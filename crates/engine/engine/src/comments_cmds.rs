//! Comment threads on the image (KitCommon CM-C; the shared `CommentThread` and `Comment` of the
//! document's KDM state, [`kdm_model::comments`]): `comment.list`, `comment.add`, `comment.reply`,
//! `comment.edit`, `comment.resolve`, `comment.move` and `comment.delete`, and File › Import ›
//! Comments…, which takes the notes of another PSD or `.kphoto` in as threads. A PSD's notes open
//! as threads and threads are saved as its notes (`kition_photo_io::annotations_map`).
//!
//! A thread is at a point of the image, in document pixels (`anchor.point`), on the image
//! (`anchor.ids` `["image"]`) or about layers (their object ids); it is `orphaned` once every
//! layer it names is gone. A comment is written as its caller: the page's own person names
//! themselves (`author`, the principal the host knows them by), an agent acting for a person
//! writes as that person's agent (`agent:local` for `person:local`), anyone else writes as the
//! principal they run as; only a comment's author changes its text. Who may delete or move what is
//! KitCommon CM-C12's one rule, by the session's comment role ([`Session::comment_role`], which the
//! editor sets, `setCommentRole`): one who may edit deletes and moves any comment or thread, a
//! commenter only their own (a thread only when every comment in it is theirs), one who may only
//! view writes nothing. A comment keeps the people its text mentions (`mentions`,
//! `kdm.CommentMentions`, CM-C13), checked against its body; a PSD note holds only the text. Each
//! write is one history step and writes only threads.

use kdm_model::kition_kit::comments::{COMMENT, Role, THREAD};
use kdm_model::kition_kit::kdm::comment::CommentMention;
use kition_photo_doc::comments::{IMAGE_OBJECT, sort_threads};
use kition_photo_doc::{Comment, CommentThread, Document, ThreadAnchor};
use serde_json::{Value, json};

use crate::commands::CommandSpec;
use crate::{EngineError, Result, Session};

/// The longest comment, in characters.
pub const MAX_BODY: usize = 10_000;
/// The longest anchor label and display name, in characters.
pub const MAX_LABEL: usize = 200;
/// The most layers one anchor names.
pub const MAX_ANCHOR_IDS: usize = 100;
/// The longest quote, in characters (the protocol's limit for an anchor's text).
pub const MAX_QUOTE: usize = 500;

/// The commands that write only comment threads (kit.json `collaboration.comments.commands`): a
/// person who may only comment runs them.
pub const WRITES: &[&str] = &["comment.add", "comment.reply", "comment.edit", "comment.resolve", "comment.move", "comment.delete"];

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

/// Now, ISO 8601 UTC to the second: the page's clock in WebAssembly, the system's natively.
fn now() -> String {
    #[cfg(target_arch = "wasm32")]
    {
        #[allow(clippy::cast_possible_truncation)]
        let seconds = (js_sys::Date::now() / 1000.0).floor() as i64;
        let days = seconds.div_euclid(86_400);
        let of_day = seconds.rem_euclid(86_400);
        let z = days + 719_468;
        let era = z.div_euclid(146_097);
        let doe = z.rem_euclid(146_097);
        let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
        let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
        let mp = (5 * doy + 2) / 153;
        let day = doy - (153 * mp + 2) / 5 + 1;
        let month = if mp < 10 { mp + 3 } else { mp - 9 };
        let year = yoe + era * 400 + i64::from(month <= 2);
        format!("{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}Z", of_day / 3600, of_day % 3600 / 60, of_day % 60)
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        crate::analysis_cmds::now_iso()
    }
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

/// Who runs a comment command, when, and what their role lets them do (CM-C12).
struct Caller {
    principal: String,
    /// The page's own person, whose principal the host knows and passes as `author`.
    local: bool,
    now: String,
    role: Role,
    /// The caller's display name, written on a comment given no `name` and by which a comment whose
    /// author is only a name is theirs: the page's person's ([`Session::comment_name`]), also for a
    /// step the editor runs for them, or an agent's own (`kition_kit::comments::Caller::serving`).
    name: Option<String>,
}

/// Whether `comment` is the own comment of `caller`, who writes as `who` (CM-C12: by id, or for an
/// author that is only a name, by the person's display name).
fn owns(comment: &Comment, caller: &Caller, who: &str) -> bool {
    kdm_model::kition_kit::comments::is_own(&comment.author, comment.name.as_deref(), who, caller.name.as_deref())
}

fn caller(s: &Session) -> Caller {
    let origin = s.origin();
    // An agent acting for the person `person:<p>` writes as that person's agent, `agent:<p>`
    // (the SDK's shared comment contract); anyone else as the principal they run as.
    let local = origin == crate::kdm_bridge::local_person();
    // The person's name goes on their comments and on those of a step the editor runs for them
    // (an `ai/run` origin); any other agent keeps its own name.
    let served = s.comment_name.as_deref().filter(|_| local || origin.kind == kdm_model::kition_kit::kdm::OriginKind::Agent);
    Caller {
        local,
        principal: kdm_model::kition_kit::comments::author_of(&origin),
        now: now(),
        role: s.comment_role,
        name: kdm_model::kition_kit::comments::Caller::serving(&origin, s.comment_role, served).name,
    }
}

/// The caller of comment write `cmd`, refused when they may only view (CM-C12).
fn writer(s: &Session, cmd: &str) -> Result<Caller> {
    let caller = caller(s);
    if caller.role == Role::View {
        return Err(EngineError::Other(format!("read-only: {cmd} changes comments, and this document is open to view only")));
    }
    Ok(caller)
}

/// Refuses a whole thread to a caller who may only comment unless every comment in it is `who`'s
/// (CM-C12): `does` is what they tried (`deletes`, `moves`).
fn own_thread(thread: &CommentThread, caller: &Caller, who: &str, cmd: &str, does: &str) -> Result<()> {
    if caller.role == Role::Edit {
        return Ok(());
    }
    match thread.comments.iter().find(|comment| !owns(comment, caller, who)) {
        Some(other) => Err(bad(
            cmd,
            format!(
                "thread {} holds comment {}, {:?}'s: one who may only comment {does} a thread only when its every comment is their own; only its author deletes that comment",
                thread_id(thread),
                comment_id(other),
                other.author
            ),
        )),
        None => Ok(()),
    }
}

/// `p.mentions` (`kdm.CommentMentions`) checked against `body` (CM-C13): none when left out.
fn mentions(p: &Value, cmd: &str, body: &str) -> Result<Vec<CommentMention>> {
    let mentions: Vec<CommentMention> = match p.get("mentions") {
        None | Some(Value::Null) => return Ok(Vec::new()),
        Some(value @ Value::Array(_)) => serde_json::from_value(value.clone()).map_err(|error| {
            bad(cmd, format!("`mentions` is a list of {{person, name, start, length}} (start and length in UTF-16 units of `body`): {error}"))
        })?,
        Some(other) => return Err(bad(cmd, format!("`mentions` is {other}: a list of {{person, name, start, length}}"))),
    };
    match kdm_model::kition_kit::comments::mentions_problem(body, &mentions) {
        Some(problem) => Err(bad(cmd, format!("`mentions`: {problem}"))),
        None => Ok(mentions),
    }
}

fn opt_string<'a>(p: &'a Value, cmd: &str, key: &str) -> Result<Option<&'a str>> {
    match p.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(text)) => Ok(Some(text.as_str())),
        Some(_) => Err(bad(cmd, format!("`{key}` must be a string"))),
    }
}

/// A comment's text: not blank, at most [`MAX_BODY`] characters.
fn body(p: &Value, cmd: &str) -> Result<String> {
    let body = opt_string(p, cmd, "body")?.ok_or_else(|| bad(cmd, "`body` must be the comment's text"))?;
    if body.trim().is_empty() {
        return Err(bad(cmd, "`body` is empty"));
    }
    if body.chars().count() > MAX_BODY {
        return Err(bad(cmd, format!("`body` is longer than {MAX_BODY} characters")));
    }
    Ok(body.to_owned())
}

/// Whom a comment is written as: the caller (see the module).
fn author(p: &Value, cmd: &str, caller: &Caller) -> Result<String> {
    match opt_string(p, cmd, "author")? {
        Some(author) if caller.local || author == caller.principal => Ok(author.to_owned()),
        Some(author) => Err(bad(cmd, format!("author {author:?} is not the caller ({}); a comment is written as its caller", caller.principal))),
        None => Ok(caller.principal.clone()),
    }
}

fn new_comment(p: &Value, cmd: &str, caller: &Caller) -> Result<Comment> {
    let body = body(p, cmd)?;
    let author = author(p, cmd, caller)?;
    let name = match opt_string(p, cmd, "name")? {
        Some(name) if name.chars().count() > MAX_LABEL => return Err(bad(cmd, format!("`name` is longer than {MAX_LABEL} characters"))),
        Some(name) if !name.trim().is_empty() => Some(name.to_owned()),
        _ => caller.name.clone(),
    };
    let created = opt_string(p, cmd, "created")?.map_or_else(|| caller.now.clone(), str::to_owned);
    let mentions = mentions(p, cmd, &body)?;
    Ok(Comment { id: new_id(), author, name, body, created: Some(created), mentions })
}

/// A Photo anchor: `{ ids?, point, area?, quote?, label? }`, `ids` the image's id (the default) or
/// layers' object ids, `point` `[x, y]` or `{ x, y }` in document pixels, `area` `{ x, y, width,
/// height }` in document pixels (the part of the image a thread is about), `quote` a type layer's
/// words. An anchor `comment.list` read goes back as it is, so its `layers` (the numbers of the
/// layers `ids` names) are taken where they agree with `ids`.
fn anchor(s: &Session, value: Option<&Value>, cmd: &str) -> Result<ThreadAnchor> {
    let Some(Value::Object(fields)) = value else {
        return Err(bad(cmd, "`anchor` must be { ids?, point, area?, quote?, label? }"));
    };
    for key in fields.keys() {
        if !matches!(key.as_str(), "ids" | "layers" | "point" | "area" | "quote" | "label") {
            return Err(bad(cmd, format!("`anchor.{key}` is not part of an image anchor (ids, point, area, quote, label)")));
        }
    }
    let layers = layer_objects(s);
    let mut ids: Vec<String> = Vec::new();
    match fields.get("ids") {
        None | Some(Value::Null) => {}
        Some(Value::Array(items)) => {
            if items.len() > MAX_ANCHOR_IDS {
                return Err(bad(cmd, format!("`anchor.ids` names more than {MAX_ANCHOR_IDS} objects")));
            }
            for item in items {
                let id = item.as_str().ok_or_else(|| bad(cmd, "`anchor.ids` must hold object ids (strings)"))?;
                if id != IMAGE_OBJECT && !layers.contains_key(id) {
                    return Err(bad(cmd, format!("no layer or image {id}: `anchor.ids` names \"image\" or layers by their object ids")));
                }
                if !ids.iter().any(|known| known == id) {
                    ids.push(id.to_owned());
                }
            }
        }
        Some(_) => return Err(bad(cmd, "`anchor.ids` must be a list of object ids")),
    }
    if let Some(numbers) = fields.get("layers").filter(|value| !value.is_null())
        && *numbers != json!(layer_numbers(&ids, &layers))
    {
        return Err(bad(cmd, format!("`anchor.layers` is {numbers}, not the numbers of the layers `anchor.ids` names: name layers by `ids`")));
    }
    if ids.is_empty() {
        ids.push(IMAGE_OBJECT.to_owned());
    }
    let point = match fields.get("point") {
        Some(Value::Array(pair)) if pair.len() == 2 => [pair[0].as_f64(), pair[1].as_f64()],
        // The form comment.list reads it in, so a thread's anchor read goes back as it is.
        Some(Value::Object(pair)) => {
            if let Some(member) = pair.keys().find(|key| !matches!(key.as_str(), "x" | "y")) {
                return Err(bad(cmd, format!("`anchor.point.{member}` is not a member of a point: write [x, y] or {{x, y}} in document pixels")));
            }
            [pair.get("x").and_then(Value::as_f64), pair.get("y").and_then(Value::as_f64)]
        }
        _ => return Err(bad(cmd, "`anchor.point` must be [x, y] or {x, y} in document pixels")),
    };
    let [Some(x), Some(y)] = point else { return Err(bad(cmd, "`anchor.point` must be [x, y] or {x, y} in document pixels")) };
    if !x.is_finite() || !y.is_finite() || x.abs() > 1e7 || y.abs() > 1e7 {
        return Err(bad(cmd, "`anchor.point` must be finite and within 10,000,000 pixels"));
    }
    let text = |key: &str, most: usize| -> Result<Option<String>> {
        match fields.get(key) {
            None | Some(Value::Null) => Ok(None),
            Some(Value::String(text)) if text.chars().count() > most => Err(bad(cmd, format!("`anchor.{key}` is longer than {most} characters"))),
            Some(Value::String(text)) => Ok(Some(text.clone()).filter(|text| !text.trim().is_empty())),
            Some(_) => Err(bad(cmd, format!("`anchor.{key}` must be a string"))),
        }
    };
    let label = text("label", MAX_LABEL)?;
    let quote = text("quote", MAX_QUOTE)?;
    let area = match fields.get("area") {
        None | Some(Value::Null) => None,
        Some(Value::Object(area)) => {
            let member = |key: &str| area.get(key).and_then(Value::as_f64).filter(|v| v.is_finite() && v.abs() <= 1e7);
            match (member("x"), member("y"), member("width"), member("height")) {
                (Some(x), Some(y), Some(width), Some(height)) if width >= 0.0 && height >= 0.0 => Some([x, y, width, height]),
                _ => return Err(bad(cmd, "`anchor.area` must be { x, y, width, height } in document pixels, finite, its size not negative")),
            }
        }
        Some(_) => return Err(bad(cmd, "`anchor.area` must be { x, y, width, height } in document pixels")),
    };
    Ok(ThreadAnchor { ids, point: [x, y], area, quote, label })
}

/// The index of the thread `id` names (`thread:<id>`, as comment.list answers it).
fn thread_at(doc: &Document, p: &Value, cmd: &str) -> Result<usize> {
    let named = opt_string(p, cmd, "id")?.ok_or_else(|| bad(cmd, "`id` must be a comment thread's id (thread:<id>), as comment.list answers it"))?;
    let id = named
        .strip_prefix(THREAD)
        .ok_or_else(|| bad(cmd, format!("`id` {named:?} is no thread's id: a thread's id is thread:<id>, as comment.list answers it")))?;
    doc.comments.iter().position(|thread| thread.id == id).ok_or_else(|| bad(cmd, format!("no comment thread {named}")))
}

/// The index of the comment `comment` names in `thread` (`comment:<id>`, as comment.list answers it).
fn comment_at(thread: &CommentThread, p: &Value, cmd: &str) -> Result<usize> {
    let named = opt_string(p, cmd, "comment")?.ok_or_else(|| bad(cmd, "`comment` must be a comment's id (comment:<id>)"))?;
    let id = named
        .strip_prefix(COMMENT)
        .ok_or_else(|| bad(cmd, format!("`comment` {named:?} is no comment's id: a comment's id is comment:<id>, as comment.list answers it")))?;
    thread.comments.iter().position(|comment| comment.id == id).ok_or_else(|| bad(cmd, format!("no comment {named} in thread {}", thread_id(thread))))
}

fn doc_of(s: &Session) -> Result<Document> {
    Ok((*s.active().ok_or(EngineError::NoDocument)?.doc).clone())
}

fn add(s: &mut Session, p: &Value) -> Result<Value> {
    const CMD: &str = "comment.add";
    let caller = writer(s, CMD)?;
    let anchor = anchor(s, p.get("anchor"), CMD)?;
    let first = new_comment(p, CMD, &caller)?;
    let mut thread = CommentThread::new(new_id(), anchor, first);
    if p.get("color").is_some() {
        let c = crate::commands::color_param(p, "color", [1.0, 1.0, 0.51, 1.0]);
        thread.color = kition_photo_color::Color::rgb(c[0], c[1], c[2]);
    }
    let out = json!({ "thread": thread_id(&thread), "comment": comment_id(&thread.comments[0]) });
    s.edit("New Comment", |d, _| {
        d.comments.push(thread);
        sort_threads(&mut d.comments);
        Ok(())
    })?;
    Ok(out)
}

fn reply(s: &mut Session, p: &Value) -> Result<Value> {
    const CMD: &str = "comment.reply";
    let caller = writer(s, CMD)?;
    let at = thread_at(&doc_of(s)?, p, CMD)?;
    let comment = new_comment(p, CMD, &caller)?;
    let out = json!({ "thread": thread_id(&doc_of(s)?.comments[at]), "comment": comment_id(&comment) });
    s.edit("Reply", |d, _| {
        d.comments[at].comments.push(comment);
        Ok(())
    })?;
    Ok(out)
}

fn edit(s: &mut Session, p: &Value) -> Result<Value> {
    const CMD: &str = "comment.edit";
    let caller = writer(s, CMD)?;
    let doc = doc_of(s)?;
    let at = thread_at(&doc, p, CMD)?;
    let index = comment_at(&doc.comments[at], p, CMD)?;
    let body = body(p, CMD)?;
    let who = author(p, CMD, &caller)?;
    let written = &doc.comments[at].comments[index];
    // Whoever may edit the document changes only their own comments' text, as does a commenter.
    if !owns(written, &caller, &who) {
        return Err(bad(CMD, format!("the comment is {:?}'s; only its author changes it", written.author)));
    }
    // The new text's mentions replace the old ones: none when left out.
    let mentions = mentions(p, CMD, &body)?;
    let out = json!({ "thread": thread_id(&doc.comments[at]), "comment": comment_id(written) });
    if written.body == body && written.mentions == mentions {
        return Ok(out);
    }
    s.edit("Edit Comment", |d, _| {
        let comment = &mut d.comments[at].comments[index];
        comment.body = body;
        comment.mentions = mentions;
        Ok(())
    })?;
    Ok(out)
}

fn resolve(s: &mut Session, p: &Value) -> Result<Value> {
    const CMD: &str = "comment.resolve";
    writer(s, CMD)?;
    let doc = doc_of(s)?;
    let at = thread_at(&doc, p, CMD)?;
    let resolved = match p.get("resolved") {
        None | Some(Value::Null) => true,
        Some(Value::Bool(flag)) => *flag,
        Some(_) => return Err(bad(CMD, "`resolved` must be true or false")),
    };
    let out = json!({ "thread": thread_id(&doc.comments[at]), "resolved": resolved });
    if doc.comments[at].resolved == resolved {
        return Ok(out);
    }
    s.edit(if resolved { "Resolve Comment" } else { "Reopen Comment" }, |d, _| {
        d.comments[at].resolved = resolved;
        Ok(())
    })?;
    Ok(out)
}

fn move_thread(s: &mut Session, p: &Value) -> Result<Value> {
    const CMD: &str = "comment.move";
    let caller = writer(s, CMD)?;
    let doc = doc_of(s)?;
    let at = thread_at(&doc, p, CMD)?;
    let who = author(p, CMD, &caller)?;
    own_thread(&doc.comments[at], &caller, &who, CMD, "moves")?;
    let anchor = anchor(s, p.get("anchor"), CMD)?;
    let out = json!({ "thread": thread_id(&doc.comments[at]) });
    if doc.comments[at].anchor == anchor {
        return Ok(out);
    }
    s.edit("Move Comment", |d, _| {
        let thread = &mut d.comments[at];
        // The note's popup travels with its icon.
        let (dx, dy) = (anchor.point[0] - thread.anchor.point[0], anchor.point[1] - thread.anchor.point[1]);
        if thread.popup != [0.0; 4] {
            thread.popup = [thread.popup[0] + dx, thread.popup[1] + dy, thread.popup[2] + dx, thread.popup[3] + dy];
        }
        thread.anchor = anchor;
        Ok(())
    })?;
    Ok(out)
}

fn delete(s: &mut Session, p: &Value) -> Result<Value> {
    const CMD: &str = "comment.delete";
    let caller = writer(s, CMD)?;
    let doc = doc_of(s)?;
    let at = thread_at(&doc, p, CMD)?;
    let id = thread_id(&doc.comments[at]);
    let who = author(p, CMD, &caller)?;
    match opt_string(p, CMD, "comment")? {
        Some(_) => {
            let index = comment_at(&doc.comments[at], p, CMD)?;
            let written = &doc.comments[at].comments[index];
            if caller.role != Role::Edit && !owns(written, &caller, &who) {
                return Err(bad(CMD, format!("the comment is {:?}'s; only its author deletes it", written.author)));
            }
            s.edit("Delete Comment", |d, _| {
                d.comments[at].comments.remove(index);
                // Its last comment takes the thread with it.
                if d.comments[at].comments.is_empty() {
                    d.comments.remove(at);
                }
                Ok(())
            })?;
        }
        None => {
            own_thread(&doc.comments[at], &caller, &who, CMD, "deletes")?;
            s.edit("Delete Comment Thread", |d, _| {
                d.comments.remove(at);
                Ok(())
            })?;
        }
    }
    Ok(json!({ "thread": id }))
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
    s.edit("Import Comments", |d, _| {
        d.comments.extend(threads);
        sort_threads(&mut d.comments);
        Ok(())
    })?;
    let mut r = list(s, &json!({}))?;
    r["imported"] = json!(count);
    Ok(r)
}

pub fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec {
            id: "comment.list",
            label: "Comments",
            menu: &[],
            shortcut: None,
            params: r#"{"resolved":bool?,"author":str?} → threads (id, anchor with the numbers of its `layers`, resolved, comments: id, author, name, body, created, mentions; orphaned)"#,
            enabled: has_doc,
            run: list,
            journal: false,
        },
        CommandSpec {
            id: "comment.add",
            label: "New Comment",
            menu: &[],
            shortcut: None,
            params: r##"{"anchor":{"ids":["image"|layer object id]?,"point":[x,y]|{x,y} px,"area":{"x":px,"y":px,"width":px,"height":px}?,"quote":str?,"label":str?},"body":str,"mentions":[{"person":str,"name":str,"start":int,"length":int}]?,"author":str?,"name":str?,"created":ISO 8601?,"color":object?}"##,
            enabled: has_doc,
            run: add,
            journal: true,
        },
        CommandSpec {
            id: "comment.reply",
            label: "Reply",
            menu: &[],
            shortcut: None,
            params: r#"{"id":thread id,"body":str,"mentions":[{"person":str,"name":str,"start":int,"length":int}]?,"author":str?,"name":str?,"created":ISO 8601?}"#,
            enabled: has_threads,
            run: reply,
            journal: true,
        },
        CommandSpec {
            id: "comment.edit",
            label: "Edit Comment",
            menu: &[],
            shortcut: None,
            params: r#"{"id":thread id,"comment":comment id,"body":str,"mentions":[{"person":str,"name":str,"start":int,"length":int}]?,"author":str?}"#,
            enabled: has_threads,
            run: edit,
            journal: true,
        },
        CommandSpec {
            id: "comment.resolve",
            label: "Resolve Comment",
            menu: &[],
            shortcut: None,
            params: r#"{"id":thread id,"resolved":bool=true}"#,
            enabled: has_threads,
            run: resolve,
            journal: true,
        },
        CommandSpec {
            id: "comment.move",
            label: "Move Comment",
            menu: &[],
            shortcut: None,
            params: r#"{"id":thread id,"anchor":{"ids":["image"|layer object id]?,"point":[x,y]|{x,y} px,"area":{"x":px,"y":px,"width":px,"height":px}?,"quote":str?,"label":str?},"author":str?}"#,
            enabled: has_threads,
            run: move_thread,
            journal: true,
        },
        CommandSpec {
            id: "comment.delete",
            label: "Delete Comment",
            menu: &[],
            shortcut: None,
            params: r#"{"id":thread id,"comment":comment id? (the whole thread without it),"author":str?}"#,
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

    #[test]
    fn add_reply_edit_resolve_move_delete_each_one_step() {
        let mut s = session();
        assert!(!s.is_enabled("comment.reply"));
        let added = s
            .execute("comment.add", json!({"anchor": {"point": [10, 12], "label": "Sky"}, "body": "fix this", "author": "person:ann", "name": "Ann", "created": "2026-12-03T09:00:00Z"}))
            .unwrap();
        let thread = added["thread"].as_str().unwrap().to_owned();
        let first = added["comment"].as_str().unwrap().to_owned();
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
        let second = reply["comment"].as_str().unwrap().to_owned();
        assert_eq!(bodies(&threads(&mut s)[0]), ["fix this", "done"]);
        let created = threads(&mut s)[0]["comments"][1]["created"].as_str().unwrap().to_owned();
        assert!(created.len() == 20 && created.ends_with('Z') && created.as_str() > "2026-01-01", "{created}");
        s.execute("comment.edit", json!({"id": thread, "comment": first, "body": "fix the sky", "author": "person:ann"})).unwrap();
        s.execute("comment.resolve", json!({"id": thread})).unwrap();
        assert_eq!(threads(&mut s)[0]["resolved"], true);
        assert_eq!(s.execute("comment.list", json!({"resolved": false})).unwrap()["threads"], json!([]));
        s.execute("comment.move", json!({"id": thread, "anchor": {"point": {"x": 40, "y": 50}}})).unwrap();
        assert_eq!(threads(&mut s)[0]["anchor"]["point"], json!({"x": 40.0, "y": 50.0}));
        assert_eq!(s.active().unwrap().history.past_len(), steps + 4, "each write is one step");
        // Undo takes the last write back.
        assert!(s.undo());
        assert_eq!(threads(&mut s)[0]["anchor"]["point"], json!({"x": 10.0, "y": 12.0}));
        s.execute("comment.delete", json!({"id": thread, "comment": second})).unwrap();
        assert_eq!(bodies(&threads(&mut s)[0]), ["fix the sky"]);
        // The last comment takes the thread with it.
        s.execute("comment.delete", json!({"id": thread, "comment": first})).unwrap();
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
            json!({"anchor": {"point": [1, 2], "page": "p"}, "body": "where?"}),
            json!({"anchor": {"ids": ["missing"], "point": [1, 2]}, "body": "where?"}),
            json!({"anchor": {"point": [1e300, 0]}, "body": "far"}),
            json!({"anchor": {"point": [1, 2]}, "body": "   "}),
            json!({"anchor": {"point": [1, 2]}}),
        ] {
            assert!(s.execute("comment.add", params.clone()).is_err(), "{params}");
        }
        assert!(threads(&mut s).is_empty(), "nothing was written by the refused calls");
        let thread = s.execute("comment.add", json!({"anchor": {"point": [1, 2]}, "body": "fine"})).unwrap()["thread"].as_str().unwrap().to_owned();
        assert!(s.execute("comment.delete", json!({"id": thread, "comment": "missing"})).is_err());
        assert!(s.execute("comment.edit", json!({"id": thread, "comment": "missing", "body": "x"})).is_err());
        assert!(s.execute("comment.resolve", json!({"id": "missing"})).is_err());
        assert!(s.execute("file.import.comments", json!({})).is_err());
        assert!(s.execute("file.import.comments", json!({"path": "/nonexistent/x.psd"})).is_err());
    }

    #[test]
    fn a_comment_is_written_as_its_caller_and_changed_by_its_author_only() {
        let mut s = session();
        let carol = Origin::person("person:carol");
        let added = s.execute_as("comment.add", json!({"anchor": {"point": [5, 5]}, "body": "From Carol"}), &carol).unwrap();
        let thread = added["thread"].as_str().unwrap().to_owned();
        let first = added["comment"].as_str().unwrap().to_owned();
        assert_eq!(threads(&mut s)[0]["comments"][0]["author"], "person:carol");
        let error = s.execute_as("comment.reply", json!({"id": thread, "body": "As Dave", "author": "person:dave"}), &carol).unwrap_err();
        assert!(error.to_string().contains("caller"), "{error}");
        let dave = Origin::person("person:dave");
        let error = s.execute_as("comment.edit", json!({"id": thread, "comment": first, "body": "Dave's"}), &dave).unwrap_err();
        assert!(error.to_string().contains("only its author"), "{error}");
        s.execute_as("comment.edit", json!({"id": thread, "comment": first, "body": "Carol's words"}), &carol).unwrap();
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
        let added = s.execute_as("comment.add", json!({"anchor": {"point": [5, 5]}, "body": "From Carol"}), &carol).unwrap();
        let thread = added["thread"].as_str().unwrap().to_owned();
        let first = added["comment"].as_str().unwrap().to_owned();
        let reply = s.execute_as("comment.reply", json!({"id": thread, "body": "From Dave"}), &dave).unwrap()["comment"].as_str().unwrap().to_owned();
        s.comment_role = Role::Comment;
        let refused = s.execute_as("comment.delete", json!({"id": thread, "comment": first}), &dave).unwrap_err();
        assert!(refused.to_string().contains("only its author"), "{refused}");
        let refused = s.execute_as("comment.delete", json!({"id": thread}), &dave).unwrap_err();
        assert!(refused.to_string().contains("only when its every comment is their own"), "{refused}");
        assert!(s.execute_as("comment.move", json!({"id": thread, "anchor": {"point": [9, 9]}}), &dave).is_err());
        s.execute_as("comment.delete", json!({"id": thread, "comment": reply}), &dave).unwrap();
        s.comment_role = Role::View;
        let refused = s.execute_as("comment.reply", json!({"id": thread, "body": "Late"}), &carol).unwrap_err();
        assert!(refused.to_string().starts_with("read-only:"), "{refused}");
        s.comment_role = Role::Edit;
        s.execute_as("comment.delete", json!({"id": thread, "comment": first}), &dave).unwrap();
        assert!(threads(&mut s).is_empty());
    }

    /// KitCommon CM-C13: a comment keeps the people its text mentions, checked against its body;
    /// an edit replaces them.
    #[test]
    fn mentions_are_kept_checked_and_replaced() {
        let mut s = session();
        let mention = json!([{"person": "u_7", "name": "Bo", "start": 0, "length": 3}]);
        let added = s.execute("comment.add", json!({"anchor": {"point": [5, 5]}, "body": "@Bo look", "mentions": mention})).unwrap();
        let (thread, first) = (added["thread"].as_str().unwrap().to_owned(), added["comment"].as_str().unwrap().to_owned());
        assert_eq!(threads(&mut s)[0]["comments"][0]["mentions"], mention);
        let outside = json!([{"person": "u_7", "name": "Bo", "start": 4, "length": 3}]);
        assert!(s.execute("comment.reply", json!({"id": thread, "body": "@Bo hi", "mentions": outside})).is_err());
        s.execute("comment.edit", json!({"id": thread, "comment": first, "body": "look again"})).unwrap();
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
