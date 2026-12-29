//! Comment threads on the image (KitCommon CM-C; the shared `CommentThread` and `Comment` of the
//! document's KDM state, [`kdm_model::comments`]): `comment.list`, `comment.add`, `comment.reply`,
//! `comment.edit`, `comment.resolve`, `comment.move` and `comment.delete`, and File › Import ›
//! Comments…, which takes the notes of another PSD or `.kphoto` in as threads. A PSD's notes open
//! as threads and threads are saved as its notes (`kition_photo_io::annotations_map`).
//!
//! The writes are kition-sdk's shared ones (`kition_kit::comments`: who may write what, the mentions,
//! the ids and the answers are every kit's); the image gives them only where a thread may be
//! ([`PhotoAnchors`]): at a point of the image, in document pixels (`anchor.point`), on the image
//! (`anchor.ids` `["image"]`) or about layers (their object ids); it is `orphaned` once every
//! layer it names is gone. A PSD note holds only the text of a comment. Each write is one history
//! step and writes only threads.

use kdm_model::kition_kit::comments::{Anchors, COMMENT, Caller, THREAD};
use kdm_model::kition_kit::kdm::comment::{AnchorArea, AnchorPoint, CommentAnchor};
use kdm_model::kition_kit::kdm::{OriginKind, Tx};
use kdm_model::kition_kit::session::KitError;
use kition_photo_doc::comments::{IMAGE_OBJECT, carry, sort_threads};
use kition_photo_doc::{Comment, CommentThread, Document, ThreadAnchor};
use serde_json::{Value, json};

use crate::commands::CommandSpec;
use crate::{EngineError, Result, Session};

/// The longest anchor label, in characters.
pub const MAX_LABEL: usize = 200;
/// The most layers one anchor names.
pub const MAX_ANCHOR_IDS: usize = 100;
/// The longest quote, in characters (the protocol's limit for an anchor's text).
pub const MAX_QUOTE: usize = 500;

fn bad(cmd: &str, msg: impl Into<String>) -> EngineError {
    EngineError::BadParams { cmd: cmd.into(), msg: msg.into() }
}

fn has_doc(s: &Session) -> std::result::Result<(), String> {
    s.active().map(|_| ()).ok_or_else(|| "no document open".into())
}

fn has_threads(s: &Session) -> std::result::Result<(), String> {
    has_doc(s)?;
    if s.active().is_some_and(|d| !d.doc.comments.is_empty()) { Ok(()) } else { Err("the image has no comments".into()) }
}

/// A new object id for a thread or a comment.
fn new_id() -> String {
    kdm_model::kition_kit::kdm::ObjectId::new().as_str().to_owned()
}

/// A thread's id as the comment commands name it: `thread:<its object id>`.
pub fn thread_id(thread: &CommentThread) -> String {
    format!("{THREAD}{}", thread.id)
}

/// A comment's id as the comment commands name it: `comment:<its object id>`.
pub fn comment_id(comment: &Comment) -> String {
    format!("{COMMENT}{}", comment.id)
}

/// A thread as `comment.list` answers it: the thread and its comments by their ids
/// ([`thread_id`], [`comment_id`]).
pub fn thread_json(thread: &CommentThread, orphaned: bool) -> Value {
    let comments: Vec<Value> = thread
        .comments
        .iter()
        .map(|comment| {
            let mut out = json!({ "id": comment_id(comment), "author": comment.author, "body": comment.body });
            if let Some(fields) = out.as_object_mut() {
                if let Some(name) = &comment.name {
                    fields.insert("name".into(), json!(name));
                }
                if let Some(created) = &comment.created {
                    fields.insert("created".into(), json!(created));
                }
                if !comment.mentions.is_empty() {
                    fields.insert("mentions".into(), json!(comment.mentions));
                }
            }
            out
        })
        .collect();
    let mut out = json!({ "id": thread_id(thread), "anchor": kdm_model::comments::anchor_json(&thread.anchor), "resolved": thread.resolved, "comments": comments });
    if let (true, Some(fields)) = (orphaned, out.as_object_mut()) {
        fields.insert("orphaned".into(), json!(true));
    }
    out
}

/// The layers' object ids of the active document's KDM state (none before it has one), each with
/// its layer's number.
fn layer_objects(s: &Session) -> std::collections::HashMap<String, u64> {
    let Some(st) = s.active() else { return Default::default() };
    let Some(kdm) = st.kdm() else { return Default::default() };
    let ids = kdm.model().ids();
    st.doc.walk().into_iter().filter_map(|(_, _, layer)| ids.object(layer.id).map(|id| (id.as_str().to_owned(), layer.id.0))).collect()
}

/// The numbers of the layers `ids` names, in its order: what a PSD keeps of a layer, where its
/// object id is new each time the file is read.
fn layer_numbers(ids: &[String], layers: &std::collections::HashMap<String, u64>) -> Vec<u64> {
    ids.iter().filter_map(|id| layers.get(id).copied()).collect()
}

/// Moves the point of each thread on a layer as its layer changed from `before` to `after`: the
/// point keeps its place in the layer's area ([`kition_photo_doc::comments::follow`]), so a pin on
/// the layer's top-right corner stays there as the layer is moved, transformed or painted. A thread
/// follows the first layer it names that is in both documents and has an area in both. Answers
/// the threads (by index in `after`) whose point moves, and where to; `object_of` gives a layer's
/// object id.
pub(crate) fn follow_layers(
    before: &Document,
    after: &Document,
    object_of: impl Fn(kition_photo_doc::LayerId) -> Option<String>,
) -> Vec<(usize, [f64; 2])> {
    if after.comments.iter().all(|thread| thread.anchor.ids.iter().all(|id| id == IMAGE_OBJECT)) {
        return Vec::new();
    }
    let named: std::collections::HashSet<&str> =
        after.comments.iter().flat_map(|thread| thread.anchor.ids.iter().map(String::as_str)).filter(|id| *id != IMAGE_OBJECT).collect();
    let boxes = |doc: &Document| -> std::collections::HashMap<String, [f64; 4]> {
        let canvas = doc.bounds();
        doc.walk()
            .into_iter()
            .filter_map(|(_, _, layer)| {
                let object = object_of(layer.id).filter(|object| named.contains(object.as_str()))?;
                let r = crate::inspect::layer_area(layer, canvas)?;
                Some((object, [f64::from(r.x0), f64::from(r.y0), f64::from(r.x1), f64::from(r.y1)]))
            })
            .collect()
    };
    if named.is_empty() {
        return Vec::new();
    }
    let (was, now) = (boxes(before), boxes(after));
    after
        .comments
        .iter()
        .enumerate()
        .filter_map(|(index, thread)| {
            let id = thread.anchor.ids.iter().find(|id| was.contains_key(id.as_str()) && now.contains_key(id.as_str()))?;
            let (a, b) = (was[id.as_str()], now[id.as_str()]);
            if a == b {
                return None;
            }
            let point = kition_photo_doc::comments::follow(thread.anchor.point, a, b);
            let point = [(point[0] * 100.0).round() / 100.0, (point[1] * 100.0).round() / 100.0];
            (point != thread.anchor.point).then_some((index, point))
        })
        .collect()
}

/// Whether every layer `thread` names is gone (a thread on the image never is).
fn orphaned(thread: &CommentThread, layers: &std::collections::HashMap<String, u64>) -> bool {
    !thread.anchor.ids.iter().any(|id| id == IMAGE_OBJECT || layers.contains_key(id))
}

fn list(s: &mut Session, p: &Value) -> Result<Value> {
    const CMD: &str = "comment.list";
    let resolved = match p.get("resolved") {
        None | Some(Value::Null) => None,
        Some(Value::Bool(flag)) => Some(*flag),
        Some(_) => return Err(bad(CMD, "`resolved` must be true or false")),
    };
    let author = match p.get("author") {
        None | Some(Value::Null) => None,
        Some(Value::String(author)) => Some(author.as_str()),
        Some(_) => return Err(bad(CMD, "`author` must be a string")),
    };
    let layers = layer_objects(s);
    let st = s.active().ok_or(EngineError::NoDocument)?;
    let threads: Vec<Value> = st
        .doc
        .comments
        .iter()
        .filter(|thread| resolved.is_none_or(|wanted| thread.resolved == wanted))
        .filter(|thread| author.is_none_or(|author| thread.comments.iter().any(|comment| comment.author == author)))
        .map(|thread| {
            let mut out = thread_json(thread, orphaned(thread, &layers));
            // The comments part a host keeps beside a PSD is this list: the numbers find the
            // layers again in the file read anew (`kdm_model::PhotoSession::restore_threads`).
            let numbers = layer_numbers(&thread.anchor.ids, &layers);
            if let (false, Some(anchor)) = (numbers.is_empty(), out["anchor"].as_object_mut()) {
                anchor.insert("layers".into(), json!(numbers));
            }
            out
        })
        .collect();
    Ok(json!({ "threads": threads }))
}

/// Where a thread may be on an image, for the shared comment commands (see the module).
#[derive(Default)]
pub struct PhotoAnchors {
    /// The layers' object ids, each with its layer's number.
    pub layers: std::collections::HashMap<String, u64>,
    /// An agent asks: it names a layer by its id (`layer:<n>`) alone.
    pub agent: bool,
}

impl Anchors for PhotoAnchors {
    fn schema(&self) -> Value {
        let text = |description: &str| json!({ "type": "string", "description": description });
        let number = |description: &str| json!({ "type": "number", "required": true, "description": description });
        let point = json!({
            "type": "object", "additionalProperties": false, "required": true,
            "description": "Where its pin is, {\"x\", \"y\"} in image pixels, as comment.list reads it",
            "properties": { "x": number("Its x"), "y": number("Its y") },
        });
        let ids = if self.agent {
            "What the thread is about: \"image\" (the default) or layers, such as \"layer:3\""
        } else {
            "What the thread is about: \"image\" (the default) or layers, by their object ids or as \"layer:3\""
        };
        let mut schema = json!({
            "type": "object",
            "x-khp-type": "kdm.CommentAnchor",
            "additionalProperties": false,
            "description": format!("Where the thread is: {}", self.notation()),
            "properties": {
                "ids": { "type": "array", "items": { "type": "string", "examples": ["layer:3"] }, "description": ids },
                "point": point,
                "area": { "type": "object", "additionalProperties": false, "description": "The part of the image the thread is about, in image pixels", "properties": {
                    "x": number("Its left"), "y": number("Its top"), "width": number("Its width"), "height": number("Its height"),
                } },
                "quote": text("The words of a type layer the thread is about"),
                "label": text("A short name of the place, shown with the thread"),
            },
        });
        if !self.agent {
            schema["properties"]["layers"] = json!({ "type": "array", "items": { "type": "integer" }, "description": "The numbers of the layers `ids` names, as comment.list reads them" });
        }
        schema
    }

    fn notation(&self) -> String {
        if self.agent {
            "{ point: { x, y } in image pixels, ids?: [\"image\" or layers such as \"layer:3\"], area?: { x, y, width, height }, quote?, label? }"
        } else {
            "{ point: { x, y } in image pixels, ids?: [\"image\" or layers' object ids], area?: { x, y, width, height }, quote?, label? }"
        }
        .to_owned()
    }

    fn check(&self, _tx: &Tx<'_>, value: &Value) -> kdm_model::kition_kit::session::Result<CommentAnchor> {
        self.read(value).map_err(|message| KitError::new(format!("invalid-params: {message}")))
    }
}

impl PhotoAnchors {
    /// The anchor `value` writes: `{ ids?, point, area?, quote?, label? }`, `ids` the image's id (the default) or
    /// layers (a stored anchor names them by their object ids), `point` `{ x, y }` in document pixels, `area` the part of the image a thread is
    /// about, `quote` a type layer's words. An anchor `comment.list` read goes back as it is, so its `layers` (the
    /// numbers of the layers `ids` names) are taken where they agree with `ids`.
    fn read(&self, value: &Value) -> std::result::Result<CommentAnchor, String> {
        let Value::Object(fields) = value else { return Err(format!("`anchor` is {value}: {}", self.notation())) };
        for key in fields.keys() {
            if !matches!(key.as_str(), "ids" | "layers" | "point" | "area" | "quote" | "label") {
                return Err(format!("`anchor.{key}` is not part of an image anchor (ids, point, area, quote, label)"));
            }
        }
        let layers = &self.layers;
        // The object id of the layer an id names.
        let object = |id: &str| match crate::agent_cmds::parse(&json!(id)) {
            Some(number) => layers.iter().find(|(_, n)| **n == number.0).map(|(object, _)| object.clone()),
            None => layers.contains_key(id).then(|| id.to_owned()).filter(|_| !self.agent),
        };
        let mut ids: Vec<String> = Vec::new();
        match fields.get("ids") {
            None | Some(Value::Null) => {}
            Some(Value::Array(items)) => {
                if items.len() > MAX_ANCHOR_IDS {
                    return Err(format!("`anchor.ids` names more than {MAX_ANCHOR_IDS} objects"));
                }
                for item in items {
                    let id = item.as_str().and_then(|id| if id == IMAGE_OBJECT { Some(id.to_owned()) } else { object(id) });
                    let id = id.ok_or_else(|| {
                        format!("`anchor.ids` holds {item}, which names nothing here: \"image\", or a layer the image has, such as \"layer:3\"")
                    })?;
                    if !ids.contains(&id) {
                        ids.push(id);
                    }
                }
            }
            Some(ids) => return Err(format!("`anchor.ids` is {ids}: a list of \"image\" or layers such as \"layer:3\"")),
        }
        if let Some(numbers) = fields.get("layers").filter(|value| !value.is_null())
            && *numbers != json!(layer_numbers(&ids, layers))
        {
            return Err(format!("`anchor.layers` is {numbers}, not the numbers of the layers `anchor.ids` names: name layers by `ids`"));
        }
        if ids.is_empty() {
            ids.push(IMAGE_OBJECT.to_owned());
        }
        let point = match fields.get("point") {
            Some(point @ Value::Array(_)) => {
                return Err(format!("`anchor.point` is {point}: {{\"x\", \"y\"}} in image pixels, as comment.list reads it"));
            }
            // The form comment.list reads it in, so a thread's anchor read goes back as it is.
            Some(Value::Object(pair)) => {
                if let Some(member) = pair.keys().find(|key| !matches!(key.as_str(), "x" | "y")) {
                    return Err(format!("`anchor.point.{member}` is not a member of a point: write {{x, y}} in document pixels"));
                }
                [pair.get("x").and_then(Value::as_f64), pair.get("y").and_then(Value::as_f64)]
            }
            _ => [None, None],
        };
        let [Some(x), Some(y)] = point else { return Err("`anchor.point` must be {x, y} in document pixels".into()) };
        if !x.is_finite() || !y.is_finite() || x.abs() > 1e7 || y.abs() > 1e7 {
            return Err("`anchor.point` must be finite and within 10,000,000 pixels".into());
        }
        let text = |key: &str, most: usize| -> std::result::Result<Option<String>, String> {
            match fields.get(key) {
                None | Some(Value::Null) => Ok(None),
                Some(Value::String(text)) if text.chars().count() > most => Err(format!("`anchor.{key}` is longer than {most} characters")),
                Some(Value::String(text)) => Ok(Some(text.clone()).filter(|text| !text.trim().is_empty())),
                Some(_) => Err(format!("`anchor.{key}` must be a string")),
            }
        };
        let label = text("label", MAX_LABEL)?;
        let quote = text("quote", MAX_QUOTE)?;
        let area = match fields.get("area") {
            None | Some(Value::Null) => None,
            Some(area) => {
                let member = |key: &str| area.get(key).and_then(Value::as_f64).filter(|v| v.is_finite() && v.abs() <= 1e7);
                match (member("x"), member("y"), member("width"), member("height")) {
                    (Some(x), Some(y), Some(width), Some(height)) if width >= 0.0 && height >= 0.0 => Some(AnchorArea { x, y, width, height }),
                    _ => return Err("`anchor.area` must be { x, y, width, height } in document pixels, finite, its size not negative".into()),
                }
            }
        };
        Ok(CommentAnchor { ids, point: Some(AnchorPoint { x, y }), area, quote, label, ..Default::default() })
    }
}

/// Who runs the running comment command (`kition_kit::comments::Caller::serving`). Only the page's own person names
/// themselves (`author`, the principal the host knows them by), and only they and an agent take the name of the
/// person served: another person's command is written as who its origin says.
fn caller(s: &Session) -> Caller {
    let origin = s.origin();
    let local = origin == crate::kdm_bridge::local_person();
    let served = s.comment_name.as_deref().filter(|_| local || origin.kind == OriginKind::Agent);
    Caller { person: local, ..Caller::serving(&origin, s.comment_role, served) }
}

fn doc_of(s: &Session) -> Result<Document> {
    Ok((*s.active().ok_or(EngineError::NoDocument)?.doc).clone())
}

/// Runs the shared comment write `command` as one history step labelled `label`; one that changes nothing makes
/// none.
fn write(s: &mut Session, command: &str, p: &Value, label: &str) -> Result<Value> {
    let caller = caller(s);
    let mut params = p.clone();
    let mut color = None;
    if let Some(fields) = params.as_object_mut() {
        // The session has read it, as every command's.
        fields.remove("coalesce");
        // The colour a PSD shows a note's icon with is the person's to give, and the image's own.
        if caller.person && command == "comment.add" && fields.remove("color").is_some_and(|color| !color.is_null()) {
            let c = crate::commands::color_param(p, "color", [1.0, 1.0, 0.51, 1.0]);
            color = Some(kition_photo_color::Color::rgb(c[0], c[1], c[2]));
        }
    }
    // The layers an anchor names are objects of the image's KDM state.
    let named = params.get("anchor").and_then(|anchor| anchor.get("ids")).and_then(Value::as_array);
    if named.is_some_and(|ids| ids.iter().any(|id| id != IMAGE_OBJECT)) {
        s.active_kdm().ok();
    }
    let anchors = PhotoAnchors { layers: layer_objects(s), agent: s.origin().kind == OriginKind::Agent };
    let before = &s.active().ok_or(EngineError::NoDocument)?.doc.comments;
    let (answer, mut after) =
        kdm_model::comments::written(before, command, &params, &caller, &anchors).map_err(|e| EngineError::Other(e.to_string()))?;
    for thread in &mut after {
        match before.iter().find(|before| before.id == thread.id) {
            // The note's popup travels with its icon.
            Some(before) if thread.popup != [0.0; 4] => {
                let [x, y] = [0, 1].map(|axis| thread.anchor.point[axis] - before.anchor.point[axis]);
                thread.popup = [thread.popup[0] + x, thread.popup[1] + y, thread.popup[2] + x, thread.popup[3] + y];
            }
            Some(_) => {}
            None => thread.color = color.take().unwrap_or(kition_photo_doc::comments::DEFAULT_THREAD_COLOR),
        }
    }
    if after == *before {
        return Ok(answer);
    }
    let deleted = p.get("id").and_then(Value::as_str).and_then(|id| id.strip_prefix(THREAD)).filter(|_| command == "comment.delete");
    take(s, label, after, deleted)?;
    Ok(answer)
}

/// The edit that leaves the image with the threads `after`, `deleted` being the one it deleted as a whole.
fn take(s: &mut Session, label: &str, after: Vec<CommentThread>, deleted: Option<&str>) -> Result<()> {
    let before = doc_of(s)?.comments;
    let kept = |d: &mut Document| carry(&mut d.comments, &before, &after, deleted);
    s.edit_kept(label, Some(&kept), |d, _| {
        d.comments.clone_from(&after);
        Ok(())
    })
}

fn add(s: &mut Session, p: &Value) -> Result<Value> {
    write(s, "comment.add", p, "New Comment")
}

fn reply(s: &mut Session, p: &Value) -> Result<Value> {
    write(s, "comment.reply", p, "Reply")
}

fn edit(s: &mut Session, p: &Value) -> Result<Value> {
    write(s, "comment.edit", p, "Edit Comment")
}

fn resolve(s: &mut Session, p: &Value) -> Result<Value> {
    write(s, "comment.resolve", p, if p.get("resolved") == Some(&Value::Bool(false)) { "Reopen Comment" } else { "Resolve Comment" })
}

fn move_thread(s: &mut Session, p: &Value) -> Result<Value> {
    write(s, "comment.move", p, "Move Comment")
}

fn delete(s: &mut Session, p: &Value) -> Result<Value> {
    let whole = p.get("id").and_then(Value::as_str).is_some_and(|id| id.starts_with(THREAD));
    write(s, "comment.delete", p, if whole { "Delete Comment Thread" } else { "Delete Comment" })
}

#[cfg(not(target_arch = "wasm32"))]
fn read(path: &str) -> Result<Vec<u8>> {
    crate::file_cmds::by_path(path)?;
    std::fs::read(path).map_err(|e| EngineError::Other(format!("{path}: {e}")))
}
#[cfg(target_arch = "wasm32")]
fn read(path: &str) -> Result<Vec<u8>> {
    Err(EngineError::Other(format!("cannot read {path}: no file system on the web")))
}

/// File › Import › Comments…: append the comment threads of another PSD or `.kphoto` file (a
/// PSD's notes), under new ids. Threads outside the canvas are pulled inside when sizes differ.
fn import(s: &mut Session, p: &Value) -> Result<Value> {
    const CMD: &str = "file.import.comments";
    let path = p.get("path").and_then(Value::as_str).ok_or_else(|| bad(CMD, "pass `path` (.psd, .psb or .kphoto)"))?;
    let bytes = read(path)?;
    let name = std::path::Path::new(path).file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| path.to_string());
    import_comments_from(s, &name, &bytes)
}

/// File › Import › Comments… from file bytes (what a file picker returns).
pub fn import_comments_from(s: &mut Session, name: &str, bytes: &[u8]) -> Result<Value> {
    let src = crate::file_cmds::import(name, bytes)?;
    if src.comments.is_empty() {
        return Err(EngineError::Other(format!("{name} has no comments")));
    }
    let d = doc_of(s)?;
    let (w, h) = (f64::from(d.size.width), f64::from(d.size.height));
    let mut threads = src.comments;
    for thread in &mut threads {
        // New objects here: new ids, on the image (the other file's layers are not these).
        thread.id = new_id();
        for comment in &mut thread.comments {
            comment.id = new_id();
        }
        let point = thread.anchor.point;
        let (nx, ny) = (point[0].clamp(0.0, (w - 16.0).max(0.0)), point[1].clamp(0.0, (h - 20.0).max(0.0)));
        let (dx, dy) = (nx - point[0], ny - point[1]);
        thread.anchor = ThreadAnchor { point: [nx, ny], ..ThreadAnchor::on_image(point) };
        if thread.popup != [0.0; 4] {
            thread.popup = [thread.popup[0] + dx, thread.popup[1] + dy, thread.popup[2] + dx, thread.popup[3] + dy];
        }
    }
    let count = threads.len();
    let mut after = d.comments;
    after.extend(threads);
    sort_threads(&mut after);
    take(s, "Import Comments", after, None)?;
    let mut r = list(s, &json!({}))?;
    r["imported"] = json!(count);
    Ok(r)
}

/// The comment commands' parameters and answers are described by the shared contract
/// (`kition_kit::comments::commands`), which the binding gives them.
pub fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec {
            id: "comment.list",
            label: "Comments",
            menu: &[],
            shortcut: None,
            params: r#"{"resolved":bool?,"author":str?}"#,
            enabled: has_doc,
            run: list,
            journal: false,
        },
        CommandSpec {
            id: "comment.add",
            label: "New Comment",
            menu: &[],
            shortcut: None,
            params: r#"{"anchor":object,"body":str}"#,
            enabled: has_doc,
            run: add,
            journal: true,
        },
        CommandSpec {
            id: "comment.reply",
            label: "Reply",
            menu: &[],
            shortcut: None,
            params: r#"{"id":str,"body":str}"#,
            enabled: has_threads,
            run: reply,
            journal: true,
        },
        CommandSpec {
            id: "comment.edit",
            label: "Edit Comment",
            menu: &[],
            shortcut: None,
            params: r#"{"id":str,"body":str}"#,
            enabled: has_threads,
            run: edit,
            journal: true,
        },
        CommandSpec {
            id: "comment.resolve",
            label: "Resolve Comment",
            menu: &[],
            shortcut: None,
            params: r#"{"id":str,"resolved":bool=true}"#,
            enabled: has_threads,
            run: resolve,
            journal: true,
        },
        CommandSpec {
            id: "comment.move",
            label: "Move Comment",
            menu: &[],
            shortcut: None,
            params: r#"{"id":str,"anchor":object}"#,
            enabled: has_threads,
            run: move_thread,
            journal: true,
        },
        CommandSpec {
            id: "comment.delete",
            label: "Delete Comment",
            menu: &[],
            shortcut: None,
            params: r#"{"id":str}"#,
            enabled: has_threads,
            run: delete,
            journal: true,
        },
        CommandSpec {
            id: "file.import.comments",
            label: "Comments…",
            menu: &["File", "Import"],
            shortcut: None,
            params: r##"{"path":".psd|.psb|.kphoto with comments or notes"}"##,
            enabled: has_doc,
            run: import,
            journal: true,
        },
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use kdm_model::kition_kit::comments::Role;
    use kdm_model::kition_kit::kdm::Origin;

    fn session() -> Session {
        let mut s = Session::new();
        s.execute("file.new", json!({"width": 100, "height": 80})).unwrap();
        s
    }

    fn threads(s: &mut Session) -> Vec<Value> {
        s.execute("comment.list", json!({})).unwrap()["threads"].as_array().unwrap().clone()
    }

    fn bodies(thread: &Value) -> Vec<String> {
        thread["comments"].as_array().unwrap().iter().map(|c| c["body"].as_str().unwrap().to_owned()).collect()
    }

    /// The id a new thread or comment answers.
    fn id(answer: &Value) -> String {
        answer["id"].as_str().unwrap_or_else(|| panic!("no id in {answer}")).to_owned()
    }

    /// The id of the first comment of the first thread.
    fn first_comment(s: &mut Session) -> String {
        id(&threads(s)[0]["comments"][0])
    }

    #[test]
    fn add_reply_edit_resolve_move_delete_each_one_step() {
        let mut s = session();
        assert!(!s.is_enabled("comment.reply"));
        let added = s
            .execute("comment.add", json!({"anchor": {"point": { "x": 10, "y": 12 }, "label": "Sky"}, "body": "fix this", "author": "person:ann", "name": "Ann", "created": "2026-12-03T09:00:00Z"}))
            .unwrap();
        let thread = id(&added);
        let first = first_comment(&mut s);
        let listed = threads(&mut s);
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0]["anchor"], json!({"ids": ["image"], "point": {"x": 10.0, "y": 12.0}, "label": "Sky"}));
        assert_eq!(
            listed[0]["comments"][0],
            json!({"id": first, "author": "person:ann", "name": "Ann", "body": "fix this", "created": "2026-12-03T09:00:00Z"})
        );
        assert!(listed[0].get("orphaned").is_none());
        let steps = s.active().unwrap().history.past_len();

        let reply = s.execute("comment.reply", json!({"id": thread, "body": "done", "author": "person:bob"})).unwrap();
        let second = id(&reply);
        assert_eq!(bodies(&threads(&mut s)[0]), ["fix this", "done"]);
        let created = threads(&mut s)[0]["comments"][1]["created"].as_str().unwrap().to_owned();
        assert!(created.len() == 20 && created.ends_with('Z') && created.as_str() > "2026-01-01", "{created}");
        s.execute("comment.edit", json!({"id": first, "body": "fix the sky", "author": "person:ann"})).unwrap();
        s.execute("comment.resolve", json!({"id": thread})).unwrap();
        assert_eq!(threads(&mut s)[0]["resolved"], true);
        assert_eq!(s.execute("comment.list", json!({"resolved": false})).unwrap()["threads"], json!([]));
        s.execute("comment.move", json!({"id": thread, "anchor": {"point": {"x": 40, "y": 50}}})).unwrap();
        assert_eq!(threads(&mut s)[0]["anchor"]["point"], json!({"x": 40.0, "y": 50.0}));
        assert_eq!(s.active().unwrap().history.past_len(), steps + 4, "each write is one step");
        // Undo takes the last write back.
        assert!(s.undo());
        assert_eq!(threads(&mut s)[0]["anchor"]["point"], json!({"x": 10.0, "y": 12.0}));
        s.execute("comment.delete", json!({"id": second})).unwrap();
        assert_eq!(bodies(&threads(&mut s)[0]), ["fix the sky"]);
        // The last comment takes the thread with it.
        s.execute("comment.delete", json!({"id": first})).unwrap();
        assert!(threads(&mut s).is_empty());
        assert!(s.execute("comment.reply", json!({"id": thread, "body": "late"})).is_err());
        assert!(s.undo());
        s.execute("comment.delete", json!({"id": thread})).unwrap();
        assert!(threads(&mut s).is_empty());
    }

    #[test]
    fn anchors_and_comments_are_checked() {
        let mut s = session();
        for params in [
            json!({"body": "where?"}),
            json!({"anchor": {}, "body": "where?"}),
            json!({"anchor": {"point": { "x": 1, "y": 2 }, "page": "p"}, "body": "where?"}),
            json!({"anchor": {"ids": ["missing"], "point": { "x": 1, "y": 2 }}, "body": "where?"}),
            json!({"anchor": {"point": { "x": 1e300, "y": 0 }}, "body": "far"}),
            json!({"anchor": {"point": { "x": 1, "y": 2 }}, "body": "   "}),
            json!({"anchor": {"point": { "x": 1, "y": 2 }}}),
        ] {
            assert!(s.execute("comment.add", params.clone()).is_err(), "{params}");
        }
        assert!(threads(&mut s).is_empty(), "nothing was written by the refused calls");
        let thread = id(&s.execute("comment.add", json!({"anchor": {"point": { "x": 1, "y": 2 }}, "body": "fine"})).unwrap());
        assert!(s.execute("comment.delete", json!({"id": "comment:missing"})).is_err());
        assert!(s.execute("comment.edit", json!({"id": "comment:missing", "body": "x"})).is_err());
        assert!(s.execute("comment.edit", json!({"id": thread, "body": "x"})).is_err(), "a thread's id is no comment's");
        assert!(s.execute("comment.resolve", json!({"id": "thread:missing"})).is_err());
        assert!(s.execute("file.import.comments", json!({})).is_err());
        assert!(s.execute("file.import.comments", json!({"path": "/nonexistent/x.psd"})).is_err());
    }

    #[test]
    fn a_comment_is_written_as_its_caller_and_changed_by_its_author_only() {
        let mut s = session();
        let carol = Origin::person("person:carol");
        let added = s.execute_as("comment.add", json!({"anchor": {"point": { "x": 5, "y": 5 }}, "body": "From Carol"}), &carol).unwrap();
        let (thread, first) = (id(&added), first_comment(&mut s));
        assert_eq!(threads(&mut s)[0]["comments"][0]["author"], "person:carol");
        let error = s.execute_as("comment.reply", json!({"id": thread, "body": "As Dave", "author": "person:dave"}), &carol).unwrap_err();
        assert!(error.to_string().contains("`author` is not yours to give"), "{error}");
        let dave = Origin::person("person:dave");
        let error = s.execute_as("comment.edit", json!({"id": first, "body": "Dave's"}), &dave).unwrap_err();
        assert!(error.to_string().contains("only its author"), "{error}");
        s.execute_as("comment.edit", json!({"id": first, "body": "Carol's words"}), &carol).unwrap();
        assert_eq!(bodies(&threads(&mut s)[0]), ["Carol's words"]);
        let agent = Origin::agent("agent:helper");
        s.execute_as("comment.reply", json!({"id": thread, "body": "Noted"}), &agent).unwrap();
        assert_eq!(threads(&mut s)[0]["comments"][1]["author"], "agent:helper");
    }

    /// KitCommon CM-C12: one who may only comment deletes and moves only their own; one who may
    /// edit any; one who may only view writes nothing.
    #[test]
    fn the_comment_role_decides_who_deletes_and_moves() {
        let mut s = session();
        let carol = Origin::person("person:carol");
        let dave = Origin::person("person:dave");
        let added = s.execute_as("comment.add", json!({"anchor": {"point": { "x": 5, "y": 5 }}, "body": "From Carol"}), &carol).unwrap();
        let (thread, first) = (id(&added), first_comment(&mut s));
        let reply = id(&s.execute_as("comment.reply", json!({"id": thread, "body": "From Dave"}), &dave).unwrap());
        s.comment_role = Role::Comment;
        let refused = s.execute_as("comment.delete", json!({"id": first}), &dave).unwrap_err();
        assert!(refused.to_string().contains("only its author"), "{refused}");
        let refused = s.execute_as("comment.delete", json!({"id": thread}), &dave).unwrap_err();
        assert!(refused.to_string().contains("only when its every comment is their own"), "{refused}");
        assert!(s.execute_as("comment.move", json!({"id": thread, "anchor": {"point": { "x": 9, "y": 9 }}}), &dave).is_err());
        s.execute_as("comment.delete", json!({"id": reply}), &dave).unwrap();
        s.comment_role = Role::View;
        let refused = s.execute_as("comment.reply", json!({"id": thread, "body": "Late"}), &carol).unwrap_err();
        assert!(refused.to_string().starts_with("read-only:"), "{refused}");
        s.comment_role = Role::Edit;
        s.execute_as("comment.delete", json!({"id": first}), &dave).unwrap();
        assert!(threads(&mut s).is_empty());
    }

    /// KitCommon CM-C13: a comment keeps the people its text mentions, checked against its body;
    /// an edit replaces them.
    #[test]
    fn mentions_are_kept_checked_and_replaced() {
        let mut s = session();
        let mention = json!([{"person": "u_7", "name": "Bo", "start": 0, "length": 3}]);
        let added = s.execute("comment.add", json!({"anchor": {"point": { "x": 5, "y": 5 }}, "body": "@Bo look", "mentions": mention})).unwrap();
        let (thread, first) = (id(&added), first_comment(&mut s));
        assert_eq!(threads(&mut s)[0]["comments"][0]["mentions"], mention);
        let outside = json!([{"person": "u_7", "name": "Bo", "start": 4, "length": 3}]);
        assert!(s.execute("comment.reply", json!({"id": thread, "body": "@Bo hi", "mentions": outside})).is_err());
        s.execute("comment.edit", json!({"id": first, "body": "look again"})).unwrap();
        assert!(threads(&mut s)[0]["comments"][0].get("mentions").is_none(), "an edit without mentions has none");
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn import_comments_from_kition_photo_and_psd() {
        let dir = std::env::temp_dir().join(format!("pc-comments-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut src =
            Document::new("src", kition_photo_doc::Size::new(400, 400), kition_photo_color::ColorMode::Rgb, kition_photo_color::SampleType::U8);
        let first = Comment { id: new_id(), author: "QA".into(), name: None, body: "from kphoto".into(), created: None, mentions: Vec::new() };
        src.comments.push(CommentThread::new(new_id(), ThreadAnchor::on_image([300.0, 300.0]), first));
        let pc = dir.join("a.kphoto");
        std::fs::write(&pc, kdm_model::kphoto::save(&src, None).unwrap()).unwrap();
        let mut s = session();
        let r = s.execute("file.import.comments", json!({"path": pc.to_str().unwrap()})).unwrap();
        assert_eq!(r["imported"], 1);
        // Pulled inside the 100×80 canvas, under a new id.
        let thread = &s.active().unwrap().doc.comments[0];
        assert_eq!(thread.comments[0].body, "from kphoto");
        assert_ne!(thread.id, src.comments[0].id);
        assert!(thread.anchor.point[0] <= 84.0 && thread.anchor.point[1] <= 60.0);
        // A PSD with notes (corpus sample, feature `corpus`) appends two more.
        #[cfg(feature = "corpus")]
        {
            let psd = concat!(env!("CARGO_MANIFEST_DIR"), "/../../../corpus/psd/ag-psd/read-write/annotations/src.psd");
            assert!(std::path::Path::new(psd).exists(), "{psd} is missing: run `cargo xtask corpus --all`");
            s.execute("file.import.comments", json!({"path": psd})).unwrap();
            assert_eq!(s.active().unwrap().doc.comments.len(), 3);
        }
        // A file without comments is an error.
        let empty = dir.join("b.kphoto");
        src.comments.clear();
        std::fs::write(&empty, kdm_model::kphoto::save(&src, None).unwrap()).unwrap();
        assert!(s.execute("file.import.comments", json!({"path": empty.to_str().unwrap()})).is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
