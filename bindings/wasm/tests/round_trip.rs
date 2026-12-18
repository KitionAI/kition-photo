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

// Filters, each on a layer of its own in a cell of the canvas, so that no later layer covers it.

/// The canvas as a 4 × 4 grid of cells, 16 × 12 px each.
const CELL_W: i64 = W as i64 / 4;
const CELL_H: i64 = H as i64 / 4;

/// The top-left corner of `cell`, numbered row by row from the top left.
fn cell_at(cell: usize) -> (i64, i64) {
    ((cell % 4) as i64 * CELL_W, (cell / 4) as i64 * CELL_H)
}

/// The centre of `cell` as a share of the canvas's width and height.
fn cell_centre(cell: usize) -> (f64, f64) {
    let (x, y) = cell_at(cell);
    ((x + CELL_W / 2) as f64 / f64::from(W), (y + CELL_H / 2) as f64 / f64::from(H))
}

/// A new layer, the active one, painted in `cell` only: a soft, wide stroke crossed by a hard,
/// narrow one in another colour, which gives a filter smooth ramps, sharp edges and two colours
/// to change. The yellow is saturated past the broadcast limits NTSC Colors keeps colours inside.
fn paint_cell(doc: &mut PhotoDocument, name: &str, cell: usize) -> i64 {
    let (x, y) = cell_at(cell);
    run(doc, "layer.new.layer", json!({ "name": name }));
    run(doc, "paint.stroke", json!({ "points": [[x + 3, y + 3, 1], [x + 13, y + 9, 1]], "size": 6, "hardness": 0, "color": {"rgb": "#3366cc"} }));
    run(doc, "paint.stroke", json!({ "points": [[x + 12, y + 2, 1], [x + 4, y + 10, 1]], "size": 3, "hardness": 1, "color": {"rgb": "#ffff00"} }));
    active(doc)
}

/// Selects the whole of `cell`.
fn select_cell(doc: &mut PhotoDocument, cell: usize) {
    let (x, y) = cell_at(cell);
    run(doc, "select.rect", json!({ "x": x, "y": y, "width": CELL_W, "height": CELL_H }));
}

/// Runs each filter command, with its parameters, on a layer painted in a cell of its own (the
/// commands in order take the cells in order), inside a selection of that cell, and checks that
/// the picture changed; then the whole document must survive saving as PSD and reopening.
fn cell_filters_round_trip(filters: &[(&str, Value)]) {
    assert!(filters.len() <= 16, "one cell per filter");
    let mut doc = new_doc();
    for (cell, (command, params)) in filters.iter().enumerate() {
        paint_cell(&mut doc, command, cell);
        select_cell(&mut doc, cell);
        let before = composite(&doc);
        run(&mut doc, command, params.clone());
        run(&mut doc, "edit.deselectAll", json!({}));
        assert!(composite(&doc) != before, "{command} changes the picture");
    }
    assert_round_trip(&mut doc);
}

/// The commands of the Filter › Distort menu, Lens Correction, Adaptive Wide Angle, Vanishing
/// Point and Liquify, with their parameters. Lens Correction (its vignette) and Adaptive Wide
/// Angle work most at the canvas's corners, so they take corner cells (0 and 3); Liquify and
/// Vanishing Point take document pixels, in their own cells (12, and 9, which lies inside the
/// perspective plane).
fn distort_filters() -> Vec<(&'static str, Value)> {
    let (vx, vy) = cell_at(9);
    let (lx, ly) = cell_at(12);
    vec![
        ("filter.lensCorrection", json!({ "distortion": 40, "vignetteAmount": -100, "edge": "transparency" })),
        ("filter.distort.twirl", json!({ "angle": 120 })),
        ("filter.distort.pinch", json!({ "amount": 0.8 })),
        (
            "filter.adaptiveWideAngle",
            json!({ "model": "fisheye", "focalLength": 10, "constraints": [{ "a": [2, 4], "b": [62, 4], "orientation": "horizontal" }] }),
        ),
        ("filter.distort.spherize", json!({ "amount": 1, "mode": "normal" })),
        (
            "filter.distort.wave",
            json!({ "generators": 2, "wavelengthMin": 4, "wavelengthMax": 10, "amplitudeMin": 2, "amplitudeMax": 4, "kind": "sine", "undefinedAreas": "wrap", "seed": 3 }),
        ),
        ("filter.distort.ripple", json!({ "amount": 400, "size": "large" })),
        ("filter.distort.polarCoordinates", json!({ "mode": "rectangularToPolar" })),
        // The map is this document itself, flattened.
        ("filter.distort.displace", json!({ "horizontal": 30, "vertical": 30, "fit": "stretch", "undefinedAreas": "repeat", "mapDocument": 0 })),
        (
            "filter.vanishingPoint",
            json!({
                "planes": [{ "corners": [[16, 4], [48, 4], [62, 46], [2, 46]] }],
                "clone": [{ "source": [vx + 11, vy + 8], "points": [[vx + 4, vy + 10], [vx + 5, vy + 9]], "size": 4, "hardness": 1, "opacity": 1 }],
            }),
        ),
        ("filter.distort.shear", json!({ "amount": 0.8, "undefinedAreas": "wrap" })),
        ("filter.distort.zigZag", json!({ "amount": 60, "ridges": 6, "style": "pondRipples" })),
        (
            "filter.liquify",
            json!({ "strokes": [{ "tool": "forwardWarp", "size": 10, "pressure": 100, "points": [[lx + 3, ly + 6], [lx + 11, ly + 6]] }] }),
        ),
    ]
}

/// The commands of the Filter › Pixelate and Filter › Stylize menus, with their parameters.
fn pixelate_and_stylize_filters() -> Vec<(&'static str, Value)> {
    vec![
        ("filter.pixelate.mosaic", json!({ "cellSize": 4 })),
        ("filter.pixelate.colorHalftone", json!({ "maxRadius": 4 })),
        ("filter.pixelate.crystallize", json!({ "cellSize": 4, "seed": 5 })),
        ("filter.pixelate.facet", json!({})),
        ("filter.pixelate.fragment", json!({})),
        ("filter.pixelate.mezzotint", json!({ "kind": "mediumDots", "seed": 5 })),
        ("filter.pixelate.pointillize", json!({ "cellSize": 3, "seed": 5 })),
        ("filter.stylize.emboss", json!({ "angle": 45, "height": 2, "amount": 1.5 })),
        ("filter.stylize.findEdges", json!({})),
        ("filter.stylize.solarize", json!({})),
        ("filter.stylize.diffuse", json!({ "mode": "normal", "seed": 5 })),
        ("filter.stylize.extrude", json!({ "kind": "blocks", "size": 4, "depth": 6, "depthMode": "random", "seed": 5 })),
        (
            "filter.stylize.oilPaint",
            json!({ "stylization": 4, "cleanliness": 5, "scale": 1, "bristleDetail": 5, "lighting": true, "angle": 60, "shine": 1 }),
        ),
        ("filter.stylize.tiles", json!({ "count": 4, "maxOffset": 20, "fill": "background", "seed": 5 })),
        ("filter.stylize.traceContour", json!({ "level": 128, "edge": "lower" })),
        ("filter.stylize.wind", json!({ "method": "blast", "direction": "fromRight", "seed": 5 })),
    ]
}

/// The commands of the Filter › Render menu, with their parameters. Picture Frame draws along the
/// canvas's edges, so it takes a corner cell (0); Lens Flare, Flame and Tree are placed in their
/// own cells (2, 7 and 8).
fn render_filters() -> Vec<(&'static str, Value)> {
    let (flare_x, flare_y) = cell_centre(2);
    let (fx, fy) = cell_at(7);
    let (tree_x, _) = cell_centre(8);
    let (_, ty) = cell_at(8);
    vec![
        ("filter.render.pictureFrame", json!({ "frameStyle": "doubleLine", "margin": 4, "thickness": 60, "seed": 5 })),
        ("filter.render.fibers", json!({ "variance": 16, "strength": 4, "seed": 5 })),
        ("filter.render.lensFlare", json!({ "brightness": 150, "centerX": flare_x, "centerY": flare_y, "lens": "zoom" })),
        ("filter.render.lightingEffects", json!({ "lightType": "infinite", "angle": 45, "elevation": 30, "intensity": 60 })),
        ("filter.render.relight", json!({ "angle": -45, "elevation": 30, "intensity": 80, "ambient": 30 })),
        ("filter.render.clouds", json!({ "seed": 5 })),
        ("filter.render.differenceClouds", json!({ "seed": 5 })),
        (
            "filter.render.flame",
            json!({ "flameType": "oneFlameAlongPath", "path": format!("M {} {} L {} {}", fx + 2, fy + 10, fx + 14, fy + 10), "length": 10, "width": 6, "seed": 5 }),
        ),
        ("filter.render.tree", json!({ "baseTreeType": 1, "x": tree_x, "y": (ty + CELL_H - 1) as f64 / f64::from(H), "size": 0.2, "seed": 5 })),
    ]
}

/// The commands of the Filter › Other and Filter › Video menus, with their parameters.
fn other_and_video_filters() -> Vec<(&'static str, Value)> {
    vec![
        ("filter.other.highPass", json!({ "radius": 2 })),
        ("filter.other.minimum", json!({ "radius": 1, "preserve": "squareness" })),
        ("filter.other.maximum", json!({ "radius": 1, "preserve": "roundness" })),
        ("filter.other.offset", json!({ "horizontal": 3, "vertical": 2, "undefinedAreas": "wrap" })),
        // A 3 × 3 sharpening kernel in the middle of the 5 × 5 matrix.
        (
            "filter.other.custom",
            json!({ "kernel": [0, 0, 0, 0, 0, 0, 0, -1, 0, 0, 0, -1, 5, -1, 0, 0, 0, -1, 0, 0, 0, 0, 0, 0, 0], "scale": 1, "offset": 0 }),
        ),
        ("filter.other.hsbHsl", json!({ "inputMode": "rgb", "rowOrder": "hsb" })),
        ("filter.other.colorToAlpha", json!({ "color": {"rgb": "#3366cc"} })),
        ("filter.video.deInterlace", json!({ "eliminate": "oddFields", "createBy": "duplication" })),
        ("filter.video.ntscColors", json!({})),
    ]
}

/// The Filter Gallery's Artistic filters, at their settings' defaults.
fn artistic_gallery_filters() -> Vec<(&'static str, Value)> {
    [
        "filter.gallery.coloredPencil",
        "filter.gallery.cutout",
        "filter.gallery.dryBrush",
        "filter.gallery.filmGrain",
        "filter.gallery.fresco",
        "filter.gallery.neonGlow",
        "filter.gallery.paintDaubs",
        "filter.gallery.paletteKnife",
        "filter.gallery.plasticWrap",
        "filter.gallery.posterEdges",
        "filter.gallery.roughPastels",
        "filter.gallery.smudgeStick",
        "filter.gallery.sponge",
        "filter.gallery.underpainting",
        "filter.gallery.watercolor",
    ]
    .into_iter()
    .map(|command| (command, json!({})))
    .collect()
}

/// The Filter Gallery's Brush Strokes and Distort filters, at their settings' defaults.
fn brush_stroke_and_distort_gallery_filters() -> Vec<(&'static str, Value)> {
    [
        "filter.gallery.accentedEdges",
        "filter.gallery.angledStrokes",
        "filter.gallery.crosshatch",
        "filter.gallery.darkStrokes",
        "filter.gallery.inkOutlines",
        "filter.gallery.spatter",
        "filter.gallery.sprayedStrokes",
        "filter.gallery.sumiE",
        "filter.gallery.diffuseGlow",
        "filter.gallery.glass",
        "filter.gallery.oceanRipple",
    ]
    .into_iter()
    .map(|command| (command, json!({})))
    .collect()
}

/// The Filter Gallery's Sketch filters, at their settings' defaults.
fn sketch_gallery_filters() -> Vec<(&'static str, Value)> {
    [
        "filter.gallery.basRelief",
        "filter.gallery.chalkCharcoal",
        "filter.gallery.charcoal",
        "filter.gallery.chrome",
        "filter.gallery.conteCrayon",
        "filter.gallery.graphicPen",
        "filter.gallery.halftonePattern",
        "filter.gallery.notePaper",
        "filter.gallery.photocopy",
        "filter.gallery.plaster",
        "filter.gallery.reticulation",
        "filter.gallery.stamp",
        "filter.gallery.tornEdges",
        "filter.gallery.waterPaper",
    ]
    .into_iter()
    .map(|command| (command, json!({})))
    .collect()
}

/// The Filter Gallery's Stylize and Texture filters, at their settings' defaults, and the Filter
/// Gallery itself with a stack of two effects.
fn filter_gallery_and_texture_filters() -> Vec<(&'static str, Value)> {
    let mut filters: Vec<(&'static str, Value)> = [
        "filter.gallery.glowingEdges",
        "filter.gallery.craquelure",
        "filter.gallery.grain",
        "filter.gallery.mosaicTiles",
        "filter.gallery.patchwork",
        "filter.gallery.stainedGlass",
        "filter.gallery.texturizer",
    ]
    .into_iter()
    .map(|command| (command, json!({})))
    .collect();
    filters.push(("filter.filterGallery", json!({ "effects": [{ "filter": "cutout", "params": { "numberOfLevels": 3 } }, { "filter": "grain" }] })));
    filters
}

#[test]
fn distort_filters_survive_save_and_reopen() {
    cell_filters_round_trip(&distort_filters());
}

#[test]
fn pixelate_and_stylize_filters_survive_save_and_reopen() {
    cell_filters_round_trip(&pixelate_and_stylize_filters());
}

#[test]
fn render_filters_survive_save_and_reopen() {
    cell_filters_round_trip(&render_filters());
}

#[test]
fn other_and_video_filters_survive_save_and_reopen() {
    cell_filters_round_trip(&other_and_video_filters());
}

#[test]
fn artistic_gallery_filters_survive_save_and_reopen() {
    cell_filters_round_trip(&artistic_gallery_filters());
}

#[test]
fn brush_stroke_and_distort_gallery_filters_survive_save_and_reopen() {
    cell_filters_round_trip(&brush_stroke_and_distort_gallery_filters());
}

#[test]
fn sketch_gallery_filters_survive_save_and_reopen() {
    cell_filters_round_trip(&sketch_gallery_filters());
}

#[test]
fn filter_gallery_and_texture_filters_survive_save_and_reopen() {
    cell_filters_round_trip(&filter_gallery_and_texture_filters());
}

#[test]
fn raw_develop_edits_survive_save_and_reopen() {
    cell_filters_round_trip(&[("filter.rawDevelop", json!({ "exposure": 0.8, "contrast": 30, "temperature": -20, "vibrance": 0.3, "clarity": 20 }))]);
}

/// The active object layer's editable filters, as the document reports them.
fn editable_filters(doc: &PhotoDocument) -> Vec<Value> {
    let state = inspect(doc);
    let id = state["activeLayer"].clone();
    let layer = state["layers"].as_array().unwrap().iter().find(|layer| layer["id"] == id).unwrap();
    layer["editableFilters"].as_array().unwrap_or_else(|| panic!("not an object layer: {layer}")).clone()
}

fn commands(filters: &[Value]) -> Vec<&str> {
    filters.iter().map(|filter| filter["command"].as_str().unwrap()).collect()
}

/// Selects the left half of `cell`, where a filter added to an object layer makes its filter mask.
fn select_left_half(doc: &mut PhotoDocument, cell: usize) {
    let (x, y) = cell_at(cell);
    run(doc, "select.rect", json!({ "x": x, "y": y, "width": CELL_W / 2, "height": CELL_H }));
}

#[test]
fn editable_filters_survive_save_and_reopen() {
    let mut doc = new_doc();
    // A stack of editable filters whose settings, visibility, blending and order are edited; the
    // first, added inside a selection, has a filter mask, which is then disabled. Each filter has
    // a PSD form whose settings read back as they were given.
    let stack = paint_cell(&mut doc, "Stack", 5);
    run(&mut doc, "filter.convertForEditableFilters", json!({ "layer": stack }));
    assert_eq!(layer(&inspect(&doc), "Stack")["kind"], "smart");
    select_left_half(&mut doc, 5);
    run(&mut doc, "filter.blur.gaussianBlur", json!({ "radius": 2.5 }));
    run(&mut doc, "edit.deselectAll", json!({}));
    run(&mut doc, "filter.pixelate.mosaic", json!({ "cellSize": 4.5 }));
    run(&mut doc, "filter.stylize.emboss", json!({ "angle": 45, "height": 2, "amount": 1.5 }));
    run(&mut doc, "filter.lastFilter", json!({}));
    run(&mut doc, "filter.other.maximum", json!({ "radius": 1.5 }));
    let filters = editable_filters(&doc);
    assert_eq!(
        commands(&filters),
        ["filter.blur.gaussianBlur", "filter.pixelate.mosaic", "filter.stylize.emboss", "filter.stylize.emboss", "filter.other.maximum"],
        "{filters:?}"
    );
    run(&mut doc, "layer.editableFilter.setParams", json!({ "index": 1, "params": { "cellSize": 3.5 } }));
    assert_eq!(editable_filters(&doc)[1]["params"]["cellSize"], 3.5);
    run(&mut doc, "layer.editableFilter.setVisible", json!({ "index": 2, "hidden": true }));
    assert_eq!(editable_filters(&doc)[2]["hidden"], true);
    run(&mut doc, "layer.editableFilter.blendingOptions", json!({ "index": 3, "blend": "multiply", "opacity": 0.5 }));
    let filters = editable_filters(&doc);
    assert_eq!((filters[3]["blend"].clone(), filters[3]["opacity"].clone()), (json!("multiply"), json!(0.5)), "{filters:?}");
    run(&mut doc, "layer.editableFilter.delete", json!({ "index": 4 }));
    run(&mut doc, "layer.editableFilter.move", json!({ "index": 0, "to": 3 }));
    let filters = editable_filters(&doc);
    assert_eq!(
        commands(&filters),
        ["filter.pixelate.mosaic", "filter.stylize.emboss", "filter.stylize.emboss", "filter.blur.gaussianBlur"],
        "{filters:?}"
    );
    assert_eq!((filters[1]["hidden"].clone(), filters[2]["blend"].clone()), (json!(true), json!("multiply")), "{filters:?}");
    let masked = composite(&doc);
    run(&mut doc, "layer.editableFilter.disableFilterMask", json!({ "enabled": false }));
    assert!(composite(&doc) != masked, "without its mask the blur reaches the whole layer");

    // A filter mask deleted.
    let unmasked = paint_cell(&mut doc, "Unmasked", 6);
    run(&mut doc, "filter.convertForEditableFilters", json!({ "layer": unmasked }));
    select_left_half(&mut doc, 6);
    run(&mut doc, "filter.blur.gaussianBlur", json!({ "radius": 1.5 }));
    run(&mut doc, "edit.deselectAll", json!({}));
    let masked = composite(&doc);
    run(&mut doc, "layer.editableFilter.deleteFilterMask", json!({}));
    assert!(composite(&doc) != masked, "without its mask the blur reaches the whole layer");

    // Editable filters disabled.
    let off = paint_cell(&mut doc, "Filters off", 10);
    run(&mut doc, "filter.convertForEditableFilters", json!({ "layer": off }));
    run(&mut doc, "filter.pixelate.mosaic", json!({ "cellSize": 4.5 }));
    let filtered = composite(&doc);
    run(&mut doc, "layer.editableFilter.disableEditableFilters", json!({ "enabled": false }));
    assert_eq!(layer(&inspect(&doc), "Filters off")["editableFiltersEnabled"], false);
    assert!(composite(&doc) != filtered, "disabled filters leave the layer unfiltered");

    // Editable filters cleared.
    let cleared = paint_cell(&mut doc, "Cleared", 9);
    run(&mut doc, "filter.convertForEditableFilters", json!({ "layer": cleared }));
    run(&mut doc, "filter.pixelate.mosaic", json!({ "cellSize": 4.5 }));
    let filtered = composite(&doc);
    run(&mut doc, "layer.editableFilter.clearEditableFilters", json!({}));
    assert_eq!(editable_filters(&doc), Vec::<Value>::new());
    assert!(composite(&doc) != filtered, "the cleared filter no longer changes the layer");
    assert_round_trip(&mut doc);
}

// Image adjustments, image size, calculations, fill and stroke, and transforms.

/// A layer in `cell` only, filled with a muted brown and crossed by a muted blue stroke: no
/// channel reaches black or white, so the automatic adjustments have a range to stretch.
fn paint_muted_cell(doc: &mut PhotoDocument, name: &str, cell: usize) -> i64 {
    let (x, y) = cell_at(cell);
    run(doc, "layer.new.layer", json!({ "name": name }));
    select_cell(doc, cell);
    run(doc, "edit.fill", json!({ "color": {"rgb": "#7a6a5a"} }));
    run(doc, "edit.deselectAll", json!({}));
    run(doc, "paint.stroke", json!({ "points": [[x + 3, y + 3, 1], [x + 13, y + 9, 1]], "size": 4, "hardness": 1, "color": {"rgb": "#5a7a9a"} }));
    active(doc)
}

/// Runs each adjustment command, with its parameters, on a muted layer in a cell of its own,
/// inside a selection of that cell, and checks that the picture changed; then the whole document
/// must survive saving as PSD and reopening.
fn adjusted_cells_round_trip(adjustments: &[(&str, Value)]) {
    assert!(adjustments.len() <= 16, "one cell per adjustment");
    let mut doc = new_doc();
    for (cell, (command, params)) in adjustments.iter().enumerate() {
        paint_muted_cell(&mut doc, command, cell);
        select_cell(&mut doc, cell);
        let before = composite(&doc);
        run(&mut doc, command, params.clone());
        run(&mut doc, "edit.deselectAll", json!({}));
        assert!(composite(&doc) != before, "{command} changes the picture");
    }
    assert_round_trip(&mut doc);
}

/// The Image › Adjustments commands that change tone, and Auto Tone, Auto Contrast and Auto
/// Color, with their parameters.
fn tone_adjustments() -> Vec<(&'static str, Value)> {
    vec![
        ("image.adjustments.brightnessContrast", json!({ "brightness": 60, "contrast": 40 })),
        ("image.adjustments.levels", json!({ "inBlack": 30, "gamma": 1.4, "inWhite": 200 })),
        ("image.adjustments.curves", json!({ "points": [[0, 0], [96, 150], [255, 255]] })),
        ("image.adjustments.exposure", json!({ "exposure": 1.2, "offset": 0.02, "gamma": 0.9 })),
        ("image.adjustments.shadowsHighlights", json!({ "shadowAmount": 80, "highlightAmount": 40 })),
        ("image.adjustments.invert", json!({})),
        ("image.adjustments.posterize", json!({ "levels": 3 })),
        ("image.adjustments.threshold", json!({ "level": 110 })),
        ("image.adjustments.equalize", json!({})),
        ("image.autoTone", json!({})),
        ("image.autoContrast", json!({})),
        ("image.autoColor", json!({})),
    ]
}

/// The Image › Adjustments commands that change colour, with their parameters. Replace Color
/// picks the layer's brown; Match Color has no source document, so it matches the layer to its
/// own statistics, with Luminance, Color Intensity and Neutralize changing it.
fn colour_adjustments() -> Vec<(&'static str, Value)> {
    vec![
        ("image.adjustments.desaturate", json!({})),
        ("image.adjustments.vibrance", json!({ "vibrance": 0.8, "saturation": 0.3 })),
        ("image.adjustments.hueSaturation", json!({ "hue": 90, "saturation": 0.3, "lightness": 0.1 })),
        ("image.adjustments.colorBalance", json!({ "midtones": [40, -20, 30] })),
        ("image.adjustments.blackWhite", json!({ "reds": 0.2, "blues": 1.2 })),
        ("image.adjustments.photoFilter", json!({ "filter": "warming85", "density": 0.6 })),
        ("image.adjustments.channelMixer", json!({ "red": [0.4, 0.6, 0, 0] })),
        ("image.adjustments.gradientMap", json!({ "stops": [[0, {"rgb": "#200040"}], [1, {"rgb": "#ffe080"}]] })),
        ("image.adjustments.selectiveColor", json!({ "method": "absolute", "reds": [0.4, 0, -0.4, 0], "neutrals": [0.2, -0.2, 0, 0] })),
        ("image.adjustments.colorLookup", json!({ "lut": "tealOrange" })),
        ("image.adjustments.replaceColor", json!({ "color": {"rgb": "#7a6a5a"}, "fuzziness": 40, "hue": 120, "saturation": 0.3 })),
        ("image.adjustments.matchColor", json!({ "luminance": 160, "intensity": 50, "neutralize": true })),
    ]
}

#[test]
fn tone_adjustments_survive_save_and_reopen() {
    adjusted_cells_round_trip(&tone_adjustments());
}

#[test]
fn colour_adjustments_survive_save_and_reopen() {
    adjusted_cells_round_trip(&colour_adjustments());
}

#[test]
fn hdr_toning_and_look_list_survive_save_and_reopen() {
    let mut doc = new_doc();
    painted(&mut doc, "Line", "#3366cc");
    paint_cell(&mut doc, "Cell", 5);
    let before = composite(&doc);
    run(&mut doc, "image.adjustments.hdrToning", json!({ "radius": 10, "strength": 1.5, "detail": 80, "saturation": 0.5 }));
    let state = inspect(&doc);
    assert_eq!(state["layers"].as_array().unwrap().len(), 1, "HDR Toning flattens the image: {state}");
    assert!(composite(&doc) != before, "HDR Toning changes the picture");
    // List Color Lookup Looks only reads: the reopened file gives the same answer.
    let looks = run(&mut doc, "image.adjustments.listColorLookups", json!({}));
    assert!(!looks.as_array().unwrap().is_empty(), "{looks}");
    assert_round_trip(&mut doc);
    assert_eq!(run(&mut reopen(&doc), "image.adjustments.listColorLookups", json!({})), looks);
}

/// A layer in `cell` shaped like an L: a red bar along the top and a blue one down the left, so
/// that every turn and flip changes it.
fn paint_corner(doc: &mut PhotoDocument, name: &str, cell: usize) -> i64 {
    let (x, y) = cell_at(cell);
    run(doc, "layer.new.layer", json!({ "name": name }));
    run(doc, "paint.stroke", json!({ "points": [[x + 2, y + 2, 1], [x + 13, y + 2, 1]], "size": 3, "hardness": 1, "color": {"rgb": "#cc2200"} }));
    run(doc, "paint.stroke", json!({ "points": [[x + 2, y + 2, 1], [x + 2, y + 10, 1]], "size": 3, "hardness": 1, "color": {"rgb": "#2244cc"} }));
    active(doc)
}

/// The width and height of the document.
fn size_of(doc: &PhotoDocument) -> (u64, u64) {
    let state = inspect(doc);
    (state["width"].as_u64().unwrap(), state["height"].as_u64().unwrap())
}

/// The whole canvas, whatever its size (`composite` shows its first 64 × 48 pixels).
fn whole_canvas(doc: &PhotoDocument) -> Vec<u8> {
    doc.render(0.0, 0.0, 1.0, doc.width(), doc.height()).unwrap()
}

/// `assert_round_trip`, and the whole canvas of the reopened file, for a document whose size is
/// not 64 × 48.
fn assert_resized_round_trip(doc: &mut PhotoDocument) {
    assert_round_trip(doc);
    assert!(whole_canvas(&reopen(doc)) == whole_canvas(doc), "the whole canvas after saving and reopening");
}

/// A new document with an L in the top-left cell and a diagonal line across it.
fn turnable_doc() -> PhotoDocument {
    let mut doc = new_doc();
    paint_corner(&mut doc, "Corner", 0);
    painted(&mut doc, "Line", "#3366cc");
    doc
}

#[test]
fn canvas_rotations_survive_save_and_reopen() {
    // Each turn on a document of its own, so that no two turns cancel out.
    for (command, params) in [
        ("image.imageRotation.flipCanvasHorizontal", json!({})),
        ("image.imageRotation.flipCanvasVertical", json!({})),
        ("image.imageRotation.rotate180", json!({})),
        ("image.imageRotation.rotate90cw", json!({})),
        ("image.imageRotation.rotate90ccw", json!({})),
        ("image.rotation.arbitrary", json!({ "angle": 20, "direction": "counterclockwise", "interpolation": "bilinear" })),
    ] {
        let mut doc = turnable_doc();
        let before = whole_canvas(&doc);
        run(&mut doc, command, params);
        let size = size_of(&doc);
        match command {
            "image.imageRotation.rotate90cw" | "image.imageRotation.rotate90ccw" => assert_eq!(size, (u64::from(H), u64::from(W)), "{command}"),
            "image.rotation.arbitrary" => assert!(size.0 > u64::from(W) && size.1 > u64::from(H), "{command}: {size:?}"),
            _ => assert_eq!(size, (u64::from(W), u64::from(H)), "{command}"),
        }
        assert!(whole_canvas(&doc) != before, "{command} turns the picture");
        assert_resized_round_trip(&mut doc);
    }
}

#[test]
fn image_and_canvas_size_crop_and_trim_survive_save_and_reopen() {
    let mut doc = turnable_doc();
    let answer = run(&mut doc, "image.imageSize", json!({ "width": 80, "height": 60, "resample": "bicubic" }));
    assert_eq!(size_of(&doc), (80, 60), "{answer}");
    run(&mut doc, "image.canvasSize", json!({ "width": 100, "height": 70, "origin": "center", "extensionColor": "white" }));
    assert_eq!(size_of(&doc), (100, 70));
    // Trim takes the margin off again, so the larger canvas is saved and reopened first.
    assert_resized_round_trip(&mut doc);
    // The white margin the canvas gained is trimmed off, down to the painted lines.
    run(&mut doc, "image.trim", json!({ "basedOn": "topLeft" }));
    let trimmed = size_of(&doc);
    assert!(trimmed.0 < 100 && trimmed.1 < 70, "{trimmed:?}");
    // A crop that keeps the cropped pixels, which Reveal All brings back.
    run(&mut doc, "image.crop", json!({ "x": 4, "y": 4, "width": 30, "height": 20, "deleteCroppedPixels": false }));
    assert_eq!(size_of(&doc), (30, 20));
    // Reveal All undoes the crop, so the cropped canvas is saved and reopened first.
    assert_resized_round_trip(&mut doc);
    run(&mut doc, "image.revealAll", json!({}));
    let revealed = size_of(&doc);
    assert!(revealed.0 > 30 && revealed.1 > 20, "{revealed:?}");
    assert_resized_round_trip(&mut doc);
}

#[test]
fn duplicated_images_survive_save_and_reopen() {
    let mut doc = turnable_doc();
    let original = lasting(&mut doc);
    let picture = whole_canvas(&doc);
    let name = inspect(&doc)["name"].clone();
    let answer = run(&mut doc, "image.duplicate", json!({ "name": name, "mergedOnly": false }));
    assert_eq!(answer["document"], 1, "{answer}");
    // The copy is the active document now: the original's layers and picture, with a history of
    // its own.
    let state = inspect(&doc);
    assert_eq!(state["canUndo"], false, "{state}");
    assert_eq!(lasting(&mut doc), original);
    assert!(whole_canvas(&doc) == picture, "the copy's picture");
    assert_round_trip(&mut doc);
}

#[test]
fn applied_images_and_calculations_survive_save_and_reopen() {
    let mut doc = new_doc();
    let source = paint_cell(&mut doc, "Source", 5);
    painted(&mut doc, "Target", "#cc6633");
    let before = composite(&doc);
    run(&mut doc, "image.applyImage", json!({ "source": { "layer": source, "channel": "composite" }, "blending": "difference", "opacity": 0.8 }));
    assert!(composite(&doc) != before, "Apply Image changes the target layer");
    let answer = run(
        &mut doc,
        "image.calculations",
        json!({ "source1": { "layer": source, "channel": "red" }, "source2": { "channel": "blue", "invert": true }, "blending": "screen", "result": "newChannel", "name": "Calculated" }),
    );
    let state = inspect(&doc);
    assert_eq!(state["channels"]["alpha"][0]["name"], "Calculated", "{answer} {state}");
    assert_round_trip(&mut doc);
    // The calculated channel's pixels survive: loaded as a selection and filled on a new layer,
    // the reopened file gives the same picture.
    let shown = |doc: &mut PhotoDocument| {
        run(doc, "select.loadSelection", json!({ "channel": "Calculated" }));
        run(doc, "layer.new.layer", json!({ "name": "Shown" }));
        run(doc, "edit.fill", json!({ "color": {"rgb": "#000000"} }));
        composite(doc)
    };
    let mut reopened = reopen(&doc);
    assert!(shown(&mut doc) == shown(&mut reopened), "the calculated channel after saving and reopening");
}

#[test]
fn trapped_inks_survive_save_and_reopen() {
    let mut doc = new_doc();
    run(&mut doc, "layer.new.layer", json!({ "name": "Inks" }));
    run(&mut doc, "edit.fill", json!({ "color": {"rgb": "#00a0e0"} }));
    run(&mut doc, "paint.stroke", json!({ "points": [[6, 24, 1], [58, 24, 1]], "size": 12, "hardness": 1, "color": {"rgb": "#e00080"} }));
    run(&mut doc, "image.mode.cmyk", json!({}));
    let before = composite(&doc);
    let answer = run(&mut doc, "image.trap", json!({ "width": 2 }));
    assert_eq!(answer["trapped"], true, "{answer}");
    assert!(composite(&doc) != before, "Trap spreads the inks at the edges");
    assert_round_trip(&mut doc);
}

#[test]
fn fills_and_strokes_survive_save_and_reopen() {
    cell_filters_round_trip(&[
        ("edit.fill", json!({ "contents": "color", "color": {"rgb": "#c04020"}, "opacity": 0.8 })),
        ("edit.stroke", json!({ "width": 2, "color": {"rgb": "#20a040"}, "location": "inside" })),
        ("edit.fillForeground", json!({})),
        ("edit.fillBackground", json!({})),
        ("edit.fillForegroundPreserve", json!({})),
        ("edit.fillBackgroundPreserve", json!({})),
    ]);
}

/// A layer in `cell` filled with grey and crossed by a red line, with the part of the line in
/// the middle of the cell selected: what Smart Fill replaces.
fn line_to_remove(doc: &mut PhotoDocument, name: &str, cell: usize) {
    let (x, y) = cell_at(cell);
    run(doc, "layer.new.layer", json!({ "name": name }));
    select_cell(doc, cell);
    run(doc, "edit.fill", json!({ "color": {"rgb": "#808080"} }));
    run(doc, "edit.deselectAll", json!({}));
    run(doc, "paint.stroke", json!({ "points": [[x + 1, y + 6, 1], [x + 15, y + 6, 1]], "size": 2, "hardness": 1, "color": {"rgb": "#ff0000"} }));
    run(doc, "select.rect", json!({ "x": x + 6, "y": y + 4, "width": 4, "height": 4 }));
}

#[test]
fn fades_smart_fills_and_smart_scale_survive_save_and_reopen() {
    let mut doc = new_doc();
    // A fill faded right after it.
    paint_cell(&mut doc, "Faded", 0);
    select_cell(&mut doc, 0);
    run(&mut doc, "edit.fill", json!({ "color": {"rgb": "#c04020"} }));
    let filled = composite(&doc);
    let answer = run(&mut doc, "edit.fade", json!({ "opacity": 0.4, "mode": "multiply" }));
    assert!(composite(&doc) != filled, "Fade blends the fill back: {answer}");
    run(&mut doc, "edit.deselectAll", json!({}));
    // Smart Fill and Delete and Fill Selection replace the selected part of a line.
    for (cell, (command, params)) in
        [(1, ("edit.smartFill", json!({ "sampling": "auto", "seed": 3 }))), (2, ("edit.deleteAndFillSelection", json!({})))]
    {
        line_to_remove(&mut doc, command, cell);
        let before = composite(&doc);
        run(&mut doc, command, params);
        run(&mut doc, "edit.deselectAll", json!({}));
        assert!(composite(&doc) != before, "{command} changes the picture");
    }
    // Smart Scale narrows the cell's contents to half their width.
    paint_cell(&mut doc, "Smart Scale", 3);
    select_cell(&mut doc, 3);
    let before = composite(&doc);
    run(&mut doc, "edit.smartScale", json!({ "scaleX": 0.5 }));
    run(&mut doc, "edit.deselectAll", json!({}));
    assert!(composite(&doc) != before, "Smart Scale changes the picture");
    assert_round_trip(&mut doc);
}

/// Where layer `id` has pixels, as the document reports it: `[x, y, width, height]`.
fn area_of(doc: &PhotoDocument, id: i64) -> [i64; 4] {
    let state = inspect(doc);
    let layer = state["layers"].as_array().unwrap().iter().find(|layer| layer["id"] == id).unwrap_or_else(|| panic!("no layer {id}: {state}"));
    let area = &layer["area"];
    ["x", "y", "width", "height"].map(|key| area[key].as_i64().unwrap_or_else(|| panic!("{key} of {layer}")))
}

#[test]
fn free_transforms_survive_save_and_reopen() {
    let mut doc = new_doc();
    // A scale, repeated with Transform Again, then once more on a copy.
    let free = paint_corner(&mut doc, "Free Transform", 0);
    let start = area_of(&doc, free);
    run(&mut doc, "edit.transform", json!({ "layer": free, "matrix": [0.75, 0, 0, 0.75, 1, 1] }));
    let scaled = area_of(&doc, free);
    assert!(scaled[2] < start[2] && scaled[3] < start[3], "{start:?} {scaled:?}");
    run(&mut doc, "edit.transform.again", json!({}));
    let again = area_of(&doc, free);
    assert!(again[2] < scaled[2], "{scaled:?} {again:?}");
    run(&mut doc, "edit.transform.againCopy", json!({}));
    let copy = active(&doc);
    assert_ne!(copy, free, "Transform Again on a Copy makes a new layer");
    let copied = area_of(&doc, copy);
    assert!(copied[2] < again[2], "{again:?} {copied:?}");
    assert_eq!(area_of(&doc, free), again, "the original stays as it was");
    // Each turn and flip on a layer of its own; the quarter turns swap the layer's width and height.
    for (cell, command) in [
        (1, "edit.transform.rotate180"),
        (2, "edit.transform.rotate90Cw"),
        (3, "edit.transform.rotate90Ccw"),
        (4, "edit.transform.flipHorizontal"),
        (5, "edit.transform.flipVertical"),
    ] {
        let id = paint_corner(&mut doc, command, cell);
        let (before, was) = (composite(&doc), area_of(&doc, id));
        run(&mut doc, command, json!({}));
        let now = area_of(&doc, id);
        if command.contains("rotate90") {
            assert_eq!((now[2], now[3]), (was[3], was[2]), "{command}");
        } else {
            assert_eq!((now[2], now[3]), (was[2], was[3]), "{command}");
        }
        assert!(composite(&doc) != before, "{command} changes the picture");
    }
    assert_round_trip(&mut doc);
}

#[test]
fn warps_survive_save_and_reopen() {
    let mut doc = new_doc();
    // Pin Warp moves the end of the L's top bar down; Perspective Warp narrows the cell's top.
    let (wx, wy) = cell_at(1);
    let (px, py) = cell_at(2);
    for (cell, (command, params)) in [
        (0, ("edit.transform.warp", json!({ "style": "arc", "bend": 0.5, "interpolation": "bilinear" }))),
        (
            1,
            (
                "edit.pinWarp",
                json!({
                    "pins": [
                        { "src": [wx + 2, wy + 2], "dst": [wx + 2, wy + 2] },
                        { "src": [wx + 2, wy + 10], "dst": [wx + 2, wy + 10] },
                        { "src": [wx + 13, wy + 2], "dst": [wx + 13, wy + 7] },
                    ],
                    "mode": "normal",
                }),
            ),
        ),
        (
            2,
            (
                "edit.perspectiveWarp",
                json!({
                    "planes": [{
                        "src": [[px, py], [px + 16, py], [px + 16, py + 12], [px, py + 12]],
                        "dst": [[px + 4, py], [px + 12, py], [px + 16, py + 12], [px, py + 12]],
                    }],
                }),
            ),
        ),
    ] {
        paint_corner(&mut doc, command, cell);
        let before = composite(&doc);
        run(&mut doc, command, params);
        assert!(composite(&doc) != before, "{command} changes the picture");
    }
    assert_round_trip(&mut doc);
}

/// The number of patch boundaries across and down the warp a command answered with.
fn knots(answer: &Value) -> (usize, usize) {
    let mesh = &answer["warp"]["mesh"];
    let count = |key: &str| mesh[key].as_array().unwrap_or_else(|| panic!("no mesh in {answer}")).len();
    (count("us"), count("vs"))
}

#[test]
fn object_layer_warps_survive_save_and_reopen() {
    let mut doc = new_doc();
    let id = paint_corner(&mut doc, "Warped", 5);
    run(&mut doc, "layer.objectLayers.convertToObjectLayer", json!({ "layer": id }));
    let before = composite(&doc);
    run(&mut doc, "edit.transform.warp", json!({ "style": "bulge", "bend": 0.6 }));
    assert!(composite(&doc) != before, "the warp changes the picture");
    // The object layer's stored warp, split in two and the split removed again: one patch of a
    // custom warp, still bulging.
    let split = knots(&run(&mut doc, "edit.transform.splitWarpHorizontally", json!({})));
    assert_eq!(split, (2, 3));
    let removed = knots(&run(&mut doc, "edit.transform.removeWarpSplit", json!({})));
    assert_eq!(removed, (2, 2));
    assert_round_trip(&mut doc);
    // The stored warp survives: one more split on the reopened file answers with the same mesh.
    let mut reopened = reopen(&doc);
    assert_eq!(
        run(&mut reopened, "edit.transform.splitWarpVertically", json!({}))["warp"],
        run(&mut doc, "edit.transform.splitWarpVertically", json!({}))["warp"],
        "the stored warp after saving and reopening"
    );
}

/// A layer covering the canvas with grey and many small rectangles in varied colours, placed by
/// a fixed sequence: corners that Auto-Align can match.
fn textured(doc: &mut PhotoDocument, name: &str) -> i64 {
    let (w, h) = size_of(doc);
    run(doc, "layer.new.layer", json!({ "name": name }));
    run(doc, "edit.fill", json!({ "color": {"rgb": "#666666"} }));
    let mut seed = 99u64;
    let mut next = |below: u64| {
        seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        (seed >> 33) % below
    };
    for _ in 0..120 {
        let (x, y, width, height) = (next(w - 8), next(h - 8), 3 + next(12), 3 + next(9));
        let colour = format!("#{:06x}", next(0x100_0000));
        run(doc, "select.rect", json!({ "x": x, "y": y, "width": width, "height": height }));
        run(doc, "edit.fill", json!({ "color": {"rgb": colour} }));
    }
    run(doc, "edit.deselectAll", json!({}));
    active(doc)
}

#[test]
fn auto_aligned_and_blended_layers_survive_save_and_reopen() {
    // Auto-Align needs enough matching corners between the layers, more than a 64 × 48 canvas
    // gives, so this document is larger than the others.
    let mut doc = PhotoDocument::create("art.psd", 256, 192).unwrap();
    let reference = textured(&mut doc, "Reference");
    run(&mut doc, "layer.duplicate", json!({ "layer": reference }));
    let shifted = active(&doc);
    run(&mut doc, "edit.transform", json!({ "layer": shifted, "matrix": [1, 0, 0, 1, 3, 2], "interpolation": "nearest" }));
    assert_eq!(area_of(&doc, shifted)[..2], [3, 2]);
    run(&mut doc, "layer.select", json!({ "layer": reference }));
    run(&mut doc, "layer.select", json!({ "layer": shifted, "mode": "add" }));
    let answer = run(&mut doc, "edit.autoAlignLayers", json!({ "projection": "reposition", "reference": reference, "interpolation": "nearest" }));
    assert_eq!(area_of(&doc, shifted)[..2], area_of(&doc, reference)[..2], "the copy moves back onto the reference: {answer}");
    let answer = run(&mut doc, "edit.autoBlendLayers", json!({ "method": "panorama", "seamlessTones": true }));
    let state = inspect(&doc);
    for id in [reference, shifted] {
        let layer = state["layers"].as_array().unwrap().iter().find(|layer| layer["id"] == id).unwrap();
        assert_eq!(layer["hasMask"], true, "Auto-Blend masks each layer: {answer} {layer}");
    }
    // Seamless Tones adds the blended result as a new layer on top, which is left selected alone.
    let blended = answer["blended"].as_i64().unwrap_or_else(|| panic!("no blended layer: {answer}"));
    assert_eq!(state["layers"][0]["id"], blended, "{state}");
    run(&mut doc, "layer.select", json!({ "layer": blended }));
    assert_resized_round_trip(&mut doc);
}
