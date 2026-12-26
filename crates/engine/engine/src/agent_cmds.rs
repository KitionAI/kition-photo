//! The agent's commands: one way per thing (kition-sdk `docs/standards/agent-interface.md`).
//!
//! An agent names a layer only by its typed id, `layer:<n>` (the layer's stored number, the id
//! `photo_inspect` reads), never by a place in the stack, a name, a point or the active layer. It
//! says where a new layer goes with `before` (a sibling's id: directly above it) or `parent` (a
//! group's id: at the top inside it), and where pixels change with an explicit `region` value. A
//! layer's adjustment, fill and layer style are written in the stored form `photo_inspect` reads
//! (`kition_photo_doc::stored`), so what an agent reads is what it writes back.
//!
//! Each command here runs the editor's own commands and edits for the layers it names, as one
//! history step (one undo step of its caller), and leaves the editor's state (the active and
//! selected layers, the pixel selection) as it found it. A call that fails after an edit takes
//! that edit back. Values outside a member's range are refused, never clamped.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use kition_photo_color::ColorMode;
use kition_photo_doc::{Adjustment, LayerContent, LayerFill, LayerId, LayerMask, stored};
use kition_photo_raster::Surface;
use serde_json::{Map, Value, json};

use crate::commands::CommandSpec;
use crate::{DocState, EngineError, Result, Session};

/// The prefix of a layer's typed id.
pub const LAYER: &str = "layer:";

/// How an agent names a layer, for refusals.
pub const NAMED: &str = "a layer is named by its id as photo_inspect reads it, such as \"layer:3\"";

/// The commands of this module.
pub const COMMANDS: &[&str] = &[
    "layer.add",
    "layer.set",
    "layer.setStyle",
    "layer.setMask",
    "layer.transform",
    "layer.move",
    "layer.merge",
    "layer.clear",
    "edit.duplicate",
    "arrange.group",
    "arrange.ungroup",
    "arrange.align",
    "arrange.distribute",
    "filter.apply",
    "image.rotate",
];

/// The kinds `layer.add` makes.
pub const ADD_KINDS: &[&str] = &["raster", "group", "text", "shape", "fill", "adjustment"];

/// The blend modes a layer takes (`blend`), as stored ([`kdm_model::BLEND_MODES`]).
pub const BLEND_MODES: &[&str] = kdm_model::BLEND_MODES;

/// The adjustment kinds an agent writes in the stored form: an adjustment layer's `adjustment`
/// and the same kinds in `filter.apply`.
pub const ADJUSTMENTS: &[&str] = &[
    "brightnessContrast",
    "levels",
    "curves",
    "exposure",
    "vibrance",
    "hueSaturation",
    "colorBalance",
    "blackWhite",
    "photoFilter",
    "channelMixer",
    "invert",
    "posterize",
    "threshold",
    "gradientMap",
    "selectiveColor",
];

/// The shapes `layer.add {kind: "shape"}` draws.
pub const SHAPES: &[&str] = &["rectangle", "roundedRectangle", "ellipse", "polygon", "star", "line"];

/// The members of a layer's look, as `layer.add` and `layer.set` take them and photo_inspect reads them.
const LOOK: &[&str] = &["name", "hidden", "opacity", "fillOpacity", "blend", "clipped"];

/// The typed id of a layer.
pub fn typed(id: LayerId) -> String {
    format!("{LAYER}{}", id.0)
}

/// The layer a typed id names (`"layer:3"`), not checked against an image.
pub fn parse(value: &Value) -> Option<LayerId> {
    value.as_str()?.strip_prefix(LAYER)?.parse().ok().map(LayerId)
}

fn bad(cmd: &str, msg: impl Into<String>) -> EngineError {
    EngineError::BadParams { cmd: cmd.into(), msg: msg.into() }
}

fn open(s: &Session) -> std::result::Result<(), String> {
    s.active().map(|_| ()).ok_or_else(|| "no image is open".into())
}

fn state(s: &Session) -> Result<&DocState> {
    s.active().ok_or(EngineError::NoDocument)
}

/// The layer `value` names (`key` the member it is in).
fn layer_at(s: &Session, cmd: &str, key: &str, value: Option<&Value>) -> Result<LayerId> {
    let value = value.filter(|v| !v.is_null()).ok_or_else(|| bad(cmd, format!("`{key}` is missing: {NAMED}")))?;
    let id = parse(value).ok_or_else(|| bad(cmd, format!("`{key}` is {value}: {NAMED}")))?;
    state(s)?
        .doc
        .layer(id)
        .map(|_| id)
        .ok_or_else(|| bad(cmd, format!("`{key}` is {value}, which names no layer of the image: read the ids with photo_inspect")))
}

/// `id`: the one layer a command acts on.
fn the_layer(s: &Session, cmd: &str, p: &Value) -> Result<LayerId> {
    layer_at(s, cmd, "id", p.get("id"))
}

/// `ids`: the layers a command acts on, at least `least`, each once.
fn the_layers(s: &Session, cmd: &str, p: &Value, least: usize) -> Result<Vec<LayerId>> {
    let list = p
        .get("ids")
        .and_then(Value::as_array)
        .ok_or_else(|| bad(cmd, format!("`ids` is the list of the layers it acts on, such as [\"layer:3\"]: {NAMED}")))?;
    if list.len() < least {
        return Err(bad(cmd, format!("`ids` names {} layer(s); it takes {least} or more", list.len())));
    }
    let mut ids = Vec::with_capacity(list.len());
    for item in list {
        let id = layer_at(s, cmd, "ids", Some(item))?;
        if ids.contains(&id) {
            return Err(bad(cmd, format!("`ids` names {item} twice")));
        }
        ids.push(id);
    }
    Ok(ids)
}

/// Refuses a member `cmd` does not take, naming the ones it takes.
fn only(cmd: &str, what: &str, value: &Map<String, Value>, takes: &[&str]) -> Result<()> {
    for key in value.keys() {
        if !takes.contains(&key.as_str()) && key != "coalesce" {
            return Err(bad(cmd, format!("{what} takes no `{key}`: it takes {}", list(takes))));
        }
    }
    Ok(())
}

fn list(words: &[&str]) -> String {
    words.iter().map(|w| format!("`{w}`")).collect::<Vec<_>>().join(", ")
}

/// A number in `lo..=hi`, refused (not clamped) otherwise.
fn number(cmd: &str, key: &str, value: &Value, lo: f64, hi: f64) -> Result<f64> {
    match value.as_f64() {
        Some(n) if n.is_finite() && (lo..=hi).contains(&n) => Ok(n),
        _ => Err(bad(cmd, format!("`{key}` is {value}: a number from {lo} to {hi}"))),
    }
}

fn boolean(cmd: &str, key: &str, value: &Value) -> Result<bool> {
    value.as_bool().ok_or_else(|| bad(cmd, format!("`{key}` is {value}: true or false")))
}

fn word<'a>(cmd: &str, key: &str, value: &'a Value, words: &[&str]) -> Result<&'a str> {
    value.as_str().filter(|w| words.contains(w)).ok_or_else(|| bad(cmd, format!("`{key}` is {value}: one of {}", list(words))))
}

/// A box `{x, y, width, height}` in image pixels, width and height above 0.
pub fn frame(cmd: &str, key: &str, value: &Value) -> Result<[f64; 4]> {
    let how = || bad(cmd, format!("`{key}` is {value}: a box {{\"x\", \"y\", \"width\", \"height\"}} in image pixels, width and height above 0"));
    let fields = value.as_object().filter(|o| o.len() == 4).ok_or_else(how)?;
    let get = |k: &str| fields.get(k).and_then(Value::as_f64).filter(|n| n.is_finite() && n.abs() < 1e7);
    match (get("x"), get("y"), get("width"), get("height")) {
        (Some(x), Some(y), Some(w), Some(h)) if w > 0.0 && h > 0.0 => Ok([x, y, w, h]),
        _ => Err(how()),
    }
}

/// A point `[x, y]` in image pixels.
fn point(cmd: &str, key: &str, value: &Value) -> Result<[f64; 2]> {
    let items = value.as_array().filter(|a| a.len() == 2);
    match items.map(|a| (a[0].as_f64(), a[1].as_f64())) {
        Some((Some(x), Some(y))) if x.is_finite() && y.is_finite() => Ok([x, y]),
        _ => Err(bad(cmd, format!("`{key}` is {value}: a point [x, y] in image pixels"))),
    }
}

// ---------- the editor's state, held for a call ----------

/// The editor's state a call leaves as it found it.
struct Held {
    active: Option<LayerId>,
    selected: Vec<LayerId>,
    anchor: Option<LayerId>,
    mask_view: Option<crate::mask_view_cmds::LayerMaskView>,
    selection: Option<Surface>,
}

fn set_selection(st: &mut DocState, selection: Option<Surface>) {
    if st.doc.selection != selection {
        Arc::make_mut(&mut st.doc).selection = selection;
    }
}

fn hold(s: &Session) -> Result<Held> {
    let st = state(s)?;
    Ok(Held {
        active: st.active_layer,
        selected: st.selected_layers.clone(),
        anchor: st.layer_anchor,
        mask_view: st.channel_view.layer_mask,
        selection: st.doc.selection.clone(),
    })
}

/// Makes `ids` the selected layers (the first active) and `selection` the pixel selection, for
/// the editor's commands a step runs. No edit.
fn aim(s: &mut Session, ids: &[LayerId], selection: Option<Surface>) -> Result<()> {
    let st = s.active_mut().ok_or(EngineError::NoDocument)?;
    st.active_layer = ids.first().copied();
    st.layer_anchor = ids.first().copied();
    st.selected_layers = ids.to_vec();
    set_selection(st, selection);
    Ok(())
}

fn put(s: &mut Session, held: Held) {
    let Some(st) = s.active_mut() else { return };
    let has = |id: &LayerId| st.doc.layer(*id).is_some();
    st.active_layer = held.active.filter(has);
    st.selected_layers = held.selected.into_iter().filter(has).collect();
    st.layer_anchor = held.anchor.filter(has);
    // A mask shown stays shown, so what the person paints next still goes to it.
    st.channel_view.layer_mask = held.mask_view;
    crate::mask_view_cmds::fix(st);
    set_selection(st, held.selection);
}

static STEPS: AtomicU64 = AtomicU64::new(0);

/// One history step for the editor's commands and edits a call runs.
pub(crate) struct Step {
    key: String,
}

impl Step {
    /// Runs the editor's `cmd` in this step.
    fn run(&self, s: &mut Session, cmd: &str, params: Value) -> Result<Value> {
        let mut params = if params.is_object() { params } else { json!({}) };
        params["coalesce"] = json!(self.key);
        s.execute(cmd, params)
    }

    /// An edit of the document in this step.
    fn edit<R>(&self, s: &mut Session, label: &str, f: impl FnOnce(&mut kition_photo_doc::Document) -> Result<R>) -> Result<R> {
        s.coalesce_request = Some(self.key.clone());
        let result = s.edit(label, |doc, _| f(doc));
        s.coalesce_request = None;
        result
    }
}

/// Runs `f` as one step, the editor's state held; a failure takes back what it changed.
fn step(s: &mut Session, cmd: &str, f: impl FnOnce(&mut Session, &Step) -> Result<Value>) -> Result<Value> {
    let held = hold(s)?;
    let start = s.begin_step()?;
    let step = Step { key: format!("{cmd}#{}", STEPS.fetch_add(1, Ordering::Relaxed)) };
    let result = match f(s, &step) {
        Ok(answer) => s.end_step(start).map(|()| answer),
        Err(error) => {
            s.take_back(start);
            Err(error)
        }
    };
    put(s, held);
    result
}

/// Every layer id of the image.
fn all_ids(s: &Session) -> Result<Vec<LayerId>> {
    Ok(state(s)?.doc.walk().into_iter().map(|(_, _, l)| l.id).collect())
}

/// The layer a create made: the one the image has now and did not have `before`.
fn made(s: &Session, cmd: &str, before: &[LayerId]) -> Result<LayerId> {
    all_ids(s)?.into_iter().find(|id| !before.contains(id)).ok_or_else(|| EngineError::Other(format!("`{cmd}` made no layer")))
}

// ---------- regions ----------

/// The forms `region` takes, for refusals and descriptions.
pub const REGION_FORMS: &str = "\"all\", {\"frame\": {x, y, width, height}}, {\"ellipse\": {x, y, width, height}}, {\"polygon\": [[x, y], …]} (3 points or more), {\"layer\": \"layer:<n>\"} (that layer's pixels, by their opacity), {\"subject\": {}} (the image's main subject), {\"sky\": {}} or {\"colorRange\": {\"color\": colour, \"fuzziness\": 0..200}}; an object form may add \"invert\": true for everything else";

/// The pixel area `region` names, as a selection, computed with the editor's selection commands on
/// a copy of the image (no edit of this one). `null` is no region; one that holds no pixel of the
/// image is refused, since without a selection the editor's commands take the whole layer.
pub fn region(st: &DocState, value: &Value) -> std::result::Result<Option<Surface>, String> {
    if value.is_null() {
        return Ok(None);
    }
    let refuse = |what: String| format!("`region` is {value}: {what}");
    let mut scratch = Session::new();
    scratch.add_document((*st.doc).clone(), None);
    let run = |scratch: &mut Session, command: &str, params: Value| -> std::result::Result<(), String> {
        scratch.execute(command, params).map(|_| ()).map_err(|error| format!("the region: {error}"))
    };
    let mut invert = false;
    match value {
        Value::String(text) if text == "all" => run(&mut scratch, "edit.selectAll", json!({}))?,
        Value::Object(fields) => {
            if let Some(flag) = fields.get("invert") {
                invert = flag.as_bool().ok_or_else(|| refuse("`invert` is true or false".into()))?;
            }
            let named: Vec<&String> = fields.keys().filter(|key| *key != "invert").collect();
            let [key] = named.as_slice() else { return Err(refuse(format!("it names one area: {REGION_FORMS}"))) };
            let inner = &fields[key.as_str()];
            match key.as_str() {
                "frame" | "ellipse" => {
                    let [x, y, width, height] = frame("region", key, inner).map_err(|e| e.to_string())?;
                    let r = |n: f64| n.round() as i64;
                    run(
                        &mut scratch,
                        "select.rect",
                        json!({"x": r(x), "y": r(y), "width": r(width).max(1), "height": r(height).max(1), "ellipse": *key == "ellipse"}),
                    )?;
                }
                "polygon" => {
                    let points = inner
                        .as_array()
                        .filter(|points| points.len() >= 3)
                        .ok_or_else(|| refuse("`polygon` is [[x, y], …], 3 points or more".into()))?;
                    for p in points {
                        point("region", "polygon", p).map_err(|e| e.to_string())?;
                    }
                    run(&mut scratch, "select.lasso", json!({ "points": points }))?;
                }
                "layer" => {
                    let id = parse(inner)
                        .filter(|id| st.doc.layer(*id).is_some())
                        .ok_or_else(|| refuse(format!("`layer` names no layer of the image: {NAMED}")))?;
                    run(&mut scratch, "select.loadSelection", json!({ "channel": "transparency", "layer": id.0 }))?;
                }
                "subject" | "sky" => {
                    if inner.as_object().is_none_or(|o| !o.is_empty()) {
                        return Err(refuse(format!("`{key}` takes no settings: {{\"{key}\": {{}}}}")));
                    }
                    run(&mut scratch, if *key == "subject" { "select.subject" } else { "select.sky" }, json!({}))?;
                }
                "colorRange" => {
                    let o = inner.as_object().ok_or_else(|| refuse("`colorRange` is {\"color\": colour, \"fuzziness\": 0..200}".into()))?;
                    for k in o.keys() {
                        if k != "color" && k != "fuzziness" {
                            return Err(refuse(format!("`colorRange` takes `color` and `fuzziness`, not `{k}`")));
                        }
                    }
                    let color = o
                        .get("color")
                        .filter(|c| c.is_object())
                        .ok_or_else(|| refuse("`colorRange.color` is a colour object such as {\"rgb\": \"#336699\"}".into()))?;
                    let fuzziness = match o.get("fuzziness") {
                        None => 40.0,
                        Some(f) => number("region", "colorRange.fuzziness", f, 0.0, 200.0).map_err(|e| e.to_string())?,
                    };
                    run(&mut scratch, "select.colorRange", json!({"select": "sampledColors", "color": color, "fuzziness": fuzziness}))?;
                }
                _ => return Err(refuse(REGION_FORMS.into())),
            }
        }
        _ => return Err(refuse(REGION_FORMS.into())),
    }
    if invert {
        run(&mut scratch, "select.inverse", json!({}))?;
    }
    let area = scratch.active().and_then(|scratch| scratch.doc.selection.clone()).filter(|area| !area.content_bounds().is_empty());
    area.map(Some).ok_or_else(|| refuse(format!("it holds no pixel of the image, which is {} x {}", st.doc.size.width, st.doc.size.height)))
}

fn region_of(s: &Session, cmd: &str, p: &Value) -> Result<Option<Surface>> {
    match p.get("region") {
        None | Some(Value::Null) => Ok(None),
        Some(value) => region(state(s)?, value).map_err(|e| bad(cmd, e)),
    }
}

// ---------- stored values: what photo_inspect reads is what is written ----------

/// Merges `given` over `base`, member by member, objects into objects (arrays and other values replace).
fn merge(base: &mut Value, given: &Value) {
    match (base, given) {
        (Value::Object(b), Value::Object(g)) => {
            for (k, v) in g {
                match b.get_mut(k) {
                    Some(slot) if slot.is_object() && v.is_object() => merge(slot, v),
                    _ => {
                        b.insert(k.clone(), v.clone());
                    }
                }
            }
        }
        (b, g) => *b = g.clone(),
    }
}

/// The members of `given` that `parsed` (its value read back) does not have: unknown members.
fn unknown(given: &Value, parsed: &Value, path: &str, out: &mut Vec<String>) {
    match (given, parsed) {
        (Value::Object(g), Value::Object(p)) => {
            for (k, v) in g {
                let at = if path.is_empty() { k.clone() } else { format!("{path}.{k}") };
                match p.get(k) {
                    Some(pv) => unknown(v, pv, &at, out),
                    None => out.push(at),
                }
            }
        }
        (Value::Array(g), Value::Array(p)) => {
            for (i, (gv, pv)) in g.iter().zip(p).enumerate() {
                unknown(gv, pv, &format!("{path}.{i}"), out);
            }
        }
        _ => {}
    }
}

/// The values at `path` (`*` any member or item) in `value`.
fn at<'a>(value: &'a Value, path: &[&str], out: &mut Vec<(String, &'a Value)>, here: String) {
    let Some((first, rest)) = path.split_first() else {
        out.push((here, value));
        return;
    };
    let join = |k: &str| if here.is_empty() { k.to_owned() } else { format!("{here}.{k}") };
    match (*first, value) {
        ("*", Value::Array(items)) => items.iter().enumerate().for_each(|(i, v)| at(v, rest, out, join(&i.to_string()))),
        ("*", Value::Object(o)) => o.iter().for_each(|(k, v)| at(v, rest, out, join(k))),
        (k, Value::Object(o)) => {
            if let Some(v) = o.get(k) {
                at(v, rest, out, join(k));
            }
        }
        _ => {}
    }
}

/// The ranges of the stored members of each adjustment kind (`path` with `*` for any item).
fn adjustment_ranges(kind: &str, value: &Value) -> Vec<(String, f64, f64)> {
    let colorize = value.get("colorize").and_then(Value::as_bool).unwrap_or(false);
    let legacy = value.get("legacy").and_then(Value::as_bool).unwrap_or(false);
    let own = |list: &[(&str, f64, f64)]| list.iter().map(|(p, lo, hi)| ((*p).to_owned(), *lo, *hi)).collect::<Vec<_>>();
    match kind {
        "brightnessContrast" => own(&[("brightness", -150.0, 150.0), ("contrast", if legacy { -100.0 } else { -50.0 }, 100.0)]),
        "levels" => ["master", "perChannel.*", "black"]
            .into_iter()
            .flat_map(|record| {
                [("inBlack", 0.0, 1.0), ("inWhite", 0.0, 1.0), ("outBlack", 0.0, 1.0), ("outWhite", 0.0, 1.0), ("gamma", 0.01, 9.99)]
                    .map(|(member, lo, hi)| (format!("{record}.{member}"), lo, hi))
            })
            .collect(),
        "curves" => ["master.*", "perChannel.*.*", "black.*"]
            .into_iter()
            .flat_map(|record| [(format!("{record}.input"), 0.0, 1.0), (format!("{record}.output"), 0.0, 1.0)])
            .collect(),
        "exposure" => own(&[("exposure", -20.0, 20.0), ("offset", -0.5, 0.5), ("gamma", 0.01, 9.99)]),
        "vibrance" => own(&[("vibrance", -1.0, 1.0), ("saturation", -1.0, 1.0)]),
        "hueSaturation" => own(&[
            if colorize { ("hue", 0.0, 360.0) } else { ("hue", -180.0, 180.0) },
            ("saturation", if colorize { 0.0 } else { -1.0 }, 1.0),
            ("lightness", -1.0, 1.0),
            ("ranges.*.hue", -180.0, 180.0),
            ("ranges.*.saturation", -1.0, 1.0),
            ("ranges.*.lightness", -1.0, 1.0),
            ("ranges.*.bounds.*", -360.0, 720.0),
        ]),
        "colorBalance" => own(&[("shadows.*", -100.0, 100.0), ("midtones.*", -100.0, 100.0), ("highlights.*", -100.0, 100.0)]),
        "blackWhite" => own(&[("weights.*", -2.0, 3.0)]),
        "photoFilter" => own(&[("density", 0.0, 1.0)]),
        "channelMixer" => own(&[("matrix.*.*", -2.0, 2.0)]),
        "posterize" => own(&[("levels", 2.0, 255.0)]),
        "threshold" => own(&[("level", 0.0, 1.0)]),
        "selectiveColor" => own(&[("adjustments.*.*", -100.0, 100.0)]),
        _ => Vec::new(),
    }
}

fn check_ranges(cmd: &str, what: &str, value: &Value, ranges: &[(String, f64, f64)]) -> Result<()> {
    for (path, lo, hi) in ranges {
        let parts: Vec<&str> = path.split('.').collect();
        let mut found = Vec::new();
        at(value, &parts, &mut found, String::new());
        for (place, v) in found {
            match v.as_f64() {
                Some(n) if n.is_finite() && (*lo..=*hi).contains(&n) => {}
                _ => return Err(bad(cmd, format!("{what}'s `{place}` is {v}: a number from {lo} to {hi}"))),
            }
        }
    }
    Ok(())
}

/// The members of an adjustment of `kind` that name their records (a channel, a range, an axis),
/// as the stored form does: a list in their place is not a second way to write them.
fn named_members(kind: &str) -> &'static [&'static str] {
    match kind {
        "levels" | "curves" => &["perChannel"],
        "colorBalance" => &["shadows", "midtones", "highlights"],
        "blackWhite" => &["weights"],
        "hueSaturation" => &["ranges"],
        "channelMixer" => &["matrix"],
        "selectiveColor" => &["adjustments"],
        _ => &[],
    }
}

/// An adjustment in the stored form (`{kind, …members}`), the members left out taking the kind's
/// neutral values; refused when a member is unknown, of the wrong kind, or out of its range.
pub fn adjustment(cmd: &str, value: &Value, mode: ColorMode) -> Result<Adjustment> {
    let kind = value.get("kind").and_then(Value::as_str).filter(|k| ADJUSTMENTS.contains(k)).ok_or_else(|| {
        bad(cmd, format!("an adjustment is {{\"kind\", …members}} with `kind` one of {} (photo_inspect reads it so), not {value}", list(ADJUSTMENTS)))
    })?;
    if let Some(member) = named_members(kind).iter().find(|member| value.get(**member).is_some_and(Value::is_array)) {
        return Err(bad(cmd, format!("the {kind} adjustment's `{member}` is written with named members, as photo_inspect reads it, not as a list")));
    }
    let neutral = crate::adjust_params::default_for(kind, mode)?;
    let mut merged = stored::to_value(&neutral).map_err(|e| EngineError::Other(e.to_string()))?;
    if let (Some(space), Some(Value::Object(channels))) = (value.get("space"), merged.get_mut("perChannel")) {
        // The channels' names follow the space written; a record left out stays neutral.
        let names = stored::channel_names(space.as_str().unwrap_or_default());
        let records: Vec<Value> = channels.values().cloned().collect();
        *channels = names.iter().map(|name| (*name).to_owned()).zip(records).collect();
    }
    merge(&mut merged, value);
    let what = format!("the {kind} adjustment");
    check_ranges(cmd, &what, &merged, &adjustment_ranges(kind, &merged))?;
    let parsed: Adjustment =
        stored::from_value(merged).map_err(|e| bad(cmd, format!("{what} is {value}: {e}; write it as photo_inspect reads it")))?;
    let back = stored::to_value(&parsed).map_err(|e| EngineError::Other(e.to_string()))?;
    let mut extra = Vec::new();
    unknown(value, &back, "", &mut extra);
    if let Some(member) = extra.first() {
        return Err(bad(cmd, format!("{what} has no member `{member}`: write it as photo_inspect reads it")));
    }
    Ok(parsed)
}

/// A fill as an agent writes and reads it (batch-2 D8): the SDK's `office.Fill` member form, the
/// member naming the kind, as kition-vector writes a paint: `{color}`, `{gradient: {stops:
/// [{position, color}], kind?, angle?, …}}`, and (read only) `{pattern: {…}}`. A gradient's `kind`
/// is its geometry (`linear`, `radial`, and photo's `angle`, `reflected`, `diamond`); the stored
/// form calls it `style`.
pub fn fill_to_stored(value: &Value) -> Value {
    let Some(o) = value.as_object() else { return value.clone() };
    let mut out = Map::new();
    if let Some(Value::Object(color)) = o.get("color") {
        out.insert("kind".into(), json!("solid"));
        out.extend(color.clone());
    } else if let Some(Value::Object(gradient)) = o.get("gradient") {
        out.insert("kind".into(), json!("gradient"));
        for (key, member) in gradient {
            out.insert(if key == "kind" { "style".into() } else { key.clone() }, member.clone());
        }
    } else if let Some(Value::Object(pattern)) = o.get("pattern") {
        out.insert("kind".into(), json!("pattern"));
        out.extend(pattern.clone());
    } else {
        return value.clone();
    }
    Value::Object(out)
}

/// The stored fill as an agent reads it ([`fill_to_stored`]'s inverse).
pub fn fill_from_stored(value: &Value) -> Value {
    let mut members = value.as_object().cloned().unwrap_or_default();
    let kind = members.remove("kind");
    match kind.as_ref().and_then(Value::as_str) {
        Some("solid") => json!({ "color": Value::Object(members) }),
        Some("gradient") => {
            let mut gradient = Map::new();
            for (key, member) in members {
                gradient.insert(if key == "style" { "kind".into() } else { key }, member);
            }
            json!({ "gradient": Value::Object(gradient) })
        }
        Some("pattern") => json!({ "pattern": Value::Object(members) }),
        _ => value.clone(),
    }
}

/// How a fill is written, for refusals.
const FILL_HOW: &str = "a fill is exactly one of {\"color\": colour} or {\"gradient\": {\"stops\": [{\"position\": 0..1, \"color\": colour}, …] (2 or more), \"kind\"?, \"angle\"?, …}} as photo_inspect reads it";

/// A fill as an agent writes it, refused when a member is unknown or out of range.
pub fn fill(cmd: &str, value: &Value) -> Result<LayerFill> {
    let how = FILL_HOW;
    let o = value.as_object().filter(|o| o.len() == 1).ok_or_else(|| bad(cmd, format!("`fill` is {value}: {how}")))?;
    let gradient = match (o.get("color"), o.get("gradient")) {
        (Some(color), None) if color.is_object() => None,
        (None, Some(gradient)) if gradient.is_object() => Some(gradient),
        _ if o.contains_key("pattern") => {
            return Err(bad(cmd, format!("`fill` is {value}: a pattern fill is read, not written; {how}")));
        }
        _ => return Err(bad(cmd, format!("`fill` is {value}: {how}"))),
    };
    if let Some(gradient) = gradient {
        let stops =
            gradient.get("stops").and_then(Value::as_array).filter(|s| s.len() >= 2).ok_or_else(|| bad(cmd, format!("`fill` is {value}: {how}")))?;
        for (i, stop) in stops.iter().enumerate() {
            let position = stop.get("position").ok_or_else(|| bad(cmd, format!("`fill.gradient.stops.{i}` has no `position`: {how}")))?;
            number(cmd, &format!("fill.gradient.stops.{i}.position"), position, 0.0, 1.0)?;
        }
    }
    let mut stored_value = fill_to_stored(value);
    if gradient.is_some() {
        // The members left out take a plain linear gradient's.
        let black = kition_photo_color::Color::rgba(0.0, 0.0, 0.0, 1.0);
        let plain = LayerFill::gradient(vec![(0.0, black), (1.0, black)], 0.0, 1.0, kition_photo_doc::GradientStyle::Linear, false);
        let mut base = stored::to_value(&plain).map_err(|e| EngineError::Other(e.to_string()))?;
        merge(&mut base, &stored_value);
        stored_value = base;
    }
    let parsed: LayerFill = stored::from_value(stored_value).map_err(|e| bad(cmd, format!("`fill` is {value}: {e}; {how}")))?;
    let back = fill_from_stored(&stored::to_value(&parsed).map_err(|e| EngineError::Other(e.to_string()))?);
    let mut extra = Vec::new();
    unknown(value, &back, "", &mut extra);
    if let Some(member) = extra.first() {
        return Err(bad(cmd, format!("`fill` has no member `{member}`: {how}")));
    }
    Ok(parsed)
}

/// The layer effects `layer.setStyle` takes, by `kind`.
pub const EFFECT_KINDS: &[&str] =
    &["dropShadow", "innerShadow", "outerGlow", "innerGlow", "stroke", "colorOverlay", "gradientOverlay", "patternOverlay", "satin", "bevelEmboss"];

/// The members every layer effect has beside its own, which the stored form keeps under `common`.
const EFFECT_COMMON: &[&str] = &["hidden", "blend", "opacity"];

/// A stored layer effect as an agent reads it: `{kind, hidden, blend, opacity, …members}`, flat.
pub fn effect_from_stored(value: &Value) -> Value {
    let mut v = value.clone();
    if let Some(o) = v.as_object_mut()
        && let Some(Value::Object(common)) = o.remove("common")
    {
        o.extend(common);
    }
    v
}

fn effect_to_stored(value: &Value, has_common: bool) -> Value {
    let mut v = value.clone();
    if has_common && let Some(o) = v.as_object_mut() {
        let mut common = Map::new();
        for key in EFFECT_COMMON {
            if let Some(x) = o.remove(*key) {
                common.insert((*key).to_owned(), x);
            }
        }
        if !common.is_empty() {
            o.insert("common".into(), Value::Object(common));
        }
    }
    v
}

/// A layer effect in the stored form, flat: members left out take the effect's defaults.
fn effect(cmd: &str, index: usize, value: &Value) -> Result<(String, Value)> {
    let kinds = EFFECT_KINDS;
    let kind =
        value.get("kind").and_then(Value::as_str).filter(|k| kinds.contains(k)).ok_or_else(|| {
            bad(cmd, format!("`effects.{index}` is {value}: an effect is {{\"kind\", …members}} with `kind` one of {}", list(kinds)))
        })?;
    let what = format!("`effects.{index}` ({kind})");
    let neutral = crate::layer_style::effect_from_params(kind, &json!({})).map_err(|e| bad(cmd, format!("{what}: {e}")))?;
    let base = stored::to_value(&neutral).map_err(|e| EngineError::Other(e.to_string()))?;
    let has_common = base.get("common").is_some();
    let mut merged = base;
    merge(&mut merged, &effect_to_stored(value, has_common));
    let flat = effect_from_stored(&merged);
    let ranges = [
        ("opacity", 0.0, 1.0),
        ("noise", 0.0, 1.0),
        ("spread", 0.0, 1.0),
        ("size", 0.0, 250.0),
        ("distance", 0.0, 30000.0),
        ("width", 1.0, 250.0),
        ("angle", -360.0, 360.0),
    ]
    .map(|(p, lo, hi)| (p.to_owned(), lo, hi));
    check_ranges(cmd, &what, &flat, &ranges)?;
    if let Some(blend) = flat.get("blend") {
        word(cmd, &format!("effects.{index}.blend"), blend, BLEND_MODES)?;
    }
    let parsed: kition_photo_doc::Effect =
        stored::from_value(merged.clone()).map_err(|e| bad(cmd, format!("{what} is {value}: {e}; write it as photo_inspect reads it")))?;
    let back = effect_from_stored(&stored::to_value(&parsed).map_err(|e| EngineError::Other(e.to_string()))?);
    let mut extra = Vec::new();
    unknown(value, &back, "", &mut extra);
    if let Some(member) = extra.first() {
        return Err(bad(cmd, format!("{what} has no member `{member}`: write it as photo_inspect reads it")));
    }
    Ok((kind.to_owned(), merged))
}

/// The look members of `p` checked, as `layer.setProps` takes them.
fn look(cmd: &str, p: &Value) -> Result<Map<String, Value>> {
    let mut out = Map::new();
    for key in LOOK {
        let Some(v) = p.get(*key) else { continue };
        match *key {
            "name" => {
                v.as_str().ok_or_else(|| bad(cmd, format!("`name` is {v}: a text")))?;
            }
            "hidden" | "clipped" => {
                boolean(cmd, key, v)?;
            }
            "opacity" | "fillOpacity" => {
                number(cmd, key, v, 0.0, 1.0)?;
            }
            _ => {
                word(cmd, key, v, BLEND_MODES)?;
            }
        }
        out.insert((*key).to_owned(), v.clone());
    }
    Ok(out)
}

/// `locks` merged over the layer's own: `{transparentPixels, pixels, position, artboard, all}` booleans.
fn locks(cmd: &str, s: &Session, id: LayerId, value: &Value) -> Result<Value> {
    const LOCKS: &[&str] = &["transparentPixels", "pixels", "position", "artboard", "all"];
    let o = value.as_object().ok_or_else(|| bad(cmd, format!("`locks` is {value}: {{{}}} each true or false", LOCKS.join(", "))))?;
    only(cmd, "`locks`", o, LOCKS)?;
    for (k, v) in o {
        boolean(cmd, &format!("locks.{k}"), v)?;
    }
    let layer = state(s)?.doc.layer(id).ok_or(EngineError::NoLayer(id))?;
    let mut now = serde_json::to_value(layer.locks).unwrap_or_else(|_| json!({}));
    merge(&mut now, value);
    Ok(now)
}

// ---------- the commands ----------

fn kind_of(s: &Session, id: LayerId) -> Result<&'static str> {
    Ok(state(s)?.doc.layer(id).ok_or(EngineError::NoLayer(id))?.content.kind_word())
}

/// Where `layer.add` and `layer.move` put layers: `(referenceLayer, position)` for `layer.moveTo`,
/// or `None` for the top of the image.
fn placement(s: &Session, cmd: &str, p: &Value) -> Result<Option<(LayerId, &'static str)>> {
    let before = match p.get("before") {
        None | Some(Value::Null) => None,
        v => Some(layer_at(s, cmd, "before", v)?),
    };
    let parent = match p.get("parent") {
        None | Some(Value::Null) => None,
        v => Some(layer_at(s, cmd, "parent", v)?),
    };
    let doc = &state(s)?.doc;
    if let Some(parent) = parent
        && !doc.layer(parent).is_some_and(kition_photo_doc::Layer::is_group)
    {
        return Err(bad(cmd, format!("`parent` is \"{}\", which is not a group: give a group's id, or `before`", typed(parent))));
    }
    match (before, parent) {
        (Some(before), Some(parent)) => {
            let inside = doc.layer(parent).and_then(|g| g.children()).is_some_and(|c| c.iter().any(|l| l.id == before));
            if !inside {
                return Err(bad(
                    cmd,
                    format!("`before` (\"{}\") is not in `parent` (\"{}\"): give `before` alone, a sibling's id", typed(before), typed(parent)),
                ));
            }
            Ok(Some((before, "above")))
        }
        (Some(before), None) => Ok(Some((before, "above"))),
        (None, Some(parent)) => Ok(Some((parent, "into"))),
        (None, None) => Ok(None),
    }
}

/// Moves `ids` to `place` (`None`: the top of the image).
fn move_layers(s: &mut Session, step: &Step, ids: &[LayerId], place: Option<(LayerId, &'static str)>) -> Result<()> {
    let (reference, position) = match place {
        Some(place) => place,
        None => {
            let doc = &state(s)?.doc;
            let top = doc.layers.iter().rev().find(|l| !ids.contains(&l.id)).map(|l| l.id);
            match top {
                Some(top) => (top, "above"),
                None => return Ok(()),
            }
        }
    };
    if ids.contains(&reference) {
        return Ok(());
    }
    let layers: Vec<u64> = ids.iter().map(|id| id.0).collect();
    step.run(s, "layer.moveTo", json!({"layers": layers, "referenceLayer": reference.0, "position": position}))?;
    Ok(())
}

const ADD_COMMON: &[&str] = &["kind", "before", "parent", "name", "hidden", "opacity", "fillOpacity", "blend", "clipped"];

fn add(s: &mut Session, p: &Value) -> Result<Value> {
    const CMD: &str = "layer.add";
    let o = p.as_object().ok_or_else(|| bad(CMD, "takes an object"))?;
    let kind = word(CMD, "kind", p.get("kind").unwrap_or(&Value::Null), ADD_KINDS)?;
    let own: &[&str] = match kind {
        "raster" => &["path"],
        "group" => &[],
        "text" => &["text", "point", "frame", "fontFamily", "fontSize", "weight", "italic", "color", "tracking", "leading", "align"],
        "shape" => &["shape", "frame", "from", "to", "radius", "sides", "starRatio", "fill", "stroke"],
        "fill" => &["fill"],
        _ => &["adjustment"],
    };
    let takes: Vec<&str> = ADD_COMMON.iter().chain(own).copied().collect();
    only(CMD, &format!("a {kind} layer"), o, &takes)?;
    let place = placement(s, CMD, p)?;
    let look = look(CMD, p)?;
    let mode = state(s)?.doc.mode;
    // Everything the kind needs, checked before anything changes.
    let create: (String, Value) = match kind {
        "raster" => match p.get("path") {
            None | Some(Value::Null) => ("layer.new.layer".into(), json!({})),
            Some(Value::String(path)) if !path.is_empty() => ("file.placeEmbedded".into(), json!({"path": path, "pixels": true})),
            Some(v) => return Err(bad(CMD, format!("`path` is {v}: a workspace file's path"))),
        },
        "group" => ("layer.new.group".into(), json!({})),
        "text" => ("text.add".into(), text_params(p)?),
        "shape" => ("shape.add".into(), shape_params(p)?),
        "fill" => {
            let value = p.get("fill").ok_or_else(|| bad(CMD, "a fill layer needs `fill`"))?;
            fill(CMD, value)?;
            ("layer.newFillLayer.solidColor".into(), json!({"color": {"rgb": "#000000"}}))
        }
        _ => {
            let value = p.get("adjustment").ok_or_else(|| bad(CMD, "an adjustment layer needs `adjustment`: {\"kind\", …members}"))?;
            adjustment(CMD, value, mode)?;
            let kind = value.get("kind").and_then(Value::as_str).unwrap_or_default();
            (format!("layer.newAdjustmentLayer.{kind}"), json!({}))
        }
    };
    step(s, CMD, |s, step| {
        let before = all_ids(s)?;
        // The new layer is made at the top of the image (or inside `parent`), then put in its place.
        match place {
            Some((parent, "into")) => aim(s, &[parent], None)?,
            _ => aim(s, &[], None)?,
        }
        step.run(s, &create.0, create.1.clone())?;
        let id = made(s, CMD, &before)?;
        if let Some(value) = p.get("fill").filter(|_| kind == "fill") {
            let parsed = fill(CMD, value)?;
            step.edit(s, "Fill Layer", |doc| {
                let l = doc.layer_mut(id).ok_or(EngineError::NoLayer(id))?;
                l.content = LayerContent::Fill(parsed);
                l.fill_cache = None;
                Ok(())
            })?;
        }
        if let Some(value) = p.get("adjustment").filter(|_| kind == "adjustment") {
            let parsed = adjustment(CMD, value, mode)?;
            step.edit(s, "Adjustment", |doc| {
                let l = doc.layer_mut(id).ok_or(EngineError::NoLayer(id))?;
                l.content = LayerContent::Adjustment(parsed);
                Ok(())
            })?;
        }
        match place {
            Some((_, "into")) => {}
            other => move_layers(s, step, &[id], other)?,
        }
        if !look.is_empty() {
            let mut props = Value::Object(look.clone());
            props["layer"] = json!(id.0);
            step.run(s, "layer.setProps", props)?;
        }
        Ok(json!({ "id": typed(id) }))
    })
}

/// `text.add`'s parameters from `layer.add {kind: "text"}`.
fn text_params(p: &Value) -> Result<Value> {
    const CMD: &str = "layer.add";
    let text = p.get("text").and_then(Value::as_str).ok_or_else(|| bad(CMD, "a text layer needs `text`, its words"))?;
    let mut out = json!({ "text": text });
    match (p.get("point"), p.get("frame")) {
        (Some(at), None) => {
            let [x, y] = point(CMD, "point", at)?;
            out["x"] = json!(x);
            out["y"] = json!(y);
        }
        (None, Some(box_)) => {
            let [x, y, width, height] = frame(CMD, "frame", box_)?;
            out["frame"] = json!({"x": x, "y": y, "width": width, "height": height});
        }
        _ => {
            return Err(bad(
                CMD,
                "a text layer needs `point` ([x, y], the first line's baseline start) or `frame` ({x, y, width, height}, a text box), one of them",
            ));
        }
    }
    for (key, lo, hi) in [("fontSize", 0.1, 1296.0), ("weight", 100.0, 900.0), ("tracking", -1000.0, 10000.0), ("leading", 0.1, 5000.0)] {
        if let Some(v) = p.get(key) {
            out[key] = json!(number(CMD, key, v, lo, hi)?);
        }
    }
    if let Some(v) = p.get("fontFamily") {
        out["fontFamily"] = json!(v.as_str().ok_or_else(|| bad(CMD, format!("`fontFamily` is {v}: a font family's name")))?);
    }
    if let Some(v) = p.get("italic") {
        out["italic"] = json!(boolean(CMD, "italic", v)?);
    }
    if let Some(v) = p.get("align") {
        out["align"] = json!(word(CMD, "align", v, &["left", "center", "right", "justify"])?);
    }
    if let Some(v) = p.get("color") {
        if !v.is_object() {
            return Err(bad(CMD, format!("`color` is {v}: a colour object such as {{\"rgb\": \"#1a1a1a\"}}")));
        }
        out["color"] = v.clone();
    }
    Ok(out)
}

/// `shape.add`'s parameters from `layer.add {kind: "shape"}`.
fn shape_params(p: &Value) -> Result<Value> {
    const CMD: &str = "layer.add";
    let shape = word(CMD, "shape", p.get("shape").unwrap_or(&Value::Null), SHAPES)?;
    let mut out = json!({ "kind": shape });
    if shape == "line" {
        if p.get("frame").is_some() {
            return Err(bad(CMD, "a line takes `from` and `to` ([x, y] each), not `frame`"));
        }
        out["from"] = json!(point(CMD, "from", p.get("from").unwrap_or(&Value::Null))?);
        out["to"] = json!(point(CMD, "to", p.get("to").unwrap_or(&Value::Null))?);
    } else {
        if p.get("from").is_some() || p.get("to").is_some() {
            return Err(bad(CMD, format!("a {shape} takes `frame`, not `from` and `to`")));
        }
        let [x, y, width, height] = frame(CMD, "frame", p.get("frame").unwrap_or(&Value::Null))?;
        out["frame"] = json!({"x": x, "y": y, "width": width, "height": height});
    }
    if let Some(v) = p.get("radius") {
        if shape != "roundedRectangle" {
            return Err(bad(CMD, "`radius` is for a roundedRectangle"));
        }
        out["radii"] = json!(number(CMD, "radius", v, 0.0, 1e6)?);
    }
    if let Some(v) = p.get("sides") {
        if !matches!(shape, "polygon" | "star") {
            return Err(bad(CMD, "`sides` is for a polygon or a star"));
        }
        out["sides"] = json!(number(CMD, "sides", v, 3.0, 100.0)?.round());
    }
    if let Some(v) = p.get("starRatio") {
        if shape != "star" {
            return Err(bad(CMD, "`starRatio` is for a star"));
        }
        out["starRatio"] = json!(number(CMD, "starRatio", v, 0.0, 1.0)?);
    }
    out["fill"] = match p.get("fill") {
        None | Some(Value::Null) => Value::Null,
        Some(value) => paint_param(&fill(CMD, value)?, value),
    };
    if let Some(stroke) = p.get("stroke") {
        let o = stroke
            .as_object()
            .ok_or_else(|| bad(CMD, format!("`stroke` is {stroke}: {{\"width\": px, \"color\": colour, \"align\"?: \"inside|center|outside\"}}")))?;
        only(CMD, "`stroke`", o, &["width", "color", "align"])?;
        let width = number(CMD, "stroke.width", o.get("width").unwrap_or(&Value::Null), 0.0, 1000.0)?;
        let color =
            o.get("color").filter(|c| c.is_object()).ok_or_else(|| bad(CMD, "`stroke.color` is a colour object such as {\"rgb\": \"#1a1a1a\"}"))?;
        let mut st = json!({"width": width, "paint": color});
        if let Some(a) = o.get("align") {
            st["align"] = json!(word(CMD, "stroke.align", a, &["inside", "center", "outside"])?);
        }
        out["stroke"] = st;
    }
    Ok(out)
}

/// A fill as `shape.add`'s `fill` takes it.
fn paint_param(parsed: &LayerFill, value: &Value) -> Value {
    match parsed {
        LayerFill::Solid(_) => value.get("color").cloned().unwrap_or(Value::Null),
        LayerFill::Gradient { .. } => {
            let gradient = value.get("gradient").cloned().unwrap_or(Value::Null);
            let stops: Vec<Value> = gradient
                .get("stops")
                .and_then(Value::as_array)
                .map(|stops| stops.iter().map(|s| json!([s.get("position"), s.get("color")])).collect())
                .unwrap_or_default();
            let mut g = json!({ "stops": stops });
            for (key, editor) in [("angle", "angle"), ("scale", "scale"), ("kind", "style"), ("reverse", "reverse")] {
                if let Some(v) = gradient.get(key) {
                    g[editor] = v.clone();
                }
            }
            json!({ "gradient": g })
        }
        _ => Value::Null,
    }
}

fn set(s: &mut Session, p: &Value) -> Result<Value> {
    const CMD: &str = "layer.set";
    let o = p.as_object().ok_or_else(|| bad(CMD, "takes an object"))?;
    only(CMD, "`layer.set`", o, &["ids", "name", "hidden", "opacity", "fillOpacity", "blend", "clipped", "locks", "adjustment", "fill"])?;
    let ids = the_layers(s, CMD, p, 1)?;
    let look = look(CMD, p)?;
    let mode = state(s)?.doc.mode;
    let adjustment = match p.get("adjustment") {
        None => None,
        Some(value) => {
            for id in &ids {
                if kind_of(s, *id)? != "adjustment" {
                    return Err(bad(CMD, format!("\"{}\" is not an adjustment layer: `adjustment` changes adjustment layers", typed(*id))));
                }
            }
            Some(adjustment(CMD, value, mode)?)
        }
    };
    let filled = match p.get("fill") {
        None => None,
        Some(value) => {
            for id in &ids {
                if kind_of(s, *id)? != "fill" {
                    return Err(bad(CMD, format!("\"{}\" is not a fill layer: `fill` changes fill layers", typed(*id))));
                }
            }
            Some(fill(CMD, value)?)
        }
    };
    let mut lock_values = Vec::new();
    if let Some(value) = p.get("locks") {
        for id in &ids {
            lock_values.push(locks(CMD, s, *id, value)?);
        }
    }
    step(s, CMD, |s, step| {
        for (i, id) in ids.iter().enumerate() {
            let mut props = Value::Object(look.clone());
            if let Some(l) = lock_values.get(i) {
                props["locks"] = l.clone();
            }
            if props.as_object().is_some_and(|o| !o.is_empty()) {
                props["layer"] = json!(id.0);
                step.run(s, "layer.setProps", props)?;
            }
            if let Some(adj) = &adjustment {
                let adj = adj.clone();
                step.edit(s, "Adjustment", |doc| {
                    doc.layer_mut(*id).ok_or(EngineError::NoLayer(*id))?.content = LayerContent::Adjustment(adj);
                    Ok(())
                })?;
            }
            if let Some(f) = &filled {
                let f = f.clone();
                step.edit(s, "Fill Layer", |doc| {
                    let l = doc.layer_mut(*id).ok_or(EngineError::NoLayer(*id))?;
                    l.content = LayerContent::Fill(f);
                    l.fill_cache = None;
                    Ok(())
                })?;
            }
        }
        Ok(json!({}))
    })
}

fn set_style(s: &mut Session, p: &Value) -> Result<Value> {
    const CMD: &str = "layer.setStyle";
    let o = p.as_object().ok_or_else(|| bad(CMD, "takes an object"))?;
    only(CMD, "`layer.setStyle`", o, &["id", "effects"])?;
    let id = the_layer(s, CMD, p)?;
    let effects = p
        .get("effects")
        .and_then(Value::as_array)
        .ok_or_else(|| bad(CMD, "`effects` is the layer's whole list of effects, [{\"kind\", …members}] as photo_inspect reads it ([] for none)"))?;
    let mut entries = Vec::with_capacity(effects.len());
    for (i, e) in effects.iter().enumerate() {
        let (kind, fx) = effect(CMD, i, e)?;
        entries.push(json!({"kind": kind, "fx": fx, "params": {}}));
    }
    step(s, CMD, |s, step| {
        step.run(s, "layer.layerStyle.replace", json!({"layer": id.0, "effects": entries}))?;
        Ok(json!({}))
    })
}

fn set_mask(s: &mut Session, p: &Value) -> Result<Value> {
    const CMD: &str = "layer.setMask";
    let o = p.as_object().ok_or_else(|| bad(CMD, "takes an object"))?;
    only(CMD, "`layer.setMask`", o, &["id", "mask"])?;
    let id = the_layer(s, CMD, p)?;
    let how = "`mask` is {\"region\"?, \"density\"?: 0..1, \"feather\"?: 0..1000 px, \"enabled\"?, \"linked\"?}, or null for none";
    let value = p.get("mask").ok_or_else(|| bad(CMD, how))?;
    let has_mask = state(s)?.doc.layer(id).is_some_and(|l| l.mask.is_some());
    if value.is_null() {
        return step(s, CMD, |s, step| {
            if has_mask {
                step.run(s, "layer.layerMask.delete", json!({"layer": id.0}))?;
            }
            Ok(json!({}))
        });
    }
    let m = value.as_object().ok_or_else(|| bad(CMD, format!("{how}, not {value}")))?;
    only(CMD, "`mask`", m, &["region", "density", "feather", "enabled", "linked"])?;
    let density = m.get("density").map(|v| number(CMD, "mask.density", v, 0.0, 1.0)).transpose()?;
    let feather = m.get("feather").map(|v| number(CMD, "mask.feather", v, 0.0, 1000.0)).transpose()?;
    let enabled = m.get("enabled").map(|v| boolean(CMD, "mask.enabled", v)).transpose()?;
    let linked = m.get("linked").map(|v| boolean(CMD, "mask.linked", v)).transpose()?;
    let surface = match m.get("region") {
        None | Some(Value::Null) => None,
        Some(Value::String(all)) if all == "all" => Some(LayerMask::reveal_all().surface),
        Some(r) => region(state(s)?, r).map_err(|e| bad(CMD, e))?,
    };
    step(s, CMD, |s, step| {
        step.edit(s, "Layer Mask", |doc| {
            let l = doc.layer_mut(id).ok_or(EngineError::NoLayer(id))?;
            let mut mask = l.mask.take().unwrap_or_else(LayerMask::reveal_all);
            if let Some(surface) = surface {
                mask.surface = surface;
            }
            if let Some(d) = density {
                mask.density = d as f32;
            }
            if let Some(f) = feather {
                mask.feather = f as f32;
            }
            if let Some(e) = enabled {
                mask.enabled = e;
            }
            if let Some(k) = linked {
                mask.linked = k;
            }
            l.mask = Some(mask);
            Ok(())
        })?;
        Ok(json!({}))
    })
}

/// A layer's frame as photo_inspect reads it: where its content is, in image pixels.
pub fn frame_of(doc: &kition_photo_doc::Document, layer: &kition_photo_doc::Layer) -> Option<[f64; 4]> {
    let r = crate::transform_cmds::transform_bounds(doc, layer);
    (!r.is_empty()).then(|| [f64::from(r.x0), f64::from(r.y0), f64::from(r.width()), f64::from(r.height())])
}

/// Whether `layer.transform` with `p` only moves its layers, by whole pixels: the Move tool's move,
/// which takes linked layers along. The run asks it, and the binding for what the call rests on.
pub fn only_moves(p: &Value) -> bool {
    let number = |key: &str, none: f64| p.get(key).map_or(Some(none), Value::as_f64);
    let whole = |key: &str| number(key, 0.0).is_some_and(|by| by.fract() == 0.0);
    number("rotation", 0.0) == Some(0.0)
        && number("scale", 1.0) == Some(1.0)
        && whole("dx")
        && whole("dy")
        && ["flip", "frame", "quad"].iter().all(|key| p.get(*key).is_none())
}

fn transform(s: &mut Session, p: &Value) -> Result<Value> {
    const CMD: &str = "layer.transform";
    let o = p.as_object().ok_or_else(|| bad(CMD, "takes an object"))?;
    only(CMD, "`layer.transform`", o, &["ids", "dx", "dy", "rotation", "scale", "flip", "frame", "quad"])?;
    let ids = the_layers(s, CMD, p, 1)?;
    let relative = ["dx", "dy", "rotation", "scale", "flip"].iter().any(|k| o.contains_key(*k));
    let absolute = ["frame", "quad"].iter().filter(|k| o.contains_key(**k)).count();
    if absolute > 1 || (absolute == 1 && (relative || ids.len() != 1)) {
        return Err(bad(
            CMD,
            "`frame` or `quad` is written for one layer alone, `{ids: [one id], frame}`, without `dx`, `dy`, `rotate`, `scale` or `flip`",
        ));
    }
    if absolute == 0 && !relative {
        return Err(bad(CMD, "say how: `dx`, `dy`, `rotate`, `scale`, `flip`, or for one layer `frame` or `quad`"));
    }
    let dx = o.get("dx").map(|v| number(CMD, "dx", v, -1e6, 1e6)).transpose()?.unwrap_or(0.0);
    let dy = o.get("dy").map(|v| number(CMD, "dy", v, -1e6, 1e6)).transpose()?.unwrap_or(0.0);
    let rotate = o.get("rotation").map(|v| number(CMD, "rotation", v, -360.0, 360.0)).transpose()?.unwrap_or(0.0);
    let scale = o.get("scale").map(|v| number(CMD, "scale", v, 0.001, 1000.0)).transpose()?.unwrap_or(1.0);
    let flip = o.get("flip").map(|v| word(CMD, "flip", v, &["horizontal", "vertical"])).transpose()?;
    let target = match (o.get("frame"), o.get("quad")) {
        (Some(f), _) => {
            let [x, y, w, h] = frame(CMD, "frame", f)?;
            Some(json!([[x, y], [x + w, y], [x + w, y + h], [x, y + h]]))
        }
        (_, Some(q)) => {
            let corners = q
                .as_array()
                .filter(|c| c.len() == 4)
                .ok_or_else(|| bad(CMD, format!("`quad` is {q}: four corners [[x, y] ×4], clockwise from the top-left")))?;
            for c in corners {
                point(CMD, "quad", c)?;
            }
            Some(q.clone())
        }
        _ => None,
    };
    let doc = &state(s)?.doc;
    if only_moves(p) {
        // Every layer named is one to move, also one its group carries, before any of them moves.
        crate::hidden_target::refuse_hidden(doc, &ids)?;
        if dx == 0.0 && dy == 0.0 {
            return Ok(json!({}));
        }
        ids.iter().try_for_each(|id| crate::layer_multi_cmds::movable(doc, *id))?;
        // One move of them all: a layer linked to another of them moves once.
        return step(s, CMD, |s, step| {
            s.coalesce_request = Some(step.key.clone());
            let moved = crate::layer_multi_cmds::translate_layers(s, &ids, dx as i32, dy as i32);
            s.coalesce_request = None;
            moved.map(|()| json!({}))
        });
    }
    // A layer inside a group of the call moves with the group, unless it is locked where it is.
    let carriers = crate::layer_multi_cmds::top_level(doc, &ids);
    ids.iter().filter(|id| !carriers.contains(id)).try_for_each(|id| crate::layer_multi_cmds::movable(doc, *id))?;
    let ids = carriers;
    step(s, CMD, |s, step| {
        for id in &ids {
            aim(s, &[*id], None)?;
            if let Some(quad) = &target {
                step.run(s, "edit.transform", json!({"layer": id.0, "quad": quad}))?;
                continue;
            }
            let doc = &state(s)?.doc;
            let layer = doc.layer(*id).ok_or(EngineError::NoLayer(*id))?;
            let [x, y, w, h] = frame_of(doc, layer).ok_or_else(|| bad(CMD, format!("\"{}\" has no content to transform", typed(*id))))?;
            let (cx, cy) = (x + w / 2.0, y + h / 2.0);
            let (fx, fy) = match flip {
                Some("horizontal") => (-1.0, 1.0),
                Some(_) => (1.0, -1.0),
                None => (1.0, 1.0),
            };
            let (sin, cos) = rotate.to_radians().sin_cos();
            // (x, y) → T(c + d) · R · S · F · T(−c); the affine [a, b, c, d, e, f] maps
            // (x, y) to (a·x + c·y + e, b·x + d·y + f).
            let (a, b) = (cos * scale * fx, sin * scale * fx);
            let (c, d) = (-sin * scale * fy, cos * scale * fy);
            let e = cx + dx - (a * cx + c * cy);
            let f = cy + dy - (b * cx + d * cy);
            step.run(s, "edit.transform", json!({"layer": id.0, "matrix": [a, b, c, d, e, f]}))?;
        }
        Ok(json!({}))
    })
}

fn move_cmd(s: &mut Session, p: &Value) -> Result<Value> {
    const CMD: &str = "layer.move";
    let o = p.as_object().ok_or_else(|| bad(CMD, "takes an object"))?;
    only(CMD, "`layer.move`", o, &["ids", "before", "parent"])?;
    let ids = the_layers(s, CMD, p, 1)?;
    let place = placement(s, CMD, p)?;
    if let Some((reference, _)) = place
        && ids.contains(&reference)
    {
        return Err(bad(CMD, format!("\"{}\" is both moved and the place it moves to", typed(reference))));
    }
    step(s, CMD, |s, step| {
        move_layers(s, step, &ids, place)?;
        Ok(json!({}))
    })
}

/// Runs the editor's `cmd` on `ids` as the selected layers, answering the layer it made.
fn on_selected(s: &mut Session, cmd: &str, editor: &str, ids: &[LayerId], params: Value) -> Result<Value> {
    let ids = ids.to_vec();
    step(s, cmd, |s, step| {
        let before = all_ids(s)?;
        aim(s, &ids, None)?;
        step.run(s, editor, params)?;
        Ok(match all_ids(s)?.into_iter().find(|id| !before.contains(id)) {
            Some(made) => json!({ "id": typed(made) }),
            None => json!({}),
        })
    })
}

fn merge_cmd(s: &mut Session, p: &Value) -> Result<Value> {
    const CMD: &str = "layer.merge";
    only(CMD, "`layer.merge`", p.as_object().ok_or_else(|| bad(CMD, "takes an object"))?, &["ids"])?;
    let ids = the_layers(s, CMD, p, 2)?;
    let ids2 = ids.clone();
    step(s, CMD, |s, step| {
        aim(s, &ids2, None)?;
        step.run(s, "layer.mergeLayers", json!({}))?;
        let merged = state(s)?.active_layer.ok_or_else(|| EngineError::Other("the merge left no layer".into()))?;
        Ok(json!({ "id": typed(merged) }))
    })
}

fn clear(s: &mut Session, p: &Value) -> Result<Value> {
    const CMD: &str = "layer.clear";
    only(CMD, "`layer.clear`", p.as_object().ok_or_else(|| bad(CMD, "takes an object"))?, &["id", "region"])?;
    let id = the_layer(s, CMD, p)?;
    let selection = region_of(s, CMD, p)?;
    step(s, CMD, |s, step| {
        aim(s, &[id], selection)?;
        step.run(s, "edit.delete", json!({}))?;
        Ok(json!({}))
    })
}

fn duplicate(s: &mut Session, p: &Value) -> Result<Value> {
    const CMD: &str = "edit.duplicate";
    only(CMD, "`edit.duplicate`", p.as_object().ok_or_else(|| bad(CMD, "takes an object"))?, &["ids"])?;
    let ids = the_layers(s, CMD, p, 1)?;
    step(s, CMD, |s, step| {
        let mut copies = Vec::with_capacity(ids.len());
        for id in &ids {
            let before = all_ids(s)?;
            aim(s, &[*id], None)?;
            step.run(s, "layer.duplicate", json!({"layer": id.0}))?;
            copies.push(typed(made(s, CMD, &before)?));
        }
        Ok(json!({ "ids": copies }))
    })
}

fn group(s: &mut Session, p: &Value) -> Result<Value> {
    const CMD: &str = "arrange.group";
    only(CMD, "`arrange.group`", p.as_object().ok_or_else(|| bad(CMD, "takes an object"))?, &["ids"])?;
    let ids = the_layers(s, CMD, p, 1)?;
    on_selected(s, CMD, "layer.groupLayers", &ids, json!({}))
}

fn ungroup(s: &mut Session, p: &Value) -> Result<Value> {
    const CMD: &str = "arrange.ungroup";
    only(CMD, "`arrange.ungroup`", p.as_object().ok_or_else(|| bad(CMD, "takes an object"))?, &["ids"])?;
    let ids = the_layers(s, CMD, p, 1)?;
    for id in &ids {
        if !state(s)?.doc.layer(*id).is_some_and(kition_photo_doc::Layer::is_group) {
            return Err(bad(CMD, format!("\"{}\" is not a group", typed(*id))));
        }
    }
    step(s, CMD, |s, step| {
        for id in &ids {
            aim(s, &[*id], None)?;
            step.run(s, "layer.ungroupLayers", json!({"layer": id.0}))?;
        }
        Ok(json!({}))
    })
}

/// `arrange.align`'s `horizontal` words and the editor's commands for them.
pub const HORIZONTAL: &[(&str, &str)] =
    &[("left", "layer.align.leftEdges"), ("center", "layer.align.horizontalCenters"), ("right", "layer.align.rightEdges")];

/// `arrange.align`'s `vertical` words and the editor's commands for them.
pub const VERTICAL: &[(&str, &str)] =
    &[("top", "layer.align.topEdges"), ("center", "layer.align.verticalCenters"), ("bottom", "layer.align.bottomEdges")];

fn align(s: &mut Session, p: &Value) -> Result<Value> {
    const CMD: &str = "arrange.align";
    only(CMD, "`arrange.align`", p.as_object().ok_or_else(|| bad(CMD, "takes an object"))?, &["ids", "horizontal", "vertical"])?;
    let pick = |key: &str, table: &[(&'static str, &'static str)]| -> Result<Option<&'static str>> {
        let Some(value) = p.get(key) else { return Ok(None) };
        let words: Vec<&str> = table.iter().map(|(w, _)| *w).collect();
        let w = word(CMD, key, value, &words)?;
        Ok(table.iter().find(|(word, _)| *word == w).map(|(_, editor)| *editor))
    };
    let editors: Vec<&str> = [pick("horizontal", HORIZONTAL)?, pick("vertical", VERTICAL)?].into_iter().flatten().collect();
    if editors.is_empty() {
        return Err(bad(CMD, "give `horizontal` (left, center, right), `vertical` (top, center, bottom) or both"));
    }
    let ids = the_layers(s, CMD, p, 2)?;
    step(s, CMD, |s, step| {
        aim(s, &ids, None)?;
        for editor in &editors {
            step.run(s, editor, json!({}))?;
        }
        Ok(json!({}))
    })
}

fn distribute(s: &mut Session, p: &Value) -> Result<Value> {
    const CMD: &str = "arrange.distribute";
    only(CMD, "`arrange.distribute`", p.as_object().ok_or_else(|| bad(CMD, "takes an object"))?, &["ids", "axis"])?;
    let axis = word(CMD, "axis", p.get("axis").unwrap_or(&Value::Null), &["horizontal", "vertical"])?;
    let ids = the_layers(s, CMD, p, 3)?;
    let editor = if axis == "horizontal" { "layer.distribute.horizontally" } else { "layer.distribute.vertically" };
    on_selected(s, CMD, editor, &ids, json!({})).map(|_| json!({}))
}

/// The filters and destructive changes `filter.apply` takes besides [`ADJUSTMENTS`], by kind: the
/// editor's command for each (`filter.<group>.<kind>`, `image.adjustments.<kind>`, `image.<kind>`).
pub fn filter_command(kind: &str) -> Option<&'static str> {
    use std::collections::HashMap;
    static TABLE: std::sync::OnceLock<HashMap<&'static str, &'static str>> = std::sync::OnceLock::new();
    TABLE
        .get_or_init(|| {
            let mut table = HashMap::new();
            for spec in crate::commands::command_specs() {
                let id = spec.id;
                let Some(kind) = id.rsplit('.').next() else { continue };
                let wanted = (id.starts_with("filter.") && !FILTERS_NOT_APPLIED.contains(&id) && !crate::gallery_cmds::uses_colours(id))
                    || (id.starts_with("image.adjustments.") && !ADJUSTMENTS.contains(&kind) && !FILTERS_NOT_APPLIED.contains(&id))
                    || matches!(id, "image.autoTone" | "image.autoContrast" | "image.autoColor");
                if wanted {
                    table.entry(kind).or_insert(id);
                }
            }
            table
        })
        .get(kind)
        .copied()
}

/// Commands of the filter families that `filter.apply` does not take: a repeat of the session's
/// last filter, dialogs over several filters, gestures, reads, those that read a file, another
/// layer or the toolbox colours, and HDR toning, which flattens the whole image.
pub const FILTERS_NOT_APPLIED: &[&str] = &[
    "filter.lastFilter",
    "filter.filterGallery",
    "filter.convertForEditableFilters",
    "filter.liquify",
    "filter.vanishingPoint",
    "filter.distort.displace",
    "filter.render.clouds",
    "filter.render.differenceClouds",
    "filter.render.fibers",
    "image.adjustments.hdrToning",
    "image.adjustments.listColorLookups",
    "image.adjustments.colorLookup",
    "image.adjustments.matchColor",
];

/// Every kind `filter.apply` takes, sorted.
pub fn filter_kinds() -> Vec<&'static str> {
    let mut kinds: Vec<&'static str> = ADJUSTMENTS.to_vec();
    for spec in crate::commands::command_specs() {
        if let Some(kind) = spec.id.rsplit('.').next()
            && filter_command(kind) == Some(spec.id)
        {
            kinds.push(kind);
        }
    }
    kinds.sort_unstable();
    kinds.dedup();
    kinds
}

fn filter_apply(s: &mut Session, p: &Value) -> Result<Value> {
    const CMD: &str = "filter.apply";
    only(CMD, "`filter.apply`", p.as_object().ok_or_else(|| bad(CMD, "takes an object"))?, &["id", "region", "filter"])?;
    let id = the_layer(s, CMD, p)?;
    let value = p
        .get("filter")
        .filter(|f| f.is_object())
        .ok_or_else(|| bad(CMD, "`filter` is {\"kind\", …its settings}, such as {\"kind\": \"gaussianBlur\", \"radius\": 2}"))?;
    let kind = value.get("kind").and_then(Value::as_str).unwrap_or_default();
    let selection = region_of(s, CMD, p)?;
    if ADJUSTMENTS.contains(&kind) {
        let adj = adjustment(CMD, value, state(s)?.doc.mode)?;
        let label = adj.label().to_owned();
        return step(s, CMD, |s, step| {
            aim(s, &[id], selection)?;
            s.coalesce_request = Some(step.key.clone());
            let r = crate::commands::destructive_adjust(s, &label, adj, &json!({"layer": id.0, "coalesce": step.key}));
            s.coalesce_request = None;
            r?;
            Ok(json!({}))
        });
    }
    let editor = filter_command(kind).ok_or_else(|| {
        bad(CMD, format!("`filter.kind` is {:?}: one of the kinds `filter.apply` lists", value.get("kind").unwrap_or(&Value::Null)))
    })?;
    // The settings are the filter command's: a member it does not take (`radus`) or a value in
    // another form (`"radius": "40"`) is refused here, by its path in the call, before anything
    // runs, not left to the filter's default.
    let mut settings = value.as_object().cloned().unwrap_or_default();
    let notation = crate::commands::find(editor).map_or("{}", |spec| spec.params);
    crate::settings::refuse_nested(CMD, "filter", editor, notation, &settings, &["kind"], true)?;
    crate::filters_ext::check_lists(editor, &Value::Object(settings.clone())).map_err(|error| match error {
        EngineError::BadParams { msg, .. } => bad(CMD, msg.replacen('`', "`filter.", 1)),
        other => other,
    })?;
    settings.remove("kind");
    step(s, CMD, |s, step| {
        aim(s, &[id], selection)?;
        let mut params = Value::Object(settings);
        params["layer"] = json!(id.0);
        step.run(s, editor, params)?;
        Ok(json!({}))
    })
}

/// The editor's command for a turn of a multiple of 90 degrees clockwise (`turn` in 0..360; ""
/// for none), or `None` for any other angle.
pub fn quarter_turn(turn: f64) -> Option<&'static str> {
    [(0.0, ""), (90.0, "image.imageRotation.rotate90cw"), (180.0, "image.imageRotation.rotate180"), (270.0, "image.imageRotation.rotate90ccw")]
        .into_iter()
        .find(|(at, _)| (turn - at).abs() < f64::EPSILON)
        .map(|(_, editor)| editor)
}

fn rotate_image(s: &mut Session, p: &Value) -> Result<Value> {
    const CMD: &str = "image.rotate";
    let o = p.as_object().ok_or_else(|| bad(CMD, "takes an object"))?;
    only(CMD, "`image.rotate`", o, &["angle", "flip"])?;
    let angle = o.get("angle").map(|v| number(CMD, "angle", v, -360.0, 360.0)).transpose()?.unwrap_or(0.0);
    let flip = o.get("flip").map(|v| word(CMD, "flip", v, &["horizontal", "vertical"])).transpose()?;
    if angle == 0.0 && flip.is_none() {
        return Err(bad(CMD, "say how: `angle` (degrees, clockwise) or `flip` (\"horizontal\" or \"vertical\")"));
    }
    step(s, CMD, |s, step| {
        let turn = angle.rem_euclid(360.0);
        if let Some(editor) = quarter_turn(turn) {
            if !editor.is_empty() {
                step.run(s, editor, json!({}))?;
            }
        } else {
            step.run(s, "image.rotation.arbitrary", json!({"angle": angle, "direction": "clockwise"}))?;
        }
        match flip {
            Some("horizontal") => {
                step.run(s, "image.imageRotation.flipCanvasHorizontal", json!({}))?;
            }
            Some(_) => {
                step.run(s, "image.imageRotation.flipCanvasVertical", json!({}))?;
            }
            None => {}
        }
        Ok(json!({}))
    })
}

macro_rules! agent {
    ($id:literal, $label:literal, $params:literal, $run:expr) => {
        CommandSpec { id: $id, label: $label, menu: &[], shortcut: None, params: $params, enabled: open, run: $run, journal: true }
    };
}

pub(crate) fn specs() -> Vec<CommandSpec> {
    vec![
        agent!(
            "layer.add",
            "Add Layer",
            r##"{"kind":"pixel|group|text|shape|fill|adjustment","before":id? (directly above this sibling),"parent":id? (a group: at its top),"name":str?,"hidden":bool?,"opacity":0..1?,"fillOpacity":0..1?,"blend":"normal|multiply|…"?,"clipped":bool?,"path":str? (pixel: a workspace image file),"text":str? (text),"point":[x,y]? (text),"frame":{"x":px,"y":px,"width":px,"height":px}? (text box, shape),"fontFamily":str?,"fontSize":pt?,"weight":100..900?,"italic":bool?,"color":object?,"tracking":-1000..10000?,"leading":pt?,"align":"left|center|right|justify"?,"shape":"rectangle|roundedRectangle|ellipse|polygon|star|line"?,"from":[x,y]?,"to":[x,y]?,"radius":px?,"sides":3..100?,"starRatio":0..1?,"fill":json?,"stroke":json?,"adjustment":json?} → {id}"##,
            add
        ),
        agent!(
            "layer.set",
            "Set Layers",
            r##"{"ids":[id],"name":str?,"hidden":bool?,"opacity":0..1?,"fillOpacity":0..1?,"blend":"normal|multiply|…"?,"clipped":bool?,"locks":json?,"adjustment":json?,"fill":json?}"##,
            set
        ),
        agent!("layer.setStyle", "Set Layer Style", r##"{"id":id,"effects":[json]}"##, set_style),
        agent!("layer.setMask", "Set Layer Mask", r##"{"id":id,"mask":json}"##, set_mask),
        agent!(
            "layer.transform",
            "Transform Layers",
            r##"{"ids":[id],"dx":px?,"dy":px?,"rotation":deg?,"scale":ratio?,"flip":"horizontal|vertical"?,"frame":{"x":px,"y":px,"width":px,"height":px}?,"quad":[[x,y]×4]?}"##,
            transform
        ),
        agent!("layer.move", "Move Layers", r##"{"ids":[id],"before":id?,"parent":id?}"##, move_cmd),
        agent!("layer.merge", "Merge Layers", r##"{"ids":[id]} → {id}"##, merge_cmd),
        agent!("layer.clear", "Clear Pixels", r##"{"id":id,"region":json?}"##, clear),
        agent!("edit.duplicate", "Duplicate Layers", r##"{"ids":[id]} → {ids}"##, duplicate),
        agent!("arrange.group", "Group Layers", r##"{"ids":[id]} → {id}"##, group),
        agent!("arrange.ungroup", "Ungroup Layers", r##"{"ids":[id]}"##, ungroup),
        agent!(
            "arrange.align",
            "Align Layers",
            r##"{"ids":[id],"horizontal":"left|center|right"?,"vertical":"top|center|bottom"? (one or both)}"##,
            align
        ),
        agent!("arrange.distribute", "Distribute Layers", r##"{"ids":[id],"axis":"horizontal|vertical"}"##, distribute),
        agent!("filter.apply", "Apply Filter", r##"{"id":id,"region":json?,"filter":json}"##, filter_apply),
        agent!("image.rotate", "Rotate Image", r##"{"angle":deg?,"flip":"horizontal|vertical"?}"##, rotate_image),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn session() -> Session {
        let mut s = Session::new();
        s.execute("file.new", json!({"width": 64, "height": 48, "background": "white"})).unwrap();
        s
    }

    fn top(s: &Session) -> Vec<String> {
        s.active().unwrap().doc.layers.iter().rev().map(|l| typed(l.id)).collect()
    }

    #[test]
    fn a_layer_is_added_with_its_look_in_its_place_as_one_step() {
        let mut s = session();
        let bottom = top(&s)[0].clone();
        let a = s.execute("layer.add", json!({"kind": "raster", "name": "A", "opacity": 0.5, "blend": "multiply"})).unwrap();
        let a = a["id"].as_str().unwrap().to_owned();
        assert_eq!(top(&s), [a.clone(), bottom.clone()]);
        let b = s.execute("layer.add", json!({"kind": "group", "before": bottom})).unwrap();
        let b = b["id"].as_str().unwrap().to_owned();
        assert_eq!(top(&s), [a.clone(), b.clone(), bottom.clone()]);
        let l = s.active().unwrap().doc.layer(parse(&json!(a)).unwrap()).unwrap().clone();
        assert_eq!((l.name.as_str(), l.opacity), ("A", 0.5));
        // One step each: undo takes the group back whole.
        s.execute("edit.undo", json!({})).unwrap();
        assert_eq!(top(&s), [a, bottom]);
    }

    /// `arrange.align` takes `horizontal` (left, center, right) and `vertical` (top, center,
    /// bottom), one or both, in one step; the single `edge` of six words is refused.
    #[test]
    fn layers_are_aligned_across_and_down_in_one_step() {
        let mut s = session();
        let mut block = |x: i32, y: i32, size: u32| {
            let made = s.execute("layer.add", json!({"kind": "raster"})).unwrap();
            let id = parse(&made["id"]).unwrap();
            let doc = std::sync::Arc::make_mut(&mut s.active_mut().unwrap().doc);
            let surface = doc.layer_mut(id).unwrap().surface_mut().unwrap();
            surface.fill_rect(kition_photo_geom::Rect::new(x, y, x + size as i32, y + size as i32), &[1.0, 0.0, 0.0, 1.0]);
            id
        };
        let (a, b) = (block(4, 6, 10), block(30, 20, 6));
        let bounds = |s: &Session, id: LayerId| s.active().unwrap().doc.layer(id).unwrap().surface().unwrap().content_bounds();
        let ids = json!([typed(a), typed(b)]);
        for bad in [
            json!({"ids": ids, "edge": "left"}),
            json!({"ids": ids, "horizontal": "top"}),
            json!({"ids": ids, "vertical": "middle"}),
            json!({"ids": ids}),
        ] {
            assert!(s.execute("arrange.align", bad.clone()).is_err(), "{bad}");
        }
        let steps = s.active().unwrap().history.entries().len();
        s.execute("arrange.align", json!({"ids": ids, "horizontal": "right", "vertical": "bottom"})).unwrap();
        assert_eq!(s.active().unwrap().history.entries().len(), steps + 1, "one step");
        let (ba, bb) = (bounds(&s, a), bounds(&s, b));
        assert_eq!((ba.x1, ba.y1), (bb.x1, bb.y1), "{ba:?} {bb:?}");
        s.execute("arrange.align", json!({"ids": ids, "vertical": "center"})).unwrap();
        let (ba, bb) = (bounds(&s, a), bounds(&s, b));
        assert_eq!(ba.y0 + ba.y1, bb.y0 + bb.y1, "{ba:?} {bb:?}");
        assert_eq!(ba.x1, bb.x1, "the horizontal line-up is kept");
    }

    #[test]
    fn the_editor_state_is_left_as_it_was() {
        let mut s = session();
        let before = s.active().unwrap().active_layer;
        s.execute("layer.add", json!({"kind": "raster"})).unwrap();
        assert_eq!(s.active().unwrap().active_layer, before);
    }

    #[test]
    fn out_of_range_and_other_spellings_are_refused() {
        let mut s = session();
        let id = top(&s)[0].clone();
        for bad in [
            json!({"ids": [id], "opacity": 80}),
            json!({"ids": [id], "opacity": "50%"}),
            json!({"ids": [3], "hidden": true}),
            json!({"ids": ["#1"], "hidden": true}),
            json!({"ids": [id], "blend": "Multiply"}),
        ] {
            assert!(s.execute("layer.set", bad.clone()).is_err(), "{bad}");
        }
        let revision = s.active().unwrap().revision;
        assert!(s.execute("layer.add", json!({"kind": "adjustment", "adjustment": {"kind": "levels", "master": {"inBlack": 10}}})).is_err());
        assert_eq!(s.active().unwrap().revision, revision, "a refused call changes nothing");
    }

    #[test]
    fn an_adjustment_reads_and_writes_in_one_form() {
        let mut s = session();
        let made = s
            .execute("layer.add", json!({"kind": "adjustment", "adjustment": {"kind": "levels", "master": {"inBlack": 0.1, "gamma": 1.2}}}))
            .unwrap();
        let id = parse(&made["id"]).unwrap();
        let LayerContent::Adjustment(adj) = &s.active().unwrap().doc.layer(id).unwrap().content else { panic!("not an adjustment") };
        let read = stored::to_value(adj).unwrap();
        assert_eq!(read["master"]["gamma"], json!(1.2_f32));
        s.execute("layer.set", json!({"ids": [typed(id)], "adjustment": read.clone()})).unwrap();
        let LayerContent::Adjustment(again) = &s.active().unwrap().doc.layer(id).unwrap().content else { panic!("not an adjustment") };
        assert_eq!(stored::to_value(again).unwrap(), read);
    }

    /// Every number written is read back at the same path (to f32 precision), every other leaf equal.
    fn same_leaves(written: &Value, read: &Value) -> bool {
        match (written, read) {
            (Value::Object(w), Value::Object(r)) => w.iter().all(|(k, v)| r.get(k).is_some_and(|rv| same_leaves(v, rv))),
            (Value::Array(w), Value::Array(r)) => w.len() == r.len() && w.iter().zip(r).all(|(a, b)| same_leaves(a, b)),
            (Value::Number(w), Value::Number(r)) => (w.as_f64().unwrap_or(f64::NAN) - r.as_f64().unwrap_or(f64::NAN)).abs() < 1e-6,
            (w, r) => w == r,
        }
    }

    #[test]
    fn channels_ranges_and_axes_are_named_members_read_and_written_the_same() {
        let mut s = session();
        let cases = [
            json!({"kind": "levels", "perChannel": {"green": {"gamma": 1.5}}}),
            json!({"kind": "curves", "perChannel": {"blue": [{"input": 0, "output": 0.2}, {"input": 1, "output": 1}]}}),
            json!({"kind": "colorBalance", "midtones": {"cyanRed": 20}}),
            json!({"kind": "blackWhite", "weights": {"greens": 0.5}}),
            json!({"kind": "hueSaturation", "ranges": {"blues": {"hue": 30}}}),
            json!({"kind": "channelMixer", "matrix": {"red": {"green": 0.5}}}),
            json!({"kind": "selectiveColor", "adjustments": {"neutrals": {"black": 10}}}),
        ];
        for written in cases {
            let made = s.execute("layer.add", json!({"kind": "adjustment", "adjustment": written.clone()})).unwrap();
            let id = parse(&made["id"]).unwrap();
            let LayerContent::Adjustment(adj) = &s.active().unwrap().doc.layer(id).unwrap().content else { panic!("not an adjustment") };
            let stored_form = stored::to_value(adj).unwrap();
            let read = stored_form.clone();
            // Each member written reads back under the same name with the same value.
            let mut found = Vec::new();
            unknown(&written, &read, "", &mut found);
            assert!(found.is_empty(), "{written} read as {read}: {found:?}");
            assert!(same_leaves(&written, &read), "{written} read as {read}");
            // A list in the named members' place is not a second way to write it.
            let mut listed = stored_form.clone();
            for member in named_members(written["kind"].as_str().unwrap()) {
                if let Some(Value::Object(records)) = listed.get(*member).cloned() {
                    listed[*member] = Value::Array(records.into_iter().map(|(_, record)| record).collect());
                }
            }
            let refused = s.execute("layer.set", json!({"ids": [typed(id)], "adjustment": listed})).unwrap_err();
            assert!(refused.to_string().contains("named members"), "{refused}");
        }
    }

    #[test]
    fn a_filter_applies_inside_a_region_only() {
        let mut s = session();
        let layer = s.execute("layer.add", json!({"kind": "fill", "fill": {"color": {"rgb": "#ff0000"}}})).unwrap();
        let px = s.execute("layer.add", json!({"kind": "raster"})).unwrap();
        let _ = layer;
        let id = px["id"].as_str().unwrap();
        s.execute("edit.fill", json!({"layer": parse(&json!(id)).unwrap().0, "contents": "black"})).unwrap();
        s.execute("filter.apply", json!({"id": id, "region": {"frame": {"x": 0, "y": 0, "width": 10, "height": 10}}, "filter": {"kind": "invert"}}))
            .unwrap();
        assert!(s.execute("filter.apply", json!({"id": id, "filter": {"kind": "gaussianBlur", "radius": 2}})).is_ok());
        assert!(s.execute("filter.apply", json!({"id": id, "filter": {"kind": "nope"}})).is_err());
    }

    /// A region outside the image, or of a layer that draws nothing, is not "no region": every
    /// command that takes one refuses it instead of changing the whole layer.
    #[test]
    fn a_region_without_a_pixel_of_the_image_is_refused() {
        let mut s = session();
        let px = s.execute("layer.add", json!({"kind": "raster"})).unwrap()["id"].as_str().unwrap().to_owned();
        let empty = s.execute("layer.add", json!({"kind": "raster"})).unwrap()["id"].as_str().unwrap().to_owned();
        s.execute("edit.fill", json!({"layer": parse(&json!(px)).unwrap().0, "contents": "black"})).unwrap();
        let (width, height) = (s.active().unwrap().doc.size.width, s.active().unwrap().doc.size.height);
        let outside = json!({"x": width + 20, "y": 0, "width": 10, "height": 10});
        let before = s.active().unwrap().doc.clone();
        for region in [
            json!({"frame": outside}),
            json!({"ellipse": outside}),
            json!({"polygon": [[-30, -30], [-10, -30], [-10, -10]]}),
            json!({"layer": empty}),
            json!({"frame": {"x": 0, "y": 0, "width": width, "height": height}, "invert": true}),
        ] {
            for (command, params) in [
                ("layer.clear", json!({"id": px, "region": region})),
                ("filter.apply", json!({"id": px, "region": region, "filter": {"kind": "invert"}})),
                ("filter.apply", json!({"id": px, "region": region, "filter": {"kind": "gaussianBlur", "radius": 2}})),
                ("layer.setMask", json!({"id": px, "mask": {"region": region}})),
            ] {
                let error = s.execute(command, params).expect_err(&format!("{command} {region}")).to_string();
                assert!(error.contains("region"), "{command} {region}: {error}");
                assert!(Arc::ptr_eq(&s.active().unwrap().doc, &before), "{command} {region} changed the image");
            }
        }
        s.execute("layer.clear", json!({"id": px, "region": {"frame": {"x": -5, "y": 0, "width": 10, "height": 10}}})).unwrap();
    }

    /// A filter's setting misspelt or in another form is refused by its path in the call, before
    /// anything changes, not run with the filter's default (a blur of radius 1).
    #[test]
    fn a_filter_setting_it_cannot_read_is_refused_by_its_path() {
        let mut s = session();
        let px = s.execute("layer.add", json!({"kind": "raster"})).unwrap();
        let id = px["id"].as_str().unwrap().to_owned();
        s.execute("edit.fill", json!({"layer": parse(&json!(id)).unwrap().0, "contents": "black"})).unwrap();
        let revision = s.active().unwrap().revision;
        for (filter, named) in [
            (json!({"kind": "gaussianBlur", "radius": "40"}), "`filter.radius`"),
            (json!({"kind": "gaussianBlur", "radus": 40}), "`filter.radus`"),
            (json!({"kind": "gaussianBlur", "layer": 1}), "`filter.layer`"),
            (json!({"kind": "fieldBlur", "pins": [[0.5, 0.5, 60]]}), "`filter.pins.0`"),
            (json!({"kind": "fieldBlur", "pins": [{"cx": 0.5}]}), "`filter.pins.0.cx`"),
        ] {
            let error = s.execute("filter.apply", json!({"id": id, "filter": filter})).expect_err(&filter.to_string()).to_string();
            assert!(error.contains(named), "{filter}: {error}");
            assert_eq!(s.active().unwrap().revision, revision, "{filter} changed nothing");
        }
        s.execute("filter.apply", json!({"id": id, "filter": {"kind": "fieldBlur", "pins": [{"x": 0.5, "y": 0.5, "blur": 4}]}})).unwrap();
    }
}
