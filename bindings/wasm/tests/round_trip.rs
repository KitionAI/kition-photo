//! Command-level round trips: a new document is edited only with engine commands, each edit is
//! checked, then the document is saved as PSD, reopened, and compared whole: the inspected
//! document, every type layer's text and style (`text.info`), and the composite's pixels. A second
//! save of the reopened file must reopen the same again.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing, clippy::panic)]

use kition_kit::KitDocument;
use kition_photo_kit::PhotoDocument;
use serde_json::{Value, json};

const W: u32 = 64;
const H: u32 = 48;

fn new_doc() -> PhotoDocument {
    PhotoDocument::create("art.psd", W, H).unwrap()
}

fn run(doc: &mut PhotoDocument, command: &str, params: Value) -> Value {
    doc.execute(command, params).unwrap_or_else(|error| panic!("{command}: {error}"))
}

fn inspect(doc: &PhotoDocument) -> Value {
    doc.inspect().unwrap()
}

fn active(doc: &PhotoDocument) -> i64 {
    inspect(doc)["activeLayer"].as_i64().unwrap()
}

fn layer<'a>(state: &'a Value, name: &str) -> &'a Value {
    state["layers"].as_array().unwrap().iter().find(|layer| layer["name"] == name).unwrap_or_else(|| panic!("no layer {name}: {state}"))
}

fn composite(doc: &PhotoDocument) -> Vec<u8> {
    doc.render(0.0, 0.0, 1.0, W, H).unwrap()
}

/// What a saved file keeps: the undo history, the revision counter and the session's selection
/// state belong to the open session, not the file.
fn lasting(doc: &mut PhotoDocument) -> Value {
    let mut state = inspect(doc);
    let object = state.as_object_mut().unwrap();
    for key in ["history", "historyIndex", "historyRedo", "canUndo", "canRedo", "revision"] {
        object.remove(key);
    }
    let types: Vec<Value> = object["layers"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|layer| layer["kind"] == "text")
        .map(|layer| run(doc, "text.info", json!({ "layer": layer["id"] })))
        .collect();
    let mut types = Value::Array(types);
    engine_data_precision(&mut types);
    object.insert("typeLayers".into(), types);
    // A PSD placed layer is read back `linked` to the uuid of the file the PSD carries for it,
    // embedded or not (see `smartSource` in the engine's inspect.rs); the contents are compared
    // by `smart_objects_and_fill_layers_survive_save_and_reopen` instead.
    for layer in object["layers"].as_array_mut().into_iter().flatten() {
        layer.as_object_mut().map(|layer| layer.remove("smartSource"));
    }
    // Layer ids number a session's layers; a reopened file numbers them afresh. Each id is
    // replaced by its layer's position in the panel.
    let ids: Vec<i64> = object["layers"].as_array().unwrap().iter().map(|layer| layer["id"].as_i64().unwrap()).collect();
    let position = |id: &Value| id.as_i64().and_then(|id| ids.iter().position(|known| *known == id)).map_or(Value::Null, |at| json!(at));
    renumber(&mut state, &position);
    state
}

/// Type layers are stored in the PSD's EngineData, which writes numbers with five decimals, and
/// whose font set names every run's font by its PostScript name: a run that named none gets the
/// one its family and weight give (both still compared).
fn engine_data_precision(value: &mut Value) {
    match value {
        Value::Object(object) => {
            object.remove("postscriptName");
            object.values_mut().for_each(engine_data_precision);
        }
        Value::Array(items) => items.iter_mut().for_each(engine_data_precision),
        Value::Number(number) if number.is_f64() => *value = json!((number.as_f64().unwrap() * 1e5).round() / 1e5),
        _ => {}
    }
}

fn renumber(value: &mut Value, position: &dyn Fn(&Value) -> Value) {
    match value {
        Value::Object(object) => {
            for (key, field) in object.iter_mut() {
                match key.as_str() {
                    "id" | "activeLayer" | "layer" | "parent" => *field = position(field),
                    // PSD stores a layer's opacity and fill in one byte each (0 to 255).
                    "opacity" | "fill" if field.is_f64() => *field = json!((field.as_f64().unwrap() * 255.0).round() as i64),
                    "selectedLayers" | "layerIds" | "children" => {
                        for id in field.as_array_mut().into_iter().flatten() {
                            *id = position(id);
                        }
                    }
                    _ => renumber(field, position),
                }
            }
        }
        Value::Array(items) => items.iter_mut().for_each(|item| renumber(item, position)),
        _ => {}
    }
}

fn differences(path: &str, a: &Value, b: &Value, out: &mut Vec<String>) {
    match (a, b) {
        (Value::Object(x), Value::Object(y)) => {
            for key in x.keys().chain(y.keys().filter(|key| !x.contains_key(*key))) {
                differences(&format!("{path}/{key}"), x.get(key).unwrap_or(&Value::Null), y.get(key).unwrap_or(&Value::Null), out);
            }
        }
        (Value::Array(x), Value::Array(y)) if x.len() == y.len() => {
            for (at, (x, y)) in x.iter().zip(y).enumerate() {
                differences(&format!("{path}/{at}"), x, y, out);
            }
        }
        _ if a != b => out.push(format!("{path}: {a} != {b}")),
        _ => {}
    }
}

fn reopen(doc: &PhotoDocument) -> PhotoDocument {
    let bytes = doc.save(Some("art.psd")).unwrap();
    PhotoDocument::open("art.psd", &bytes).unwrap()
}

fn assert_round_trip(doc: &mut PhotoDocument) {
    let mut reopened = reopen(doc);
    let (before, after) = (lasting(doc), lasting(&mut reopened));
    let mut changed = Vec::new();
    differences("", &before, &after, &mut changed);
    assert!(changed.is_empty(), "the document after saving and reopening:\n{}", changed.join("\n"));
    assert!(composite(&reopened) == composite(doc), "the composite after saving and reopening");
    let mut again = reopen(&reopened);
    assert_eq!(lasting(&mut again), before, "a second save of the reopened file");
}

#[test]
fn layers_survive_save_and_reopen() {
    let mut doc = new_doc();
    run(&mut doc, "layer.new.layer", json!({ "name": "Ink" }));
    let ink = active(&doc);
    run(&mut doc, "paint.stroke", json!({ "points": [[4, 4, 1], [40, 30, 1]], "size": 6, "color": {"rgb": "#ff0000"} }));
    run(&mut doc, "layer.setProps", json!({ "layer": ink, "opacity": 0.6, "blend": "multiply", "name": "Ink line" }));
    run(&mut doc, "layer.setLabelColor", json!({ "layer": ink, "color": "red" }));
    run(&mut doc, "layer.duplicate", json!({ "layer": ink }));
    let copy = active(&doc);
    run(&mut doc, "layer.setProps", json!({ "layer": copy, "hidden": true, "name": "Hidden copy", "fillOpacity": 0.5 }));
    run(&mut doc, "layer.new.group", json!({ "name": "Group" }));
    let state = inspect(&doc);
    assert_eq!(layer(&state, "Ink line")["blend"], "multiply");
    assert_eq!(layer(&state, "Ink line")["labelColor"], "red");
    assert_eq!(layer(&state, "Hidden copy")["hidden"], true);
    assert!(state["layers"].as_array().unwrap().iter().any(|layer| layer["name"] == "Group"));
    assert_round_trip(&mut doc);
}

fn painted(doc: &mut PhotoDocument, name: &str, color: &str) -> i64 {
    run(doc, "layer.new.layer", json!({ "name": name }));
    let id = active(doc);
    run(doc, "paint.stroke", json!({ "points": [[6, 6, 1], [58, 40, 1]], "size": 10, "color": {"rgb": color} }));
    id
}

#[test]
fn adjustment_layers_survive_save_and_reopen() {
    let mut doc = new_doc();
    painted(&mut doc, "Paint", "#3366cc");
    let before = composite(&doc);
    run(&mut doc, "layer.newAdjustmentLayer.levels", json!({ "gamma": 1.6, "inBlack": 20, "outWhite": 230 }));
    run(&mut doc, "layer.newAdjustmentLayer.hueSaturation", json!({ "hue": 40, "saturation": 0.25 }));
    let state = inspect(&doc);
    assert_eq!(state["layers"].as_array().unwrap().iter().filter(|layer| layer["kind"] == "adjustment").count(), 2, "{state}");
    assert!(composite(&doc) != before, "the adjustments change the picture");
    assert_round_trip(&mut doc);
}

#[test]
fn masks_and_clipping_survive_save_and_reopen() {
    let mut doc = new_doc();
    let base = painted(&mut doc, "Base", "#22aa44");
    run(&mut doc, "select.rect", json!({ "x": 10, "y": 8, "width": 30, "height": 20 }));
    run(&mut doc, "layer.layerMask.revealSelection", json!({ "layer": base }));
    run(&mut doc, "edit.deselectAll", json!({}));
    let clipped = painted(&mut doc, "Clipped", "#ffcc00");
    run(&mut doc, "layer.addClippingMask", json!({ "layer": clipped }));
    let state = inspect(&doc);
    assert_eq!(layer(&state, "Base")["hasMask"], true);
    assert_eq!(layer(&state, "Clipped")["clipped"], true);
    assert_round_trip(&mut doc);
}

#[test]
fn type_layers_survive_save_and_reopen() {
    let mut doc = new_doc();
    run(&mut doc, "text.add", json!({ "text": "Kition 中文 ✓", "x": 4, "y": 30, "fontSize": 14, "color": {"rgb": "#aa2200"}, "name": "Title" }));
    let title = active(&doc);
    let info = run(&mut doc, "text.info", json!({ "layer": title }));
    assert!(info.to_string().contains("Kition 中文 ✓"), "{info}");
    assert_eq!(layer(&inspect(&doc), "Title")["kind"], "text");
    assert_round_trip(&mut doc);
}

#[test]
fn layer_styles_survive_save_and_reopen() {
    let mut doc = new_doc();
    let shape = painted(&mut doc, "Shape", "#8844ff");
    let before = composite(&doc);
    run(&mut doc, "layer.layerStyle.dropShadow", json!({ "layer": shape, "distance": 4, "size": 3, "color": {"rgb": "#000000"}, "opacity": 0.6 }));
    run(&mut doc, "layer.layerStyle.stroke", json!({ "layer": shape, "width": 2, "color": {"rgb": "#ffffff"}, "position": "outside" }));
    assert!(composite(&doc) != before, "the styles change the picture");
    assert_round_trip(&mut doc);
}

#[test]
fn smart_objects_and_fill_layers_survive_save_and_reopen() {
    let mut doc = new_doc();
    let art = painted(&mut doc, "Art", "#cc0066");
    run(&mut doc, "layer.objectLayers.convertToObjectLayer", json!({ "layer": art }));
    run(&mut doc, "layer.newFillLayer.solidColor", json!({ "color": {"rgb": "#204060"} }));
    let fill = active(&doc);
    run(&mut doc, "layer.setProps", json!({ "layer": fill, "opacity": 0.4 }));
    let state = inspect(&doc);
    assert_eq!(layer(&state, "Art")["kind"], "smart", "{state}");
    assert_round_trip(&mut doc);
    // The object layer's contents survive: converted back to layers, the reopened file gives the
    // same layers and picture as the document it was saved from.
    let mut reopened = reopen(&doc);
    let id = |doc: &PhotoDocument| layer(&inspect(doc), "Art")["id"].clone();
    let (original, saved) = (id(&doc), id(&reopened));
    run(&mut doc, "layer.objectLayers.convertToLayers", json!({ "layer": original }));
    run(&mut reopened, "layer.objectLayers.convertToLayers", json!({ "layer": saved }));
    let mut changed = Vec::new();
    differences("", &lasting(&mut doc), &lasting(&mut reopened), &mut changed);
    assert!(changed.is_empty(), "the object layer's contents:\n{}", changed.join("\n"));
    assert!(composite(&reopened) == composite(&doc), "the converted contents' picture");
}

/// A layer of its own in square `cell` (16 px, four to a row) of the canvas, so that no later
/// layer covers it: a soft, wide stroke crossed by a hard, narrow one in another colour, which
/// gives a filter smooth ramps, sharp edges and two colours to change.
fn painted_cell(doc: &mut PhotoDocument, name: &str, cell: usize) {
    let (x, y) = (cell % 4 * 16, cell / 4 * 16);
    run(doc, "layer.new.layer", json!({ "name": name }));
    run(doc, "paint.stroke", json!({ "points": [[x + 3, y + 4, 1], [x + 13, y + 12, 1]], "size": 7, "hardness": 0, "color": {"rgb": "#3366cc"} }));
    run(doc, "paint.stroke", json!({ "points": [[x + 12, y + 3, 1], [x + 4, y + 13, 1]], "size": 3, "hardness": 1, "color": {"rgb": "#ffcc00"} }));
}

/// Runs each filter command on a newly painted layer, the active one, and checks that the picture
/// changed; then the whole document must survive saving as PSD and reopening.
fn filtered_layers_round_trip(filters: &[(&str, Value)]) {
    let mut doc = new_doc();
    for (cell, (command, params)) in filters.iter().enumerate() {
        painted_cell(&mut doc, command, cell);
        let before = composite(&doc);
        run(&mut doc, command, params.clone());
        assert!(composite(&doc) != before, "{command} changes the picture");
    }
    assert_round_trip(&mut doc);
}

/// The commands of the Filter › Blur menu, with their parameters. Average comes first: it fills
/// its whole layer with one colour, and its layer is the lowest, under every other one.
fn blur_filters() -> Vec<(&'static str, Value)> {
    vec![
        ("filter.blur.average", json!({})),
        ("filter.blur.gaussianBlur", json!({ "radius": 2 })),
        ("filter.blur.blur", json!({})),
        ("filter.blur.blurMore", json!({})),
        ("filter.blur.boxBlur", json!({ "radius": 2 })),
        ("filter.blur.motionBlur", json!({ "angle": 30, "distance": 6 })),
        ("filter.blur.radialBlur", json!({ "amount": 20, "method": "spin", "quality": "good", "centerX": 0.5, "centerY": 0.5 })),
        ("filter.blur.surfaceBlur", json!({ "radius": 3, "threshold": 40 })),
        ("filter.blur.smartBlur", json!({ "radius": 3, "threshold": 50, "quality": "high", "mode": "normal" })),
        ("filter.blur.lensBlur", json!({ "radius": 4, "shape": "hexagon" })),
        ("filter.blur.shapeBlur", json!({ "radius": 5, "shape": "circle" })),
    ]
}

/// The commands of the Filter › Blur Gallery menu, with their parameters. Each one's centre is
/// set so that its layer's square (in this order: the first four along the top row, then the
/// left of the middle row) lies where it blurs.
fn blur_gallery_filters() -> Vec<(&'static str, Value)> {
    vec![
        ("filter.blurGallery.tiltShift", json!({ "blur": 8, "centerX": 0.5, "centerY": 0.9, "angle": 0, "focus": 0.1, "transition": 0.15 })),
        ("filter.blurGallery.irisBlur", json!({ "blur": 8, "centerX": 0.875, "centerY": 0.8, "radiusX": 0.1, "radiusY": 0.1, "feather": 0.5 })),
        ("filter.blurGallery.fieldBlur", json!({ "blur": 4, "centerX": 0.5, "centerY": 0.5 })),
        ("filter.blurGallery.spinBlur", json!({ "blurAngle": 40, "centerX": 0.875, "centerY": 0.17, "radiusX": 0.15, "radiusY": 0.2 })),
        ("filter.blurGallery.pathBlur", json!({ "speed": 10, "taper": 0, "startX": 0.02, "startY": 0.5, "endX": 0.23, "endY": 0.5 })),
    ]
}

/// The commands of the Filter › Sharpen menu, with their parameters.
fn sharpen_filters() -> Vec<(&'static str, Value)> {
    vec![
        ("filter.sharpen.sharpen", json!({})),
        ("filter.sharpen.sharpenMore", json!({})),
        ("filter.sharpen.sharpenEdges", json!({})),
        ("filter.sharpen.unsharpMask", json!({ "amount": 1.5, "radius": 2, "threshold": 0 })),
        ("filter.sharpen.smartSharpen", json!({ "amount": 1.5, "radius": 2, "reduceNoise": 0.1 })),
    ]
}

/// The commands of the Filter › Noise menu, with their parameters.
fn noise_filters() -> Vec<(&'static str, Value)> {
    vec![
        ("filter.noise.despeckle", json!({})),
        ("filter.noise.addNoise", json!({ "amount": 0.25, "distribution": "gaussian", "monochromatic": false, "seed": 7 })),
        ("filter.noise.median", json!({ "radius": 2 })),
        ("filter.noise.dustAndScratches", json!({ "radius": 2, "threshold": 0 })),
        ("filter.noise.reduceNoise", json!({ "strength": 8, "preserveDetails": 30, "reduceColorNoise": 60, "sharpenDetails": 25 })),
    ]
}

#[test]
fn blur_filters_survive_save_and_reopen() {
    filtered_layers_round_trip(&blur_filters());
}

#[test]
fn blur_gallery_filters_survive_save_and_reopen() {
    filtered_layers_round_trip(&blur_gallery_filters());
}

#[test]
fn sharpen_filters_survive_save_and_reopen() {
    filtered_layers_round_trip(&sharpen_filters());
}

#[test]
fn noise_filters_survive_save_and_reopen() {
    filtered_layers_round_trip(&noise_filters());
}
