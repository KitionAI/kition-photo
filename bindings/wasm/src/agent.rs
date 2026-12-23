//! The agent's face of the kit: one way per thing (kition-sdk `docs/standards/agent-interface.md`).
//!
//! - **Ids.** A layer is `layer:<n>` (its stored number) in every read, parameter and answer an
//!   agent sees; `"#n"`, a name, a point and the active layer name no layer for an agent.
//! - **The kept commands.** The engine's agent commands (`kition_photo_engine::agent_cmds`) and a
//!   few of the editor's commands an agent writes in its own form ([`KEPT_EDITOR`]): `id`/`ids`
//!   instead of `layer`, a `frame` instead of `x, y, width, height`, a fill value instead of
//!   `contents` and `color`. [`translate`] turns that form into the editor's call.
//! - **Closed commands and parameters.** `kit.json`'s `agent.editorOnly`: kition-kits refuses them
//!   before a step runs; this kit refuses them too for an agent's call that reaches it another way
//!   (an open editor's `executeAs`), with the same words ([`refuse_closed`]).
//! - **The read.** A headless kit serves agents ([`serve_agents`]): its `inspect` is [`inspect`],
//!   one form per layer, every value in the form the commands write it.

use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};

use kition_kit::KitCommand;
use kition_photo_engine::DocState;
use kition_photo_engine::agent_cmds::{self, NAMED, parse, typed};
use kition_photo_engine::doc::{Layer, LayerContent, stored};
use serde_json::{Map, Value, json};

use crate::context::invalid;

/// The kit's manifest, for `agent.editorOnly`.
const MANIFEST: &str = include_str!("../../../kit.json");

static AGENT_FACE: AtomicBool = AtomicBool::new(false);

thread_local! {
    /// On while the person's editor answers what an agent's step depends on ([`for_agent`]).
    static CALL: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// This process serves agents (the headless kit `kition-photo`): `inspect` answers the agent's
/// read ([`inspect`]).
pub fn serve_agents() {
    AGENT_FACE.store(true, Ordering::Relaxed);
}

/// Whether this process serves agents ([`serve_agents`]), or this call does ([`for_agent`]).
pub fn serves_agents() -> bool {
    AGENT_FACE.load(Ordering::Relaxed) || CALL.get()
}

/// Answers `read` as a process that serves agents does, whatever this one serves: the page's engine
/// serves the person and, through the same image, the agent working in the open editor
/// (`KitDocument::as_agent`).
pub(crate) fn for_agent<T>(read: impl FnOnce() -> T) -> T {
    let before = CALL.replace(true);
    let answer = read();
    CALL.set(before);
    answer
}

/// `agent.editorOnly`: each closed command, `<command>#<parameter>` or family `<namespace>.*`, with
/// what an agent uses instead; `None` for a key `false` (open to agents).
pub fn editor_only() -> &'static Vec<(String, Option<String>)> {
    static CLOSED: OnceLock<Vec<(String, Option<String>)>> = OnceLock::new();
    CLOSED.get_or_init(|| {
        let manifest: Value = serde_json::from_str(MANIFEST).unwrap_or(Value::Null);
        manifest["agent"]["editorOnly"]
            .as_object()
            .map(|closed| closed.iter().map(|(key, instead)| (key.clone(), instead.as_str().map(str::to_owned))).collect())
            .unwrap_or_default()
    })
}

/// What `agent.editorOnly` says an agent uses instead of `key` (a command or `<command>#<parameter>`),
/// as Kition reads it: the exact key, else for a command the longest family `<namespace>.*` that
/// covers it; `None` when it is open to agents.
pub fn closed_text(key: &str) -> Option<&'static str> {
    kition_kit::schema::editor_only_text(editor_only().iter().map(|(key, text)| (key.as_str(), text.as_deref())), key)
}

/// Refuses an agent's call of a command or parameter `kit.json` keeps for a person, in the words
/// kition-kits uses.
pub fn refuse_closed(command: &str, params: &Value) -> Result<(), String> {
    if let Some(instead) = closed_text(command) {
        return Err(crate::context::disabled(format!("`{command}` is the editor's, not an agent's command (agent.editorOnly): use {instead}")));
    }
    refuse_closed_members(command, params)
}

/// Refuses a parameter of `command` `kit.json` keeps for a person (`<command>#<parameter>`).
fn refuse_closed_members(command: &str, params: &Value) -> Result<(), String> {
    if let Some(fields) = params.as_object() {
        for key in fields.keys() {
            if let Some(instead) = closed_text(&format!("{command}#{key}")) {
                return Err(invalid(format!("`{command}`'s `{key}` is the editor's, not an agent's (agent.editorOnly): use {instead}")));
            }
        }
    }
    Ok(())
}

/// The engine's and the binding's commands an agent also runs in their one form, beside the
/// engine's agent commands and [`KEPT_EDITOR`]: undo and redo, the document's properties, the
/// comments, the read (`file.inspect`), the export and the picture (`file.render`). With those two sets this
/// is everything an agent may call ([`refuse_outside`]): a command the editor gains later is the
/// editor's until it is added to one of them.
pub const AGENT_SHARED: &[&str] = &[
    "edit.undo",
    "edit.redo",
    "file.properties",
    "file.inspect",
    "file.export",
    "file.render",
    "comment.list",
    "comment.add",
    "comment.reply",
    "comment.edit",
    "comment.resolve",
];

/// Refuses an agent's call of a command outside the agent's set ([`agent_cmds::COMMANDS`],
/// [`KEPT_EDITOR`], [`AGENT_SHARED`]), naming the kept way when `agent.editorOnly` keeps it for
/// the person, and a parameter `agent.editorOnly` keeps ([`refuse_closed`]). An allow-list: any
/// other id is refused before its parameters are read.
pub fn refuse_outside(command: &str, params: &Value) -> Result<(), String> {
    if !allowed(command) {
        if closed_text(command).is_some() {
            return refuse_closed(command, params);
        }
        return Err(crate::context::disabled(format!("unknown command `{command}`: photo_commands lists the commands an agent runs")));
    }
    // An offered command is never under a family (check-manifest): only its closed members.
    refuse_closed_members(command, params)
}

/// The editor's commands an agent keeps, written in the agent's form ([`translate`]).
pub const KEPT_EDITOR: &[&str] = &[
    "arrange.bringForward",
    "arrange.bringToFront",
    "arrange.sendBackward",
    "arrange.sendToBack",
    "edit.delete",
    "edit.fill",
    "image.applyLook",
    "image.canvasSize",
    "image.crop",
    "image.imageSize",
    "image.reframe",
    "image.splitLayers",
    "image.trim",
    "layer.removeBackground",
    "text.edit",
    "text.posterLayout",
    "text.setStyle",
];

/// Every command an agent is offered: the engine's agent commands, [`KEPT_EDITOR`], undo and redo,
/// the comment commands and the document's properties.
pub fn offered() -> Vec<&'static str> {
    let mut all: Vec<&'static str> = agent_cmds::COMMANDS.to_vec();
    all.extend(KEPT_EDITOR);
    all.extend(AGENT_SHARED.iter().filter(|id| !matches!(**id, "file.inspect" | "file.export" | "file.render")));
    all.sort_unstable();
    all
}

/// Whether `command` is one an agent may call at all ([`refuse_outside`]'s allow-list).
pub fn allowed(command: &str) -> bool {
    agent_cmds::COMMANDS.contains(&command) || KEPT_EDITOR.contains(&command) || AGENT_SHARED.contains(&command)
}

/// Whether `params` are a call in the agent's form of kept editor command `command`: they hold a
/// member the agent writes and the editor's form does not have.
pub fn agent_form(command: &str, params: &Value) -> bool {
    const AGENT_ONLY: &[&str] = &["id", "ids", "frame", "fill", "start", "end", "subjects"];
    let Some(fields) = params.as_object() else { return false };
    fields.keys().any(|key| AGENT_ONLY.contains(&key.as_str()) && kept_members(command).contains(&key.as_str()))
        && !(command == "image.splitLayers" && fields.contains_key("layer"))
}

/// Takes out of the agent's commands the members the kit adds to every command for the editor
/// (`coalesce`, a mask or channel `target`).
pub fn finish(commands: &mut [KitCommand]) {
    for command in commands.iter_mut().filter(|c| agent_cmds::COMMANDS.contains(&c.id.as_str())) {
        if let Some(Value::Object(schema)) = command.schema.as_mut() {
            schema.remove("coalesce");
            schema.remove("target");
        }
    }
}

/// What a command of [`KEPT_EDITOR`] says in the agent's list where the person's says something
/// else. One whose layer the agent names (`id`, `ids`) runs whatever the active layer is: it is
/// enabled whenever the image takes edits (`editable`) and does not read the active layer.
/// Deleting layers and cropping to a `frame` do not read the pixel selection either. A
/// description, and what a command answers, speak of the members and ids an agent has.
pub fn as_agents_call(commands: &mut [KitCommand], editable: bool) {
    use kition_kit::EditorState::Area;
    for command in commands.iter_mut().filter(|c| KEPT_EDITOR.contains(&c.id.as_str())) {
        let id = command.id.clone();
        if NAMES_LAYER.contains(&id.as_str()) {
            command.enabled = editable;
            command.reads = if id == "edit.fill" { &[Area] } else { &[] };
        }
        let mut describe = |key: &str, text: &str| {
            if let Some(Value::Object(property)) = command.schema.as_mut().and_then(|schema| schema.get_mut(key)) {
                property.insert("description".into(), json!(text));
            }
        };
        match id.as_str() {
            "image.canvasSize" => {
                describe("width", "The canvas's width in pixels, 1..300000; absent: as it is.");
                describe("height", "The canvas's height in pixels, 1..300000; absent: as it is.");
                describe(
                    "extensionColor",
                    "The colour of the new area: a colour object such as {\"rgb\": \"#ffffff\"}, or \"transparent\"; absent: the background colour.",
                );
                command.description = "Changes the canvas to `width`×`height` px around `origin`, without scaling layers; new area takes `extensionColor`, shrinking crops.".to_owned();
            }
            "image.crop" => command.reads = &[],
            "image.splitLayers" => {
                command.description = "Splits the flat picture layer `id` into an editable group: a hidden Original, sky, background and foreground masks over one completed plate, one masked layer per subject (each of `subjects` by its `frame`, with optional include/exclude points) and an overlay of small bright marks. Answers the layers' ids, names, roles and areas, and quality warnings.".to_owned();
                command.params = Some(
                    "{id, subjects?, …} → {group, layers: [{id, name, role, area, edge?, marks?}], original, filled: {pixels, seam}, compositeError, warnings}"
                        .to_owned(),
                );
            }
            "layer.removeBackground" => {
                command.description =
                    "Masks out the background of the picture layer `id` with a layer mask; a Background layer becomes a normal one.".to_owned();
                command.params = Some("{id, sampleAllLayers?, refine?} → {id, area: {x, y, width, height}}".to_owned());
            }
            "text.edit" => command.params = Some("{id, text, start?, end?}".to_owned()),
            _ => {}
        }
        for key in needed_members(&id) {
            if let Some(Value::Object(member)) = command.schema.as_mut().and_then(|schema| schema.get_mut(*key)) {
                member.insert("required".into(), json!(true));
            }
        }
    }
}

/// The members an agent's call of a command of [`KEPT_EDITOR`] cannot do without. The person's may
/// leave them out: the active layer, or the selection, stands for them.
fn needed_members(command: &str) -> &'static [&'static str] {
    match command {
        "arrange.bringForward" | "arrange.bringToFront" | "arrange.sendBackward" | "arrange.sendToBack" | "edit.delete" => &["ids"],
        "edit.fill" => &["id", "fill"],
        "image.crop" => &["frame"],
        "image.splitLayers" | "layer.removeBackground" | "text.setStyle" => &["id"],
        "text.edit" => &["id", "text"],
        _ => &[],
    }
}

/// The commands of [`KEPT_EDITOR`] an agent's call of which names its layers, by `id` or `ids`.
const NAMES_LAYER: &[&str] = &[
    "arrange.bringForward",
    "arrange.bringToFront",
    "arrange.sendBackward",
    "arrange.sendToBack",
    "edit.delete",
    "edit.fill",
    "image.splitLayers",
    "layer.removeBackground",
    "text.edit",
    "text.setStyle",
];

/// The members an agent writes for each command of [`KEPT_EDITOR`] (besides `region`, which the
/// commands that act inside an area take as the agent's call context).
pub fn kept_members(command: &str) -> &'static [&'static str] {
    match command {
        "arrange.bringForward" | "arrange.bringToFront" | "arrange.sendBackward" | "arrange.sendToBack" | "edit.delete" => &["ids"],
        "edit.fill" => &["id", "region", "fill", "blend", "opacity"],
        "image.crop" => &["frame", "angle"],
        "image.canvasSize" => &["width", "height", "origin", "extensionColor"],
        "image.imageSize" => &["width", "height", "resolution", "resample"],
        "image.trim" => &["basedOn", "top", "bottom", "left", "right"],
        "image.reframe" => &["id", "aspect", "layout"],
        "image.splitLayers" => &["id", "subjects", "autoSubjects", "overlays", "strata", "fill", "keepOriginal", "names"],
        "layer.removeBackground" => &["id", "sampleAllLayers", "refine"],
        "image.applyLook" => &["style", "amount"],
        "text.posterLayout" => &["title", "subtitle", "tagline", "credits", "date", "style", "emphasis", "layout", "position"],
        "text.edit" => &["id", "text", "start", "end"],
        "text.setStyle" => TEXT_STYLE_MEMBERS,
        _ => &[],
    }
}

/// `text.setStyle`'s members for an agent: the layer, the range and the character and paragraph keys.
const TEXT_STYLE_MEMBERS: &[&str] = &[
    "id",
    "start",
    "end",
    "align",
    "alignLast",
    "autoLeading",
    "baselineShift",
    "caps",
    "color",
    "direction",
    "discretionaryLigatures",
    "endIndent",
    "fauxBold",
    "fauxItalic",
    "features",
    "firstLineIndent",
    "fontFamily",
    "fontSize",
    "fontStyle",
    "horizontalScale",
    "hyphenate",
    "italic",
    "kerning",
    "language",
    "leading",
    "ligatures",
    "spaceAfter",
    "spaceBefore",
    "startIndent",
    "strikethrough",
    "tracking",
    "underline",
    "variations",
    "verticalScale",
    "weight",
];

/// A step of the editor's commands an agent's call of a kept command runs.
pub struct Call {
    pub command: String,
    pub params: Value,
}

fn layer_number(params: &Value, key: &str, command: &str) -> Result<u64, String> {
    let value = params.get(key).filter(|v| !v.is_null()).ok_or_else(|| invalid(format!("`{command}` needs `{key}`: {NAMED}")))?;
    parse(value).map(|id| id.0).ok_or_else(|| invalid(format!("`{key}` is {value}: {NAMED}")))
}

fn layer_numbers(params: &Value, command: &str) -> Result<Vec<u64>, String> {
    let list = params.get("ids").and_then(Value::as_array).filter(|l| !l.is_empty());
    let list = list.ok_or_else(|| invalid(format!("`{command}` needs `ids`, the layers it acts on, such as [\"layer:3\"]: {NAMED}")))?;
    list.iter().map(|item| parse(item).map(|id| id.0).ok_or_else(|| invalid(format!("`ids` holds {item}: {NAMED}")))).collect()
}

/// Refuses a member of `command` an agent does not write.
fn only_members(command: &str, params: &Value) -> Result<(), String> {
    let takes = kept_members(command);
    if let Some(fields) = params.as_object() {
        for key in fields.keys() {
            if !takes.contains(&key.as_str()) {
                let list: Vec<String> = takes.iter().map(|k| format!("`{k}`")).collect();
                return Err(invalid(format!("`{command}` takes no `{key}`: it takes {}", list.join(", "))));
            }
        }
    }
    Ok(())
}

/// The editor's calls an agent's call of a kept editor command makes: one per layer for the
/// commands that act on one, the agent's members renamed to the editor's.
pub fn translate(command: &str, params: &Value) -> Result<Vec<Call>, String> {
    // A member the person's form has is refused naming the agent's way (`agent.editorOnly`).
    refuse_closed(command, params)?;
    only_members(command, params)?;
    let call = |command: &str, params: Value| Call { command: command.to_owned(), params };
    let mut p = params.as_object().cloned().unwrap_or_default();
    let renamed = |p: &mut Map<String, Value>, number: Option<u64>| {
        p.remove("id");
        if let Some(n) = number {
            p.insert("layer".into(), json!(n));
        }
    };
    Ok(match command {
        "arrange.bringForward" | "arrange.bringToFront" | "arrange.sendBackward" | "arrange.sendToBack" => {
            layer_numbers(params, command)?.into_iter().map(|n| call(command, json!({ "layer": n }))).collect()
        }
        "edit.delete" => layer_numbers(params, command)?.into_iter().map(|n| call("layer.delete", json!({ "layer": n }))).collect(),
        "edit.fill" => {
            let n = layer_number(params, "id", command)?;
            let how = "`fill` is {\"color\": colour}: edit.fill paints one colour (a gradient is a fill layer, layer.add {kind: \"fill\", fill: {gradient}})";
            let fill = p.remove("fill").ok_or_else(|| invalid(format!("`edit.fill` needs `fill`: {how}")))?;
            let color = fill
                .as_object()
                .filter(|f| f.len() == 1)
                .and_then(|f| f.get("color"))
                .filter(|c| c.is_object())
                .ok_or_else(|| invalid(format!("`fill` is {fill}: {how}")))?;
            let mut out = json!({ "layer": n, "contents": "color", "color": color });
            if let Some(blend) = p.remove("blend") {
                if !blend.as_str().is_some_and(|b| agent_cmds::BLEND_MODES.contains(&b) && b != "passThrough") {
                    return Err(invalid(format!("`blend` is {blend}: one of the blend modes photo_inspect reads, such as \"multiply\"")));
                }
                out["mode"] = blend;
            }
            if let Some(opacity) = p.remove("opacity") {
                ratio("opacity", &opacity)?;
                out["opacity"] = opacity;
            }
            if let Some(region) = p.remove("region") {
                out["region"] = region;
            }
            vec![call(command, out)]
        }
        "image.crop" => {
            let box_ = p
                .remove("frame")
                .ok_or_else(|| invalid("`image.crop` needs `frame`, the box kept: {\"x\", \"y\", \"width\", \"height\"} in image pixels"))?;
            let [x, y, width, height] = agent_cmds::frame("image.crop", "frame", &box_).map_err(|e| invalid(e.to_string()))?;
            let mut out = json!({ "x": x, "y": y, "width": width, "height": height });
            if let Some(angle) = p.remove("angle") {
                out["angle"] = angle;
            }
            vec![call(command, out)]
        }
        "image.canvasSize" => {
            if let Some(color) = p.get("extensionColor")
                && !(color.is_object() || color == "transparent")
            {
                return Err(invalid(format!("`extensionColor` is {color}: a colour object such as {{\"rgb\": \"#ffffff\"}}, or \"transparent\"")));
            }
            vec![call(command, Value::Object(p))]
        }
        "image.reframe" | "layer.removeBackground" => {
            let n = match p.get("id") {
                Some(_) => Some(layer_number(params, "id", command)?),
                None if command == "layer.removeBackground" => return Err(invalid(format!("`{command}` needs `id`: {NAMED}"))),
                None => None,
            };
            renamed(&mut p, n);
            vec![call(command, Value::Object(p))]
        }
        "image.splitLayers" => {
            let n = layer_number(params, "id", command)?;
            renamed(&mut p, Some(n));
            if let Some(Value::Array(subjects)) = p.get_mut("subjects") {
                for subject in subjects.iter_mut().filter_map(Value::as_object_mut) {
                    if subject.contains_key("area") {
                        return Err(invalid("a subject's box is `frame`: {\"name\"?, \"frame\": {x, y, width, height}, \"include\"?, \"exclude\"?}"));
                    }
                    if let Some(frame) = subject.remove("frame") {
                        subject.insert("area".into(), frame);
                    }
                }
            }
            vec![call(command, Value::Object(p))]
        }
        "text.edit" => {
            let n = layer_number(params, "id", command)?;
            let text = p.get("text").and_then(Value::as_str).ok_or_else(|| invalid("`text.edit` needs `text`: the words, as a string"))?.to_owned();
            match (p.get("start"), p.get("end")) {
                (None, None) => vec![call(command, json!({ "layer": n, "text": text }))],
                (Some(start), Some(end)) => vec![call(command, json!({ "layer": n, "replace": { "start": start, "end": end, "text": text } }))],
                _ => {
                    return Err(invalid(
                        "`start` and `end` go together: the characters `text` replaces, counted from 0; without both the whole text is replaced",
                    ));
                }
            }
        }
        "text.setStyle" => {
            let n = layer_number(params, "id", command)?;
            let start = p.remove("start");
            let end = p.remove("end");
            renamed(&mut p, Some(n));
            match (start, end) {
                (None, None) => {}
                (Some(start), Some(end)) => {
                    p.insert("range".into(), json!([start, end]));
                }
                _ => {
                    return Err(invalid(
                        "`start` and `end` go together: the characters styled, counted from 0; without both the whole text is styled",
                    ));
                }
            }
            vec![call(command, Value::Object(p))]
        }
        _ => vec![call(command, Value::Object(p))],
    })
}

fn ratio(key: &str, value: &Value) -> Result<(), String> {
    match value.as_f64() {
        Some(n) if (0.0..=1.0).contains(&n) => Ok(()),
        _ => Err(invalid(format!("`{key}` is {value}: a number from 0 to 1"))),
    }
}

/// An answer as an agent reads it: a layer is its typed id, and the layer a command made or acted
/// on is `id` (`{"layer": 3}` and `{"groupId": 3}` answer `{"id": "layer:3"}`).
pub fn typed_answer(value: Value) -> Value {
    match value {
        Value::Object(fields) => {
            let mut out = Map::new();
            for (key, v) in fields {
                match (key.as_str(), &v) {
                    ("layer" | "groupId", Value::Number(n)) => {
                        out.insert("id".into(), json!(n.as_u64().map(|n| format!("layer:{n}"))));
                    }
                    ("group" | "original", Value::Number(n)) => {
                        out.insert(key, json!(n.as_u64().map(|n| format!("layer:{n}"))));
                    }
                    ("layers", Value::Array(items)) if items.iter().all(Value::is_u64) => {
                        out.insert(key, json!(items.iter().filter_map(Value::as_u64).map(|n| format!("layer:{n}")).collect::<Vec<_>>()));
                    }
                    // A look's strength is its group's opacity, kept as a PSD stores it (one byte).
                    ("amount", Value::Number(n)) => {
                        out.insert(key, n.as_f64().map_or(Value::Null, |n| stored_fraction(n as f32, true)));
                    }
                    _ => {
                        out.insert(key, typed_answer(v));
                    }
                }
            }
            Value::Object(out)
        }
        Value::Array(items) => Value::Array(items.into_iter().map(typed_answer).collect()),
        other => stored_numbers(other),
    }
}

/// What a call depends on ([`kition_kit::Under`]) with each layer named by its tool id
/// (`layer:<n>`, the model's `toolId`), the id the premise guard reads others' changes by.
pub fn typed_under(mut under: kition_kit::Under) -> kition_kit::Under {
    for premise in &mut under.premises {
        typed_id(&mut premise.id);
    }
    for object in &mut under.objects {
        typed_id(object);
    }
    for window in &mut under.within {
        typed_id(&mut window.parent);
    }
    for order in &mut under.orders {
        typed_id(&mut order.parent);
        order.objects.iter_mut().for_each(typed_id);
    }
    for content in &mut under.content {
        typed_id(&mut content.id);
    }
    under
}

/// A layer the kit names by its stored number, named by its tool id (`3` → `"layer:3"`); any other
/// id (the image, a typed id) stays. Every answer the premise guard reads goes through it
/// ([`typed_under`], [`typed_covered`], [`typed_derived`]), so the guard and the kit name a layer alike.
pub fn typed_id(value: &mut Value) {
    if let Some(n) = value.as_u64() {
        *value = json!(format!("{}{n}", agent_cmds::LAYER));
    }
}

/// What a place named at `basis` ([`kition_kit::CoveredAt`]) with each layer named by its tool id.
pub fn typed_covered(mut at: kition_kit::CoveredAt) -> kition_kit::CoveredAt {
    at.under.iter_mut().for_each(typed_id);
    for entry in &mut at.covered {
        typed_id(&mut entry.id);
    }
    at
}

/// Derived values ([`kition_kit::DerivedValues`]) keyed by each layer's tool id, the id change sets
/// name it by.
pub fn typed_derived(mut values: Vec<kition_kit::DerivedValues>) -> Vec<kition_kit::DerivedValues> {
    for object in &mut values {
        typed_id(&mut object.id);
    }
    values
}

// ---------- what is stored, as it was written ----------
//
// Read equals write (standard R1): the image keeps a number at the precision its file stores it
// (an `f32`; in a PSD a layer's opacity, fill opacity and mask density in one byte, the resolution
// in 16.16 fixed point), so `0.85` is kept as 217/255. An agent reads each such number as the
// shortest decimal that is stored as the same value: `0.85`, never `0.8509804010391235`. Written
// back, it stores the same value. Storage is unchanged.

/// The shortest decimal (at most nine places) that `stores` keeps as `kept`; `None` when there is
/// none that short.
fn shortest(kept: f32, stores: impl Fn(f64) -> f32) -> Option<f64> {
    (0..=9).map(|places| 10f64.powi(places)).map(|scale| (f64::from(kept) * scale).round() / scale).find(|d| stores(*d).to_bits() == kept.to_bits())
}

/// A number the image stores as an `f32`, as the shortest decimal that is that `f32`.
pub fn stored_f32(kept: f32) -> Value {
    format!("{kept}").parse::<f64>().ok().filter(|d| d.is_finite()).map_or_else(|| json!(kept), |d| json!(d))
}

/// A fraction 0..1 a PSD stores in one byte (`round(v × 255)`), as the shortest decimal that
/// stores the same byte; in an image saved otherwise, as its `f32`.
pub fn stored_fraction(kept: f32, psd: bool) -> Value {
    if !psd {
        return stored_f32(kept);
    }
    shortest(kept, |d| kition_photo_io::stored::psd_fraction(d as f32)).map_or_else(|| stored_f32(kept), |d| json!(d))
}

/// The resolution, which a PSD stores in 16.16 fixed point, as the shortest decimal stored alike.
fn stored_resolution(kept: f64, psd: bool) -> Value {
    let kept32 = kept as f32;
    if f64::from(kept32) != kept {
        return json!(kept);
    }
    if !psd {
        return stored_f32(kept32);
    }
    shortest(kept32, |d| ((f64::from(d as f32) * 65536.0).round() / 65536.0) as f32).map_or_else(|| stored_f32(kept32), |d| json!(d))
}

/// `value` with every number that is an `f32` (not a whole number) as the shortest decimal of
/// that `f32`: what an adjustment, a fill, an effect or an answer holds, read as it was written.
pub fn stored_numbers(value: Value) -> Value {
    match value {
        Value::Number(n) => match n.as_f64() {
            Some(d) if d.fract() != 0.0 && f64::from(d as f32) == d => stored_f32(d as f32),
            _ => Value::Number(n),
        },
        Value::Array(items) => Value::Array(items.into_iter().map(stored_numbers).collect()),
        Value::Object(fields) => Value::Object(fields.into_iter().map(|(key, v)| (key, stored_numbers(v))).collect()),
        other => other,
    }
}

// ---------- the read ----------

/// The image as an agent reads it: its size, mode and the layers top first, each in one form,
/// every value written the way the commands take it, at the precision it is stored at.
pub fn inspect(st: &DocState) -> Value {
    let doc = &st.doc;
    let psd = st.psd_values;
    json!({
        "width": doc.size.width,
        "height": doc.size.height,
        "mode": stored::to_value(&doc.mode).unwrap_or(Value::Null),
        "bitDepth": doc.depth.bits(),
        "resolution": stored_resolution(f64::from(doc.resolution_dpi), psd),
        "layers": doc.layers.iter().rev().map(|l| layer(doc, l, psd)).collect::<Vec<_>>(),
        "canUndo": st.history.can_undo(),
        "canRedo": st.history.can_redo(),
    })
}

/// The kind of a layer as `layer.add` names it and the object model stores it (`smart`, an
/// object layer, is read only).
fn kind(l: &Layer) -> &'static str {
    l.content.kind_word()
}

fn layer(doc: &kition_photo_engine::doc::Document, l: &Layer, psd: bool) -> Value {
    let mut v = json!({
        "id": typed(l.id),
        "name": l.name,
        "kind": kind(l),
        "hidden": !l.visible,
        "opacity": stored_fraction(l.opacity, psd),
        "fillOpacity": stored_fraction(l.fill_opacity, psd),
        "blend": stored::to_value(&l.blend).unwrap_or(Value::Null),
        "clipped": l.clipped,
        "locks": serde_json::to_value(l.locks).unwrap_or(Value::Null),
    });
    if let Some([x, y, width, height]) = agent_cmds::frame_of(doc, l) {
        v["frame"] = json!({ "x": x, "y": y, "width": width, "height": height });
    }
    if let Some(m) = &l.mask {
        v["mask"] = json!({ "density": stored_fraction(m.density, psd), "feather": stored_f32(m.feather), "enabled": m.enabled, "linked": m.linked });
    }
    if !l.effects.items.is_empty() {
        v["effects"] = Value::Array(
            l.effects.items.iter().map(|e| stored_numbers(agent_cmds::effect_from_stored(&stored::to_value(e).unwrap_or(Value::Null)))).collect(),
        );
    }
    match &l.content {
        LayerContent::Group(g) => {
            v["children"] = Value::Array(g.children.iter().rev().map(|c| layer(doc, c, psd)).collect());
        }
        LayerContent::Adjustment(a) => {
            v["adjustment"] = stored_numbers(stored::to_value(a).unwrap_or(Value::Null));
        }
        LayerContent::Fill(f) => {
            v["fill"] = stored_numbers(agent_cmds::fill_from_stored(&stored::to_value(f).unwrap_or(Value::Null)));
        }
        LayerContent::Text(t) => {
            let style = t.runs.first().map(|run| &run.style);
            v["text"] = json!({
                "text": t.text,
                "fontFamily": t.font_family,
                "fontSize": stored_numbers(json!(t.font_size)),
                "weight": style.map_or(400, |s| s.weight),
            });
        }
        _ => {}
    }
    v
}

// ---------- what an agent is told ----------

fn prop(kind: &str, description: &str) -> Value {
    json!({ "type": kind, "description": description })
}

fn required(mut spec: Value) -> Value {
    spec["required"] = json!(true);
    spec
}

fn ratio_prop(description: &str) -> Value {
    json!({ "type": "number", "minimum": 0, "maximum": 1, "description": description })
}

fn words(list: &[&str], description: &str) -> Value {
    json!({ "type": "string", "enum": list, "description": description })
}

fn ids_prop(description: &str) -> Value {
    json!({ "type": "array", "items": { "type": "string" }, "required": true, "description": description })
}

fn id_prop(description: &str) -> Value {
    required(prop("string", description))
}

/// What a fill is, wherever one is written or read.
pub const FILL_FORM: &str = "A fill, as photo_inspect reads a fill layer's `fill`, exactly one member: {\"color\": colour} or {\"gradient\": {\"stops\": [{\"position\": 0..1, \"color\": colour}, …] (2 or more), \"kind\"?: \"linear|radial|angle|reflected|diamond\", \"angle\"?: degrees, \"reverse\"?: bool, \"scale\"?: ratio}} ({\"pattern\": {…}} is read, not written). A colour is a colour object such as {\"rgb\": \"#336699\"} (also rgbFloat, gray, cmyk, lab, each with \"alpha\" 0..1).";

/// What an adjustment is, wherever one is written or read.
pub const ADJUSTMENT_FORM: &str = "An adjustment, as photo_inspect reads an adjustment layer's `adjustment`: {\"kind\", …members}; a member left out keeps the kind's neutral value; ratios are 0..1; a channel, range or axis is a named member, never a place in a list. Kinds and members: brightnessContrast {brightness -150..150, contrast -50..100 (legacy: -100..100), legacy bool}; levels {master, perChannel {red, green, blue} (space cmyk: {cyan, magenta, yellow}; lab: {lightness, a, b}), black (cmyk), space \"rgb|cmyk|lab\"}, each record {inBlack, inWhite, outBlack, outWhite 0..1, gamma 0.01..9.99}; curves {master, perChannel (as levels), black, space}, each curve [{input 0..1, output 0..1}, …]; exposure {exposure -20..20 stops, offset -0.5..0.5, gamma 0.01..9.99}; vibrance {vibrance -1..1, saturation -1..1}; hueSaturation {hue -180..180 (colorize: 0..360), saturation -1..1, lightness -1..1, colorize bool, ranges {reds, yellows, greens, cyans, blues, magentas} each {hue, saturation, lightness, bounds {start, fullStart, fullEnd, end} degrees}}; colorBalance {shadows, midtones, highlights: each {cyanRed, magentaGreen, yellowBlue} -100..100, preserveLuminosity bool}; blackWhite {weights {reds, yellows, greens, cyans, blues, magentas} each -2..3, tint colour?}; photoFilter {color colour, density 0..1, preserveLuminosity bool}; channelMixer {matrix {red, green, blue} each {red, green, blue, constant} -2..2, monochrome bool}; invert {}; posterize {levels 2..255}; threshold {level 0..1}; gradientMap {stops [{position 0..1, color colour}, …], reverse bool, dither bool}; selectiveColor {relative bool, adjustments {reds, yellows, greens, cyans, blues, magentas, whites, neutrals, blacks} each {cyan, magenta, yellow, black} -100..100}.";

/// The forms of `region`.
fn region_prop() -> Value {
    json!({ "description": format!("Where pixels change; absent: the whole layer. {}", agent_cmds::REGION_FORMS), "oneOf": [{ "type": "string" }, { "type": "object", "additionalProperties": true }] })
}

fn object_prop(description: &str) -> Value {
    json!({ "type": "object", "additionalProperties": true, "description": description })
}

/// The look members of a layer, as layer.add and layer.set take them.
fn look_props(schema: &mut Map<String, Value>) {
    schema.insert("name".into(), prop("string", "The layer's name."));
    schema.insert("hidden".into(), prop("boolean", "Whether the layer is hidden."));
    schema.insert("opacity".into(), ratio_prop("The layer's opacity, 0..1."));
    schema.insert("fillOpacity".into(), ratio_prop("The opacity of the layer's own pixels, not of its layer style, 0..1."));
    schema.insert("blend".into(), words(agent_cmds::BLEND_MODES, "The blend mode."));
    schema.insert("clipped".into(), prop("boolean", "Whether the layer is clipped to the layer below it."));
}

const FRAME_DESCRIPTION: &str = "A box {\"x\", \"y\", \"width\", \"height\"} in image pixels.";

/// Sets the schemas and descriptions an agent reads for the commands it is offered; `agent`: the
/// list is the agent's (the headless kit's, or `agent_commands` through the person's editor), so
/// the comment commands are in the agent's form too.
pub fn declare(commands: &mut [KitCommand], agent: bool) {
    for command in commands.iter_mut() {
        let id = command.id.clone();
        if agent_cmds::COMMANDS.contains(&id.as_str()) {
            let (description, schema) = agent_command(&id);
            command.description = description;
            command.schema = Some(Value::Object(schema));
            command.reads = &[];
            command.targets = None;
        } else if KEPT_EDITOR.contains(&id.as_str()) {
            kept_editor(command);
        } else if AGENT_COMMENTS.contains(&id.as_str()) && agent {
            agent_comment(command);
        }
    }
}

/// A comment command as an agent writes it ([`comment_call`]): threads, comments and layers by
/// their typed ids, `comment.edit` naming the comment itself.
fn agent_comment(command: &mut KitCommand) {
    let thread = || id_prop("The thread, as comment.list reads its `id`, such as \"thread:…\".");
    let name = || prop("string", "Your display name, shown with the comment (the author is the caller); absent: the name Kition knows you by.");
    let mut s = Map::new();
    command.description = match command.id.as_str() {
        "comment.list" => {
            s.insert("resolved".into(), prop("boolean", "Only resolved threads (true) or only open ones (false); absent: all."));
            s.insert("author".into(), prop("string", "Only threads with a comment by this principal."));
            "Lists the image's comment threads, oldest first: {\"threads\": [{\"id\": \"thread:…\", \"anchor\": {\"point\": {\"x\", \"y\"}, \"ids\": [\"image\" or \"layer:<n>\"], \"label\"?}, \"resolved\", \"comments\": [{\"id\": \"comment:…\", \"author\", \"name\"?, \"body\", \"created\"}]}]}."
        }
        "comment.add" => {
            s.insert("anchor".into(), required(object_prop(&format!("Where the thread is. {ANCHOR_FORM}; `ids` absent: the image."))));
            s.insert("body".into(), required(prop("string", "The comment's text.")));
            s.insert("name".into(), name());
            "Starts a comment thread at a point of the image, about the image or layers, and answers {\"id\": \"thread:…\"}."
        }
        "comment.reply" => {
            s.insert("id".into(), thread());
            s.insert("body".into(), required(prop("string", "The reply's text.")));
            s.insert("name".into(), name());
            "Adds a comment to thread `id` and answers {\"id\": \"comment:…\"}."
        }
        "comment.edit" => {
            s.insert("id".into(), id_prop("The comment, as comment.list reads its `id`, such as \"comment:…\"; only its author changes it."));
            s.insert("body".into(), required(prop("string", "The comment's new text.")));
            "Changes the text of comment `id`."
        }
        "comment.resolve" => {
            s.insert("id".into(), thread());
            s.insert("resolved".into(), prop("boolean", "false opens the thread again; absent: true."));
            "Marks thread `id` resolved (an agent resolves a thread it has dealt with; deleting one is the person's)."
        }
        _ => return,
    }
    .to_owned();
    command.schema = Some(Value::Object(s));
    // As the shared comment commands (`kition_kit::comments::commands`): no parameter is declared
    // an object; what a write holds of its thread or comment is the shared contract's premise, by
    // the typed id (`kition_kit::comments::premise`), and the kit adds an anchor's layers
    // (`resource_rests::under`).
    command.objects = &[];
    command.object_types = &[];
}

fn agent_command(id: &str) -> (String, Map<String, Value>) {
    let mut s = Map::new();
    let description = match id {
        "layer.add" => {
            s.insert("kind".into(), required(words(agent_cmds::ADD_KINDS, "What the layer is.")));
            s.insert(
                "before".into(),
                prop("string", "A sibling's id: the layer goes directly above it. Not with `parent` unless it is in that group."),
            );
            s.insert("parent".into(), prop("string", "A group's id: the layer goes at the top inside it."));
            look_props(&mut s);
            s.insert("path".into(), prop("string", "raster: a workspace image or short video (mp4, mov, webm, picture track only) whose pixels the layer holds, centred, scaled down to fit when larger than the image."));
            s.insert("text".into(), prop("string", "text: the words."));
            s.insert("point".into(), json!({ "type": "array", "items": { "type": "number" }, "description": "text: [x, y], where the first line's baseline starts (one line of point text). Or `frame`." }));
            s.insert(
                "frame".into(),
                object_prop(&format!(
                    "text: the text box (paragraph text), or `point`. shape: the shape's box (all but a line). {FRAME_DESCRIPTION}"
                )),
            );
            s.insert("fontFamily".into(), prop("string", "text: the font family."));
            s.insert("fontSize".into(), json!({ "type": "number", "minimum": 0.1, "maximum": 1296, "description": "text: the size in points." }));
            s.insert(
                "weight".into(),
                json!({ "type": "number", "minimum": 100, "maximum": 900, "description": "text: the weight, 400 regular, 700 bold." }),
            );
            s.insert("italic".into(), prop("boolean", "text: italic."));
            s.insert("color".into(), object_prop("text: the colour, a colour object such as {\"rgb\": \"#1a1a1a\"}."));
            s.insert(
                "tracking".into(),
                json!({ "type": "number", "minimum": -1000, "maximum": 10000, "description": "text: the spacing in 1/1000 em." }),
            );
            s.insert(
                "leading".into(),
                json!({ "type": "number", "minimum": 0.1, "maximum": 5000, "description": "text: the line distance in points; absent: automatic." }),
            );
            s.insert("align".into(), words(&["left", "center", "right", "justify"], "text: the paragraph alignment."));
            s.insert("shape".into(), words(agent_cmds::SHAPES, "shape: which shape."));
            s.insert("from".into(), json!({ "type": "array", "items": { "type": "number" }, "description": "shape line: [x, y] where it starts." }));
            s.insert("to".into(), json!({ "type": "array", "items": { "type": "number" }, "description": "shape line: [x, y] where it ends." }));
            s.insert(
                "radius".into(),
                json!({ "type": "number", "minimum": 0, "description": "shape roundedRectangle: the corners' radius in pixels." }),
            );
            s.insert(
                "sides".into(),
                json!({ "type": "integer", "minimum": 3, "maximum": 100, "description": "shape polygon or star: how many sides (points)." }),
            );
            s.insert("starRatio".into(), ratio_prop("shape star: the inner radius as a share of the outer, 0..1."));
            s.insert("fill".into(), object_prop(&format!("fill: the layer's fill. shape: its fill (absent: none). {FILL_FORM}")));
            s.insert(
                "stroke".into(),
                object_prop("shape: its outline, {\"width\": px, \"color\": colour, \"align\"?: \"inside|center|outside\"} (absent: none)."),
            );
            s.insert("adjustment".into(), object_prop(&format!("adjustment: what it does to the layers below it. {ADJUSTMENT_FORM}")));
            "Makes one layer with its content and look in one call, at the top of the image, directly above `before`, or at the top inside the group `parent`, and answers {\"id\": \"layer:<n>\"}. Each kind takes its own members: raster {path?} (a pixel layer, empty without it); group {}; text {text, point | frame, fontFamily?, fontSize?, weight?, italic?, color?, tracking?, leading?, align?}; shape {shape, frame (a line: from, to), radius?, sides?, starRatio?, fill?, stroke?}; fill {fill}; adjustment {adjustment}. Every kind takes name, hidden, opacity, fillOpacity, blend and clipped. A value out of its range is refused, not clamped.".to_owned()
        }
        "layer.set" => {
            s.insert("ids".into(), ids_prop("The layers changed, such as [\"layer:3\"]."));
            look_props(&mut s);
            s.insert("locks".into(), object_prop("What the layers' own locks keep: {\"opacity\"?, \"pixels\"?, \"position\"?, \"artboard\"?, \"all\"?}, each true or false; a lock left out stays as it is."));
            s.insert("adjustment".into(), object_prop(&format!("Adjustment layers only: the whole adjustment, replacing theirs. {ADJUSTMENT_FORM}")));
            s.insert("fill".into(), object_prop(&format!("Fill layers only: the whole fill, replacing theirs. {FILL_FORM}")));
            "Changes the layers `ids` by the members given, the names photo_inspect reads: name, hidden, opacity, fillOpacity, blend, clipped, locks, and for adjustment layers `adjustment`, for fill layers `fill`. A member left out stays as it is; a value out of its range is refused, not clamped.".to_owned()
        }
        "layer.setStyle" => {
            s.insert("id".into(), id_prop("The layer, such as \"layer:3\"."));
            s.insert("effects".into(), json!({ "type": "array", "items": { "type": "object", "additionalProperties": true }, "required": true, "description": "The layer's whole list of effects, as photo_inspect reads its `effects` ([] for none): each {\"kind\": \"dropShadow|innerShadow|outerGlow|innerGlow|stroke|colorOverlay|gradientOverlay|patternOverlay|satin|bevelEmboss\", \"hidden\"?, \"blend\"?, \"opacity\"? 0..1, …the effect's members}; a member left out takes the effect's default. A shadow has color, angle (degrees), distance (px), spread 0..1, size (px), noise 0..1; a stroke width (px), position \"outside|inside|center\", paint; a colour overlay color; a glow color, size, spread." }));
            "Replaces the whole layer style (its effects) of layer `id` with `effects`, in the form photo_inspect reads them.".to_owned()
        }
        "layer.setMask" => {
            s.insert("id".into(), id_prop("The layer, such as \"layer:3\"."));
            s.insert("mask".into(), json!({ "required": true, "oneOf": [{ "type": "object", "additionalProperties": true }, { "type": "null" }], "description": format!("{{\"region\"?, \"density\"?: 0..1, \"feather\"?: 0..1000 px, \"enabled\"?: bool, \"linked\"?: bool}}, or null to remove the mask. `region` is what the mask shows (the rest is hidden): {}; absent: the mask keeps what it shows (a new mask shows everything).", agent_cmds::REGION_FORMS) }));
            "Gives layer `id` a layer mask, changes it, or removes it (`mask: null`); photo_inspect reads the mask's density, feather, enabled and linked.".to_owned()
        }
        "layer.transform" => {
            s.insert("ids".into(), ids_prop("The layers, such as [\"layer:3\"]."));
            s.insert("dx".into(), prop("number", "Moves right by this many pixels (negative: left)."));
            s.insert("dy".into(), prop("number", "Moves down by this many pixels (negative: up)."));
            s.insert("rotation".into(), json!({ "type": "number", "minimum": -360, "maximum": 360, "description": "Turns clockwise by this many degrees about each layer's frame centre." }));
            s.insert("scale".into(), json!({ "type": "number", "minimum": 0.001, "maximum": 1000, "description": "Scales by this factor about each layer's frame centre (1 is unchanged)." }));
            s.insert("flip".into(), words(&["horizontal", "vertical"], "Mirrors each layer about its frame centre."));
            s.insert(
                "frame".into(),
                object_prop(&format!(
                    "One layer only: the box its content is scaled and moved into, as photo_inspect reads its `frame`. {FRAME_DESCRIPTION}"
                )),
            );
            s.insert("quad".into(), json!({ "type": "array", "items": { "type": "array", "items": { "type": "number" } }, "description": "One layer only: where the four corners of its frame go, [[x, y] ×4] clockwise from the top-left (a perspective or skew)." }));
            "Moves, turns, scales or mirrors layers: `{ids, dx?, dy?, rotation?, scale?, flip?}`, each layer about its own frame centre. `frame` (the box its content goes into) and `quad` (where its frame's corners go) are written for one layer alone, `{ids: [one id], frame}`, with no other member.".to_owned()
        }
        "layer.move" => {
            s.insert("ids".into(), ids_prop("The layers moved, such as [\"layer:3\"]; they keep their order."));
            s.insert("before".into(), prop("string", "A layer's id: the layers go directly above it, in its group."));
            s.insert("parent".into(), prop("string", "A group's id: the layers go at the top inside it."));
            "Moves layers in the stack: directly above `before`, at the top inside the group `parent`, or with neither at the top of the image. (One step up or down, or to the front or back of their group: arrange.bringForward, arrange.sendBackward, arrange.bringToFront, arrange.sendToBack.)".to_owned()
        }
        "layer.merge" => {
            s.insert("ids".into(), ids_prop("Two layers or more, such as [\"layer:3\", \"layer:4\"]."));
            "Merges the layers `ids` into one pixel layer and answers its id.".to_owned()
        }
        "layer.clear" => {
            s.insert("id".into(), id_prop("The layer, such as \"layer:3\"."));
            s.insert("region".into(), region_prop());
            "Clears pixels of layer `id` to transparency (a Background layer to its background colour), inside `region` or all of them.".to_owned()
        }
        "edit.duplicate" => {
            s.insert("ids".into(), ids_prop("The layers copied, such as [\"layer:3\"]."));
            "Copies each layer of `ids` directly above itself and answers the copies' ids, {\"ids\": [...]}, in the same order.".to_owned()
        }
        "arrange.group" => {
            s.insert("ids".into(), ids_prop("The layers put in the new group."));
            "Puts the layers `ids` into a new group where the top one was, and answers the group's id.".to_owned()
        }
        "arrange.ungroup" => {
            s.insert("ids".into(), ids_prop("Groups."));
            "Removes each group of `ids`, leaving its layers in its place in their order.".to_owned()
        }
        "arrange.align" => {
            s.insert("ids".into(), ids_prop("Two layers or more."));
            s.insert(
                "horizontal".into(),
                words(&["left", "center", "right"], "Where the layers line up across: their left edges, vertical centre lines or right edges."),
            );
            s.insert(
                "vertical".into(),
                words(&["top", "center", "bottom"], "Where the layers line up down: their top edges, horizontal centre lines or bottom edges."),
            );
            "Lines the layers `ids` up: `horizontal` (left, center, right), `vertical` (top, center, bottom), or both.".to_owned()
        }
        "arrange.distribute" => {
            s.insert("ids".into(), ids_prop("Three layers or more."));
            s.insert("axis".into(), required(words(&["horizontal", "vertical"], "The direction spaced.")));
            "Spaces the layers `ids` evenly along `axis`, the outermost staying where they are.".to_owned()
        }
        "filter.apply" => {
            s.insert("id".into(), id_prop("A pixel layer, such as \"layer:3\"."));
            s.insert("region".into(), region_prop());
            s.insert("filter".into(), required(object_prop(&filter_form())));
            "Changes the pixels of layer `id` (inside `region`, or all of them) by one filter or adjustment: `{id, region?, filter: {kind, …its settings}}`. For a change that stays editable, add an adjustment layer (layer.add {kind: \"adjustment\"}).".to_owned()
        }
        "image.rotate" => {
            s.insert("angle".into(), json!({ "type": "number", "minimum": -360, "maximum": 360, "description": "Degrees clockwise; the canvas grows to fit any angle but a multiple of 90." }));
            s.insert("flip".into(), words(&["horizontal", "vertical"], "Mirrors the whole image."));
            "Turns or mirrors the whole image and every layer: `{angle?, flip?}`, one of them or both.".to_owned()
        }
        _ => String::new(),
    };
    (description, s)
}

/// The kinds `filter.apply` takes and each one's settings.
fn filter_form() -> String {
    static FORM: OnceLock<String> = OnceLock::new();
    FORM.get_or_init(|| {
        let mut lines = vec![format!(
            "{{\"kind\", …settings}}. The adjustment kinds take the members of an adjustment: {ADJUSTMENT_FORM} The other kinds and their settings (a setting left out takes its default):"
        )];
        for kind in agent_cmds::filter_kinds() {
            if agent_cmds::ADJUSTMENTS.contains(&kind) {
                continue;
            }
            let Some(command) = agent_cmds::filter_command(kind) else { continue };
            let notation = kition_photo_engine::commands::find(command).map(|spec| settings_notation(spec.params)).unwrap_or_default();
            lines.push(format!("{kind} {notation}"));
        }
        lines.join("; ")
    })
    .clone()
}

/// A filter command's notation without the members an agent does not write there.
fn settings_notation(params: &str) -> String {
    let text = params.split(" → ").next().unwrap_or(params).trim();
    if text == "{}" { "{}".to_owned() } else { text.to_owned() }
}

/// An editor command an agent keeps, in the agent's form: the members of [`kept_members`] (the
/// editor's own stay in the schema for the editor, closed to agents in `agent.editorOnly`).
fn kept_editor(command: &mut KitCommand) {
    let id = command.id.clone();
    let Some(Value::Object(schema)) = command.schema.as_mut() else { return };
    // Not marked required: the person's editor writes the same command in its own form.
    let mut set = |key: &str, mut spec: Value| {
        if let Some(fields) = spec.as_object_mut() {
            fields.remove("required");
        }
        schema.insert(key.to_owned(), spec);
    };
    match id.as_str() {
        "arrange.bringForward" | "arrange.bringToFront" | "arrange.sendBackward" | "arrange.sendToBack" => {
            set("ids", ids_prop("The layers moved, such as [\"layer:3\"]."));
            let what = match id.as_str() {
                "arrange.bringForward" => "one step up",
                "arrange.bringToFront" => "to the top of its group",
                "arrange.sendBackward" => "one step down",
                _ => "to the bottom of its group",
            };
            command.description = format!("Moves each layer of `ids` {what} in the stack.");
        }
        "edit.delete" => {
            set("ids", ids_prop("The layers deleted, such as [\"layer:3\"]."));
            command.description = "Deletes the layers `ids`. (The person's editor runs it without `ids` to clear the selected pixels; an agent clears pixels with layer.clear.)".to_owned();
        }
        "edit.fill" => {
            set("id", id_prop("A pixel layer, such as \"layer:3\"."));
            set("fill", required(object_prop("The colour: {\"color\": colour}, a colour object such as {\"rgb\": \"#336699\"}.")));
            set("blend", words(agent_cmds::BLEND_MODES, "How the colour mixes with the pixels; absent: normal."));
            command.description = "Paints layer `id` with one colour, inside `region` or all of it: `{id, region?, fill: {color}, blend?, opacity?}`. (A gradient or a colour that stays editable is a fill layer, layer.add {kind: \"fill\"}.)".to_owned();
        }
        "image.crop" => {
            set("frame", required(object_prop(&format!("The box kept. {FRAME_DESCRIPTION}"))));
            command.description = "Crops the image to `frame` (turned by `angle` degrees when given).".to_owned();
        }
        "text.edit" => {
            set("id", id_prop("A text layer, such as \"layer:3\"."));
            set("text", required(prop("string", "The words: the whole text, or what replaces the characters `start`..`end`.")));
            set("start", json!({ "type": "integer", "minimum": 0, "description": "With `end`: the first character replaced, counted from 0." }));
            set("end", json!({ "type": "integer", "minimum": 0, "description": "With `start`: the character after the last one replaced." }));
            command.description = "Changes the words of text layer `id`, keeping its styles: `{id, text}` replaces them all, `{id, start, end, text}` the characters start..end. (Style: text.setStyle; place and size: layer.transform.)".to_owned();
        }
        "text.setStyle" => {
            set("id", id_prop("A text layer, such as \"layer:3\"."));
            set(
                "start",
                json!({ "type": "integer", "minimum": 0, "description": "With `end`: the first character styled, counted from 0; without both, the whole text." }),
            );
            set("end", json!({ "type": "integer", "minimum": 0, "description": "With `start`: the character after the last one styled." }));
            command.description = "Sets character and paragraph styles of text layer `id`, for the characters start..end or all of them: font, size (points), colour, tracking, leading, alignment and the other members listed.".to_owned();
        }
        "image.reframe" | "image.splitLayers" | "layer.removeBackground" => {
            set(
                "id",
                if id == "image.reframe" {
                    prop("string", "The photo's layer, such as \"layer:3\"; absent: the image's largest picture layer.")
                } else {
                    id_prop("A picture layer, such as \"layer:3\".")
                },
            );
            if id == "image.splitLayers" {
                set(
                    "subjects",
                    json!({ "type": "array", "items": { "type": "object", "additionalProperties": true }, "description": "Subjects to cut out, each {\"name\"?, \"frame\": {x, y, width, height}, \"include\"?: [[x, y], …], \"exclude\"?: [[x, y], …]}." }),
                );
            }
        }
        _ => {}
    }
}

// ---------- comments ----------

/// A comment thread as an agent names it: `thread:<its object id>`, as `kition_kit::comments` does.
pub const THREAD: &str = "thread:";
/// A comment as an agent names it: `comment:<its object id>`, as `kition_kit::comments` does.
pub const COMMENT: &str = "comment:";

/// The comment commands an agent writes in their one form (KitCommon CM-C, the shared contract of
/// `kition_kit::comments`): `comment.move` and `comment.delete` are the person's (`agent.editorOnly`).
pub const AGENT_COMMENTS: &[&str] = &["comment.list", "comment.add", "comment.reply", "comment.edit", "comment.resolve"];

/// The layers' object ids (what a stored anchor names) by their stored numbers.
fn layer_objects(st: &DocState) -> Vec<(u64, String)> {
    let Some(kdm) = st.kdm() else { return Vec::new() };
    let ids = kdm.model().ids();
    st.doc.walk().into_iter().filter_map(|(_, _, layer)| ids.object(layer.id).map(|id| (layer.id.0, id.as_str().to_owned()))).collect()
}

/// The object id behind a typed thread or comment id (`thread:<id>`).
fn untyped<'a>(params: &'a Value, key: &str, prefix: &str, command: &str, what: &str) -> Result<&'a str, String> {
    let value = params.get(key).filter(|v| !v.is_null()).ok_or_else(|| invalid(format!("`{command}` needs `{key}`: {what}")))?;
    value
        .as_str()
        .and_then(|text| text.strip_prefix(prefix))
        .filter(|rest| !rest.is_empty())
        .ok_or_else(|| invalid(format!("`{key}` is {value}: {what}")))
}

const THREAD_NAMED: &str = "a thread's id as comment.list reads it, such as \"thread:…\"";
const COMMENT_NAMED: &str = "a comment's own id as comment.list reads it, such as \"comment:…\"";
const ANCHOR_FORM: &str = "`anchor` is {\"point\": {\"x\", \"y\"} in image pixels, \"ids\"?: [\"image\" or layers such as \"layer:3\"], \"label\"?: a short name of the place}, as comment.list reads it";

/// An agent's anchor in the stored form: its layers by their object ids.
fn stored_anchor(st: &DocState, anchor: &Value) -> Result<Value, String> {
    let Some(fields) = anchor.as_object() else { return Err(invalid(format!("`anchor` is {anchor}: {ANCHOR_FORM}"))) };
    let mut out = fields.clone();
    if let Some(point) = fields.get("point")
        && !point.is_object()
    {
        return Err(invalid(format!("`anchor.point` is {point}: {ANCHOR_FORM}")));
    }
    if let Some(ids) = fields.get("ids").filter(|ids| !ids.is_null()) {
        let items = ids.as_array().ok_or_else(|| invalid(format!("`anchor.ids` is {ids}: {ANCHOR_FORM}")))?;
        let layers = layer_objects(st);
        let mut stored = Vec::new();
        for item in items {
            if item == kition_photo_engine::doc::comments::IMAGE_OBJECT {
                stored.push(item.clone());
                continue;
            }
            let object = parse(item)
                .and_then(|id| layers.iter().find(|(n, _)| *n == id.0))
                .ok_or_else(|| invalid(format!("`anchor.ids` holds {item}: \"image\" or a layer by its id ({NAMED})")))?;
            stored.push(json!(object.1));
        }
        out.insert("ids".into(), Value::Array(stored));
    }
    Ok(Value::Object(out))
}

/// The engine's call of an agent's comment command `command`: the typed ids made the object ids
/// the engine keeps, and `comment.edit`'s comment found in its thread.
///
/// An agent's comment carries the agent's own name when it gives none: `label`, the name Kition
/// knows the agent by (its origin's label, `originLabel`), as the shared contract writes it. A step
/// the editor runs for its person (`ai/run`) names no agent: the engine writes the person's name.
pub fn comment_call(st: &DocState, command: &str, params: &Value, label: Option<&str>) -> Result<Value, String> {
    let mut p = params.as_object().cloned().unwrap_or_default();
    if matches!(command, "comment.add" | "comment.reply")
        && p.get("name").and_then(Value::as_str).is_none_or(|name| name.trim().is_empty())
        && let Some(label) = label.filter(|label| !label.trim().is_empty() && *label != kition_kit::comments::RUN_LABEL)
    {
        p.insert("name".into(), json!(label));
    }
    match command {
        "comment.add" => {
            let anchor = p.get("anchor").ok_or_else(|| invalid(format!("`comment.add` needs `anchor`: {ANCHOR_FORM}")))?;
            let anchor = stored_anchor(st, anchor)?;
            p.insert("anchor".into(), anchor);
        }
        // The engine takes a thread's id as it is (`thread:<id>`).
        "comment.reply" | "comment.resolve" => {
            untyped(params, "id", THREAD, command, THREAD_NAMED)?;
        }
        "comment.edit" => {
            let comment = untyped(params, "id", COMMENT, command, COMMENT_NAMED)?;
            let thread = st
                .doc
                .comments
                .iter()
                .find(|thread| thread.comments.iter().any(|c| c.id == comment))
                .ok_or_else(|| invalid(format!("no comment {COMMENT}{comment}: {COMMENT_NAMED}")))?;
            p.insert("id".into(), json!(kition_photo_engine::comments_cmds::thread_id(thread)));
            p.insert("comment".into(), json!(format!("{COMMENT}{comment}")));
        }
        _ => {}
    }
    Ok(Value::Object(p))
}

/// The engine's answer of comment command `command` as an agent reads it: a new thread or comment
/// is `{"id": "thread:…"}` / `{"id": "comment:…"}`, another write answers `{}`, and `comment.list`
/// names threads, comments and layers by their typed ids.
pub fn comment_answer(st: &DocState, command: &str, answer: Value) -> Value {
    match command {
        "comment.add" => json!({ "id": answer["thread"] }),
        "comment.reply" => json!({ "id": answer["comment"] }),
        "comment.list" => {
            let layers = layer_objects(st);
            let mut answer = answer;
            for thread in answer["threads"].as_array_mut().into_iter().flatten() {
                for id in thread["anchor"]["ids"].as_array_mut().into_iter().flatten() {
                    if let Some((n, _)) = layers.iter().find(|(_, object)| Some(object.as_str()) == id.as_str()) {
                        *id = json!(typed(kition_photo_engine::doc::LayerId(*n)));
                    }
                }
                // The typed ids say the numbers.
                if let Some(anchor) = thread["anchor"].as_object_mut() {
                    anchor.remove("layers");
                }
            }
            answer
        }
        _ => json!({}),
    }
}

// ---------- diagnostics ----------

/// A diagnostic whose `fix` an agent runs as it is: the editor's fix in the agent's one form
/// (`layer.setProps {layer}` as `layer.set {ids}` or `layer.setMask`, `text.setStyle {layer, range}`
/// as `{id, start, end}`, a text move as `layer.transform {ids, dx, dy}`), or no fix where the
/// agent's commands have no step that does the same (a matrix transform).
pub fn agent_fix(mut diagnostic: kition_kit::diagnostics::Diagnostic) -> kition_kit::diagnostics::Diagnostic {
    let Some(fix) = diagnostic.fix.take() else { return diagnostic };
    let params = fix.params.clone().unwrap_or_else(|| json!({}));
    let layer = params.get("layer").and_then(Value::as_u64).map(|n| typed(kition_photo_engine::doc::LayerId(n)));
    let mut rest = params.as_object().cloned().unwrap_or_default();
    rest.remove("layer");
    let agent = |command: &str, params: Value| Some(kition_kit::diagnostics::Fix { command: command.to_owned(), params: Some(params) });
    diagnostic.fix = match (fix.command.as_str(), layer) {
        // Already the agent's form (the kit's own checks), or a recipe the agent runs as the editor does.
        ("edit.delete" | "layer.set" | "text.posterLayout", _) => Some(fix),
        ("layer.setProps", Some(id)) if rest.contains_key("maskFeather") => {
            agent("layer.setMask", json!({ "id": id, "mask": { "feather": rest.get("maskFeather") } }))
        }
        ("layer.setProps", Some(id)) => {
            let mut set = Value::Object(rest);
            set["ids"] = json!([id]);
            agent("layer.set", set)
        }
        ("text.setStyle", Some(id)) => {
            if let Some(Value::Array(range)) = rest.remove("range")
                && let [start, end] = range.as_slice()
            {
                rest.insert("start".into(), start.clone());
                rest.insert("end".into(), end.clone());
            }
            let mut style = Value::Object(rest);
            style["id"] = json!(id);
            agent("text.setStyle", style)
        }
        ("text.edit", Some(id)) => match rest.get("move").and_then(Value::as_array).map(Vec::as_slice) {
            Some([dx, dy]) => agent("layer.transform", json!({ "ids": [id], "dx": dx, "dy": dy })),
            _ => None,
        },
        _ => None,
    };
    diagnostic
}
