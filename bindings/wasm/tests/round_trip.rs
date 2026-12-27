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

// Layer management, arrangement, layer and vector masks, adjustment and fill layers, layer styles,
// and rasterizing.

/// Selects the layers `ids`: the first alone, the others added to it.
fn select_layers(doc: &mut PhotoDocument, ids: &[i64]) {
    for (at, id) in ids.iter().enumerate() {
        run(doc, "layer.select", json!({ "layer": id, "mode": if at == 0 { "replace" } else { "add" } }));
    }
}

/// Selects the top layer alone, as a reopened file does: a saved file does not keep which layers
/// were selected.
fn select_top(doc: &mut PhotoDocument) {
    let top = inspect(doc)["layers"][0]["id"].as_i64().unwrap();
    select_layers(doc, &[top]);
}

/// The colour of the pixel at `(x, y)` in a picture `composite` gives.
fn at(picture: &[u8], x: i64, y: i64) -> [u8; 3] {
    let start = (y as usize * W as usize + x as usize) * 4;
    [picture[start], picture[start + 1], picture[start + 2]]
}

/// The largest difference between two pictures in any channel of any pixel, of 255.
fn apart(a: &[u8], b: &[u8]) -> u8 {
    assert_eq!(a.len(), b.len());
    a.iter().zip(b).map(|(a, b)| a.abs_diff(*b)).max().unwrap()
}

/// Checks that `after` shows the letters which type of colour `ink` showed in `before` over `paper`,
/// the picture without them. Type blends its soft edges with a gamma of its own, which pixels do not
/// have: a pixel the letters cover in part may be darker or lighter, one they cover whole or not at
/// all stays.
fn assert_same_letters(paper: &[u8], before: &[u8], after: &[u8], ink: [u8; 3], what: &str) {
    let mut covered = 0;
    let pixels = |picture: &[u8]| picture.as_chunks::<4>().0.to_vec();
    for (at, ((paper, before), after)) in pixels(paper).into_iter().zip(pixels(before)).zip(pixels(after)).enumerate() {
        if before == paper || before[..3] == ink {
            assert!(apart(&before, &after) <= 1, "{what}: pixel {at} was {before:?} and is {after:?}");
        } else {
            assert!(after != paper && apart(&before, &after) <= 48, "{what}: pixel {at} was {before:?} and is {after:?}");
        }
        covered += usize::from(before != paper);
    }
    assert!(covered > 0, "{what}: no letters");
}

/// The pixels, as `(x, y)`, in which two pictures differ.
fn changed_pixels(a: &[u8], b: &[u8]) -> Vec<(i64, i64)> {
    let width = W as usize;
    a.as_chunks::<4>()
        .0
        .iter()
        .zip(b.as_chunks::<4>().0)
        .enumerate()
        .filter(|(_, (a, b))| a != b)
        .map(|(at, _)| ((at % width) as i64, (at / width) as i64))
        .collect()
}

/// A new layer, the active one, filled with `colour` in the rectangle `[x, y, width, height]`.
fn block(doc: &mut PhotoDocument, name: &str, rect: [i64; 4], colour: &str) -> i64 {
    run(doc, "layer.new.layer", json!({ "name": name }));
    run(doc, "select.rect", json!({ "x": rect[0], "y": rect[1], "width": rect[2], "height": rect[3] }));
    run(doc, "edit.fill", json!({ "color": {"rgb": colour} }));
    run(doc, "edit.deselectAll", json!({}));
    active(doc)
}

/// Every layer as inspect reports it, top first, a group's layers right after the group.
fn every_layer(state: &Value) -> Vec<Value> {
    fn walk(layers: &Value, out: &mut Vec<Value>) {
        for layer in layers.as_array().into_iter().flatten() {
            out.push(layer.clone());
            walk(&layer["children"], out);
        }
    }
    let mut out = Vec::new();
    walk(&state["layers"], &mut out);
    out
}

/// Layer `id` as inspect reports it, in a group or not.
fn layer_of(doc: &PhotoDocument, id: i64) -> Value {
    let state = inspect(doc);
    every_layer(&state).into_iter().find(|layer| layer["id"] == id).unwrap_or_else(|| panic!("no layer {id}: {state}"))
}

/// The id of the layer named `name`, in a group or not.
fn id_of(doc: &PhotoDocument, name: &str) -> i64 {
    let state = inspect(doc);
    every_layer(&state)
        .iter()
        .find(|layer| layer["name"] == name)
        .and_then(|layer| layer["id"].as_i64())
        .unwrap_or_else(|| panic!("no layer {name}: {state}"))
}

/// The names of the layers `layers` holds (a document's or a group's), top first.
fn names_in(layers: &Value) -> Vec<String> {
    layers.as_array().unwrap().iter().map(|layer| layer["name"].as_str().unwrap().to_owned()).collect()
}

/// A path as a PSD path record stores it: each point's x and y as a fraction of the canvas's
/// width and height in 8.24 fixed point, so `13.0` comes back as `12.999999…` on a 48 px canvas.
/// Each coordinate is replaced by that fixed-point number.
fn psd_path_precision(path: &mut Value, (width, height): (u64, u64)) {
    for knot in path["subpaths"].as_array_mut().into_iter().flatten().flat_map(|subpath| subpath["knots"].as_array_mut().into_iter().flatten()) {
        for point in ["anchor", "in", "out"] {
            if let Some([x, y]) = knot[point].as_array_mut().map(Vec::as_mut_slice) {
                for (value, side) in [(x, width), (y, height)] {
                    *value = json!((value.as_f64().unwrap() / side as f64 * f64::from(1 << 24)).round() as i64);
                }
            }
        }
    }
}

/// Every layer, in a group or not: as inspect reports it, with the names of the layers a group
/// holds in their order (`lasting` compares the members of the top level's layers alone), and what
/// inspect leaves out, as the read commands answer it: the layer style's settings
/// (`layer.layerStyle.get`), the vector mask (`layer.vectorMask.info`) and a shape layer's path
/// (`shape.info`), with paths at the precision a PSD keeps (`psd_path_precision`). One entry per
/// layer, in `every_layer`'s order, each session id replaced by the layer's place in it.
fn editable_state(doc: &mut PhotoDocument) -> Value {
    let size = size_of(doc);
    let layers = every_layer(&inspect(doc));
    let position = |id: &Value| layers.iter().position(|layer| layer["id"] == *id).map_or(Value::Null, |at| json!(at));
    let entries = layers
        .iter()
        .map(|layer| {
            let id = &layer["id"];
            let mut inspected = layer.clone();
            let members = inspected.as_object_mut().unwrap();
            // As `lasting` leaves it out.
            members.remove("smartSource");
            if let Some(children) = members.remove("children") {
                members.insert("holds".into(), json!(names_in(&children)));
            }
            renumber(&mut inspected, &position);
            let mut entry = json!({
                "inspected": inspected,
                "style": run(doc, "layer.layerStyle.get", json!({ "layer": id })),
                "vectorMask": run(doc, "layer.vectorMask.info", json!({ "layer": id })),
            });
            if layer["kind"] == "shape" {
                entry["shape"] = run(doc, "shape.info", json!({ "layer": id }));
            }
            for answer in entry.as_object_mut().unwrap().values_mut() {
                answer.as_object_mut().map(|answer| answer.remove("layer"));
                if answer["path"].is_object() {
                    psd_path_precision(&mut answer["path"], size);
                }
            }
            entry
        })
        .collect();
    Value::Array(entries)
}

/// `assert_round_trip`, and every layer with what inspect leaves out of it (`editable_state`): the
/// reopened file must answer the same, and a second save of it must give the same picture.
fn assert_editable_round_trip(doc: &mut PhotoDocument) {
    assert_round_trip(doc);
    let mut reopened = reopen(doc);
    let mut changed = Vec::new();
    differences("", &editable_state(doc), &editable_state(&mut reopened), &mut changed);
    assert!(changed.is_empty(), "the layers, their styles, vector masks and shapes after saving and reopening:\n{}", changed.join("\n"));
    assert!(composite(&reopen(&reopened)) == composite(doc), "the composite after a second save of the reopened file");
}

#[test]
fn grouped_moved_and_locked_layers_survive_save_and_reopen() {
    let mut doc = new_doc();
    let a = block(&mut doc, "A", [2, 2, 12, 10], "#cc3322");
    let b = block(&mut doc, "B", [16, 4, 12, 10], "#22aa44");
    let c = block(&mut doc, "C", [30, 6, 12, 10], "#2244cc");
    let d = block(&mut doc, "D", [44, 8, 12, 10], "#ccaa22");
    // Group Layers and Group from Layers group the selected layers; Ungroup Layers undoes the second.
    select_layers(&mut doc, &[a, b]);
    run(&mut doc, "layer.groupLayers", json!({ "name": "Pair" }));
    let pair = id_of(&doc, "Pair");
    assert_eq!(names_in(&layer_of(&doc, pair)["children"]), ["B", "A"]);
    select_layers(&mut doc, &[c, d]);
    run(&mut doc, "layer.new.groupFromLayers", json!({ "name": "Second" }));
    let second = id_of(&doc, "Second");
    assert_eq!(names_in(&layer_of(&doc, second)["children"]), ["D", "C"]);
    select_layers(&mut doc, &[second]);
    run(&mut doc, "layer.ungroupLayers", json!({ "layer": second }));
    assert_eq!(names_in(&inspect(&doc)["layers"]), ["D", "C", "Pair", "Background"]);
    // A collapsed group.
    run(&mut doc, "layer.setExpanded", json!({ "layer": pair, "expanded": false }));
    assert_eq!(layer_of(&doc, pair)["expanded"], false);
    // D moved into the group; a copy of C placed above A.
    run(&mut doc, "layer.moveTo", json!({ "layer": d, "referenceLayer": pair, "position": "into" }));
    run(&mut doc, "layer.moveTo", json!({ "layer": c, "referenceLayer": a, "copy": true }));
    assert_eq!(names_in(&layer_of(&doc, pair)["children"]), ["D", "B", "C copy", "A"]);
    // C moved and renamed.
    run(&mut doc, "layer.translate", json!({ "layer": c, "dx": 3, "dy": 20 }));
    assert_eq!(area_of(&doc, c)[..2], [33, 26]);
    run(&mut doc, "layer.renameLayer", json!({ "layer": c, "name": "Moved C" }));
    assert_eq!(layer_of(&doc, c)["name"], "Moved C");
    // Locked layers.
    select_layers(&mut doc, &[d]);
    run(&mut doc, "layer.lockLayers", json!({ "pixels": true, "position": true }));
    let locks = &layer_of(&doc, d)["locks"];
    assert_eq!((locks["pixels"].clone(), locks["position"].clone()), (json!(true), json!(true)), "{locks}");
    // A layer's effect hidden.
    run(&mut doc, "layer.layerStyle.dropShadow", json!({ "layer": b, "distance": 3, "size": 2 }));
    run(&mut doc, "layer.setEffectsVisible", json!({ "layer": b, "index": 0, "hidden": true }));
    assert_eq!(layer_of(&doc, b)["effects"]["items"][0]["hidden"], true);
    // A layer deleted, and the hidden layers deleted.
    let spare = block(&mut doc, "Spare", [4, 30, 8, 8], "#808080");
    run(&mut doc, "layer.delete", json!({ "layer": spare }));
    let hidden = block(&mut doc, "Hidden", [14, 30, 8, 8], "#404040");
    run(&mut doc, "layer.hideLayers", json!({ "layer": hidden }));
    assert_eq!(layer_of(&doc, hidden)["hidden"], true);
    run(&mut doc, "layer.delete.hiddenLayers", json!({}));
    let names: Vec<Value> = every_layer(&inspect(&doc)).iter().map(|layer| layer["name"].clone()).collect();
    assert!(!names.contains(&json!("Spare")) && !names.contains(&json!("Hidden")), "{names:?}");
    // Show Only This Layer hides every other layer; Show Layers shows one of them again.
    run(&mut doc, "layer.showOnly", json!({ "layer": c }));
    assert_eq!(layer_of(&doc, pair)["hidden"], true);
    run(&mut doc, "layer.showLayers", json!({ "layer": pair }));
    assert_eq!((layer_of(&doc, pair)["hidden"].clone(), layer_of(&doc, c)["hidden"].clone()), (json!(false), json!(false)));
    assert_eq!(layer(&inspect(&doc), "Background")["hidden"], true);
    select_top(&mut doc);
    assert_editable_round_trip(&mut doc);
}

#[test]
fn merged_stamped_and_lifted_layers_survive_save_and_reopen() {
    let mut doc = new_doc();
    // Layer From Background: the Background becomes a normal layer.
    run(&mut doc, "layer.new.layerFromBackground", json!({}));
    let base = layer(&inspect(&doc), "Layer 0").clone();
    assert_eq!((base["locks"]["position"].clone(), base["locks"]["transparentPixels"].clone()), (json!(false), json!(false)), "{base}");
    // Merge Down.
    let lower = block(&mut doc, "Lower", [2, 2, 10, 8], "#cc3322");
    let upper = block(&mut doc, "Upper", [8, 6, 10, 8], "#2244cc");
    run(&mut doc, "layer.mergeDown", json!({ "layer": upper }));
    assert_eq!(area_of(&doc, lower), [2, 2, 16, 12]);
    // Merge Layers merges the selected layers into one.
    let first = block(&mut doc, "First", [22, 2, 6, 6], "#22aa44");
    let second = block(&mut doc, "Second", [26, 6, 6, 6], "#aa22aa");
    let count = inspect(&doc)["layers"].as_array().unwrap().len();
    select_layers(&mut doc, &[first, second]);
    run(&mut doc, "layer.mergeLayers", json!({}));
    assert_eq!(inspect(&doc)["layers"].as_array().unwrap().len(), count - 1);
    assert_eq!(area_of(&doc, active(&doc)), [22, 2, 10, 10]);
    // Stamp Down merges a copy of the active layer into the layer below and keeps the original.
    let under = block(&mut doc, "Under", [36, 2, 6, 6], "#ccaa22");
    let over = block(&mut doc, "Over", [40, 6, 6, 6], "#22aacc");
    run(&mut doc, "layer.stampDown", json!({}));
    assert_eq!(area_of(&doc, under), [36, 2, 10, 10]);
    assert_eq!(area_of(&doc, over), [40, 6, 6, 6]);
    // Layer via Copy and Layer via Cut lift the selected part of a layer onto a new layer.
    let source = block(&mut doc, "Source", [2, 20, 20, 10], "#663399");
    run(&mut doc, "select.rect", json!({ "x": 2, "y": 20, "width": 8, "height": 10 }));
    let copied = run(&mut doc, "layer.new.layerViaCopy", json!({}))["layer"].as_i64().unwrap();
    assert_eq!((area_of(&doc, copied), area_of(&doc, source)), ([2, 20, 8, 10], [2, 20, 20, 10]));
    select_layers(&mut doc, &[source]);
    run(&mut doc, "select.rect", json!({ "x": 14, "y": 20, "width": 8, "height": 10 }));
    let cut = run(&mut doc, "layer.new.layerViaCut", json!({}))["layer"].as_i64().unwrap();
    assert_eq!((area_of(&doc, cut), area_of(&doc, source)), ([14, 20, 8, 10], [2, 20, 12, 10]));
    // Remove Background masks a layer to its subject.
    let subject = block(&mut doc, "Subject", [30, 20, 14, 14], "#dd4411");
    let answer = run(&mut doc, "layer.removeBackground", json!({ "layer": subject }));
    assert_eq!(layer_of(&doc, subject)["hasMask"], true, "{answer}");
    // Stamp Visible merges every visible layer into a new layer above the active one.
    let (before, count) = (composite(&doc), inspect(&doc)["layers"].as_array().unwrap().len());
    let stamped = run(&mut doc, "layer.stampVisible", json!({}))["layer"].as_i64().unwrap();
    assert_eq!(inspect(&doc)["layers"].as_array().unwrap().len(), count + 1);
    assert_eq!(area_of(&doc, stamped), [0, 0, W as i64, H as i64]);
    run(&mut doc, "layer.showOnly", json!({ "layer": stamped }));
    assert!(composite(&doc) == before, "the stamped layer alone is the picture");
    run(&mut doc, "edit.undo", json!({}));
    // A layer-based slice; the file's slices are compared after the reopen.
    let sliced = block(&mut doc, "Sliced", [48, 30, 10, 10], "#118844");
    let answer = run(&mut doc, "layer.newLayerBasedSlice", json!({ "layer": sliced, "name": "button" }));
    let slices = |doc: &mut PhotoDocument| {
        let mut slices = run(doc, "slice.list", json!({}));
        for slice in slices["slices"].as_array_mut().unwrap() {
            let slice = slice.as_object_mut().unwrap();
            let named = slice.get("layer").and_then(Value::as_i64).map(|id| layer_of(doc, id)["name"].clone());
            slice.insert("layer".into(), named.unwrap_or(Value::Null));
        }
        slices
    };
    let listed = slices(&mut doc);
    assert!(listed["slices"].as_array().unwrap().iter().any(|slice| slice["layer"] == "Sliced" && slice["origin"] == "layer"), "{answer} {listed}");
    // Auto-Select's list of the layers with pixels at a point only reads: the reopened file gives
    // the same names.
    let picked = |doc: &mut PhotoDocument| {
        let answer = run(doc, "layer.pickAt", json!({ "x": 50, "y": 32, "select": false, "list": true }));
        answer["layers"].as_array().unwrap().iter().map(|layer| layer["name"].clone()).collect::<Vec<_>>()
    };
    let names = picked(&mut doc);
    assert_eq!(names.first(), Some(&json!("Sliced")), "{names:?}");
    select_top(&mut doc);
    assert_editable_round_trip(&mut doc);
    let mut reopened = reopen(&doc);
    assert_eq!(slices(&mut reopened), listed, "the slices after saving and reopening");
    assert_eq!(picked(&mut reopened), names, "Auto-Select's list after saving and reopening");
}

#[test]
fn merged_visible_and_flattened_images_survive_save_and_reopen() {
    // Each on a document of its own: both merge the whole image.
    for (command, left) in [("layer.mergeVisible", 2), ("layer.flattenImage", 1)] {
        let mut doc = new_doc();
        block(&mut doc, "A", [4, 4, 20, 14], "#cc3322");
        block(&mut doc, "B", [14, 10, 20, 14], "#2244cc");
        let hidden = block(&mut doc, "Hidden", [30, 20, 20, 14], "#22aa44");
        run(&mut doc, "layer.hideLayers", json!({ "layer": hidden }));
        let before = composite(&doc);
        run(&mut doc, command, json!({}));
        let state = inspect(&doc);
        assert_eq!(state["layers"].as_array().unwrap().len(), left, "{command}: {state}");
        assert!(composite(&doc) == before, "{command} keeps the picture");
        select_top(&mut doc);
        assert_round_trip(&mut doc);
    }
}

#[test]
fn layers_copied_to_another_document_survive_save_and_reopen() {
    let mut doc = new_doc();
    let art = paint_cell(&mut doc, "Art", 5);
    let from = area_of(&doc, art);
    run(&mut doc, "layer.layerStyle.stroke", json!({ "layer": art, "width": 1, "color": {"rgb": "#000000"} }));
    run(&mut doc, "file.new", json!({ "width": W, "height": H, "background": "white", "name": "art.psd" }));
    let answer = run(&mut doc, "layer.copyToDocument", json!({ "document": 1, "source": 0, "layers": [art], "offset": [4, 2] }));
    assert_eq!(answer["document"], 1, "{answer}");
    // The destination is the active document now, with a copy of the layer moved by the offset.
    let copy = id_of(&doc, "Art");
    assert_eq!(area_of(&doc, copy), [from[0] + 4, from[1] + 2, from[2], from[3]]);
    assert_eq!(layer_of(&doc, copy)["effects"]["items"][0]["kind"], "stroke");
    select_top(&mut doc);
    assert_editable_round_trip(&mut doc);
}

/// The names of group `id`'s layers, top first.
fn children_of(doc: &PhotoDocument, id: i64) -> Vec<String> {
    names_in(&layer_of(doc, id)["children"])
}

#[test]
fn arranged_layers_survive_save_and_reopen() {
    let mut doc = new_doc();
    // Overlapping layers in a group, so that every move changes the picture and none passes the
    // Background.
    let a = block(&mut doc, "A", [4, 4, 24, 18], "#cc3322");
    let b = block(&mut doc, "B", [14, 10, 24, 18], "#22aa44");
    let c = block(&mut doc, "C", [24, 16, 24, 18], "#2244cc");
    select_layers(&mut doc, &[a, b, c]);
    run(&mut doc, "layer.groupLayers", json!({ "name": "Stack" }));
    let stack = id_of(&doc, "Stack");
    for (command, id, order) in [
        ("arrange.bringForward", a, ["C", "A", "B"]),
        ("arrange.sendBackward", c, ["A", "C", "B"]),
        ("arrange.bringToFront", b, ["B", "A", "C"]),
        ("arrange.sendToBack", b, ["A", "C", "B"]),
    ] {
        let before = composite(&doc);
        run(&mut doc, command, json!({ "layer": id }));
        assert_eq!(children_of(&doc, stack), order, "{command}");
        assert!(composite(&doc) != before, "{command} changes the picture");
    }
    select_layers(&mut doc, &[a, b, c]);
    run(&mut doc, "arrange.reverse", json!({}));
    assert_eq!(children_of(&doc, stack), ["B", "C", "A"]);
    select_top(&mut doc);
    assert_editable_round_trip(&mut doc);
}

/// A new document with three blocks of different sizes, apart from each other, all selected:
/// what the align and distribute commands move.
fn three_blocks() -> (PhotoDocument, [i64; 3]) {
    let mut doc = new_doc();
    let ids = [
        block(&mut doc, "Small", [4, 4, 10, 8], "#cc3322"),
        block(&mut doc, "Wide", [24, 14, 14, 12], "#22aa44"),
        block(&mut doc, "Tall", [46, 26, 6, 20], "#2244cc"),
    ];
    select_layers(&mut doc, &ids);
    (doc, ids)
}

/// What an align command lines up, from a layer's `[x, y, width, height]`.
type Edge = fn([i64; 4]) -> i64;

#[test]
fn aligned_layers_survive_save_and_reopen() {
    // Each on a document of its own. The edge (or twice the centre) each command lines up.
    let edges: [(&str, Edge); 6] = [
        ("layer.align.topEdges", |a| 2 * a[1]),
        ("layer.align.verticalCenters", |a| 2 * a[1] + a[3]),
        ("layer.align.bottomEdges", |a| 2 * (a[1] + a[3])),
        ("layer.align.leftEdges", |a| 2 * a[0]),
        ("layer.align.horizontalCenters", |a| 2 * a[0] + a[2]),
        ("layer.align.rightEdges", |a| 2 * (a[0] + a[2])),
    ];
    for (command, edge) in edges {
        let (mut doc, ids) = three_blocks();
        let answer = run(&mut doc, command, json!({}));
        assert!(answer["moved"].as_u64() >= Some(2), "{command} moves the layers not on that line: {answer}");
        let lined = ids.map(|id| edge(area_of(&doc, id)));
        assert!(lined.iter().max().unwrap() - lined.iter().min().unwrap() <= 1, "{command} lines the layers up: {lined:?}");
        select_top(&mut doc);
        assert_round_trip(&mut doc);
    }
}

#[test]
fn distributed_layers_survive_save_and_reopen() {
    // Each on a document of its own. The outer two blocks stay and the middle one, 14 × 12 px, goes
    // where its edge or centre is halfway between theirs, or where the gaps are equal: to another
    // place for each command.
    for (command, left, top) in [
        ("layer.distribute.topEdges", 24, 15),
        ("layer.distribute.verticalCenters", 24, 16),
        ("layer.distribute.bottomEdges", 24, 17),
        ("layer.distribute.leftEdges", 25, 14),
        ("layer.distribute.horizontalCenters", 22, 14),
        ("layer.distribute.rightEdges", 19, 14),
        ("layer.distribute.horizontally", 23, 14),
        ("layer.distribute.vertically", 24, 13),
    ] {
        let (mut doc, ids) = three_blocks();
        assert_eq!(run(&mut doc, command, json!({}))["moved"], 1, "{command}");
        assert_eq!(ids.map(|id| area_of(&doc, id)), [[4, 4, 10, 8], [left, top, 14, 12], [46, 26, 6, 20]], "{command}");
        select_top(&mut doc);
        assert_round_trip(&mut doc);
    }
}

#[test]
fn layer_mask_edits_survive_save_and_reopen() {
    let mut doc = new_doc();
    // Reveal All and Hide All.
    let revealed = paint_cell(&mut doc, "Reveal All", 0);
    run(&mut doc, "layer.layerMask.revealAll", json!({ "layer": revealed }));
    assert_eq!(layer_of(&doc, revealed)["hasMask"], true);
    let hidden = paint_cell(&mut doc, "Hide All", 1);
    let before = composite(&doc);
    run(&mut doc, "layer.layerMask.hideAll", json!({ "layer": hidden }));
    assert_eq!(layer_of(&doc, hidden)["hasMask"], true);
    assert!(composite(&doc) != before, "Hide All hides the layer");
    // A mask deleted.
    let deleted = paint_cell(&mut doc, "Deleted", 2);
    run(&mut doc, "layer.layerMask.hideAll", json!({ "layer": deleted }));
    run(&mut doc, "layer.layerMask.delete", json!({ "layer": deleted }));
    assert_eq!(layer_of(&doc, deleted)["hasMask"], false);
    // A mask disabled, and a mask unlinked from its layer.
    let disabled = paint_cell(&mut doc, "Disabled", 3);
    run(&mut doc, "layer.layerMask.hideAll", json!({ "layer": disabled }));
    let masked = composite(&doc);
    run(&mut doc, "layer.layerMask.enabled", json!({ "layer": disabled, "enabled": false }));
    assert_eq!(layer_of(&doc, disabled)["maskEnabled"], false);
    assert!(composite(&doc) != masked, "the disabled mask no longer hides the layer");
    let unlinked = paint_cell(&mut doc, "Unlinked", 4);
    run(&mut doc, "layer.layerMask.revealAll", json!({ "layer": unlinked }));
    run(&mut doc, "layer.layerMask.linked", json!({ "layer": unlinked, "linked": false }));
    assert_eq!(layer_of(&doc, unlinked)["maskLinked"], false);
    // A mask applied: the layer loses its mask and keeps only what the mask showed (the left half
    // of its cell), so the picture stays as it was with the mask.
    let applied = paint_cell(&mut doc, "Applied", 5);
    let unmasked = composite(&doc);
    select_left_half(&mut doc, 5);
    run(&mut doc, "layer.layerMask.revealSelection", json!({ "layer": applied }));
    run(&mut doc, "edit.deselectAll", json!({}));
    let masked = composite(&doc);
    assert!(masked != unmasked, "the mask hides the right half");
    run(&mut doc, "layer.layerMask.apply", json!({ "layer": applied }));
    assert_eq!(layer_of(&doc, applied)["hasMask"], false);
    assert!(composite(&doc) == masked, "the applied mask's hidden half is gone from the layer");
    // Hide Selection: a mask that hides the selected left half of the cell.
    let hide_selection = paint_cell(&mut doc, "Hide Selection", 6);
    select_left_half(&mut doc, 6);
    let before = composite(&doc);
    run(&mut doc, "layer.layerMask.hideSelection", json!({ "layer": hide_selection }));
    run(&mut doc, "edit.deselectAll", json!({}));
    assert_eq!(layer_of(&doc, hide_selection)["hasMask"], true);
    assert!(composite(&doc) != before, "Hide Selection hides part of the layer");
    // From Transparency: the layer's transparency becomes its mask.
    // The picture stays, and without the mask the layer's pixels, opaque now, cover more of it.
    let transparency = paint_cell(&mut doc, "From Transparency", 7);
    let before = composite(&doc);
    run(&mut doc, "layer.layerMask.fromTransparency", json!({ "layer": transparency }));
    assert_eq!(layer_of(&doc, transparency)["hasMask"], true);
    assert!(apart(&composite(&doc), &before) <= 1, "the mask shows what the transparency showed");
    run(&mut doc, "layer.layerMask.enabled", json!({ "layer": transparency, "enabled": false }));
    assert!(apart(&composite(&doc), &before) > 32, "the transparency is in the mask, no longer in the layer");
    run(&mut doc, "layer.layerMask.enabled", json!({ "layer": transparency, "enabled": true }));
    // Mask All Objects masks a layer to the objects it finds.
    let objects = block(&mut doc, "Objects", [6, 26, 14, 14], "#dd4411");
    let answer = run(&mut doc, "layer.maskAllObjects", json!({ "layer": objects }));
    assert_eq!(layer_of(&doc, objects)["hasMask"], true, "{answer}");
    // A clipping mask, which shows a layer that fills the cell only where the one below it has
    // pixels, released.
    paint_cell(&mut doc, "Base", 10);
    let (x, y) = cell_at(10);
    let released = block(&mut doc, "Released", [x, y, CELL_W, CELL_H], "#663399");
    let before = composite(&doc);
    run(&mut doc, "layer.addClippingMask", json!({ "layer": released }));
    assert_eq!(layer_of(&doc, released)["clipped"], true);
    let clipped = composite(&doc);
    assert_eq!((at(&clipped, x, y), at(&clipped, x + 8, y + 6)), ([255; 3], at(&before, x + 8, y + 6)));
    run(&mut doc, "layer.releaseClippingMask", json!({ "layer": released }));
    assert_eq!(layer_of(&doc, released)["clipped"], false);
    assert!(composite(&doc) == before, "the released layer fills the cell again");
    select_top(&mut doc);
    assert_round_trip(&mut doc);
}

/// A triangle inside `cell`, as a path.
fn triangle(cell: usize) -> Value {
    let (x, y) = cell_at(cell);
    json!({ "subpaths": [{ "closed": true, "knots": [[x + 1, y + 1], [x + 15, y + 1], [x + 8, y + 11]] }] })
}

#[test]
fn vector_masks_survive_save_and_reopen() {
    let mut doc = new_doc();
    let info = |doc: &mut PhotoDocument, id: i64| run(doc, "layer.vectorMask.info", json!({ "layer": id }));
    // Add Vector Mask with a path, from the work path, and as the current path.
    let added = paint_cell(&mut doc, "Added", 0);
    let before = composite(&doc);
    run(&mut doc, "layer.vectorMask.add", json!({ "layer": added, "path": triangle(0) }));
    assert!(info(&mut doc, added)["path"]["subpaths"].is_array());
    assert!(composite(&doc) != before, "the vector mask hides part of the layer");
    run(&mut doc, "path.set", json!({ "name": "work", "path": triangle(1) }));
    let from_path = paint_cell(&mut doc, "From Path", 1);
    run(&mut doc, "layer.vectorMask.fromPath", json!({ "layer": from_path }));
    assert!(info(&mut doc, from_path)["path"]["subpaths"].is_array());
    run(&mut doc, "path.set", json!({ "name": "work", "path": triangle(2) }));
    let current = paint_cell(&mut doc, "Current Path", 2);
    run(&mut doc, "layer.vectorMask.currentPath", json!({ "layer": current }));
    assert!(info(&mut doc, current)["path"]["subpaths"].is_array());
    // Reveal All and Hide All.
    let revealed = paint_cell(&mut doc, "Reveal All", 3);
    run(&mut doc, "layer.vectorMask.revealAll", json!({ "layer": revealed }));
    assert!(info(&mut doc, revealed)["enabled"] == true);
    let hidden = paint_cell(&mut doc, "Hide All", 4);
    let before = composite(&doc);
    run(&mut doc, "layer.vectorMask.hideAll", json!({ "layer": hidden }));
    assert_eq!(info(&mut doc, hidden)["path"]["inverted"], true);
    assert!(composite(&doc) != before, "Hide All hides the layer");
    // A vector mask edited: its density and feather.
    let edited = paint_cell(&mut doc, "Edited", 5);
    run(&mut doc, "layer.vectorMask.add", json!({ "layer": edited, "path": triangle(5) }));
    run(&mut doc, "layer.vectorMask.edit", json!({ "layer": edited, "density": 0.6, "feather": 1.5 }));
    let edit = info(&mut doc, edited);
    assert!(edit["density"] == 0.6 && edit["feather"] == 1.5, "{edit}");
    // A vector mask disabled, one unlinked, and one deleted.
    let disabled = paint_cell(&mut doc, "Disabled", 6);
    run(&mut doc, "layer.vectorMask.add", json!({ "layer": disabled, "path": triangle(6) }));
    run(&mut doc, "layer.vectorMask.enabled", json!({ "layer": disabled, "enabled": false }));
    assert_eq!(info(&mut doc, disabled)["enabled"], false);
    let unlinked = paint_cell(&mut doc, "Unlinked", 7);
    run(&mut doc, "layer.vectorMask.add", json!({ "layer": unlinked, "path": triangle(7) }));
    run(&mut doc, "layer.vectorMask.linked", json!({ "layer": unlinked, "linked": false }));
    assert_eq!(info(&mut doc, unlinked)["linked"], false);
    let deleted = paint_cell(&mut doc, "Deleted", 8);
    run(&mut doc, "layer.vectorMask.add", json!({ "layer": deleted, "path": triangle(8) }));
    run(&mut doc, "layer.vectorMask.delete", json!({ "layer": deleted }));
    assert!(info(&mut doc, deleted)["vectorMask"].is_null() && info(&mut doc, deleted).get("path").is_none());
    select_top(&mut doc);
    // Vector Mask Info only reads: `assert_editable_round_trip` compares its answers for every
    // layer.
    assert_editable_round_trip(&mut doc);
}

/// A 2 × 2 × 2 Color Lookup table in the .cube format that turns blue into red, red into green and
/// green into blue, within 0.2 to 0.8: values that the .cube text a PSD stores keeps exactly.
const ROTATED_LOOK: &str = "TITLE \"Rotated\"\nLUT_3D_SIZE 2\n\
    0.2 0.2 0.2\n0.2 0.8 0.2\n0.2 0.2 0.8\n0.2 0.8 0.8\n\
    0.8 0.2 0.2\n0.8 0.8 0.2\n0.8 0.2 0.8\n0.8 0.8 0.8\n";

/// Every kind of adjustment layer, with settings that are not its defaults.
fn adjustment_layers() -> Vec<(&'static str, Value)> {
    vec![
        ("layer.newAdjustmentLayer.brightnessContrast", json!({ "brightness": 40, "contrast": -10, "legacy": true })),
        ("layer.newAdjustmentLayer.curves", json!({ "points": [[0, 0], [128, 170], [255, 255]], "blue": [[0, 20], [255, 235]] })),
        ("layer.newAdjustmentLayer.exposure", json!({ "exposure": 1.5, "offset": 0.05, "gamma": 1.4 })),
        ("layer.newAdjustmentLayer.vibrance", json!({ "vibrance": 0.8, "saturation": 0.4 })),
        ("layer.newAdjustmentLayer.colorBalance", json!({ "shadows": [10, -5, 0], "midtones": [40, -20, -30], "preserveLuminosity": false })),
        ("layer.newAdjustmentLayer.blackWhite", json!({ "reds": 1.2, "blues": -0.4, "tint": true, "tintColor": {"rgb": "#d0a070"} })),
        ("layer.newAdjustmentLayer.photoFilter", json!({ "color": {"rgb": "#3366cc"}, "density": 0.6, "preserveLuminosity": false })),
        ("layer.newAdjustmentLayer.channelMixer", json!({ "red": [0.4, 0.6, 0, 0], "blue": [0, 0.1, 0.9, 0] })),
        ("layer.newAdjustmentLayer.invert", json!({})),
        ("layer.newAdjustmentLayer.posterize", json!({ "levels": 3 })),
        ("layer.newAdjustmentLayer.threshold", json!({ "level": 110 })),
        (
            "layer.newAdjustmentLayer.gradientMap",
            json!({ "stops": [[0, {"rgb": "#200040"}], [0.5, {"rgb": "#ff0000"}], [1, {"rgb": "#ffe080"}]], "reverse": true }),
        ),
        ("layer.newAdjustmentLayer.selectiveColor", json!({ "method": "absolute", "reds": [0.4, 0, -0.4, 0], "neutrals": [0.2, -0.2, 0, 0] })),
        ("layer.newAdjustmentLayer.colorLookup", json!({ "data": ROTATED_LOOK })),
    ]
}

#[test]
fn adjustment_layers_of_every_kind_survive_save_and_reopen() {
    // Each adjustment layer is masked to a cell of its own (the selection when it is made becomes
    // its mask), over a muted layer in that cell.
    let mut doc = new_doc();
    let mut made = Vec::new();
    for (cell, (command, params)) in adjustment_layers().into_iter().enumerate() {
        paint_muted_cell(&mut doc, command, cell);
        select_cell(&mut doc, cell);
        let before = composite(&doc);
        run(&mut doc, command, params);
        run(&mut doc, "edit.deselectAll", json!({}));
        let id = active(&doc);
        let kind = command.rsplit('.').next().unwrap();
        assert_eq!(layer_of(&doc, id)["adjustmentKind"], kind, "{command}");
        assert!(composite(&doc) != before, "{command} changes the picture");
        made.push(id);
    }
    // Adjustment Properties changes the Brightness/Contrast layer's settings.
    let before = composite(&doc);
    run(&mut doc, "layer.setAdjustment", json!({ "layer": made[0], "brightness": -60 }));
    assert_eq!(layer_of(&doc, made[0])["adjustmentParams"]["brightness"], -60.0);
    assert!(composite(&doc) != before, "the new settings change the picture");
    select_top(&mut doc);
    assert_round_trip(&mut doc);
}

#[test]
fn gradient_pattern_and_solid_fills_survive_save_and_reopen() {
    let mut doc = new_doc();
    // Each fill layer is masked to a cell of its own.
    select_cell(&mut doc, 0);
    run(&mut doc, "layer.newFillLayer.gradient", json!({ "from": {"rgb": "#ff2000"}, "to": {"rgb": "#0020ff"}, "angle": 30, "style": "linear" }));
    let gradient = active(&doc);
    assert!(layer_of(&doc, gradient)["fillContent"]["gradient"].is_object(), "{}", layer_of(&doc, gradient));
    select_cell(&mut doc, 1);
    run(&mut doc, "layer.newFillLayer.pattern", json!({ "scale": 0.5, "angle": 0 }));
    let pattern = active(&doc);
    assert!(layer_of(&doc, pattern)["fillContent"]["pattern"].is_string(), "{}", layer_of(&doc, pattern));
    // A solid colour fill whose colour is changed.
    select_cell(&mut doc, 2);
    run(&mut doc, "layer.newFillLayer.solidColor", json!({ "color": {"rgb": "#204060"} }));
    run(&mut doc, "edit.deselectAll", json!({}));
    let solid = active(&doc);
    let (before, colour) = (composite(&doc), layer_of(&doc, solid)["fillContent"].clone());
    run(&mut doc, "layer.fill.setSolidColor", json!({ "layer": solid, "color": {"rgb": "#e0a020"} }));
    assert_ne!(layer_of(&doc, solid)["fillContent"], colour);
    assert!(composite(&doc) != before, "the new colour changes the picture");
    // Layer Content Options only reads (which editor the layer opens): the reopened file answers
    // the same for each fill layer.
    let names = [gradient, pattern, solid].map(|id| layer_of(&doc, id)["name"].as_str().unwrap().to_owned());
    let editors = |doc: &mut PhotoDocument| -> Vec<Value> {
        names
            .iter()
            .map(|name| {
                let id = id_of(doc, name);
                select_layers(doc, &[id]);
                let answer = run(doc, "layer.layerContentOptions", json!({}));
                assert_eq!(answer["layer"], id, "{answer}");
                answer["editor"].clone()
            })
            .collect()
    };
    let opened = editors(&mut doc);
    assert_eq!(opened, ["fill", "fill", "fill"]);
    select_top(&mut doc);
    assert_round_trip(&mut doc);
    assert_eq!(editors(&mut reopen(&doc)), opened, "Layer Content Options after saving and reopening");
}

/// The effects of layer `id`'s style, as `layer.layerStyle.get` answers them.
fn style_of(doc: &mut PhotoDocument, id: i64) -> Vec<Value> {
    run(doc, "layer.layerStyle.get", json!({ "layer": id }))["items"].as_array().unwrap().clone()
}

/// The kinds of the effects `style_of` answers.
fn effect_kinds(items: &[Value]) -> Vec<&str> {
    items.iter().map(|item| item["kind"].as_str().unwrap()).collect()
}

#[test]
fn layer_effects_survive_save_and_reopen() {
    // Each effect on a layer of its own; the settings are compared after the reopen.
    cell_effects_round_trip(&[
        ("layer.layerStyle.innerShadow", json!({ "color": {"rgb": "#000000"}, "opacity": 0.8, "distance": 3, "choke": 0.2, "size": 3 })),
        ("layer.layerStyle.outerGlow", json!({ "color": {"rgb": "#ffee00"}, "opacity": 0.9, "spread": 0.2, "size": 4 })),
        ("layer.layerStyle.innerGlow", json!({ "color": {"rgb": "#ff00ff"}, "opacity": 0.9, "source": "center", "size": 3 })),
        ("layer.layerStyle.colorOverlay", json!({ "color": {"rgb": "#00aa88"}, "opacity": 0.7 })),
        ("layer.layerStyle.patternOverlay", json!({ "scale": 0.5, "opacity": 0.8 })),
        (
            "layer.layerStyle.bevelEmboss",
            json!({ "style": "innerBevel", "depth": 2, "size": 4, "angle": 60, "altitude": 40, "useGlobalLight": false }),
        ),
        ("layer.layerStyle.satin", json!({ "color": {"rgb": "#002080"}, "opacity": 0.8, "angle": 30, "distance": 4, "size": 3 })),
    ]);
}

/// Runs each layer style command, with its parameters, on a layer painted in a cell of its own,
/// and checks that the layer has that effect and the picture changed; then the whole document,
/// with each effect's settings, must survive saving as PSD and reopening.
fn cell_effects_round_trip(effects: &[(&str, Value)]) {
    let mut doc = new_doc();
    for (cell, (command, params)) in effects.iter().enumerate() {
        let id = paint_cell(&mut doc, command, cell);
        let before = composite(&doc);
        let mut params = params.clone();
        params["layer"] = json!(id);
        run(&mut doc, command, params);
        let kind = command.rsplit('.').next().unwrap();
        assert_eq!(effect_kinds(&style_of(&mut doc, id)), [kind], "{command}");
        assert!(composite(&doc) != before, "{command} changes the picture");
    }
    assert_editable_round_trip(&mut doc);
}

#[test]
fn layer_style_edits_survive_save_and_reopen() {
    let mut doc = new_doc();
    // Edit Layer Style replaces a layer's whole style.
    let replaced = paint_cell(&mut doc, "Replaced", 0);
    run(&mut doc, "layer.layerStyle.colorOverlay", json!({ "layer": replaced, "color": {"rgb": "#00aa88"} }));
    let effects = json!([
        { "kind": "dropShadow", "params": { "distance": 3, "size": 2, "opacity": 0.6 } },
        { "kind": "stroke", "params": { "width": 1, "color": {"rgb": "#ffffff"}, "position": "outside" } },
    ]);
    run(&mut doc, "layer.layerStyle.replace", json!({ "layer": replaced, "effects": effects }));
    assert_eq!(effect_kinds(&style_of(&mut doc, replaced)), ["dropShadow", "stroke"]);
    // A style cleared.
    let cleared = paint_cell(&mut doc, "Cleared", 1);
    run(&mut doc, "layer.layerStyle.colorOverlay", json!({ "layer": cleared, "color": {"rgb": "#00aa88"} }));
    let before = composite(&doc);
    run(&mut doc, "layer.layerStyle.clear", json!({ "layer": cleared }));
    assert_eq!(style_of(&mut doc, cleared), Vec::<Value>::new());
    assert!(composite(&doc) != before, "the cleared style no longer changes the layer");
    // A style copied from one layer and pasted on another, with the copied layer's blend mode.
    let copied = paint_cell(&mut doc, "Copied", 2);
    run(&mut doc, "layer.layerStyle.satin", json!({ "layer": copied, "color": {"rgb": "#002080"}, "distance": 4, "size": 3 }));
    run(&mut doc, "layer.setProps", json!({ "layer": copied, "blend": "multiply" }));
    run(&mut doc, "layer.layerStyle.copyLayerStyle", json!({ "layer": copied }));
    let pasted = paint_cell(&mut doc, "Pasted", 3);
    run(&mut doc, "layer.layerStyle.pasteLayerStyle", json!({ "layer": pasted }));
    assert_eq!(layer_of(&doc, pasted)["blend"], "multiply");
    assert_eq!(style_of(&mut doc, pasted), style_of(&mut doc, copied));
    // Blending Options: blend mode, opacities, Blend If and a knockout.
    let blended = paint_cell(&mut doc, "Blended", 4);
    run(
        &mut doc,
        "layer.layerStyle.blendingOptions",
        json!({ "layer": blended, "blend": "screen", "opacity": 0.75, "fillOpacity": 0.5, "blendIf": { "channel": "gray", "thisLayer": [30, 220] }, "knockout": "shallow" }),
    );
    // Opacity and fill are kept in steps of 1/255, as a PSD stores them, so each is within one step.
    let state = layer_of(&doc, blended);
    let near = |key: &str, value: f64| (state[key].as_f64().unwrap() - value).abs() <= 1.0 / 255.0;
    assert!(state["blend"] == "screen" && near("opacity", 0.75) && near("fillOpacity", 0.5), "{state}");
    assert!(state["blendIf"].is_array() && state["advancedBlending"].is_object(), "{state}");
    // Global Light moves the shadow of a layer that uses it.
    let lit = paint_cell(&mut doc, "Lit", 5);
    run(&mut doc, "layer.layerStyle.dropShadow", json!({ "layer": lit, "distance": 3, "size": 1, "useGlobalLight": true }));
    let before = composite(&doc);
    let light = run(&mut doc, "layer.layerStyle.globalLight", json!({ "angle": 30, "altitude": 50 }));
    assert!(light["angle"] == 30.0 && light["altitude"] == 50.0, "{light}");
    assert!(composite(&doc) != before, "the shadow follows the global light");
    // Create Layers turns each effect into a layer of its own.
    let converted = paint_cell(&mut doc, "Converted", 6);
    run(&mut doc, "layer.layerStyle.dropShadow", json!({ "layer": converted, "distance": 2, "size": 1 }));
    run(&mut doc, "layer.layerStyle.innerGlow", json!({ "layer": converted, "color": {"rgb": "#ff00ff"}, "size": 3 }));
    select_layers(&mut doc, &[converted]);
    let (before, state) = (composite(&doc), inspect(&doc));
    let (x, y) = cell_at(6);
    let answer = run(&mut doc, "layer.layerStyle.convertToLayer", json!({ "layer": converted }));
    assert_eq!(answer["layers"], 2, "{answer}");
    let made: Vec<i64> = inspect(&doc)["layers"].as_array().unwrap().iter().filter_map(|layer| layer["id"].as_i64()).collect();
    let made: Vec<i64> = made.into_iter().filter(|id| !state["layers"].as_array().unwrap().iter().any(|layer| layer["id"] == *id)).collect();
    assert_eq!(made.len(), 2, "{made:?}");
    assert_eq!(style_of(&mut doc, converted), Vec::<Value>::new());
    let shown = composite(&doc);
    // The layers look as the effects did, but where the layer covers a pixel in part: a drop shadow
    // shows through there, the layer made of it is cut out under the layer.
    for (px, py) in [(8, 6), (7, 5), (9, 7), (1, 11), (15, 1)] {
        let (shown, before) = (at(&shown, x + px, y + py), at(&before, x + px, y + py));
        assert!(apart(&shown, &before) <= 2, "at {px}, {py}: {shown:?} was {before:?}");
    }
    for id in &made {
        run(&mut doc, "layer.hideLayers", json!({ "layer": id }));
    }
    let far = |a: &[u8]| a.iter().zip(&before).map(|(a, b)| u64::from(a.abs_diff(*b))).sum::<u64>();
    let bare = far(&composite(&doc));
    assert!(far(&shown) * 4 < bare, "the layers differ from the effects by {}, no effects by {bare}", far(&shown));
    for id in &made {
        run(&mut doc, "layer.showLayers", json!({ "layer": id }));
    }
    assert!(composite(&doc) == shown);
    for id in made {
        run(&mut doc, "layer.hideLayers", json!({ "layer": id }));
        assert!(composite(&doc) != shown, "layer {id} holds an effect: {}", layer_of(&doc, id));
        run(&mut doc, "layer.showLayers", json!({ "layer": id }));
    }
    // Scale Effects doubles the active layer's effect sizes.
    let scaled = paint_cell(&mut doc, "Scaled", 7);
    run(&mut doc, "layer.layerStyle.dropShadow", json!({ "layer": scaled, "distance": 2, "size": 2 }));
    select_layers(&mut doc, &[scaled]);
    run(&mut doc, "layer.layerStyle.scaleEffects", json!({ "scale": 2 }));
    let shadow = &style_of(&mut doc, scaled)[0]["params"];
    assert!(shadow["distance"] == 4.0 && shadow["size"] == 4.0, "{shadow}");
    // Move Layer Effects moves a layer's effects onto another layer.
    let from = paint_cell(&mut doc, "Effects From", 8);
    run(&mut doc, "layer.layerStyle.satin", json!({ "layer": from, "color": {"rgb": "#802000"}, "distance": 3, "size": 2 }));
    let to = paint_cell(&mut doc, "Effects To", 9);
    run(&mut doc, "layer.layerStyle.transferEffects", json!({ "from": from, "to": to }));
    assert_eq!((style_of(&mut doc, from), effect_kinds(&style_of(&mut doc, to))), (Vec::<Value>::new(), vec!["satin"]));
    // Layer Style Default only reads (the factory defaults here): a reopened file answers the same.
    let defaults = run(&mut doc, "layer.layerStyle.defaultFor", json!({ "kind": "dropShadow" }));
    assert_eq!(defaults["user"], false, "{defaults}");
    select_top(&mut doc);
    assert_editable_round_trip(&mut doc);
    let mut reopened = reopen(&doc);
    assert_eq!(run(&mut reopened, "layer.layerStyle.defaultFor", json!({ "kind": "dropShadow" })), defaults);
    // Global Light answers the angle and altitude the document has, those it is not given kept. No
    // effect here draws with the altitude.
    assert_eq!(run(&mut reopened, "layer.layerStyle.globalLight", json!({})), light, "the global light after saving and reopening");
    // Hide All Effects; the document is saved and reopened with every style hidden, then Show All
    // Effects shows them again.
    let before = composite(&doc);
    run(&mut doc, "layer.layerStyle.hideAllEffects", json!({}));
    assert_eq!(layer_of(&doc, replaced)["effects"]["hidden"], true);
    assert!(composite(&doc) != before, "hidden effects no longer change the picture");
    assert_editable_round_trip(&mut doc);
    run(&mut doc, "layer.layerStyle.showAllEffects", json!({}));
    assert_eq!(layer_of(&doc, replaced)["effects"]["hidden"], false);
    assert!(composite(&doc) == before, "the effects are shown again");
    assert_editable_round_trip(&mut doc);
}

#[test]
fn rasterized_layers_survive_save_and_reopen() {
    let mut doc = new_doc();
    let (x, y) = cell_at(1);
    // A layer of each kind in a cell of its own, rasterized.
    let vector = paint_cell(&mut doc, "Vector Mask", 0);
    run(&mut doc, "layer.vectorMask.add", json!({ "layer": vector, "path": triangle(0) }));
    let shape = run(
        &mut doc,
        "shape.add",
        json!({ "kind": "rectangle", "frame": {"x": x + 2, "y": y + 2, "width": 12, "height": 8}, "fill": {"rgb": "#aa3388"}, "name": "Shape" }),
    );
    let shape = shape["layer"].as_i64().unwrap();
    let (x, y) = cell_at(2);
    run(&mut doc, "text.add", json!({ "text": "Ab", "x": x + 1, "y": y + 10, "fontSize": 10, "color": {"rgb": "#aa2200"}, "name": "Any Layer" }));
    let any = active(&doc);
    let (x, y) = cell_at(3);
    run(&mut doc, "text.add", json!({ "text": "Cd", "x": x + 1, "y": y + 10, "fontSize": 10, "color": {"rgb": "#0022aa"}, "name": "Type" }));
    let text = active(&doc);
    select_cell(&mut doc, 4);
    run(&mut doc, "layer.newFillLayer.solidColor", json!({ "color": {"rgb": "#204060"} }));
    run(&mut doc, "edit.deselectAll", json!({}));
    let fill = active(&doc);
    let object = paint_cell(&mut doc, "Object", 5);
    run(&mut doc, "layer.objectLayers.convertToObjectLayer", json!({ "layer": object }));
    let object = active(&doc);
    run(&mut doc, "layer.videoLayers.newBlankVideoLayer", json!({}));
    let video = active(&doc);
    let (x, y) = cell_at(6);
    run(&mut doc, "paint.stroke", json!({ "points": [[x + 2, y + 2, 1], [x + 13, y + 9, 1]], "size": 3, "color": {"rgb": "#22aa44"} }));
    assert!(layer_of(&doc, video)["video"].is_object(), "{}", layer_of(&doc, video));
    for (command, id) in [
        ("layer.rasterize.vectorMask", vector),
        ("layer.rasterize.shape", shape),
        ("layer.rasterize.layer", any),
        ("layer.rasterize.type", text),
        ("layer.rasterize.fillContent", fill),
        ("layer.rasterize.objectLayer", object),
        ("layer.rasterize.video", video),
    ] {
        select_layers(&mut doc, &[id]);
        let (before, name, area) = (composite(&doc), layer_of(&doc, id)["name"].clone(), area_of(&doc, id));
        run(&mut doc, command, json!({ "layer": id }));
        let state = layer_of(&doc, id);
        assert_eq!((state["kind"].clone(), state["name"].clone()), (json!("raster"), name), "{command}: {state}");
        assert!(state.get("video").is_none(), "{command}: {state}");
        // The pixels of a fill cover the canvas; its mask still shows them in the cell alone.
        assert_eq!(area_of(&doc, id), if id == fill { [0, 0, i64::from(W), i64::from(H)] } else { area }, "{command}");
        let after = composite(&doc);
        run(&mut doc, "layer.hideLayers", json!({ "layer": id }));
        let without = composite(&doc);
        run(&mut doc, "layer.showLayers", json!({ "layer": id }));
        assert!(without != before, "{command}: the layer shows");
        if id == any || id == text {
            assert_same_letters(&without, &before, &after, if id == any { [0xaa, 0x22, 0x00] } else { [0x00, 0x22, 0xaa] }, command);
        } else {
            assert!(apart(&after, &before) <= 1, "{command} keeps the picture: {}", apart(&after, &before));
        }
    }
    // New Blank Video Layer gave the document a timeline, which a PSD does not keep; the rasterized
    // layer no longer needs it.
    run(&mut doc, "timeline.delete", json!({}));
    assert_eq!(layer_of(&doc, vector)["hasMask"], true, "the vector mask became a layer mask");
    let info = run(&mut doc, "layer.vectorMask.info", json!({ "layer": vector }));
    assert_eq!(info, json!({ "layer": vector, "vectorMask": null }), "a vector mask answers its path");
    select_top(&mut doc);
    assert_editable_round_trip(&mut doc);
}

#[test]
fn rasterized_documents_survive_save_and_reopen() {
    let mut doc = new_doc();
    run(&mut doc, "text.add", json!({ "text": "Ab", "x": 4, "y": 20, "fontSize": 14, "color": {"rgb": "#aa2200"}, "name": "Type" }));
    run(
        &mut doc,
        "shape.add",
        json!({ "kind": "ellipse", "frame": {"x": 30, "y": 8, "width": 20, "height": 16}, "fill": {"rgb": "#aa3388"}, "name": "Shape" }),
    );
    select_cell(&mut doc, 13);
    run(&mut doc, "layer.newFillLayer.solidColor", json!({ "color": {"rgb": "#204060"} }));
    run(&mut doc, "edit.deselectAll", json!({}));
    let layers = |doc: &PhotoDocument| -> Vec<(Value, Value)> {
        inspect(doc)["layers"].as_array().unwrap().iter().map(|layer| (layer["id"].clone(), layer["name"].clone())).collect()
    };
    let (before, held) = (composite(&doc), layers(&doc));
    let answer = run(&mut doc, "layer.rasterize.allLayers", json!({}));
    assert_eq!(answer["rasterized"], 3, "{answer}");
    let state = inspect(&doc);
    assert!(state["layers"].as_array().unwrap().iter().all(|layer| layer["kind"] == "raster"), "{state}");
    assert_eq!(layers(&doc), held, "every layer stays");
    // The picture stays but for the soft edges of the letters (`assert_same_letters`), left of the shape.
    let after = composite(&doc);
    let mut without = before.clone();
    for (at, pixel) in without.as_chunks_mut::<4>().0.iter_mut().enumerate() {
        if at % W as usize <= 28 && at / (W as usize) < 24 {
            pixel.fill(255);
        }
    }
    assert_same_letters(&without, &before, &after, [0xaa, 0x22, 0x00], "layer.rasterize.allLayers");
    select_top(&mut doc);
    assert_round_trip(&mut doc);
}

#[test]
fn combined_shapes_survive_save_and_reopen() {
    let mut doc = new_doc();
    // Two overlapping rectangles on one shape layer per cell; each command changes how the second
    // one combines with the first.
    for (cell, command, added, operation) in [
        (0, "layer.combineShapes.unite", "subtract", "combine"),
        (1, "layer.combineShapes.subtractFrontShape", "combine", "subtract"),
        (2, "layer.combineShapes.intersectShapeAreas", "combine", "intersect"),
        (3, "layer.combineShapes.excludeOverlappingShapes", "combine", "exclude"),
    ] {
        let (x, y) = cell_at(cell);
        let id = run(
            &mut doc,
            "shape.add",
            json!({ "kind": "rectangle", "frame": {"x": x + 1, "y": y + 1, "width": 9, "height": 7}, "fill": {"rgb": "#aa3388"}, "name": command }),
        );
        let id = id["layer"].as_i64().unwrap();
        run(
            &mut doc,
            "shape.add",
            json!({ "kind": "rectangle", "frame": {"x": x + 5, "y": y + 4, "width": 9, "height": 7}, "addTo": id, "operation": added }),
        );
        let before = composite(&doc);
        run(&mut doc, command, json!({ "layer": id, "subpath": 1 }));
        let info = run(&mut doc, "shape.info", json!({ "layer": id }));
        assert_eq!(info["path"]["subpaths"][1]["operation"], operation, "{command}: {info}");
        assert!(composite(&doc) != before, "{command} changes the picture");
    }
    // Merge Shape Components bakes the two rectangles into one outline.
    let (x, y) = cell_at(4);
    let merged = run(
        &mut doc,
        "shape.add",
        json!({ "kind": "rectangle", "frame": {"x": x + 1, "y": y + 1, "width": 9, "height": 7}, "fill": {"rgb": "#3388aa"}, "name": "Merged" }),
    );
    let merged = merged["layer"].as_i64().unwrap();
    run(
        &mut doc,
        "shape.add",
        json!({ "kind": "rectangle", "frame": {"x": x + 5, "y": y + 4, "width": 9, "height": 7}, "addTo": merged, "operation": "combine" }),
    );
    run(&mut doc, "layer.combineShapes.mergeShapeComponents", json!({ "layer": merged }));
    let info = run(&mut doc, "shape.info", json!({ "layer": merged }));
    assert_eq!(info["path"]["subpaths"].as_array().unwrap().len(), 1, "{info}");
    select_top(&mut doc);
    assert_editable_round_trip(&mut doc);
}

#[test]
fn matted_layers_survive_save_and_reopen() {
    // The soft stroke of each cell's layer gives the matting commands partly transparent edges.
    let mut doc = new_doc();
    for (cell, (command, params)) in [
        ("layer.matting.defringe", json!({ "width": 2 })),
        ("layer.matting.removeBlackMatte", json!({})),
        ("layer.matting.removeWhiteMatte", json!({})),
        ("layer.matting.colorDecontaminate", json!({ "amount": 1, "radius": 4 })),
    ]
    .into_iter()
    .enumerate()
    {
        let id = paint_cell(&mut doc, command, cell);
        let (before, area) = (composite(&doc), area_of(&doc, id));
        run(&mut doc, command, params);
        let after = composite(&doc);
        assert!(after != before, "{command} changes the picture");
        // The colours of the edges alone: the yellow stroke's middle stays, and the layer covers
        // what it covered.
        let (x, y) = cell_at(cell);
        assert_eq!((at(&after, x + 8, y + 6), area_of(&doc, id)), (at(&before, x + 8, y + 6), area), "{command}");
    }
    select_top(&mut doc);
    assert_round_trip(&mut doc);
}

// Object layers and stack modes, artboards and frames, layer comps, video layers and the timeline,
// guides and slices.

/// A folder of its own for the files a test writes, in the system's temporary folder: made here,
/// never one that was there, and removed with what is in it when the test ends or fails.
struct TempDir(std::path::PathBuf);

impl TempDir {
    fn new() -> Self {
        (0..1000)
            .map(|at| std::env::temp_dir().join(format!("kition-photo-round-trip-{}-{at}", std::process::id())))
            .find(|path| std::fs::create_dir(path).is_ok())
            .map(Self)
            .expect("a new folder in the system's temporary folder")
    }

    fn file(&self, name: &str) -> String {
        self.0.join(name).to_string_lossy().into_owned()
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// A 12 × 8 PNG at `path`, made with commands: white, with a rectangle of `colour`.
fn write_png(path: &str, colour: &str) {
    let mut source = PhotoDocument::create("contents.psd", 12, 8).unwrap();
    run(&mut source, "select.rect", json!({ "x": 2, "y": 1, "width": 8, "height": 5 }));
    run(&mut source, "edit.fill", json!({ "color": {"rgb": colour} }));
    run(&mut source, "edit.deselectAll", json!({}));
    run(&mut source, "file.export", json!({ "format": "png", "path": path }));
}

/// A layer painted in `cell` (`paint_cell`), converted to an object layer, which is active.
fn object_layer(doc: &mut PhotoDocument, name: &str, cell: usize) -> i64 {
    let id = paint_cell(doc, name, cell);
    run(doc, "layer.objectLayers.convertToObjectLayer", json!({ "layer": id }));
    active(doc)
}

/// `assert_round_trip`, then the contents of each object layer: `plain` and `warped` name them all,
/// from the top. Moved by a pixel, an object layer is drawn again from its contents and what it
/// keeps with them (stack mode, warp, editable filters); converted to layers, it gives its contents
/// back, and one of `warped` is refused and stays an object layer. The reopened file must do each
/// alike and give the same layers and picture after each step. Both steps edit `doc`, so this comes
/// last.
fn assert_object_layers_round_trip(doc: &mut PhotoDocument, plain: &[&str], warped: &[&str]) {
    assert_round_trip(doc);
    let mut reopened = reopen(doc);
    for step in ["edit.transform", "layer.objectLayers.convertToLayers"] {
        for doc in [&mut *doc, &mut reopened] {
            let state = inspect(&*doc);
            let objects: Vec<&Value> = state["layers"].as_array().unwrap().iter().filter(|layer| layer["kind"] == "smart").collect();
            let names: Vec<&str> = objects.iter().map(|layer| layer["name"].as_str().unwrap()).collect();
            let mut expected = [plain, warped].concat();
            expected.sort_by_key(|name| names.iter().position(|known| known == name));
            assert_eq!(names, expected, "the object layers before {step}");
            for name in names {
                let id = id_of(&*doc, name);
                if step == "edit.transform" {
                    let [x, y, width, height] = area_of(&*doc, id);
                    run(doc, step, json!({ "layer": id, "matrix": [1, 0, 0, 1, 1, 0] }));
                    let moved = area_of(&*doc, id);
                    // Drawn again from its contents, a layer's soft edge may reach another pixel.
                    assert!(moved[0] - x == 1 && moved[1] == y && moved[2] == width && moved[3] == height, "{name} moves by a pixel: {moved:?}");
                } else if warped.contains(&name) {
                    let error = doc.execute(step, json!({ "layer": id })).expect_err(name);
                    assert!(error.contains("warped"), "{name}: {error}");
                    assert_eq!(layer_of(&*doc, id)["kind"], "smart", "{name}");
                } else {
                    run(doc, step, json!({ "layer": id }));
                }
            }
        }
        let mut changed = Vec::new();
        differences("", &lasting(doc), &lasting(&mut reopened), &mut changed);
        assert!(changed.is_empty(), "after {step} on every object layer:\n{}", changed.join("\n"));
        assert!(composite(&reopened) == composite(doc), "the composite after {step} on every object layer");
    }
}

#[test]
fn object_layer_contents_survive_save_and_reopen() {
    let files = TempDir::new();
    let [replacement, exported, linked, embedded] = ["replacement.png", "exported.png", "linked.png", "embedded.png"].map(|name| files.file(name));
    let mut doc = new_doc();
    // New Object Layer via Copy: a copy with contents of its own, moved to the next cell.
    let art = object_layer(&mut doc, "Art", 0);
    let copy = run(&mut doc, "layer.objectLayers.newObjectLayerViaCopy", json!({ "layer": art }))["layer"].as_i64().unwrap();
    assert_eq!((layer_of(&doc, copy)["kind"].clone(), layer_of(&doc, copy)["name"].clone()), (json!("smart"), json!("Art copy")));
    run(&mut doc, "layer.translate", json!({ "layer": copy, "dx": CELL_W, "dy": 0 }));
    assert_eq!(area_of(&doc, copy)[0], area_of(&doc, art)[0] + CELL_W);
    // Edit Contents opens the contents as a document; Save Contents puts the stroke painted there
    // into the object layer.
    let edited = object_layer(&mut doc, "Edited", 2);
    let before = composite(&doc);
    run(&mut doc, "layer.objectLayers.editContents", json!({ "layer": edited }));
    assert_eq!(inspect(&doc)["name"], "Edited.kphoto");
    run(&mut doc, "paint.stroke", json!({ "points": [[1, 1, 1], [10, 8, 1]], "size": 3, "color": {"rgb": "#ff00ff"} }));
    assert_eq!(run(&mut doc, "layer.objectLayers.saveContents", json!({}))["updated"], true);
    // Looked at while the contents are open: closing them would save them too.
    run(&mut doc, "file.activate", json!({ "document": 0 }));
    assert_eq!(inspect(&doc)["name"], "art.psd");
    let saved = composite(&doc);
    assert!(saved != before, "the saved contents change the picture");
    run(&mut doc, "file.activate", json!({ "document": 1 }));
    run(&mut doc, "file.close", json!({}));
    assert_eq!(inspect(&doc)["name"], "art.psd");
    assert!(composite(&doc) == saved, "closing the saved contents changes nothing more");
    // Replace Contents puts a PNG in; Export Contents writes that PNG out again.
    write_png(&replacement, "#ff8800");
    let replaced = object_layer(&mut doc, "Replaced", 4);
    let before = composite(&doc);
    run(&mut doc, "layer.objectLayers.replaceContents", json!({ "layer": replaced, "path": replacement }));
    assert_eq!(area_of(&doc, replaced)[2..], [12, 8]);
    assert!(composite(&doc) != before, "the new contents change the picture");
    let export = |doc: &mut PhotoDocument| {
        let _ = std::fs::remove_file(&exported);
        let id = id_of(doc, "Replaced");
        let answer = run(doc, "layer.objectLayers.exportContents", json!({ "layer": id, "path": exported }));
        (answer, std::fs::read(&exported).unwrap())
    };
    let (answer, bytes) = export(&mut doc);
    assert_eq!(bytes, std::fs::read(&replacement).unwrap(), "{answer}");
    // Update Modified Content and Update All Modified Content: each layer is linked to a PNG
    // (Relink to File), the PNG is rewritten in another colour, and the update draws it; for two
    // layers at once, whichever is active.
    write_png(&linked, "#ff8800");
    let updated = object_layer(&mut doc, "Updated", 5);
    run(&mut doc, "layer.objectLayers.relinkToFile", json!({ "layer": updated, "path": linked }));
    write_png(&linked, "#00aaff");
    let middle = |doc: &PhotoDocument, id: i64| {
        let [x, y, width, height] = area_of(doc, id);
        at(&composite(doc), x + width / 2, y + height / 2 - 1)
    };
    assert_eq!(middle(&doc, updated), [0xff, 0x88, 0x00]);
    run(&mut doc, "layer.objectLayers.updateModifiedContent", json!({ "layer": updated }));
    assert_eq!(middle(&doc, updated), [0x00, 0xaa, 0xff], "the rewritten file is drawn");
    let all = [("Updated One", 6, "one.png"), ("Updated Two", 9, "two.png")].map(|(name, cell, file)| {
        let file = files.file(file);
        write_png(&file, "#ff8800");
        let id = object_layer(&mut doc, name, cell);
        run(&mut doc, "layer.objectLayers.relinkToFile", json!({ "layer": id, "path": file }));
        write_png(&file, "#00aaff");
        id
    });
    assert_eq!(all.map(|id| middle(&doc, id)), [[0xff, 0x88, 0x00]; 2]);
    let updated = run(&mut doc, "layer.objectLayers.updateAllModifiedContent", json!({}));
    assert_eq!(all.map(|id| middle(&doc, id)), [[0x00, 0xaa, 0xff]; 2], "both rewritten files are drawn: {updated}");
    // Convert to Embedded: the linked PNG goes into the document, which no longer needs the file.
    write_png(&embedded, "#8800ff");
    let embed = object_layer(&mut doc, "Embedded", 7);
    run(&mut doc, "layer.objectLayers.relinkToFile", json!({ "layer": embed, "path": embedded }));
    run(&mut doc, "layer.objectLayers.convertToEmbedded", json!({ "layer": embed }));
    assert_eq!(layer_of(&doc, embed)["smartSource"]["kind"], "embedded");
    std::fs::remove_file(&embedded).unwrap();
    // Rasterize turns an object layer into a pixel layer.
    let rasterized = object_layer(&mut doc, "Rasterized", 8);
    let before = composite(&doc);
    run(&mut doc, "layer.objectLayers.rasterize", json!({ "layer": rasterized }));
    assert_eq!(layer_of(&doc, rasterized)["kind"], "raster");
    assert!(composite(&doc) == before, "the pixel layer shows what the object layer showed");
    select_top(&mut doc);
    assert_round_trip(&mut doc);
    // Export Contents only reads: the reopened file writes the same file and answers the same.
    let mut reopened = reopen(&doc);
    assert_eq!(export(&mut reopened), (answer, bytes), "Export Contents after saving and reopening");
    // The copy's contents are its own: editing them leaves the original as it was, in the reopened
    // file as in the document it was saved from.
    let art_cell = |doc: &PhotoDocument| doc.render(0.0, 0.0, 1.0, CELL_W as u32, CELL_H as u32).unwrap();
    for doc in [&mut doc, &mut reopened] {
        let (original, before, copy) = (art_cell(&*doc), composite(&*doc), id_of(&*doc, "Art copy"));
        run(doc, "layer.objectLayers.editContents", json!({ "layer": copy }));
        run(doc, "paint.stroke", json!({ "points": [[1, 1, 1], [10, 8, 1]], "size": 3, "color": {"rgb": "#ff00ff"} }));
        run(doc, "layer.objectLayers.saveContents", json!({}));
        run(doc, "file.close", json!({}));
        assert!(art_cell(&*doc) == original && composite(&*doc) != before, "only the copy changes");
    }
    let mut changed = Vec::new();
    differences("", &lasting(&mut doc), &lasting(&mut reopened), &mut changed);
    assert!(changed.is_empty(), "after editing the copy's contents:\n{}", changed.join("\n"));
    assert!(composite(&reopened) == composite(&doc), "the composite after editing the copy's contents");
    select_top(&mut doc);
    assert_object_layers_round_trip(&mut doc, &["Art", "Art copy", "Edited", "Replaced", "Updated", "Updated One", "Updated Two", "Embedded"], &[]);
}

#[test]
fn warped_and_unstacked_object_layers_survive_save_and_reopen() {
    let mut doc = new_doc();
    // Warp: a bulge, kept with the object layer.
    let warped = object_layer(&mut doc, "Warped", 0);
    let before = composite(&doc);
    run(&mut doc, "layer.objectLayers.warp", json!({ "layer": warped, "style": "bulge", "bend": 0.6 }));
    assert!(composite(&doc) != before, "the warp changes the picture");
    assert_eq!(layer_of(&doc, warped)["kind"], "smart", "the warp is kept with the object layer");
    // Stack Mode None: three overlapping layers in one object layer, drawn as their median, then
    // as layers again.
    let ids = [
        block(&mut doc, "Red", [20, 16, 24, 16], "#cc2200"),
        block(&mut doc, "Green", [28, 20, 24, 16], "#22aa44"),
        block(&mut doc, "Blue", [36, 24, 24, 16], "#2244cc"),
    ];
    select_layers(&mut doc, &ids);
    run(&mut doc, "layer.objectLayers.convertToObjectLayer", json!({}));
    let stack = active(&doc);
    run(&mut doc, "layer.renameLayer", json!({ "layer": stack, "name": "Stack" }));
    let layered = composite(&doc);
    assert_eq!(run(&mut doc, "layer.stackMode.median", json!({ "layer": stack }))["stackMode"], "median");
    assert!(composite(&doc) != layered, "the median changes the picture");
    assert_eq!(run(&mut doc, "layer.stackMode.none", json!({ "layer": stack }))["stackMode"], Value::Null);
    assert!(composite(&doc) == layered, "without a stack mode the layers are drawn as layers");
    select_top(&mut doc);
    assert_object_layers_round_trip(&mut doc, &["Stack"], &["Warped"]);
}

#[test]
fn artboards_and_frames_survive_save_and_reopen() {
    // Each new layer is made with the Background selected, so that it starts at the top level of
    // the panel, outside every board.
    let mut doc = new_doc();
    let background = id_of(&doc, "Background");
    // New Artboard, black, with a layer moved into it.
    let before = composite(&doc);
    let board =
        run(&mut doc, "layer.new.artboard", json!({ "frame": {"x": 0, "y": 0, "width": 20, "height": 16}, "name": "Board", "background": "black" }));
    let board = board["layer"].as_i64().unwrap();
    assert_eq!(
        layer_of(&doc, board)["artboard"],
        json!({ "frame": {"x": 0, "y": 0, "width": 20, "height": 16}, "background": "black", "preset": "" })
    );
    assert!(composite(&doc) != before, "the black board changes the picture");
    select_layers(&mut doc, &[background]);
    let inside = block(&mut doc, "Inside", [4, 4, 8, 6], "#cc2200");
    run(&mut doc, "layer.moveTo", json!({ "layer": inside, "referenceLayer": board, "position": "into" }));
    assert_eq!(children_of(&doc, board), ["Inside"]);
    // Saved while the board is black: it takes another colour below.
    select_top(&mut doc);
    assert_editable_round_trip(&mut doc);
    // Artboard from Group, white.
    select_layers(&mut doc, &[background]);
    let grouped = block(&mut doc, "Grouped", [24, 2, 12, 10], "#22aa44");
    select_layers(&mut doc, &[grouped]);
    run(&mut doc, "layer.groupLayers", json!({ "name": "Group" }));
    let group = id_of(&doc, "Group");
    select_layers(&mut doc, &[group]);
    let answer = run(&mut doc, "layer.new.artboardFromGroup", json!({ "layer": group }));
    assert_eq!(answer["frame"], json!({ "x": 24, "y": 2, "width": 12, "height": 10 }));
    assert_eq!(layer_of(&doc, group)["artboard"]["background"], "white");
    // Artboard from Layers: a transparent board around two layers.
    select_layers(&mut doc, &[background]);
    let a = block(&mut doc, "A", [42, 2, 10, 8], "#2244cc");
    let b = block(&mut doc, "B", [50, 8, 10, 8], "#ccaa22");
    select_layers(&mut doc, &[a, b]);
    let pair = run(&mut doc, "layer.new.artboardFromLayers", json!({ "name": "Pair", "background": "transparent" }));
    assert_eq!(pair["frame"], json!({ "x": 42, "y": 2, "width": 18, "height": 14 }));
    let pair = pair["layer"].as_i64().unwrap();
    assert_eq!(
        (layer_of(&doc, pair)["artboard"]["background"].clone(), children_of(&doc, pair)),
        (json!("transparent"), vec!["B".to_owned(), "A".to_owned()])
    );
    // Edit Artboard: the board moves down with its layer, grows wider, takes a custom colour and is
    // renamed.
    select_layers(&mut doc, &[board]);
    let before = composite(&doc);
    run(
        &mut doc,
        "layer.artboard.set",
        json!({ "layer": board, "frame": {"x": 2, "y": 28, "width": 24}, "background": "custom", "color": {"rgb": "#336699"}, "name": "Moved" }),
    );
    let state = layer_of(&doc, board);
    assert_eq!(
        (state["name"].clone(), state["artboard"]["frame"].clone(), state["artboard"]["background"].clone()),
        (json!("Moved"), json!({ "x": 2, "y": 28, "width": 24, "height": 16 }), json!("custom"))
    );
    assert_eq!(layer_of(&doc, inside)["area"], json!({ "x": 6, "y": 32, "width": 8, "height": 6 }));
    assert!(composite(&doc) != before, "the moved board changes the picture");
    // Frame from Layers groups two layers and clips the group to their bounds.
    select_layers(&mut doc, &[background]);
    let c = block(&mut doc, "C", [30, 30, 10, 8], "#aa22aa");
    let d = block(&mut doc, "D", [44, 36, 10, 8], "#22aacc");
    select_layers(&mut doc, &[c, d]);
    let framed = run(&mut doc, "layer.new.frameFromLayers", json!({ "name": "Frame" }));
    assert_eq!(framed["frame"], json!({ "x": 30, "y": 30, "width": 24, "height": 14 }));
    let frame = framed["layer"].as_i64().unwrap();
    assert_eq!((layer_of(&doc, frame)["hasMask"].clone(), children_of(&doc, frame)), (json!(true), vec!["D".to_owned(), "C".to_owned()]));
    assert_eq!(size_of(&doc), (u64::from(W), u64::from(H)), "every board fits on the canvas");
    select_top(&mut doc);
    assert_resized_round_trip(&mut doc);
    assert_editable_round_trip(&mut doc);
}

/// `assert_round_trip`, then the layer comps (inspect gives only their ids and names) as
/// `layerComp.list` answers them, and what each comp restores: the document's Last Document State,
/// then each comp applied in turn, on the document and on the reopened file alike, must give the
/// same layers and picture. Before each, every layer is moved and shown the other way round on both,
/// so that a position or a visibility the comp does not restore shows.
fn assert_comps_round_trip(doc: &mut PhotoDocument) {
    assert_round_trip(doc);
    let mut reopened = reopen(doc);
    let list = run(doc, "layerComp.list", json!({}));
    assert_eq!(run(&mut reopened, "layerComp.list", json!({})), list, "the layer comps after saving and reopening");
    let mut steps = Vec::new();
    if list["hasLastDocumentState"] == true {
        steps.push(("layerComp.restoreLastDocumentState", json!({})));
    }
    steps.extend(list["comps"].as_array().unwrap().iter().map(|comp| ("layerComp.apply", json!({ "comp": comp["id"] }))));
    assert!(!steps.is_empty(), "no layer comps: {list}");
    for (command, params) in steps {
        for doc in [&mut *doc, &mut reopened] {
            for layer in inspect(&*doc)["layers"].as_array().unwrap().iter().filter(|layer| layer["name"] != "Background") {
                // A hidden layer does not move.
                run(doc, "layer.setProps", json!({ "layer": layer["id"], "hidden": false }));
                run(doc, "layer.translate", json!({ "layer": layer["id"], "dx": 3, "dy": 5 }));
                run(doc, "layer.setProps", json!({ "layer": layer["id"], "hidden": layer["hidden"] == false }));
            }
            let moved = inspect(&*doc)["layers"].clone();
            run(doc, command, params.clone());
            assert!(inspect(&*doc)["layers"] != moved, "{command} {params} restores the layers");
        }
        let mut changed = Vec::new();
        differences("", &lasting(doc), &lasting(&mut reopened), &mut changed);
        assert!(changed.is_empty(), "after {command} {params}:\n{}", changed.join("\n"));
        assert!(composite(&reopened) == composite(doc), "the composite after {command} {params}");
    }
}

/// Whether layer `id` is hidden, and where its pixels start.
fn shown_at(doc: &PhotoDocument, id: i64) -> (bool, [i64; 2]) {
    let [x, y, ..] = area_of(doc, id);
    (layer_of(doc, id)["hidden"] == true, [x, y])
}

#[test]
fn layer_comps_survive_save_and_reopen() {
    // The layers' appearance (opacity, blend mode, effects) stays as it is after the comps record it.
    let mut doc = new_doc();
    let a = block(&mut doc, "A", [4, 4, 16, 12], "#cc2200");
    let b = block(&mut doc, "B", [24, 8, 16, 12], "#2244cc");
    let c = block(&mut doc, "C", [44, 30, 12, 10], "#22aa44");
    // New Layer Comp records every layer's visibility and position.
    let start = run(&mut doc, "layerComp.new", json!({ "name": "Start", "comment": "all shown" }))["comp"].clone();
    run(&mut doc, "layer.hideLayers", json!({ "layer": b }));
    run(&mut doc, "layer.translate", json!({ "layer": a, "dx": 8, "dy": 10 }));
    run(&mut doc, "layerComp.new", json!({ "name": "Moved", "appearance": false }));
    // Update Layer Comp records A's position again, after another move.
    run(&mut doc, "layer.translate", json!({ "layer": a, "dx": 4, "dy": 0 }));
    run(&mut doc, "layerComp.update", json!({ "comp": "Moved", "what": "position" }));
    // Duplicate, rename, comment and options: a copy of Start that restores positions only.
    let copy = run(&mut doc, "layerComp.duplicate", json!({ "comp": start }))["comp"].clone();
    run(&mut doc, "layerComp.rename", json!({ "comp": copy, "name": "Positions" }));
    run(&mut doc, "layerComp.setComment", json!({ "comp": "Moved", "comment": "B hidden" }));
    run(&mut doc, "layerComp.setOptions", json!({ "comp": "Positions", "visibility": false, "comment": "where they started" }));
    // A comp made and deleted again.
    run(&mut doc, "layerComp.new", json!({ "name": "Spare" }));
    run(&mut doc, "layerComp.delete", json!({ "comp": "Spare" }));
    let list = run(&mut doc, "layerComp.list", json!({}));
    let comps = list["comps"].as_array().unwrap();
    let names: Vec<&str> = comps.iter().map(|comp| comp["name"].as_str().unwrap()).collect();
    assert_eq!(names, ["Start", "Positions", "Moved"], "{list}");
    assert_eq!((comps[1]["visibility"].clone(), comps[1]["comment"].clone()), (json!(false), json!("where they started")));
    assert_eq!((comps[2]["appearance"].clone(), comps[2]["comment"].clone()), (json!(false), json!("B hidden")));
    // Apply Layer Comp: Start puts A back and shows B.
    run(&mut doc, "layerComp.apply", json!({ "comp": "Start" }));
    assert_eq!((shown_at(&doc, a), shown_at(&doc, b).0), ((false, [4, 4]), false));
    // Next and Previous: Positions leaves C hidden, Moved shows it and hides B, and Positions moves
    // A back without showing B.
    run(&mut doc, "layer.hideLayers", json!({ "layer": c }));
    assert_eq!(run(&mut doc, "layerComp.next", json!({}))["comp"], copy);
    assert_eq!((shown_at(&doc, a), shown_at(&doc, c).0), ((false, [4, 4]), true));
    run(&mut doc, "layerComp.next", json!({}));
    assert_eq!((shown_at(&doc, a), shown_at(&doc, b).0, shown_at(&doc, c).0), ((false, [16, 14]), true, false));
    assert_eq!(run(&mut doc, "layerComp.previous", json!({}))["comp"], copy);
    assert_eq!((shown_at(&doc, a), shown_at(&doc, b).0), ((false, [4, 4]), true));
    // Restore Last Document State: the layers as they were before the comps were applied over
    // them (the last time they did not match the comp applied before): B shown and C hidden.
    run(&mut doc, "layerComp.restoreLastDocumentState", json!({}));
    assert_eq!((shown_at(&doc, a), shown_at(&doc, b).0, shown_at(&doc, c).0), ((false, [4, 4]), false, true));
    // Layer Comp Warnings: C deleted, every comp misses it until the warnings are cleared.
    run(&mut doc, "layer.delete", json!({ "layer": c }));
    assert_eq!(run(&mut doc, "layerComp.updateWarnings", json!({}))["count"], 3);
    run(&mut doc, "layerComp.updateWarnings", json!({ "clear": true }));
    assert_eq!(run(&mut doc, "layerComp.updateWarnings", json!({})), json!({ "warnings": [], "count": 0 }));
    select_top(&mut doc);
    assert_comps_round_trip(&mut doc);
    // What each comp recorded, applied to the reopened file with A moved away and both layers hidden:
    // Positions says nothing of what shows.
    let mut reopened = reopen(&doc);
    for (comp, first, second) in [("Start", (false, [4, 4]), false), ("Positions", (true, [4, 4]), true), ("Moved", (false, [16, 14]), true)] {
        let (a, b) = (id_of(&reopened, "A"), id_of(&reopened, "B"));
        run(&mut reopened, "layer.showLayers", json!({ "layer": a }));
        run(&mut reopened, "layer.translate", json!({ "layer": a, "dx": 7, "dy": 9 }));
        for id in [a, b] {
            run(&mut reopened, "layer.hideLayers", json!({ "layer": id }));
        }
        run(&mut reopened, "layerComp.apply", json!({ "comp": comp }));
        assert_eq!((shown_at(&reopened, a), shown_at(&reopened, b).0), (first, second), "{comp}");
    }
}

#[test]
fn rasterized_video_layers_survive_save_and_reopen() {
    let mut doc = new_doc();
    run(&mut doc, "layer.videoLayers.newBlankVideoLayer", json!({}));
    let video = active(&doc);
    run(&mut doc, "paint.stroke", json!({ "points": [[4, 4, 1], [30, 20, 1]], "size": 4, "color": {"rgb": "#22aa44"} }));
    assert_eq!(run(&mut doc, "timeline.info", json!({}))["timeline"]["duration"], 1);
    // Rasterize keeps the frame the video layer shows as a pixel layer.
    let before = composite(&doc);
    run(&mut doc, "layer.videoLayers.rasterize", json!({}));
    let state = layer_of(&doc, video);
    assert!(state["kind"] == "raster" && state.get("video").is_none(), "{state}");
    assert!(composite(&doc) == before, "the rasterized layer shows the same frame");
    // Delete Timeline: the document has no timeline left, which Timeline Info reads.
    run(&mut doc, "timeline.delete", json!({}));
    assert!(inspect(&doc).get("timeline").is_none());
    let info = run(&mut doc, "timeline.info", json!({}));
    assert_eq!(info, json!({ "timeline": null }));
    select_top(&mut doc);
    assert_round_trip(&mut doc);
    assert_eq!(run(&mut reopen(&doc), "timeline.info", json!({})), info, "Timeline Info after saving and reopening");
}

/// The slices as `slice.list` answers them: a layer-based slice's layer by its name, and without
/// whether slices are locked, which View › Lock Slices sets for the session.
fn slices_of(doc: &mut PhotoDocument) -> Value {
    let names: Vec<(i64, Value)> = every_layer(&inspect(doc)).iter().map(|layer| (layer["id"].as_i64().unwrap(), layer["name"].clone())).collect();
    let mut slices = run(doc, "slice.list", json!({}));
    slices.as_object_mut().unwrap().remove("locked");
    for slice in slices["slices"].as_array_mut().unwrap() {
        if let Some(id) = slice.get("layer").and_then(Value::as_i64) {
            slice["layer"] = names.iter().find(|(known, _)| *known == id).map_or(Value::Null, |(_, name)| name.clone());
        }
    }
    slices
}

/// `assert_editable_round_trip`, then the guides (`guides()`) and the slices (`slices_of`), which
/// inspect does not show: the reopened file must answer the same.
fn assert_guides_and_slices_round_trip(doc: &mut PhotoDocument) {
    assert_editable_round_trip(doc);
    let mut reopened = reopen(doc);
    assert_eq!(reopened.guides().unwrap(), doc.guides().unwrap(), "the guides after saving and reopening");
    assert_eq!(slices_of(&mut reopened), slices_of(doc), "the slices after saving and reopening");
}

/// A new document with a 32 × 24 artboard at the top left and two guides of each orientation, one
/// inside the board and one outside.
fn board_with_guides() -> (PhotoDocument, i64) {
    let mut doc = new_doc();
    let board = run(&mut doc, "layer.new.artboard", json!({ "frame": {"x": 0, "y": 0, "width": 32, "height": 24}, "name": "Board" }));
    for (orientation, position) in [("vertical", 16), ("vertical", 48), ("horizontal", 12), ("horizontal", 36)] {
        run(&mut doc, "view.newGuide", json!({ "orientation": orientation, "position": position }));
    }
    (doc, board["layer"].as_i64().unwrap())
}

#[test]
fn guides_survive_save_and_reopen() {
    // Every guide lies on a whole or half pixel, which a PSD stores exactly (in 1/32 px).
    let mut doc = new_doc();
    // New Guide, Move Guide and Delete Guide.
    for (orientation, position) in [("vertical", 16.0), ("vertical", 40.5), ("horizontal", 12.0), ("horizontal", 30.0)] {
        run(&mut doc, "view.newGuide", json!({ "orientation": orientation, "position": position }));
    }
    run(&mut doc, "view.moveGuide", json!({ "orientation": "vertical", "index": 1, "position": 44.5 }));
    run(&mut doc, "view.deleteGuide", json!({ "orientation": "horizontal", "index": 1 }));
    assert_eq!(doc.guides().unwrap(), json!({ "horizontal": [12.0], "vertical": [16.0, 44.5] }));
    // New Guide Layout: margins, four columns and two rows, with gutters.
    run(&mut doc, "view.newGuideLayout", json!({ "columns": 4, "gutter": 4, "rows": 2, "margin": [2, 4, 2, 4] }));
    // New Guides From Shape: the edges and the middle of a rectangle.
    run(
        &mut doc,
        "shape.add",
        json!({ "kind": "rectangle", "frame": {"x": 8, "y": 6, "width": 20, "height": 14}, "fill": {"rgb": "#aa3388"}, "name": "Shape" }),
    );
    run(&mut doc, "view.newGuidesFromShape", json!({}));
    assert_eq!(
        doc.guides().unwrap(),
        json!({
            "horizontal": [12.0, 2.0, 46.0, 22.0, 26.0, 6.0, 13.0, 20.0],
            "vertical": [16.0, 44.5, 4.0, 60.0, 15.0, 19.0, 30.0, 34.0, 45.0, 49.0, 8.0, 18.0, 28.0],
        })
    );
    select_top(&mut doc);
    assert_guides_and_slices_round_trip(&mut doc);
    // Clear Guides removes every guide; only the one added after it is left.
    let mut doc = new_doc();
    run(&mut doc, "view.newGuide", json!({ "orientation": "vertical", "position": 10 }));
    run(&mut doc, "view.clearGuides", json!({}));
    run(&mut doc, "view.newGuide", json!({ "orientation": "horizontal", "position": 20 }));
    assert_eq!(doc.guides().unwrap(), json!({ "horizontal": [20.0], "vertical": [] }));
    assert_guides_and_slices_round_trip(&mut doc);
    // Clear Canvas Guides keeps the guides inside the artboard; Clear Selected Artboard Guides
    // removes them and keeps the others.
    let (mut doc, _) = board_with_guides();
    assert_eq!(run(&mut doc, "view.clearCanvasGuides", json!({}))["cleared"], 2);
    assert_eq!(doc.guides().unwrap(), json!({ "horizontal": [12.0], "vertical": [16.0] }));
    select_top(&mut doc);
    assert_guides_and_slices_round_trip(&mut doc);
    let (mut doc, board) = board_with_guides();
    select_layers(&mut doc, &[board]);
    assert_eq!(run(&mut doc, "view.clearSelectedArtboardGuides", json!({}))["cleared"], 2);
    assert_eq!(doc.guides().unwrap(), json!({ "horizontal": [36.0], "vertical": [48.0] }));
    assert_guides_and_slices_round_trip(&mut doc);
}

/// The stored slice `id` as `slice.list` answers it.
fn slice_of(doc: &mut PhotoDocument, id: i64) -> Value {
    let slices = slices_of(doc);
    slices["slices"].as_array().unwrap().iter().find(|slice| slice["id"] == id).cloned().unwrap_or_else(|| panic!("no slice {id}: {slices}"))
}

#[test]
fn slices_survive_save_and_reopen() {
    let mut doc = new_doc();
    // New Slice with its options, and one without an image.
    let options = json!({
        "name": "hero",
        "url": "https://example.org/",
        "target": "_blank",
        "message": "Hero",
        "altText": "Hero image",
        "background": {"rgb": "#336699"},
    });
    let mut params = options.clone();
    params["frame"] = json!({ "x": 4, "y": 4, "width": 20, "height": 12 });
    let hero = run(&mut doc, "slice.new", params)["slice"].as_i64().unwrap();
    let slice = slice_of(&mut doc, hero);
    assert_eq!((slice["origin"].clone(), slice["frame"].clone()), (json!("user"), json!({ "x": 4, "y": 4, "width": 20, "height": 12 })));
    for (key, value) in options.as_object().unwrap() {
        assert_eq!(&slice[key], value, "{key}: {slice}");
    }
    let text = run(&mut doc, "slice.new", json!({ "frame": {"x": 40, "y": 4, "width": 20, "height": 12}, "kind": "noImage", "cellText": "Hello" }));
    let text = slice_of(&mut doc, text["slice"].as_i64().unwrap());
    assert_eq!((text["kind"].clone(), text["cellText"].clone()), (json!("noImage"), json!("Hello")));
    // Slice Options: the hero slice renamed, linked elsewhere and moved; an auto slice (the strip
    // above both) promoted to a user slice by its number.
    let answer = run(
        &mut doc,
        "slice.set",
        json!({ "slice": hero, "name": "banner", "url": "https://example.org/b", "frame": {"x": 4, "y": 6, "width": 24, "height": 10} }),
    );
    assert_eq!((answer["name"].clone(), answer["frame"].clone()), (json!("banner"), json!({ "x": 4, "y": 6, "width": 24, "height": 10 })));
    let slice = slice_of(&mut doc, hero);
    assert_eq!(
        (slice["name"].clone(), slice["url"].clone(), slice["altText"].clone(), slice["frame"].clone()),
        (json!("banner"), json!("https://example.org/b"), json!("Hero image"), json!({ "x": 4, "y": 6, "width": 24, "height": 10 })),
        "{slice}"
    );
    let strip = run(&mut doc, "slice.set", json!({ "number": 1, "name": "strip", "altText": "top" }));
    assert_eq!((strip["origin"].clone(), strip["frame"]["y"].clone()), (json!("user"), json!(0)));
    // A layer-based slice with outsets, which follows its layer.
    let sliced = block(&mut doc, "Sliced", [8, 26, 12, 10], "#118844");
    let outset = run(&mut doc, "layer.newLayerBasedSlice", json!({ "layer": sliced, "name": "button" }))["slice"].as_i64().unwrap();
    run(&mut doc, "slice.set", json!({ "slice": outset, "outsets": {"top": 1, "left": 2, "bottom": 3, "right": 4} }));
    assert_eq!(slice_of(&mut doc, outset)["frame"], json!({ "x": 6, "y": 25, "width": 18, "height": 14 }));
    // Promote: a layer-based slice becomes a user slice, which stays when its layer moves.
    let lifted = block(&mut doc, "Lifted", [28, 26, 10, 8], "#aa22aa");
    let promoted = run(&mut doc, "layer.newLayerBasedSlice", json!({ "layer": lifted }))["slice"].as_i64().unwrap();
    run(&mut doc, "slice.promote", json!({ "slice": promoted }));
    run(&mut doc, "layer.translate", json!({ "layer": lifted, "dx": 0, "dy": 4 }));
    let slice = slice_of(&mut doc, promoted);
    assert_eq!(
        (slice["origin"].clone(), slice["frame"].clone(), slice.get("layer")),
        (json!("user"), json!({ "x": 28, "y": 26, "width": 10, "height": 8 }), None)
    );
    // Divide Slice: three across and two down; Delete Slice removes one more.
    let grid =
        run(&mut doc, "slice.new", json!({ "frame": {"x": 44, "y": 28, "width": 18, "height": 12}, "name": "grid" }))["slice"].as_i64().unwrap();
    let divided = run(&mut doc, "slice.divide", json!({ "slice": grid, "horizontal": 2, "vertical": 3 }));
    assert_eq!(divided["count"], 6);
    assert_eq!(slice_of(&mut doc, grid)["frame"], json!({ "x": 44, "y": 28, "width": 6, "height": 6 }));
    let slices = slices_of(&mut doc);
    for (x, y) in [(44, 28), (50, 28), (56, 28), (44, 34), (50, 34), (56, 34)] {
        let frame = json!({ "x": x, "y": y, "width": 6, "height": 6 });
        let found = slices["slices"].as_array().unwrap().iter().filter(|slice| slice["origin"] == "user" && slice["frame"] == frame).count();
        assert_eq!(found, 1, "the part at {x}, {y}: {slices}");
    }
    let spare = run(&mut doc, "slice.new", json!({ "frame": {"x": 40, "y": 40, "width": 4, "height": 4} }))["slice"].as_i64().unwrap();
    run(&mut doc, "slice.delete", json!({ "slice": spare }));
    assert!(slices_of(&mut doc)["slices"].as_array().unwrap().iter().all(|slice| slice["id"] != spare));
    select_top(&mut doc);
    assert_guides_and_slices_round_trip(&mut doc);
    // The layer-based slice keeps its outsets: moved with its layer, it gives the same list.
    let mut reopened = reopen(&doc);
    for doc in [&mut doc, &mut reopened] {
        let sliced = id_of(&*doc, "Sliced");
        run(doc, "layer.translate", json!({ "layer": sliced, "dx": 6, "dy": 2 }));
    }
    assert_eq!(slice_of(&mut doc, outset)["frame"], json!({ "x": 12, "y": 27, "width": 18, "height": 14 }));
    assert_eq!(slices_of(&mut reopened), slices_of(&mut doc), "the slices after moving the sliced layer");
    // Slices From Guides replaces the slices with the grid the guides make.
    let mut doc = new_doc();
    run(&mut doc, "slice.new", json!({ "frame": {"x": 4, "y": 4, "width": 10, "height": 10} }));
    run(&mut doc, "view.newGuide", json!({ "orientation": "vertical", "position": 32 }));
    run(&mut doc, "view.newGuide", json!({ "orientation": "horizontal", "position": 24 }));
    assert_eq!(run(&mut doc, "slice.fromGuides", json!({}))["slices"], 4);
    let frames: Vec<Value> = slices_of(&mut doc)["slices"].as_array().unwrap().iter().map(|slice| slice["frame"].clone()).collect();
    assert_eq!(frames[3], json!({ "x": 32, "y": 24, "width": 32, "height": 24 }), "{frames:?}");
    assert_guides_and_slices_round_trip(&mut doc);
    // Clear Slices removes the user and layer-based slices: one auto slice is left.
    let mut doc = new_doc();
    run(&mut doc, "slice.new", json!({ "frame": {"x": 4, "y": 4, "width": 10, "height": 10} }));
    let sliced = block(&mut doc, "Sliced", [30, 20, 10, 10], "#118844");
    run(&mut doc, "layer.newLayerBasedSlice", json!({ "layer": sliced }));
    assert_eq!(run(&mut doc, "view.clearSlices", json!({}))["cleared"], 2);
    let slices = slices_of(&mut doc);
    assert!(slices["slices"].as_array().unwrap().iter().all(|slice| slice["origin"] == "auto"), "{slices}");
    select_top(&mut doc);
    assert_guides_and_slices_round_trip(&mut doc);
}

/// Shows the Channels panel as a reopened file shows it: the composite targeted, every colour
/// channel shown and every alpha and spot channel hidden. Which channel is targeted and which
/// channels show belong to the session's view, which a file does not keep.
fn view_composite(doc: &mut PhotoDocument) {
    run(doc, "channel.target", json!({ "channel": "composite" }));
    let channels = run(doc, "channel.list", json!({}));
    for colour in channels["colors"].as_array().unwrap() {
        if colour["hidden"] == true {
            let name = colour["name"].as_str().unwrap().to_lowercase();
            run(doc, "channel.setVisible", json!({ "channel": name, "hidden": false }));
        }
    }
    for alpha in channels["alpha"].as_array().unwrap() {
        if alpha["hidden"] == false {
            run(doc, "channel.setVisible", json!({ "channel": alpha["index"], "hidden": true }));
        }
    }
}

/// The bounds of the selection, and the selection filled black over a white sheet: black where it
/// selects, white where it does not. An empty selection gives no bounds and the bare sheet.
fn picture_of_selection(doc: &mut PhotoDocument) -> (Value, Vec<u8>) {
    let state = inspect(doc);
    if state["hasSelection"] != true {
        return (Value::Null, vec![255; composite(doc).len()]);
    }
    run(doc, "layer.new.layer", json!({ "name": "Selected" }));
    let selected = active(doc);
    run(doc, "edit.fill", json!({ "color": {"rgb": "#000000"} }));
    run(doc, "edit.deselectAll", json!({}));
    // The sheet goes under the filled layer: made first, it would be selected through.
    let sheet = block(doc, "Sheet", [0, 0, i64::from(W), i64::from(H)], "#ffffff");
    run(doc, "layer.moveTo", json!({ "layer": sheet, "referenceLayer": selected, "position": "below" }));
    let picture = composite(doc);
    for layer in [selected, sheet] {
        run(doc, "layer.delete", json!({ "layer": layer }));
    }
    (state["selectionArea"].clone(), picture)
}

/// The pixels of the Quick Mask and of each alpha and spot channel, which inspect does not show,
/// through the selection each gives: leaving Quick Mask mode turns the Quick Mask into a selection,
/// and Load Selection (`select.loadSelection`) loads a channel as one (`picture_of_selection`).
/// Edits `doc`, so this comes last.
fn channel_pictures(doc: &mut PhotoDocument) -> Vec<(String, Value, Vec<u8>)> {
    let channels = run(doc, "channel.list", json!({}));
    let mut pictures = Vec::new();
    if channels["quickMask"].is_object() {
        run(doc, "select.editInQuickMaskMode", json!({ "on": false }));
        let (area, picture) = picture_of_selection(doc);
        pictures.push(("the Quick Mask".to_owned(), area, picture));
    }
    for alpha in channels["alpha"].as_array().unwrap() {
        run(doc, "select.loadSelection", json!({ "channel": alpha["index"] }));
        let (area, picture) = picture_of_selection(doc);
        pictures.push((alpha["name"].as_str().unwrap().to_owned(), area, picture));
    }
    pictures
}

/// Checks each `(name, x, y, level)`: channel `name` of `pictures` (`channel_pictures`) selects the
/// pixel at `(x, y)` as much as `level`, a level of the channel from 0 (not at all) to 255 (whole).
fn assert_levels(pictures: &[(String, Value, Vec<u8>)], levels: &[(&str, i64, i64, u8)]) {
    for (name, x, y, level) in levels {
        let (_, _, picture) = pictures.iter().find(|(known, _, _)| known == name).unwrap_or_else(|| panic!("no channel {name}"));
        let [shown, ..] = at(picture, *x, *y);
        assert!((255 - shown).abs_diff(*level) <= 2, "{name} at {x}, {y}: {} is not {level}", 255 - shown);
    }
}

/// `assert_round_trip`, then what inspect does not show of the channels: the reopened file must
/// answer Channels (`channel.list`, which only reads) the same and give the same pixels in the
/// Quick Mask and in each channel (`channel_pictures`), which are the answer. Edits `doc`, so this
/// comes last.
fn assert_channels_round_trip(doc: &mut PhotoDocument) -> Vec<(String, Value, Vec<u8>)> {
    assert_round_trip(doc);
    let mut reopened = reopen(doc);
    let mut changed = Vec::new();
    differences("", &run(doc, "channel.list", json!({})), &run(&mut reopened, "channel.list", json!({})), &mut changed);
    assert!(changed.is_empty(), "Channels after saving and reopening:\n{}", changed.join("\n"));
    let (original, saved) = (channel_pictures(doc), channel_pictures(&mut reopened));
    assert_eq!(saved.len(), original.len(), "the channels after saving and reopening");
    for ((what, area, picture), (_, saved_area, saved_picture)) in original.iter().zip(&saved) {
        assert_eq!(saved_area, area, "the selection {what} gives after saving and reopening");
        assert!(saved_picture == picture, "the pixels of {what} after saving and reopening");
    }
    original
}

/// The work path (`path.info`), with its points at the precision a PSD keeps (`psd_path_precision`).
fn work_path(doc: &mut PhotoDocument) -> Value {
    let size = size_of(doc);
    let mut answer = run(doc, "path.info", json!({ "name": "work" }));
    psd_path_precision(&mut answer["path"], size);
    answer
}

#[test]
fn floated_traced_refined_and_saved_selections_survive_save_and_reopen() {
    let mut doc = new_doc();
    // Float Selection cuts the selected pixels into a floating piece and moves it; Drop Floating
    // Selection puts the piece back into its layer. With `copy` the selected pixels stay and a
    // moved duplicate is dropped.
    let pixel = |doc: &mut PhotoDocument, x: i64, y: i64| run(doc, "file.pixel", json!({ "x": x, "y": y }));
    block(&mut doc, "Red", [4, 4, 12, 10], "#cc2200");
    let (red, white) = (pixel(&mut doc, 5, 5), pixel(&mut doc, 1, 1));
    run(&mut doc, "select.rect", json!({ "x": 4, "y": 4, "width": 12, "height": 10 }));
    assert_eq!(run(&mut doc, "select.float", json!({ "dx": 4, "dy": 2 }))["offset"], json!([4, 2]));
    assert_eq!(run(&mut doc, "select.drop", json!({}))["dropped"], true);
    assert_eq!((pixel(&mut doc, 5, 5), pixel(&mut doc, 18, 15)), (white, red.clone()), "the piece is moved");
    run(&mut doc, "select.rect", json!({ "x": 8, "y": 6, "width": 12, "height": 10 }));
    run(&mut doc, "select.float", json!({ "dx": 0, "dy": 14, "copy": true }));
    assert_eq!(run(&mut doc, "select.drop", json!({}))["dropped"], true);
    run(&mut doc, "edit.deselectAll", json!({}));
    assert_eq!((pixel(&mut doc, 10, 8), pixel(&mut doc, 10, 22)), (red.clone(), red), "the piece stays and its copy is dropped below it");
    // Convert Selection to Shape makes a shape layer of the selection.
    run(&mut doc, "select.rect", json!({ "x": 48, "y": 4, "width": 12, "height": 10 }));
    let shape = run(&mut doc, "select.convertToShape", json!({ "fill": {"rgb": "#22aa44"}, "name": "Box" }));
    assert_eq!(layer_of(&doc, shape["layer"].as_i64().unwrap())["kind"], "shape", "{shape}");
    // Edge Refine puts the refined selection in a layer mask, or in a new layer with a mask.
    let blue = block(&mut doc, "Blue", [24, 26, 16, 16], "#2244cc");
    run(&mut doc, "select.rect", json!({ "x": 26, "y": 28, "width": 10, "height": 10 }));
    assert_eq!(run(&mut doc, "select.edgeRefine", json!({ "feather": 1, "output": "layerMask" }))["layer"], blue);
    assert_eq!(layer_of(&doc, blue)["hasMask"], true);
    let shown = composite(&doc);
    assert_eq!((at(&shown, 31, 33), at(&shown, 39, 41)), ([0x22, 0x44, 0xcc], [255; 3]), "the mask shows what was selected");
    let green = block(&mut doc, "Green", [44, 26, 16, 16], "#22aa44");
    run(&mut doc, "select.rect", json!({ "x": 46, "y": 28, "width": 10, "height": 10 }));
    let made = run(&mut doc, "select.edgeRefine", json!({ "smooth": 20, "output": "newLayerWithMask" }))["layer"].as_i64().unwrap();
    assert_ne!(made, green);
    assert_eq!((layer_of(&doc, made)["hasMask"].clone(), layer_of(&doc, green)["hidden"].clone()), (json!(true), json!(true)));
    let shown = composite(&doc);
    assert_eq!((at(&shown, 51, 33), at(&shown, 59, 41)), ([0x22, 0xaa, 0x44], [255; 3]), "the new layer shows what was selected");
    // Save Selection keeps a selection as a channel: a feathered ellipse with a rectangle added to
    // it, and a lasso in a channel of its own.
    run(&mut doc, "select.rect", json!({ "x": 8, "y": 6, "width": 30, "height": 20, "ellipse": true, "feather": 3 }));
    assert_eq!(run(&mut doc, "select.saveSelection", json!({ "name": "Oval" }))["channel"], 0);
    run(&mut doc, "select.rect", json!({ "x": 20, "y": 10, "width": 30, "height": 20 }));
    assert_eq!(run(&mut doc, "select.saveSelection", json!({ "channel": "Oval", "operation": "add" }))["channel"], 0);
    run(&mut doc, "select.lasso", json!({ "points": [[4, 4], [40, 6], [30, 40], [6, 30]] }));
    assert_eq!(run(&mut doc, "select.saveSelection", json!({ "name": "Lasso" }))["channel"], 1);
    let names: Vec<Value> = run(&mut doc, "channel.list", json!({}))["alpha"].as_array().unwrap().iter().map(|alpha| alpha["name"].clone()).collect();
    assert_eq!(names, ["Oval", "Lasso"]);
    // Make Work Path traces the selection.
    run(&mut doc, "select.rect", json!({ "x": 26, "y": 4, "width": 20, "height": 14, "ellipse": true }));
    let traced = run(&mut doc, "select.toWorkPath", json!({ "tolerance": 1 }));
    assert!(traced["knots"].as_u64().unwrap() >= 2, "{traced}");
    assert!(run(&mut doc, "path.list", json!({}))["workPath"].is_object());
    // Edit in Quick Mask Mode turns the selection into the Quick Mask, which is painted on and
    // left on: a file keeps the Quick Mask.
    run(&mut doc, "select.rect", json!({ "x": 40, "y": 20, "width": 20, "height": 20 }));
    assert_eq!(run(&mut doc, "select.editInQuickMaskMode", json!({ "on": true }))["quickMask"], true);
    run(&mut doc, "paint.stroke", json!({ "points": [[4, 44, 1], [30, 44, 1]], "size": 4, "color": {"rgb": "#ffffff"}, "target": "quickMask" }));
    let state = inspect(&doc);
    assert_eq!((state["quickMask"].clone(), state["hasSelection"].clone()), (json!(true), json!(false)), "{state}");
    select_top(&mut doc);
    assert_editable_round_trip(&mut doc);
    assert_eq!(work_path(&mut reopen(&doc)), work_path(&mut doc), "the work path after saving and reopening");
    let pictures = assert_channels_round_trip(&mut doc);
    assert_levels(
        &pictures,
        &[
            // The selected square and the white stroke.
            ("the Quick Mask", 50, 30, 255),
            ("the Quick Mask", 16, 44, 255),
            ("the Quick Mask", 10, 30, 0),
            // The ellipse, the rectangle added to it, and neither.
            ("Oval", 16, 16, 255),
            ("Oval", 45, 25, 255),
            ("Oval", 56, 40, 0),
            ("Lasso", 20, 20, 255),
            ("Lasso", 50, 20, 0),
        ],
    );
}

/// A new document with two blocks on a layer above the white Background: red at the left, blue
/// at the right.
fn two_blocks() -> PhotoDocument {
    let mut doc = new_doc();
    block(&mut doc, "Red", [6, 8, 18, 14], "#cc2200");
    block(&mut doc, "Blue", [36, 20, 20, 18], "#2244cc");
    doc
}

/// The names of the alpha and spot channels, in the Channels panel's order.
fn channel_names(doc: &mut PhotoDocument) -> Vec<Value> {
    run(doc, "channel.list", json!({}))["alpha"].as_array().unwrap().iter().map(|alpha| alpha["name"].clone()).collect()
}

#[test]
fn alpha_and_spot_channels_survive_save_and_reopen() {
    // A PSD stores a channel's opacity and a spot channel's solidity in whole percent, and their
    // colours as 16-bit RGB: these values are stored exactly.
    let mut doc = two_blocks();
    // New Channel: filled white, from a feathered selection, and black; each new channel is
    // targeted and shown.
    let white = run(
        &mut doc,
        "channel.new",
        json!({ "name": "White", "fill": "white", "color": {"rgb": "#00ff00"}, "opacity": 0.3, "indicates": "selected" }),
    );
    assert_eq!(white["channel"], 0);
    run(&mut doc, "select.rect", json!({ "x": 8, "y": 6, "width": 30, "height": 20, "ellipse": true, "feather": 2 }));
    run(&mut doc, "channel.new", json!({ "name": "Oval", "fill": "selection" }));
    run(&mut doc, "edit.deselectAll", json!({}));
    run(&mut doc, "channel.new", json!({ "name": "Black" }));
    let channels = run(&mut doc, "channel.list", json!({}));
    assert_eq!(channels["alpha"][0]["color"], json!({ "rgb": "#00FF00" }), "{channels}");
    assert_eq!(
        (channels["alpha"][0]["indicates"].clone(), channels["alpha"][0]["opacity"].clone()),
        (json!("selectedAreas"), json!(0.3)),
        "{channels}"
    );
    assert_eq!(channels["target"], json!({ "kind": "alpha", "index": 2 }), "{channels}");
    // With the black channel targeted, a stroke paints into it; a `target` sends a stroke into
    // another channel.
    run(&mut doc, "paint.stroke", json!({ "points": [[8, 40, 1], [56, 40, 1]], "size": 4, "color": {"rgb": "#ffffff"} }));
    run(&mut doc, "paint.pencil", json!({ "points": [[4, 30], [60, 30]], "size": 3, "color": {"rgb": "#000000"}, "target": {"channel": 0} }));
    // New Spot Channel from a selection, with its ink colour and solidity.
    run(&mut doc, "select.rect", json!({ "x": 30, "y": 4, "width": 24, "height": 12 }));
    run(&mut doc, "channel.newSpot", json!({ "name": "Gold", "color": {"rgb": "#d4a017"}, "solidity": 0.4 }));
    run(&mut doc, "edit.deselectAll", json!({}));
    // Duplicate Channel: a colour channel copied into a new channel, and that copy inverted.
    run(&mut doc, "channel.duplicate", json!({ "channel": "red", "name": "Red copy" }));
    run(&mut doc, "channel.duplicate", json!({ "channel": "Red copy", "name": "Inverted", "invert": true }));
    assert_eq!(channel_names(&mut doc), ["White", "Oval", "Black", "Gold", "Red copy", "Inverted"]);
    // What each holds, looked at in a copy: White and Black with their strokes, Gold where the
    // selection was, and the red of the red block, the blue one and the paper.
    let mut copy = reopen(&doc);
    let held = [
        ("White", 30, 10, 255),
        ("White", 30, 30, 0),
        ("Oval", 23, 16, 255),
        ("Oval", 60, 40, 0),
        ("Black", 30, 40, 255),
        ("Black", 30, 20, 0),
        ("Gold", 40, 10, 255),
        ("Gold", 10, 10, 0),
        ("Red copy", 10, 15, 0xcc),
        ("Red copy", 45, 30, 0x22),
        ("Red copy", 1, 1, 255),
        ("Inverted", 10, 15, 255 - 0xcc),
        ("Inverted", 45, 30, 255 - 0x22),
        ("Inverted", 1, 1, 0),
    ];
    assert_levels(&channel_pictures(&mut copy), &held);
    // Rename, Reorder and Delete Channel.
    run(&mut doc, "channel.rename", json!({ "channel": "White", "name": "Light" }));
    run(&mut doc, "channel.move", json!({ "channel": "Oval", "to": 0 }));
    run(&mut doc, "channel.delete", json!({ "channel": "Black" }));
    assert_eq!(channel_names(&mut doc), ["Oval", "Light", "Gold", "Red copy", "Inverted"]);
    // Channel Options: another name, colour, opacity and what the colour indicates; and an alpha
    // channel made a spot channel.
    run(
        &mut doc,
        "channel.options",
        json!({ "channel": "Light", "name": "Options", "indicates": "masked", "color": {"rgb": "#0000ff"}, "opacity": 0.75 }),
    );
    run(&mut doc, "channel.options", json!({ "channel": "Inverted", "indicates": "spot", "color": {"rgb": "#00aa88"}, "solidity": 0.6 }));
    let channels = run(&mut doc, "channel.list", json!({}));
    assert_eq!(channels["alpha"][1]["name"], "Options", "{channels}");
    assert_eq!(channels["alpha"][1]["color"], json!({ "rgb": "#0000FF" }), "{channels}");
    assert_eq!(channels["alpha"][2]["spot"], json!({ "color": {"rgb": "#D4A017"}, "solidity": 0.4 }), "{channels}");
    assert_eq!(channels["alpha"][4]["spot"], json!({ "color": {"rgb": "#00AA88"}, "solidity": 0.6 }), "{channels}");
    view_composite(&mut doc);
    select_top(&mut doc);
    // The same pixels after the channels were moved, renamed and given other options.
    let held: Vec<_> = held
        .into_iter()
        .filter(|held| held.0 != "Black")
        .map(|(name, x, y, level)| (if name == "White" { "Options" } else { name }, x, y, level))
        .collect();
    assert_levels(&assert_channels_round_trip(&mut doc), &held);
}

/// `assert_round_trip` for a document named apart from its file: a reopened file takes the name
/// it is opened under (`reopen` opens art.psd), so the document's name is left out.
fn assert_renamed_round_trip(doc: &mut PhotoDocument) {
    let without_name = |mut state: Value| {
        state.as_object_mut().unwrap().remove("name");
        state
    };
    let mut reopened = reopen(doc);
    let before = without_name(lasting(doc));
    let mut changed = Vec::new();
    differences("", &before, &without_name(lasting(&mut reopened)), &mut changed);
    assert!(changed.is_empty(), "the document after saving and reopening:\n{}", changed.join("\n"));
    assert!(composite(&reopened) == composite(doc), "the composite after saving and reopening");
    assert_eq!(without_name(lasting(&mut reopen(&reopened))), before, "a second save of the reopened file");
}

#[test]
fn merged_split_and_combined_channels_survive_save_and_reopen() {
    // Merge Spot Channel prints the spot ink into the image, which it flattens.
    let mut doc = two_blocks();
    run(&mut doc, "select.rect", json!({ "x": 8, "y": 6, "width": 30, "height": 20 }));
    run(&mut doc, "channel.newSpot", json!({ "name": "Gold", "color": {"rgb": "#d4a017"}, "solidity": 0.5 }));
    run(&mut doc, "edit.deselectAll", json!({}));
    run(&mut doc, "channel.mergeSpot", json!({ "channel": "Gold" }));
    assert!(channel_names(&mut doc).is_empty());
    assert_eq!(names_in(&inspect(&doc)["layers"]), ["Background"]);
    // On the white paper the ink has its own colour, whatever its solidity; outside it nothing
    // changes.
    let printed = composite(&doc);
    assert_eq!((at(&printed, 28, 10), at(&printed, 1, 1), at(&printed, 45, 30)), ([0xd4, 0xa0, 0x17], [255; 3], [0x22, 0x44, 0xcc]));
    assert_ne!(at(&printed, 10, 15), [0xcc, 0x22, 0x00], "the ink is printed over the red block");
    view_composite(&mut doc);
    select_top(&mut doc);
    assert_channels_round_trip(&mut doc);
    // Split Channels makes a grayscale document of each colour channel and closes the original;
    // Merge Channels combines the three into one RGB document.
    let mut doc = two_blocks();
    let whole = composite(&doc);
    assert_eq!(run(&mut doc, "channel.split", json!({}))["documents"], json!([0, 1, 2]));
    for (index, name) in ["art.psd_R", "art.psd_G", "art.psd_B"].iter().enumerate() {
        run(&mut doc, "file.activate", json!({ "document": index }));
        assert_eq!(inspect(&doc)["name"], *name);
        let plane = composite(&doc);
        for (x, y) in [(10, 15), (45, 30), (1, 1)] {
            assert_eq!(at(&plane, x, y), [at(&whole, x, y)[index]; 3], "{name} at {x}, {y}");
        }
        assert_renamed_round_trip(&mut doc);
    }
    // In this order: without `documents` the active one, blue, would be the red channel.
    assert_eq!(run(&mut doc, "channel.merge", json!({ "mode": "rgb", "documents": [0, 1, 2], "name": "Merged" }))["document"], 0);
    assert!(composite(&doc) == whole, "the merged channels give the picture they were split from");
    assert_eq!(inspect(&doc)["name"], "Merged");
    assert_eq!(run(&mut doc, "channel.list", json!({}))["composite"], "RGB");
    assert_renamed_round_trip(&mut doc);
}

/// The parameters of a tool used in a cell whose top-left corner is at `(x, y)`.
type AtCell = fn(i64, i64) -> Value;

/// The settings of each command in `tools`, as `(command, params)` of a tool used in square `cell`
/// of the canvas (`cell_at`), its top-left corner at `(x, y)`: the brushes, retouching and clone
/// tools that work on a layer's pixels, as `paint_cell` paints them.
fn retouching_tools() -> Vec<(&'static str, Value)> {
    let tools: [(&str, AtCell); 16] = [
        ("paint.pencil", |x, y| json!({ "points": [[x + 2, y + 6], [x + 14, y + 6]], "size": 2, "color": {"rgb": "#ff00ff"} })),
        (
            "paint.mixerBrush",
            |x, y| json!({ "points": [[x + 3, y + 3], [x + 13, y + 9]], "size": 5, "color": {"rgb": "#ff00ff"}, "wet": 0.5, "load": 0.5, "mix": 0.5 }),
        ),
        ("paint.colorReplacement", |x, y| json!({ "points": [[x + 4, y + 4], [x + 12, y + 8]], "size": 6, "color": {"rgb": "#00ff00"} })),
        ("paint.magicEraser", |x, y| json!({ "x": x + 8, "y": y + 6 })),
        ("paint.backgroundEraser", |x, y| json!({ "points": [[x + 4, y + 4], [x + 12, y + 8]], "size": 6 })),
        ("paint.cloneStamp", |x, y| json!({ "points": [[x + 12, y + 9], [x + 14, y + 10]], "size": 4, "source": [x + 8, y + 6] })),
        ("paint.patternStamp", |x, y| json!({ "points": [[x + 3, y + 3], [x + 13, y + 9]], "size": 6 })),
        ("paint.healingBrush", |x, y| json!({ "points": [[x + 12, y + 9], [x + 14, y + 10]], "size": 4, "source": [x + 8, y + 6] })),
        ("paint.spotHealing", |x, y| json!({ "points": [[x + 8, y + 6]], "size": 4 })),
        ("paint.dodge", |x, y| json!({ "points": [[x + 3, y + 3], [x + 13, y + 9]], "size": 6, "exposure": 1 })),
        ("paint.burn", |x, y| json!({ "points": [[x + 3, y + 3], [x + 13, y + 9]], "size": 6, "exposure": 1 })),
        ("paint.sponge", |x, y| json!({ "points": [[x + 3, y + 3], [x + 13, y + 9]], "size": 6 })),
        ("paint.blur", |x, y| json!({ "points": [[x + 3, y + 3], [x + 13, y + 9]], "size": 6, "strength": 1 })),
        ("paint.sharpen", |x, y| json!({ "points": [[x + 3, y + 3], [x + 13, y + 9]], "size": 6, "strength": 1 })),
        ("paint.smudge", |x, y| json!({ "points": [[x + 3, y + 3], [x + 13, y + 9]], "size": 6 })),
        ("paint.bucket", |x, y| json!({ "x": x + 1, "y": y + 11, "color": {"rgb": "#00ff88"} })),
    ];
    tools
        .iter()
        .enumerate()
        .map(|(cell, (command, params))| {
            let (x, y) = cell_at(cell);
            (*command, params(x, y))
        })
        .collect()
}

#[test]
fn painted_and_retouched_layers_survive_save_and_reopen() {
    // Each tool works on a layer painted in a cell of its own, inside a selection of that cell.
    let mut doc = new_doc();
    for (cell, (command, params)) in retouching_tools().into_iter().enumerate() {
        let id = paint_cell(&mut doc, command, cell);
        select_cell(&mut doc, cell);
        let before = composite(&doc);
        run(&mut doc, command, params);
        run(&mut doc, "edit.deselectAll", json!({}));
        let after = composite(&doc);
        let changed = changed_pixels(&before, &after);
        assert!(!changed.is_empty(), "{command} changes the picture");
        // Inside the selected cell alone, and never by emptying the layer.
        let (x, y) = cell_at(cell);
        let inside = |(at_x, at_y): &(i64, i64)| (x..x + CELL_W).contains(at_x) && (y..y + CELL_H).contains(at_y);
        assert!(changed.iter().all(inside), "{command} changes its cell alone: {changed:?}");
        assert!(area_of(&doc, id)[2..].iter().all(|side| *side > 2), "{command} leaves the layer its paint: {}", layer_of(&doc, id));
        // The tools that lay down a colour of their own.
        match command {
            "paint.pencil" => assert_eq!(at(&after, x + 8, y + 6), [0xff, 0x00, 0xff]),
            "paint.bucket" => assert_eq!(at(&after, x, y + 11), [0x00, 0xff, 0x88]),
            _ => {}
        }
    }
    select_top(&mut doc);
    assert_round_trip(&mut doc);
}

#[test]
fn patched_moved_restored_and_filled_layers_survive_save_and_reopen() {
    let mut doc = new_doc();
    // Each command works on a layer painted in a cell of its own; the picture must change.
    let changed = |doc: &mut PhotoDocument, command: &str, params: Value| {
        let before = composite(doc);
        let answer = run(doc, command, params);
        assert!(composite(doc) != before, "{command} changes the picture");
        answer
    };
    // Gradient, inside a selection of the cell.
    paint_cell(&mut doc, "paint.gradient", 0);
    select_cell(&mut doc, 0);
    let (x, y) = cell_at(0);
    changed(
        &mut doc,
        "paint.gradient",
        json!({ "from": [x, y], "to": [x + 16, y + 12], "colors": [{"rgb": "#ff0000"}, {"rgb": "#0000ff"}], "opacity": 0.5 }),
    );
    // Paint Bucket with a pattern, inside a selection of the cell.
    run(&mut doc, "edit.deselectAll", json!({}));
    paint_cell(&mut doc, "paint.bucket", 1);
    select_cell(&mut doc, 1);
    let (x, y) = cell_at(1);
    changed(&mut doc, "paint.bucket", json!({ "x": x + 1, "y": y + 11, "contents": "pattern", "scale": 0.5 }));
    run(&mut doc, "edit.deselectAll", json!({}));
    // Patch: a yellow blemish on an opaque blue block is repaired with the clean blue from where
    // the selection was dragged to (the patch is healed into the pixels around it, so it needs an
    // opaque layer).
    let (x, y) = cell_at(2);
    block(&mut doc, "paint.patch", [x, y, CELL_W, CELL_H], "#3366cc");
    run(&mut doc, "paint.stroke", json!({ "points": [[x + 4, y + 6, 1], [x + 5, y + 6, 1]], "size": 3, "hardness": 1, "color": {"rgb": "#ffff00"} }));
    run(&mut doc, "select.rect", json!({ "x": x + 1, "y": y + 3, "width": 7, "height": 7 }));
    assert_eq!(at(&composite(&doc), x + 4, y + 6), [0xff, 0xff, 0x00]);
    let patched = changed(&mut doc, "paint.patch", json!({ "offset": [8, 0] }));
    assert_eq!(patched["offset"], json!([8, 0]), "{patched}");
    let blue = [0x33, 0x66, 0xcc];
    let shown = composite(&doc);
    for (px, py) in [(4, 6), (5, 6), (1, 1), (12, 6), (15, 11)] {
        assert!(apart(&at(&shown, x + px, y + py), &blue) <= 2, "the block is blue at {px}, {py}: {:?}", at(&shown, x + px, y + py));
    }
    // Smart Move: a red square on a blue block moves by the offset, and the place it left is filled
    // from what is around it, here the blue and the bare canvas beside the block.
    let (x, y) = cell_at(3);
    block(&mut doc, "paint.smartMove", [x, y, CELL_W, CELL_H], "#3366cc");
    run(&mut doc, "select.rect", json!({ "x": x + 2, "y": y + 3, "width": 4, "height": 4 }));
    run(&mut doc, "edit.fill", json!({ "color": {"rgb": "#cc2200"} }));
    run(&mut doc, "select.rect", json!({ "x": x + 1, "y": y + 2, "width": 6, "height": 6 }));
    let moved = changed(&mut doc, "paint.smartMove", json!({ "offset": [8, 2] }));
    assert_eq!(moved["mode"], "move", "{moved}");
    let shown = composite(&doc);
    assert!(apart(&at(&shown, x + 11, y + 6), &[0xcc, 0x22, 0x00]) <= 8, "the red square is there: {:?}", at(&shown, x + 11, y + 6));
    assert!(at(&shown, x + 3, y + 4)[2] > 128, "and not where it was: {:?}", at(&shown, x + 3, y + 4));
    assert_eq!(at(&shown, x + 15, y), blue, "the rest of the block stays");
    run(&mut doc, "edit.deselectAll", json!({}));
    // History Brush paints back the state before a blur of the cell.
    let blurred = paint_cell(&mut doc, "paint.historyBrush", 4);
    select_cell(&mut doc, 4);
    run(&mut doc, "filter.blur.gaussianBlur", json!({ "radius": 3 }));
    run(&mut doc, "edit.deselectAll", json!({}));
    let history = inspect(&doc)["history"].as_array().unwrap().clone();
    let state = history.iter().rposition(|entry| entry == "Gaussian Blur").unwrap() - 1;
    let (x, y) = cell_at(4);
    changed(&mut doc, "paint.historyBrush", json!({ "layer": blurred, "points": [[x + 3, y + 3], [x + 13, y + 9]], "size": 6, "state": state }));
    // Red Eye darkens a red pupil in an eye that fills the four cells at the bottom left.
    run(&mut doc, "layer.new.layer", json!({ "name": "paint.redEye" }));
    run(&mut doc, "select.rect", json!({ "x": 4, "y": 26, "width": 20, "height": 20, "ellipse": true }));
    run(&mut doc, "edit.fill", json!({ "color": {"rgb": "#f0d0b0"} }));
    run(&mut doc, "select.rect", json!({ "x": 10, "y": 32, "width": 8, "height": 8, "ellipse": true }));
    run(&mut doc, "edit.fill", json!({ "color": {"rgb": "#e01010"} }));
    run(&mut doc, "edit.deselectAll", json!({}));
    let fixed = changed(&mut doc, "paint.redEye", json!({ "x": 14, "y": 36 }));
    assert!(fixed["pixels"].as_u64().unwrap() > 0, "{fixed}");
    select_top(&mut doc);
    assert_round_trip(&mut doc);
    // Smart Move on a layer that is blue all over: the red square moves and leaves only blue.
    let mut doc = new_doc();
    block(&mut doc, "Blue", [0, 0, i64::from(W), i64::from(H)], "#3366cc");
    let bare = composite(&doc);
    run(&mut doc, "select.rect", json!({ "x": 10, "y": 12, "width": 8, "height": 8 }));
    run(&mut doc, "edit.fill", json!({ "color": {"rgb": "#cc2200"} }));
    run(&mut doc, "select.rect", json!({ "x": 8, "y": 10, "width": 12, "height": 12 }));
    run(&mut doc, "paint.smartMove", json!({ "offset": [30, 14] }));
    run(&mut doc, "edit.deselectAll", json!({}));
    let shown = composite(&doc);
    assert!(apart(&at(&shown, 44, 30), &[0xcc, 0x22, 0x00]) <= 8, "the red square is there: {:?}", at(&shown, 44, 30));
    let strays: Vec<_> = changed_pixels(&bare, &shown).into_iter().filter(|(x, y)| !((38..50).contains(x) && (24..36).contains(y))).collect();
    assert!(strays.iter().all(|(x, y)| apart(&at(&shown, *x, *y), &blue) <= 2), "all else is blue: {strays:?}");
    assert_round_trip(&mut doc);
}

/// Each gradient fill layer's settings as Gradient Fill Settings (`gradient.fill.get`) answers
/// them, with the layer given by its name: inspect leaves out a gradient fill's opacity stops,
/// midpoints, offset, dither and alignment.
fn gradient_fills(doc: &mut PhotoDocument) -> Vec<Value> {
    let layers = every_layer(&inspect(doc));
    layers
        .iter()
        .filter(|layer| layer["fillContent"]["gradient"].is_object())
        .map(|layer| {
            let mut answer = run(doc, "gradient.fill.get", json!({ "layer": layer["id"] }));
            answer["layer"] = layer["name"].clone();
            answer
        })
        .collect()
}

/// `assert_round_trip`, then each gradient fill's settings (`gradient_fills`): the reopened file
/// must answer the same.
fn assert_gradient_fills_round_trip(doc: &mut PhotoDocument) {
    assert_round_trip(doc);
    let mut changed = Vec::new();
    differences("", &Value::Array(gradient_fills(doc)), &Value::Array(gradient_fills(&mut reopen(doc))), &mut changed);
    assert!(changed.is_empty(), "the gradient fills after saving and reopening:\n{}", changed.join("\n"));
}

#[test]
fn gradient_fill_layers_survive_save_and_reopen() {
    // A PSD stores a stop's location in 1/4096 and a midpoint in whole percent: every location and
    // midpoint here is stored exactly.
    let mut doc = new_doc();
    // Gradient (Live) with its handles, stops, style, reverse and dither, masked by the selection.
    select_cell(&mut doc, 0);
    let (x, y) = cell_at(0);
    let added = run(
        &mut doc,
        "gradient.fill.add",
        json!({ "from": [x, y], "to": [x + 16, y + 12], "style": "radial", "stops": [[0, {"rgb": "#ffee00"}], [0.5, {"rgb": "#ff0000"}], [1, {"rgb": "#220066"}]], "reverse": true, "dither": false }),
    );
    run(&mut doc, "edit.deselectAll", json!({}));
    let first = added["layer"].as_i64().unwrap();
    let settings = run(&mut doc, "gradient.fill.get", json!({ "layer": first }));
    assert_eq!(
        (settings["style"].clone(), settings["reverse"].clone(), settings["dither"].clone()),
        (json!("radial"), json!(true), json!(false)),
        "{settings}"
    );
    assert_eq!(layer_of(&doc, first)["hasMask"], true);
    // Edit Gradient Fill: style, angle, scale, offset, reverse, dither and alignment; then the
    // handles.
    select_cell(&mut doc, 1);
    let (x, y) = cell_at(1);
    let second = run(
        &mut doc,
        "gradient.fill.add",
        json!({ "from": [x, y], "to": [x + 16, y + 12], "stops": [[0, {"rgb": "#ff2000"}], [1, {"rgb": "#0020ff"}]] }),
    )["layer"]
        .as_i64()
        .unwrap();
    run(&mut doc, "edit.deselectAll", json!({}));
    let set = run(
        &mut doc,
        "gradient.fill.set",
        json!({ "layer": second, "style": "diamond", "angle": 30, "scale": 0.75, "offset": [0.25, -0.125], "reverse": true, "dither": false, "align": true }),
    );
    assert_eq!(
        (set["style"].clone(), set["angle"].clone(), set["scale"].clone(), set["offset"].clone()),
        (json!("diamond"), json!(30.0), json!(0.75), json!([0.25, -0.125])),
        "{set}"
    );
    assert_eq!((set["reverse"].clone(), set["dither"].clone(), set["align"].clone()), (json!(true), json!(false), json!(true)), "{set}");
    select_cell(&mut doc, 2);
    let (x, y) = cell_at(2);
    let third = run(
        &mut doc,
        "gradient.fill.add",
        json!({ "from": [x, y], "to": [x + 16, y + 12], "stops": [[0, {"rgb": "#ff2000"}], [1, {"rgb": "#0020ff"}]] }),
    )["layer"]
        .as_i64()
        .unwrap();
    run(&mut doc, "edit.deselectAll", json!({}));
    let before = composite(&doc);
    let set = run(&mut doc, "gradient.fill.set", json!({ "layer": third, "from": [16, 12], "to": [48, 36] }));
    assert_eq!((set["from"].clone(), set["to"].clone()), (json!([16.0, 12.0]), json!([48.0, 36.0])), "{set}");
    assert!(composite(&doc) != before, "the handles change the picture");
    // New stops and midpoints.
    select_cell(&mut doc, 3);
    let (x, y) = cell_at(3);
    let fourth = run(
        &mut doc,
        "gradient.fill.add",
        json!({ "from": [x, y], "to": [x + 16, y + 12], "stops": [[0, {"rgb": "#ff2000"}], [1, {"rgb": "#0020ff"}]] }),
    )["layer"]
        .as_i64()
        .unwrap();
    run(&mut doc, "edit.deselectAll", json!({}));
    let set = run(
        &mut doc,
        "gradient.fill.set",
        json!({ "layer": fourth, "stops": [[0, {"rgb": "#000000"}], [0.25, {"rgb": "#ff0000"}], [1, {"rgb": "#ffffff"}]], "midpoints": [0.25, 0.75] }),
    );
    assert_eq!(set["midpoints"], json!([0.25, 0.75]), "{set}");
    // Edit Gradient Stop: add, move, recolour and delete colour stops, and move a midpoint.
    select_cell(&mut doc, 4);
    let (x, y) = cell_at(4);
    let fifth = run(
        &mut doc,
        "gradient.fill.add",
        json!({ "from": [x, y], "to": [x + 16, y + 12], "stops": [[0, {"rgb": "#ff2000"}], [1, {"rgb": "#0020ff"}]] }),
    )["layer"]
        .as_i64()
        .unwrap();
    run(&mut doc, "edit.deselectAll", json!({}));
    for edit in [
        json!({ "action": "add", "location": 0.5, "color": {"rgb": "#00ff00"} }),
        json!({ "action": "move", "index": 1, "location": 0.75 }),
        json!({ "action": "color", "index": 0, "color": {"rgb": "#ffff00"} }),
        json!({ "action": "add", "location": 0.25, "color": {"rgb": "#ff00ff"} }),
        json!({ "action": "delete", "index": 1 }),
        json!({ "action": "midpoint", "index": 0, "location": 0.25 }),
    ] {
        let mut params = edit.clone();
        params["layer"] = json!(fifth);
        let before = run(&mut doc, "gradient.fill.get", json!({ "layer": fifth }));
        assert_ne!(run(&mut doc, "gradient.fill.stop", params), before, "gradient.fill.stop {edit}");
    }
    let settings = run(&mut doc, "gradient.fill.get", json!({ "layer": fifth }));
    assert_eq!(settings["stops"], json!([[0.0, {"rgb": "#FFFF00"}], [0.75, {"rgb": "#00FF00"}], [1.0, {"rgb": "#0020FF"}]]), "{settings}");
    assert_eq!(settings["midpoints"], json!([0.25, 0.5]), "{settings}");
    select_top(&mut doc);
    assert_gradient_fills_round_trip(&mut doc);
}

/// The patterns the document keeps (`pattern.list`, those `inDocument`), without `inLibrary`:
/// the pattern library belongs to the app's preferences, not to the file.
fn document_patterns(doc: &mut PhotoDocument) -> Vec<Value> {
    let patterns = run(doc, "pattern.list", json!({}));
    patterns
        .as_array()
        .unwrap()
        .iter()
        .filter(|pattern| pattern["inDocument"] == true)
        .map(|pattern| {
            let mut pattern = pattern.clone();
            pattern.as_object_mut().unwrap().remove("inLibrary");
            pattern
        })
        .collect()
}

#[test]
fn document_patterns_survive_save_and_reopen() {
    let files = TempDir::new();
    let [exported, saved, reread] = ["patterns.pat", "patterns-saved.pat", "patterns-reread.pat"].map(|name| files.file(name));
    let mut doc = new_doc();
    paint_cell(&mut doc, "Cell", 5);
    let (x, y) = cell_at(5);
    run(&mut doc, "edit.definePattern", json!({ "name": "Cell pattern", "area": {"x": x, "y": y, "width": CELL_W, "height": CELL_H} }));
    // The pattern goes out to a .pat file and comes back into the library from it.
    assert_eq!(run(&mut doc, "pattern.export", json!({ "path": exported, "patterns": ["Cell pattern"] }))["count"], 1);
    run(&mut doc, "pattern.delete", json!({ "pattern": "Cell pattern" }));
    assert_eq!(run(&mut doc, "pattern.import", json!({ "path": exported }))["imported"].as_array().unwrap().len(), 1);
    // A Pattern Fill layer copies the pattern into the document.
    select_cell(&mut doc, 0);
    run(&mut doc, "layer.newFillLayer.pattern", json!({ "pattern": "Cell pattern", "scale": 1 }));
    run(&mut doc, "edit.deselectAll", json!({}));
    // Rename Pattern renames the document's copy too; deleted from the library, the pattern stays
    // in the document.
    run(&mut doc, "pattern.rename", json!({ "pattern": "Cell pattern", "name": "Renamed pattern" }));
    let in_library = |doc: &mut PhotoDocument| {
        let patterns = run(doc, "pattern.list", json!({}));
        patterns.as_array().unwrap().iter().any(|pattern| pattern["name"] == "Renamed pattern" && pattern["inLibrary"] == true)
    };
    assert!(in_library(&mut doc));
    run(&mut doc, "pattern.delete", json!({ "pattern": "Renamed pattern" }));
    assert!(!in_library(&mut doc), "the pattern is gone from the library");
    let kept = document_patterns(&mut doc);
    assert_eq!(kept.len(), 1, "{kept:?}");
    assert_eq!(kept[0]["name"], "Renamed pattern", "{kept:?}");
    select_top(&mut doc);
    assert_round_trip(&mut doc);
    // Patterns (`pattern.list`) and Export Patterns only read: the reopened file lists the same
    // document pattern and exports the same bytes.
    let mut reopened = reopen(&doc);
    assert_eq!(document_patterns(&mut reopened), kept, "the document's patterns after saving and reopening");
    run(&mut doc, "pattern.export", json!({ "path": saved, "patterns": ["Renamed pattern"] }));
    run(&mut reopened, "pattern.export", json!({ "path": reread, "patterns": ["Renamed pattern"] }));
    let (original, again) = (std::fs::read(&saved).unwrap(), std::fs::read(&reread).unwrap());
    assert!(original == again, "the exported pattern after saving and reopening");
}

// Paths, shapes and clipping paths; type layers, their styles and their type features.

/// A closed path with a smooth point between corners, in the canvas's top half.
fn curve() -> Value {
    json!({ "subpaths": [{ "closed": true, "knots": [
        {"anchor": [8, 8], "out": [16, 4]},
        {"anchor": [40, 10], "in": [32, 4], "out": [48, 16], "smooth": true},
        [44, 36],
        [10, 38]
    ] }] })
}

/// The document's paths as the read commands answer them: the Paths panel (`path.list`, without
/// the session's layer id of the active layer's path), and each saved path and the work path
/// (`path.info`) with their points at the precision a PSD keeps (`psd_path_precision`).
fn document_paths(doc: &mut PhotoDocument) -> Value {
    let size = size_of(doc);
    let mut list = run(doc, "path.list", json!({}));
    let mut saved = Vec::new();
    for path in list["paths"].as_array().unwrap().clone() {
        let mut answer = run(doc, "path.info", json!({ "name": path["name"] }));
        psd_path_precision(&mut answer["path"], size);
        saved.push(answer);
    }
    let work = if list["workPath"].is_object() { work_path(doc) } else { Value::Null };
    list["layerPath"].as_object_mut().map(|path| path.remove("layer"));
    json!({ "list": list, "saved": saved, "work": work })
}

/// The reopened file must answer the paths the same (`document_paths`).
fn assert_paths_round_trip(doc: &mut PhotoDocument) {
    let mut changed = Vec::new();
    differences("", &document_paths(doc), &document_paths(&mut reopen(doc)), &mut changed);
    assert!(changed.is_empty(), "the paths after saving and reopening:\n{}", changed.join("\n"));
}

#[test]
fn shape_layers_survive_save_and_reopen() {
    let mut doc = new_doc();
    let info = |doc: &mut PhotoDocument, id: i64| run(doc, "shape.info", json!({ "layer": id }));
    let id = |answer: &Value| answer["layer"].as_i64().unwrap();
    let frame = |cell: usize| {
        let (x, y) = cell_at(cell);
        json!({ "x": x + 2, "y": y + 2, "width": 12, "height": 8 })
    };
    // New Shape Layer of each kind whose parameters a file keeps, one per cell: a rectangle with a
    // dashed stroke, a rounded rectangle, an ellipse with a gradient fill, a line and a free path,
    // and a rectangle with an ellipse subtracted from it.
    let rectangle = run(
        &mut doc,
        "shape.add",
        json!({ "kind": "rectangle", "frame": frame(0), "fill": {"rgb": "#aa3388"}, "name": "Rectangle",
            "stroke": {"width": 2, "paint": {"rgb": "#112233"}, "opacity": 0.5, "align": "inside", "cap": "round", "join": "bevel", "dashes": [2, 1], "dashOffset": 1, "miterLimit": 4} }),
    );
    assert_eq!(
        (rectangle["kind"].clone(), rectangle["stroke"]["dashes"].clone(), rectangle["stroke"]["join"].clone()),
        (json!("rectangle"), json!([2.0, 1.0]), json!("bevel"))
    );
    let rounded = run(
        &mut doc,
        "shape.add",
        json!({ "kind": "roundedRectangle", "frame": frame(1), "radii": {"topLeft": 1, "topRight": 2, "bottomRight": 3, "bottomLeft": 0}, "fill": {"rgb": "#3388aa"} }),
    );
    assert_eq!(rounded["live"]["radii"]["bottomRight"], 3.0, "{rounded}");
    let gradient = json!({ "gradient": {"stops": [[0, {"rgb": "#ff0000"}], [1, {"rgb": "#0000ff"}]], "angle": 30, "scale": 1, "style": "linear", "reverse": true} });
    let ellipse = run(&mut doc, "shape.add", json!({ "kind": "ellipse", "frame": frame(2), "fill": gradient }));
    assert_eq!((ellipse["kind"].clone(), ellipse["fill"]["gradient"]["reverse"].clone()), (json!("ellipse"), json!(true)), "{ellipse}");
    let (x, y) = cell_at(3);
    let line = run(
        &mut doc,
        "shape.add",
        json!({ "kind": "line", "from": [x + 2, y + 2], "to": [x + 14, y + 10], "strokeWidth": 2, "fill": {"rgb": "#22aa44"} }),
    );
    assert_eq!(line["live"]["strokeWidth"], 2.0, "{line}");
    let free = run(&mut doc, "shape.add", json!({ "kind": "path", "path": triangle(4), "fill": {"rgb": "#cc8800"}, "name": "Free" }));
    assert_eq!(free["kind"], "path");
    let cut = id(&run(&mut doc, "shape.add", json!({ "kind": "rectangle", "frame": frame(5), "fill": {"rgb": "#2244cc"}, "name": "Cut" })));
    let (x, y) = cell_at(5);
    let added = run(
        &mut doc,
        "shape.add",
        json!({ "kind": "ellipse", "frame": {"x": x + 5, "y": y + 3, "width": 6, "height": 6}, "addTo": cut, "operation": "subtract" }),
    );
    assert_eq!(added["path"]["subpaths"][1]["operation"], "subtract", "{added}");
    // Edit Shape: a new frame and name, corner radii, a move and a transform, a fill and a stroke
    // merged into the current one, no fill, a new path, and a subpath's operation.
    let shapes: Vec<i64> = (6..13)
        .map(|cell| {
            id(&run(
                &mut doc,
                "shape.add",
                json!({ "kind": "rectangle", "frame": frame(cell), "fill": {"rgb": "#aa3388"}, "stroke": {"width": 1, "paint": {"rgb": "#112233"}} }),
            ))
        })
        .collect();
    let (x, y) = cell_at(6);
    let edited =
        run(&mut doc, "shape.edit", json!({ "layer": shapes[0], "frame": {"x": x + 4, "y": y + 3, "width": 8, "height": 6}, "name": "Edited" }));
    assert_eq!((edited["live"]["frame"]["width"].clone(), edited["name"].clone()), (json!(8.0), json!("Edited")), "{edited}");
    assert_eq!(run(&mut doc, "shape.edit", json!({ "layer": shapes[1], "radii": 3 }))["kind"], "roundedRectangle");
    let moved = run(&mut doc, "shape.edit", json!({ "layer": shapes[2], "move": [1, 1] }));
    assert_eq!(moved["live"]["frame"]["x"], json!(cell_at(8).0 as f64 + 3.0), "{moved}");
    assert_eq!(run(&mut doc, "shape.edit", json!({ "layer": shapes[2], "transform": [1, 0, 0.25, 1, 0, 0] }))["kind"], "path");
    let painted = run(&mut doc, "shape.edit", json!({ "layer": shapes[3], "fill": {"rgb": "#22aa44"}, "stroke": {"width": 2, "align": "outside"} }));
    assert_eq!(
        (painted["fill"].clone(), painted["stroke"]["width"].clone(), painted["stroke"]["paint"].clone()),
        (json!({"rgb": "#22AA44"}), json!(2.0), json!({"rgb": "#112233"})),
        "{painted}"
    );
    assert!(run(&mut doc, "shape.edit", json!({ "layer": shapes[4], "fill": null })).get("fill").is_none());
    let reshaped = run(&mut doc, "shape.edit", json!({ "layer": shapes[5], "path": triangle(11) }));
    assert_eq!((reshaped["kind"].clone(), reshaped["path"]["subpaths"][0]["knots"].as_array().unwrap().len()), (json!("path"), 3), "{reshaped}");
    let (x, y) = cell_at(12);
    run(&mut doc, "shape.add", json!({ "kind": "rectangle", "frame": {"x": x + 6, "y": y + 4, "width": 8, "height": 6}, "addTo": shapes[6] }));
    let excluded = run(&mut doc, "shape.edit", json!({ "layer": shapes[6], "operation": "exclude", "subpath": 1 }));
    assert_eq!(excluded["path"]["subpaths"][1]["operation"], "exclude", "{excluded}");
    // Free Transform Path and Drag Segment on a shape layer's path ("layer").
    let before = info(&mut doc, id(&free))["path"].clone();
    run(&mut doc, "path.transform", json!({ "name": "layer", "layer": id(&free), "angle": 15 }));
    assert_ne!(info(&mut doc, id(&free))["path"], before);
    let before = info(&mut doc, shapes[5])["path"].clone();
    run(&mut doc, "path.bendSegment", json!({ "name": "layer", "layer": shapes[5], "subpath": 0, "knot": 0, "move": [0, -2] }));
    assert_ne!(info(&mut doc, shapes[5])["path"], before);
    // Rasterize Shape.
    let raster = id(&run(&mut doc, "shape.add", json!({ "kind": "ellipse", "frame": frame(13), "fill": {"rgb": "#118844"} })));
    let before = composite(&doc);
    run(&mut doc, "shape.rasterize", json!({ "layer": raster }));
    assert_eq!(layer_of(&doc, raster)["kind"], "raster");
    assert!(apart(&composite(&doc), &before) <= 1, "the pixel layer shows the shape: {}", apart(&composite(&doc), &before));
    // Copy Fill and Copy Complete Stroke copy the active shape layer's; Paste Fill and Paste Complete
    // Stroke give them to another shape layer.
    let source = id(&run(
        &mut doc,
        "shape.add",
        json!({ "kind": "rectangle", "frame": frame(14), "fill": {"rgb": "#cc2200"}, "stroke": {"width": 2, "paint": {"rgb": "#2244cc"}, "dashes": [1, 1]}, "name": "Source" }),
    ));
    let target = id(&run(&mut doc, "shape.add", json!({ "kind": "ellipse", "frame": frame(15), "fill": {"rgb": "#22aa44"}, "name": "Target" })));
    select_layers(&mut doc, &[source]);
    run(&mut doc, "path.style.copyFill", json!({}));
    run(&mut doc, "path.style.copyStroke", json!({}));
    select_layers(&mut doc, &[target]);
    run(&mut doc, "path.style.pasteFill", json!({ "layer": target }));
    let pasted = run(&mut doc, "path.style.pasteStroke", json!({ "layer": target }));
    let copied = info(&mut doc, source);
    assert_eq!((pasted["fill"].clone(), pasted["stroke"].clone()), (copied["fill"].clone(), copied["stroke"].clone()), "{pasted}");
    select_top(&mut doc);
    // Shape Layer Info, Paths and Path Info only read: the reopened file must answer them the same
    // for every layer and path.
    assert_editable_round_trip(&mut doc);
    assert_paths_round_trip(&mut doc);
}

#[test]
fn saved_work_and_clipping_paths_survive_save_and_reopen() {
    let mut doc = new_doc();
    let path = |doc: &mut PhotoDocument, name: &str| run(doc, "path.info", json!({ "name": name }))["path"].clone();
    let list = |doc: &mut PhotoDocument| run(doc, "path.list", json!({}));
    // Set Path saves a path, adds a subpath to it with an operation, and saves an open, inverted
    // path; renaming the work path saves it too.
    run(&mut doc, "path.set", json!({ "name": "Triangles", "path": triangle(0) }));
    let added = run(&mut doc, "path.set", json!({ "name": "Triangles", "path": triangle(5), "operation": "subtract" }));
    assert_eq!(added["path"]["subpaths"][1]["operation"], "subtract", "{added}");
    run(
        &mut doc,
        "path.set",
        json!({ "name": "Open", "path": { "subpaths": [{ "closed": false, "knots": [[4, 40], [30, 30], [60, 44]] }], "inverted": true } }),
    );
    let open = path(&mut doc, "Open");
    assert_eq!((open["inverted"].clone(), open["subpaths"][0]["closed"].clone()), (json!(true), json!(false)), "{open}");
    run(&mut doc, "path.set", json!({ "path": triangle(10) }));
    assert_eq!(run(&mut doc, "path.rename", json!({ "name": "work", "to": "From Work" }))["name"], "From Work");
    assert!(list(&mut doc)["workPath"].is_null());
    run(&mut doc, "path.rename", json!({ "name": "Open", "to": "Open path" }));
    run(&mut doc, "path.set", json!({ "name": "Doomed", "path": triangle(15) }));
    run(&mut doc, "path.delete", json!({ "name": "Doomed" }));
    let names: Vec<Value> = list(&mut doc)["paths"].as_array().unwrap().iter().map(|path| path["name"].clone()).collect();
    assert_eq!(names, ["Triangles", "Open path", "From Work"]);
    // Free Transform Path on a saved path and on the work path.
    let before = path(&mut doc, "Triangles");
    run(&mut doc, "path.transform", json!({ "name": "Triangles", "translateX": 4, "translateY": -2, "scaleX": 1.5, "scaleY": 0.5, "angle": 30 }));
    assert_ne!(path(&mut doc, "Triangles"), before);
    run(&mut doc, "path.set", json!({ "path": curve() }));
    let before = path(&mut doc, "work");
    assert_eq!(
        run(&mut doc, "path.transform", json!({ "name": "work", "matrix": [0.5, 0, 0, 0.5, 8, 4] }))["matrix"],
        json!([0.5, 0.0, 0.0, 0.5, 8.0, 4.0])
    );
    assert_ne!(path(&mut doc, "work"), before);
    // Drag Anchor Points and Convert Point on a saved path; Drag Direction Point (smooth and
    // independent) and Drag Segment on the work path.
    run(&mut doc, "path.set", json!({ "name": "Curve", "path": curve() }));
    let dragged = run(&mut doc, "path.moveAnchors", json!({ "name": "Curve", "anchors": [[0, 1], [0, 2]], "move": [3, -2] }));
    assert_eq!(dragged["path"]["subpaths"][0]["knots"][1]["anchor"], json!([43.0, 8.0]), "{dragged}");
    let converted = run(&mut doc, "path.convertPoint", json!({ "name": "Curve", "subpath": 0, "knot": 1 }));
    assert_eq!(converted["path"]["subpaths"][0]["knots"][1]["smooth"], false, "{converted}");
    let handle = run(&mut doc, "path.moveHandle", json!({ "subpath": 0, "knot": 1, "handle": "out", "to": [30, 12] }));
    assert_eq!(handle["path"]["subpaths"][0]["knots"][1]["out"], json!([30.0, 12.0]), "{handle}");
    let corner = run(&mut doc, "path.moveHandle", json!({ "subpath": 0, "knot": 0, "handle": "out", "to": [12, 2], "independent": true }));
    assert_eq!(corner["path"]["subpaths"][0]["knots"][0]["out"], json!([12.0, 2.0]), "{corner}");
    let before = path(&mut doc, "work");
    run(&mut doc, "path.bendSegment", json!({ "subpath": 0, "knot": 2, "t": 0.5, "move": [0, 2] }));
    assert_ne!(path(&mut doc, "work"), before);
    // Free Transform Path and Convert Point on a vector mask ("layer").
    let masked = paint_cell(&mut doc, "Masked", 6);
    run(&mut doc, "layer.vectorMask.add", json!({ "layer": masked, "path": triangle(6) }));
    let mask = run(&mut doc, "layer.vectorMask.info", json!({ "layer": masked }));
    run(&mut doc, "path.transform", json!({ "name": "layer", "layer": masked, "translateX": 2 }));
    assert_ne!(run(&mut doc, "layer.vectorMask.info", json!({ "layer": masked })), mask);
    let (x, y) = cell_at(6);
    let smooth = run(&mut doc, "path.convertPoint", json!({ "name": "layer", "layer": masked, "subpath": 0, "knot": 1, "out": [x + 20, y + 4] }));
    assert_eq!(smooth["path"]["subpaths"][0]["knots"][1]["smooth"], true, "{smooth}");
    // Clipping Path names a saved path; renaming the path renames the clipping path.
    assert_eq!(run(&mut doc, "path.clippingPath.set", json!({ "name": "Triangles" }))["name"], "Triangles");
    run(&mut doc, "path.rename", json!({ "name": "Triangles", "to": "Clip" }));
    assert_eq!(list(&mut doc)["clippingPath"], json!({ "name": "Clip", "flatness": 0.0 }));
    // Fill Path and Stroke Path (brush, pencil and eraser) paint pixel layers; Make Selection from
    // Path gives a selection that a fill paints.
    let pixel = |doc: &mut PhotoDocument, x: i64, y: i64| run(doc, "file.pixel", json!({ "x": x, "y": y }));
    run(&mut doc, "layer.new.layer", json!({ "name": "Filled" }));
    let (x, y) = cell_at(10);
    let white = pixel(&mut doc, x + 8, y + 4);
    run(&mut doc, "path.fill", json!({ "name": "From Work", "color": {"rgb": "#cc8800"}, "opacity": 0.8 }));
    assert_ne!(pixel(&mut doc, x + 8, y + 4), white, "Fill Path paints the path");
    run(&mut doc, "layer.new.layer", json!({ "name": "Stroked" }));
    let before = composite(&doc);
    run(&mut doc, "path.stroke", json!({ "name": "Curve", "tool": "brush", "size": 2, "hardness": 0.8, "color": {"rgb": "#2244cc"} }));
    assert!(composite(&doc) != before, "Stroke Path paints along the path");
    let before = composite(&doc);
    run(&mut doc, "path.stroke", json!({ "name": "Open path", "tool": "pencil", "size": 1, "color": {"rgb": "#cc2244"} }));
    assert!(composite(&doc) != before, "Stroke Path with the pencil");
    block(&mut doc, "Erased", [34, 26, 28, 20], "#22aa44");
    let green = [0x22, 0xaa, 0x44];
    assert_eq!(at(&composite(&doc), 45, 37), green);
    run(&mut doc, "path.stroke", json!({ "name": "Open path", "tool": "eraser", "size": 3 }));
    let shown = composite(&doc);
    assert_ne!(at(&shown, 45, 37), green, "Stroke Path with the eraser erases along the path");
    assert_eq!([(38, 42), (56, 30), (61, 27)].map(|(x, y)| at(&shown, x, y)), [green; 3], "and nowhere else");
    run(&mut doc, "layer.new.layer", json!({ "name": "From Selection" }));
    assert_eq!(run(&mut doc, "path.toSelection", json!({ "name": "Curve", "feather": 1 }))["selected"], true);
    let before = composite(&doc);
    run(&mut doc, "edit.fill", json!({ "color": {"rgb": "#6600cc"} }));
    run(&mut doc, "edit.deselectAll", json!({}));
    assert!(composite(&doc) != before, "the selection made from the path is filled");
    select_top(&mut doc);
    // Paths, Path Info and Vector Mask Info only read: the reopened file must answer them the same.
    assert_editable_round_trip(&mut doc);
    assert_paths_round_trip(&mut doc);
    // Clear Clipping Path and Delete Path on the work path: a file keeps neither.
    let mut doc = new_doc();
    run(&mut doc, "path.set", json!({ "name": "Clip", "path": triangle(5) }));
    let clip = path(&mut doc, "Clip");
    run(&mut doc, "path.clippingPath.set", json!({ "name": "Clip" }));
    run(&mut doc, "path.clippingPath.clear", json!({}));
    run(&mut doc, "path.set", json!({ "path": curve() }));
    run(&mut doc, "path.delete", json!({ "name": "work" }));
    let paths = list(&mut doc);
    assert!(paths["clippingPath"].is_null() && paths["workPath"].is_null(), "{paths}");
    let names: Vec<Option<&str>> = paths["paths"].as_array().unwrap().iter().map(|path| path["name"].as_str()).collect();
    assert_eq!((names, path(&mut doc, "Clip")), (vec![Some("Clip")], clip), "the saved path stays");
    assert_round_trip(&mut doc);
    assert_paths_round_trip(&mut doc);
}

/// A point type layer named `name` with its baseline's start at the bottom left of `cell`, in the
/// default black, 12 pt Inter, and the active layer.
fn type_in(doc: &mut PhotoDocument, text: &str, name: &str, cell: usize) -> i64 {
    let (x, y) = cell_at(cell);
    run(doc, "text.add", json!({ "text": text, "x": x + 1, "y": y + 10, "name": name }));
    active(doc)
}

/// A paragraph type layer over the whole canvas, in the default black, 12 pt Inter, and the active
/// layer.
fn paragraph_type(doc: &mut PhotoDocument, text: &str, name: &str) -> i64 {
    run(doc, "text.add", json!({ "text": text, "frame": {"x": 2, "y": 2, "width": 60, "height": 44}, "name": name }));
    active(doc)
}

fn text_of(doc: &mut PhotoDocument, id: i64) -> Value {
    run(doc, "text.info", json!({ "layer": id }))
}

/// What the type reads answer for each type layer: the caret at its start, its second character,
/// its middle and its end (`text.caret`), the next word, the next line and the end from its start
/// (`text.navigate`), and the character at the middle of its area (`text.hitTest`); with Check
/// Spelling's list of the misspelled words and the fonts the document can use (`text.fonts`).
/// Positions at the precision `lasting` gives type layers.
fn type_reads(doc: &mut PhotoDocument) -> Value {
    let mut layers = Vec::new();
    for layer in every_layer(&inspect(doc)).into_iter().filter(|layer| layer["kind"] == "text") {
        let id = &layer["id"];
        let info = run(doc, "text.info", json!({ "layer": id }));
        let length = info["text"].as_str().unwrap().chars().count();
        let carets: Vec<Value> =
            [0, 1, length / 2, length].iter().map(|index| run(doc, "text.caret", json!({ "layer": id, "index": index }))).collect();
        let moves: Vec<Value> =
            ["wordNext", "lineNext", "end"].iter().map(|word| run(doc, "text.navigate", json!({ "layer": id, "index": 0, "move": word }))).collect();
        let area = &info["area"];
        let (x, y) = (
            area["x"].as_f64().unwrap() + area["width"].as_f64().unwrap() / 2.0,
            area["y"].as_f64().unwrap() + area["height"].as_f64().unwrap() / 2.0,
        );
        let hit = run(doc, "text.hitTest", json!({ "layer": id, "x": x, "y": y }));
        assert_eq!(hit["layer"], *id, "{hit}");
        layers.push(json!({ "name": layer["name"], "carets": carets, "moves": moves, "hit": { "index": hit["index"], "line": hit["line"], "inside": hit["inside"] } }));
    }
    let mut reads = json!({
        "layers": layers,
        "spelling": run(doc, "edit.checkSpelling", json!({ "action": "list" })),
        "fonts": run(doc, "text.fonts", json!({})),
    });
    // Each misspelling names its layer by its session id; the layer's position replaces it.
    let ids: Vec<Value> = every_layer(&inspect(doc)).iter().map(|layer| layer["id"].clone()).collect();
    renumber(&mut reads["spelling"], &|id| ids.iter().position(|known| known == id).map_or(Value::Null, |at| json!(at)));
    engine_data_precision(&mut reads);
    reads
}

/// `assert_round_trip`, then the type reads (`type_reads`): the reopened file must answer them the
/// same.
fn assert_type_round_trip(doc: &mut PhotoDocument) {
    assert_round_trip(doc);
    let mut changed = Vec::new();
    differences("", &type_reads(doc), &type_reads(&mut reopen(doc)), &mut changed);
    assert!(changed.is_empty(), "the type reads after saving and reopening:\n{}", changed.join("\n"));
}

#[test]
fn edited_and_restyled_type_layers_survive_save_and_reopen() {
    let mut doc = new_doc();
    let style = |doc: &mut PhotoDocument, id: i64, run: usize| text_of(doc, id)["runs"][run]["style"].clone();
    // Edit Type: the whole text, a part of it, and the formatting of a part.
    let edited = type_in(&mut doc, "Hello world", "Edited", 0);
    run(&mut doc, "text.edit", json!({ "layer": edited, "text": "Kition type" }));
    run(&mut doc, "text.edit", json!({ "layer": edited, "replace": {"start": 0, "end": 6, "text": "Photo"} }));
    run(
        &mut doc,
        "text.edit",
        json!({ "layer": edited, "runs": [{"start": 0, "end": 5, "fontSize": 14, "color": {"rgb": "#118844"}, "underline": true}] }),
    );
    let info = text_of(&mut doc, edited);
    assert_eq!(
        (info["text"].clone(), info["runs"][0]["style"]["fontSize"].clone(), info["runs"][0]["style"]["underline"].clone()),
        (json!("Photo type"), json!(14.0), json!(true)),
        "{info}"
    );
    // Edit Type: point text into paragraph text and back, a move and a transform, the
    // anti-aliasing and the name, and the kerning.
    let boxed = type_in(&mut doc, "Hello world again", "Boxed", 4);
    run(&mut doc, "text.edit", json!({ "layer": boxed, "frame": {"x": 2, "y": 14, "width": 40, "height": 30} }));
    assert_eq!(text_of(&mut doc, boxed)["frame"]["width"], 40.0);
    let pointed = paragraph_type(&mut doc, "One two three four", "Pointed");
    run(&mut doc, "text.edit", json!({ "layer": pointed, "point": [6, 40] }));
    assert_eq!(text_of(&mut doc, pointed)["shape"]["kind"], "point");
    let moved = type_in(&mut doc, "Moved", "Moved", 1);
    let before = text_of(&mut doc, moved)["transform"].clone();
    run(&mut doc, "text.edit", json!({ "layer": moved, "move": [2, 1] }));
    assert_ne!(text_of(&mut doc, moved)["transform"], before);
    run(&mut doc, "text.edit", json!({ "layer": moved, "transform": [1, 0, -0.25, 1, 19, 23] }));
    assert_eq!(text_of(&mut doc, moved)["transform"][2], -0.25);
    let renamed = type_in(&mut doc, "Crisp", "Crisp", 2);
    run(&mut doc, "text.edit", json!({ "layer": renamed, "antialias": "crisp", "name": "Renamed" }));
    assert_eq!((text_of(&mut doc, renamed)["antialias"].clone(), layer_of(&doc, renamed)["name"].clone()), (json!("crisp"), json!("Renamed")));
    let kerned = type_in(&mut doc, "AVATAR", "Kerned", 3);
    run(&mut doc, "text.edit", json!({ "layer": kerned, "kerning": "optical" }));
    run(&mut doc, "text.edit", json!({ "layer": kerned, "kerning": 50, "range": [1, 3] }));
    let before = text_of(&mut doc, kerned)["runs"].clone();
    run(&mut doc, "text.edit", json!({ "layer": kerned, "kernPair": {"at": 5, "by": -40} }));
    let runs = text_of(&mut doc, kerned)["runs"].clone();
    assert!(runs != before && runs[0]["style"]["kerning"] == "optical" && runs[1]["style"]["kerning"] == "off", "{runs}");
    let manual: Vec<&Value> = runs.as_array().unwrap().iter().map(|run| &run["style"]["manualKerning"]).collect();
    assert_eq!((&runs[1]["start"], &runs[1]["end"], manual[1]), (&json!(1), &json!(3), &json!(50.0)), "{runs}");
    // The pair before the caret at 5, 40 closer than the font sets it.
    let pair =
        runs.as_array().unwrap().iter().find(|run| run["start"] == 4 && run["end"] == 5).unwrap_or_else(|| panic!("no run of the pair: {runs}"));
    assert!(
        pair["style"]["kerning"] == "off" && pair["style"]["manualKerning"].as_f64().is_some_and(|kern| (-60.0..-20.0).contains(&kern)),
        "{pair}"
    );
    // Set Type Style: character keys on a part of the text, weight and italic, ligatures, and
    // paragraph keys.
    let styled = type_in(&mut doc, "Hello world", "Styled", 5);
    run(
        &mut doc,
        "text.setStyle",
        json!({ "layer": styled, "range": [0, 5], "fontSize": 14, "tracking": 100, "baselineShift": 2, "horizontalScale": 1.25, "verticalScale": 0.75,
            "fauxBold": true, "fauxItalic": true, "strikethrough": true, "caps": "small", "leading": 18, "color": {"rgb": "#3366cc"} }),
    );
    let first = style(&mut doc, styled, 0);
    assert_eq!(
        (first["tracking"].clone(), first["caps"].clone(), first["leading"].clone()),
        (json!(100.0), json!("smallCaps"), json!(18.0)),
        "{first}"
    );
    let bold = type_in(&mut doc, "Bold", "Bold", 6);
    run(&mut doc, "text.setStyle", json!({ "layer": bold, "weight": 700, "italic": true }));
    assert_eq!((style(&mut doc, bold, 0)["weight"].clone(), style(&mut doc, bold, 0)["italic"].clone()), (json!(700), json!(true)));
    let ligatures = type_in(&mut doc, "office", "Ligatures", 7);
    run(&mut doc, "text.setStyle", json!({ "layer": ligatures, "ligatures": false, "discretionaryLigatures": true }));
    let set = style(&mut doc, ligatures, 0);
    assert_eq!((set["ligatures"].clone(), set["discretionaryLigatures"].clone()), (json!(false), json!(true)), "{set}");
    let paragraph = paragraph_type(&mut doc, "One two three four five six seven eight nine ten", "Paragraph");
    run(
        &mut doc,
        "text.setStyle",
        json!({ "layer": paragraph, "align": "justify", "alignLast": "center", "firstLineIndent": 4, "startIndent": 2, "endIndent": 3, "spaceBefore": 2, "spaceAfter": 5, "autoLeading": 1.5, "hyphenate": true }),
    );
    let set = text_of(&mut doc, paragraph)["paragraphs"][0]["style"].clone();
    assert_eq!((set["spaceAfter"].clone(), set["autoLeading"].clone(), set["hyphenate"].clone()), (json!(5.0), json!(1.5), json!(true)), "{set}");
    // Insert Glyph at a character and over a range.
    let glyphs = type_in(&mut doc, "Hello", "Glyphs", 8);
    run(&mut doc, "text.insertText", json!({ "layer": glyphs, "text": " ✓", "at": 5 }));
    assert_eq!(run(&mut doc, "text.insertText", json!({ "layer": glyphs, "text": "J", "range": [0, 1] }))["caret"], 1);
    assert_eq!(text_of(&mut doc, glyphs)["text"], "Jello ✓");
    // Check Spelling: Change one word and Change All.
    let spelled = type_in(&mut doc, "Teh cat", "Spelled", 9);
    run(&mut doc, "edit.checkSpelling", json!({ "action": "change", "layer": spelled, "start": 0, "end": 3, "word": "Teh", "replace": "The" }));
    let respelled = type_in(&mut doc, "recieve and recieve", "Respelled", 10);
    assert_eq!(run(&mut doc, "edit.checkSpelling", json!({ "action": "changeAll", "word": "recieve", "replace": "receive" }))["changed"], 2);
    assert_eq!(
        (text_of(&mut doc, spelled)["text"].clone(), text_of(&mut doc, respelled)["text"].clone()),
        (json!("The cat"), json!("receive and receive"))
    );
    // Find and Replace Text: Change All in every type layer, then Find and Change.
    let found = type_in(&mut doc, "a cow and a Cow", "Found", 11);
    assert_eq!(run(&mut doc, "edit.findAndReplaceText", json!({ "find": "cow", "replace": "ox", "action": "changeAll" }))["count"], 2);
    run(&mut doc, "edit.findAndReplaceText", json!({ "find": "ox", "replace": "Bull", "action": "find", "caseSensitive": true }));
    assert!(
        run(&mut doc, "edit.findAndReplaceText", json!({ "find": "ox", "replace": "Bull", "action": "change", "caseSensitive": true }))["changed"]
            .is_object()
    );
    assert_eq!(text_of(&mut doc, found)["text"], "a Bull and a ox");
    // Paste Lorem Ipsum into a type layer and as a new paragraph type layer.
    let filler = type_in(&mut doc, "Start ", "Filler", 12);
    run(&mut doc, "text.pasteLoremIpsum", json!({ "layer": filler, "at": 6 }));
    assert!(text_of(&mut doc, filler)["text"].as_str().unwrap().starts_with("Start Lorem ipsum"));
    let lorem = run(&mut doc, "text.pasteLoremIpsum", json!({ "new": true, "fontSize": 6 }))["layer"].as_i64().unwrap();
    assert!(text_of(&mut doc, lorem)["frame"].is_object());
    // Save Default Type Styles keeps a type layer's formatting in the session; Load Default Type
    // Styles gives it to another type layer.
    let model = type_in(&mut doc, "Model", "Model", 13);
    run(&mut doc, "text.setStyle", json!({ "layer": model, "fontSize": 15, "tracking": 80, "underline": true }));
    run(&mut doc, "text.saveDefaultTypeStyles", json!({}));
    let loaded = type_in(&mut doc, "Loaded", "Loaded", 14);
    run(&mut doc, "text.setStyle", json!({ "layer": loaded, "fontSize": 9 }));
    run(&mut doc, "text.loadDefaultTypeStyles", json!({ "layer": loaded }));
    assert_eq!(style(&mut doc, loaded, 0), style(&mut doc, model, 0));
    // Resolve Missing Fonts lists a family the fonts do not have and replaces it with another;
    // Replace All Missing Fonts gives the default family.
    let missing = run(&mut doc, "text.add", json!({ "text": "Gone", "x": 49, "y": 46, "fontFamily": "Nowhere Sans", "name": "Missing" }))["layer"]
        .as_i64()
        .unwrap();
    assert_eq!(run(&mut doc, "text.resolveMissingFonts", json!({})), json!({ "missing": ["Nowhere Sans"] }));
    assert_eq!(run(&mut doc, "text.resolveMissingFonts", json!({ "map": {"Nowhere Sans": "JetBrains Mono"} }))["replaced"], 1);
    assert_eq!(style(&mut doc, missing, 0)["fontFamily"], "JetBrains Mono");
    let unknown = run(&mut doc, "text.add", json!({ "text": "Lost", "x": 33, "y": 46, "fontFamily": "Elsewhere Serif", "name": "Unknown" }))["layer"]
        .as_i64()
        .unwrap();
    assert_eq!(run(&mut doc, "text.replaceAllMissingFonts", json!({}))["replaced"], 1);
    assert_eq!(style(&mut doc, unknown, 0)["fontFamily"], "Inter");
    // Update All Text Layers lays every type layer out again, which changes nothing here, where
    // every font has been there all along.
    let types: Vec<Value> = every_layer(&inspect(&doc))
        .iter()
        .filter(|layer| layer["kind"] == "text")
        .map(|layer| text_of(&mut doc, layer["id"].as_i64().unwrap()))
        .collect();
    let before = composite(&doc);
    assert_eq!(run(&mut doc, "text.updateAllTextLayers", json!({}))["updated"], types.len());
    let again: Vec<Value> = every_layer(&inspect(&doc))
        .iter()
        .filter(|layer| layer["kind"] == "text")
        .map(|layer| text_of(&mut doc, layer["id"].as_i64().unwrap()))
        .collect();
    assert_eq!(again, types);
    assert!(composite(&doc) == before, "every type layer is drawn as it was");
    select_top(&mut doc);
    // Hit-Test Type, Type Caret, Navigate Type, List Fonts and Check Spelling's list only read: the
    // reopened file must answer them the same.
    assert_type_round_trip(&mut doc);
}

#[test]
fn rasterized_converted_and_warped_type_layers_survive_save_and_reopen() {
    let mut doc = new_doc();
    // Rasterize Type and Rasterize Type Layer.
    for (cell, command) in [(0, "text.rasterize"), (1, "text.rasterizeTypeLayer")] {
        let paper = composite(&doc);
        let id = type_in(&mut doc, "Ab", command, cell);
        let before = composite(&doc);
        assert!(before != paper);
        run(&mut doc, command, json!({ "layer": id }));
        assert_eq!(layer_of(&doc, id)["kind"], "raster", "{command}");
        assert_same_letters(&paper, &before, &composite(&doc), [0; 3], command);
    }
    // Create Work Path traces the glyphs; Convert to Shape makes a shape layer of them.
    let traced = type_in(&mut doc, "Ko", "Traced", 2);
    assert_eq!(run(&mut doc, "text.convertToWorkPath", json!({ "layer": traced }))["subpaths"], 3);
    assert_eq!(run(&mut doc, "path.list", json!({}))["workPath"]["subpaths"], 3);
    let shaped = type_in(&mut doc, "Ko", "Shaped", 3);
    let before = composite(&doc);
    run(&mut doc, "text.convertToShape", json!({ "layer": shaped }));
    assert_eq!(layer_of(&doc, shaped)["kind"], "shape");
    // The outlines of a K and of an o with its hole, drawn as the letters were.
    let outlines = run(&mut doc, "shape.info", json!({ "layer": shaped }));
    assert_eq!(outlines["path"]["subpaths"].as_array().unwrap().len(), 3, "{outlines}");
    assert!(apart(&composite(&doc), &before) <= 48, "the shape looks as the letters did: {}", apart(&composite(&doc), &before));
    // Convert to Paragraph Text and Convert to Point Text.
    let to_paragraph = type_in(&mut doc, "Hello world", "To Paragraph", 4);
    run(&mut doc, "text.convertToParagraphText", json!({ "layer": to_paragraph }));
    assert!(text_of(&mut doc, to_paragraph)["frame"].is_object());
    let to_point = paragraph_type(&mut doc, "One two three four five six seven", "To Point");
    assert!(run(&mut doc, "text.convertToPointText", json!({ "layer": to_point }))["inserted"].as_u64().unwrap() >= 1);
    let info = text_of(&mut doc, to_point);
    assert!(info["frame"].is_null() && info["text"].as_str().unwrap().contains('\n'), "{info}");
    // Warp Text: arc with both distortions, a vertical flag, a twist, and a warp taken off.
    for (cell, warp) in [
        (8, json!({ "style": "arc", "bend": 0.5, "horizontalDistortion": 0.25, "verticalDistortion": -0.25 })),
        (9, json!({ "style": "flag", "bend": -0.3, "orientation": "vertical" })),
        (10, json!({ "style": "twist", "bend": 0.75 })),
    ] {
        let id = type_in(&mut doc, "Warped", "Warped", cell);
        let mut params = warp.clone();
        params["layer"] = json!(id);
        let answer = run(&mut doc, "text.warpText", params);
        assert_eq!(text_of(&mut doc, id)["warp"], answer["warp"]);
        assert_eq!(answer["warp"]["style"], warp["style"], "{answer}");
    }
    let unwarped = type_in(&mut doc, "Plain", "Unwarped", 11);
    run(&mut doc, "text.warpText", json!({ "layer": unwarped, "style": "wave" }));
    assert_eq!(run(&mut doc, "text.warpText", json!({ "layer": unwarped, "style": "none" }))["warp"], Value::Null);
    assert!(text_of(&mut doc, unwarped)["warp"].is_null());
    select_top(&mut doc);
    assert_editable_round_trip(&mut doc);
    assert_paths_round_trip(&mut doc);
    assert_type_round_trip(&mut doc);
}

/// The type styles as the read commands answer them: every character and paragraph style
/// (`text.characterStyle.list`, `text.paragraphStyle.list`), and the styles each type layer's text
/// uses (`current`), with whether the text overrides its paragraph style. Whether it overrides its
/// character style is left out: a reopened file names each run's font by its PostScript name, which
/// no style sets (the runs' formatting itself is compared by `lasting`).
fn type_styles(doc: &mut PhotoDocument) -> Value {
    let mut layers = Vec::new();
    for layer in every_layer(&inspect(doc)).into_iter().filter(|layer| layer["kind"] == "text") {
        let character = run(doc, "text.characterStyle.list", json!({ "layer": layer["id"] }))["current"]["character"].clone();
        let paragraphs = run(doc, "text.paragraphStyle.list", json!({ "layer": layer["id"] }))["current"].clone();
        let (paragraph, paragraph_override) = (paragraphs["paragraph"].clone(), paragraphs["paragraphOverride"].clone());
        layers.push(json!({ "name": layer["name"], "character": character, "paragraph": paragraph, "paragraphOverride": paragraph_override }));
    }
    let character = run(doc, "text.characterStyle.list", json!({}))["styles"].clone();
    let paragraph = run(doc, "text.paragraphStyle.list", json!({}))["styles"].clone();
    json!({ "character": character, "paragraph": paragraph, "layers": layers })
}

/// `assert_round_trip`, then the type styles (`type_styles`): the reopened file must answer them
/// the same.
fn assert_styles_round_trip(doc: &mut PhotoDocument) {
    assert_round_trip(doc);
    let mut changed = Vec::new();
    differences("", &type_styles(doc), &type_styles(&mut reopen(doc)), &mut changed);
    assert!(changed.is_empty(), "the type styles after saving and reopening:\n{}", changed.join("\n"));
}

#[test]
fn character_styles_survive_save_and_reopen() {
    let mut doc = new_doc();
    let sheet = |doc: &mut PhotoDocument, id: i64, run: usize| text_of(doc, id)["runs"][run]["style"]["styleSheet"].clone();
    let attrs = |doc: &mut PhotoDocument, id: u64| {
        let list = run(doc, "text.characterStyle.list", json!({}));
        list["styles"].as_array().unwrap().iter().find(|style| style["id"] == id).unwrap_or_else(|| panic!("no style {id}: {list}"))["attrs"].clone()
    };
    let first = type_in(&mut doc, "Hello world", "First", 0);
    let second = type_in(&mut doc, "Second", "Second", 8);
    // New Character Style from attributes, applied to a part of the text; and from the text's own
    // formatting, applied to it.
    let accent = run(
        &mut doc,
        "text.characterStyle.new",
        json!({ "name": "Accent", "attrs": {"fontSize": 16, "color": {"rgb": "#CC2200"}, "underline": true}, "fromSelection": false }),
    );
    assert_eq!(accent, json!({ "id": 1, "name": "Accent" }));
    run(&mut doc, "text.characterStyle.apply", json!({ "id": 1, "layer": first, "range": [0, 5] }));
    assert_eq!((sheet(&mut doc, first, 0), text_of(&mut doc, first)["runs"][0]["style"]["fontSize"].clone()), (json!(1), json!(16.0)));
    run(&mut doc, "text.setStyle", json!({ "layer": second, "tracking": 40 }));
    assert_eq!(run(&mut doc, "text.characterStyle.new", json!({ "name": "Spaced", "layer": second, "apply": true }))["id"], 2);
    assert_eq!((sheet(&mut doc, second, 0), attrs(&mut doc, 2)["tracking"].as_f64()), (json!(2), Some(40.0)));
    // Rename Style, and Character Style Options: attributes merged, replaced, and cleared.
    run(&mut doc, "text.characterStyle.rename", json!({ "id": 2, "name": "Wide" }));
    run(&mut doc, "text.characterStyle.set", json!({ "id": 1, "attrs": {"fauxBold": true} }));
    assert_eq!(attrs(&mut doc, 1)["fauxBold"], true);
    run(&mut doc, "text.characterStyle.set", json!({ "id": 1, "attrs": {"fontSize": 18, "color": {"rgb": "#118844"}}, "replace": true }));
    assert_eq!(text_of(&mut doc, first)["runs"][0]["style"]["fontSize"], 18.0, "the text using the style follows it");
    run(&mut doc, "text.characterStyle.set", json!({ "id": 2, "attrs": {"horizontalScale": 1.25}, "clear": ["tracking"] }));
    let wide = attrs(&mut doc, 2);
    assert!(wide["horizontalScale"] == 1.25 && wide.get("tracking").is_none(), "{wide}");
    // Duplicate Style, applied to the rest of the first layer's text; Redefine Character Style takes
    // that text's new formatting into the style.
    assert_eq!(run(&mut doc, "text.characterStyle.duplicate", json!({ "id": 2 })), json!({ "id": 3, "name": "Wide copy" }));
    run(&mut doc, "text.characterStyle.apply", json!({ "id": 3, "layer": first, "range": [6, 11] }));
    run(&mut doc, "text.setStyle", json!({ "layer": first, "range": [6, 11], "baselineShift": 2 }));
    run(&mut doc, "text.characterStyle.redefine", json!({ "layer": first, "range": [6, 11] }));
    let copy = attrs(&mut doc, 3);
    assert!(copy["horizontalScale"] == 1.25 && copy["baselineShift"].as_f64() == Some(2.0), "{copy}");
    // Clear Override puts a part of the text back to its style.
    run(&mut doc, "text.setStyle", json!({ "layer": first, "range": [0, 5], "tracking": 120 }));
    assert_eq!(text_of(&mut doc, first)["runs"][0]["style"]["tracking"], 120.0);
    run(&mut doc, "text.characterStyle.clearOverride", json!({ "layer": first, "range": [0, 5] }));
    assert_eq!(text_of(&mut doc, first)["runs"][0]["style"]["tracking"], 0.0);
    // Delete Style: the text keeps its formatting, without the style.
    run(&mut doc, "text.characterStyle.new", json!({ "name": "Doomed", "attrs": {"fontSize": 10}, "fromSelection": false }));
    run(&mut doc, "text.characterStyle.apply", json!({ "id": 4, "layer": second, "range": [0, 3] }));
    let kept = text_of(&mut doc, second)["runs"][0]["style"]["fontSize"].clone();
    assert_eq!(run(&mut doc, "text.characterStyle.delete", json!({ "id": 4 }))["deleted"], 4);
    assert_eq!((sheet(&mut doc, second, 0), text_of(&mut doc, second)["runs"][0]["style"]["fontSize"].clone()), (Value::Null, kept));
    let names: Vec<Value> =
        run(&mut doc, "text.characterStyle.list", json!({}))["styles"].as_array().unwrap().iter().map(|style| style["name"].clone()).collect();
    assert_eq!(names, ["None", "Accent", "Wide", "Wide copy"]);
    select_top(&mut doc);
    // List Character Styles only reads: `assert_styles_round_trip` compares its answers.
    assert_styles_round_trip(&mut doc);
}

#[test]
fn paragraph_styles_survive_save_and_reopen() {
    let mut doc = new_doc();
    let paragraph = |doc: &mut PhotoDocument, id: i64, at: usize| text_of(doc, id)["paragraphs"][at]["style"].clone();
    let attrs = |doc: &mut PhotoDocument, id: u64| {
        let list = run(doc, "text.paragraphStyle.list", json!({}));
        list["styles"].as_array().unwrap().iter().find(|style| style["id"] == id).unwrap_or_else(|| panic!("no style {id}: {list}"))["attrs"].clone()
    };
    // Three paragraphs: "One two" (0 to 8), "three four" (8 to 19) and "five six" (19 to 27).
    let text = paragraph_type(&mut doc, "One two\nthree four\nfive six", "Paragraphs");
    let other = type_in(&mut doc, "Other", "Other", 15);
    // New Paragraph Style from attributes, applied to the first paragraph; and from the second
    // paragraph's formatting, applied to it.
    assert_eq!(
        run(
            &mut doc,
            "text.paragraphStyle.new",
            json!({ "name": "Centered", "attrs": {"align": "center", "spaceBefore": 4}, "fromSelection": false })
        )["id"],
        1
    );
    run(&mut doc, "text.paragraphStyle.apply", json!({ "id": 1, "layer": text, "range": [0, 3] }));
    let first = paragraph(&mut doc, text, 0);
    assert_eq!(
        (first["styleSheet"].clone(), first["align"].clone(), first["spaceBefore"].clone()),
        (json!(1), json!("center"), json!(4.0)),
        "{first}"
    );
    run(&mut doc, "text.setStyle", json!({ "layer": text, "range": [8, 13], "align": "right", "startIndent": 3 }));
    assert_eq!(run(&mut doc, "text.paragraphStyle.new", json!({ "name": "Indented", "layer": text, "range": [8, 13], "apply": true }))["id"], 2);
    let indented = attrs(&mut doc, 2);
    assert!(indented["align"] == "right" && indented["startIndent"].as_f64() == Some(3.0), "{indented}");
    assert_eq!(paragraph(&mut doc, text, 1)["styleSheet"], 2);
    // Rename Style, and Paragraph Style Options: attributes merged, and one cleared.
    run(&mut doc, "text.paragraphStyle.rename", json!({ "id": 2, "name": "Right" }));
    run(&mut doc, "text.paragraphStyle.set", json!({ "id": 1, "attrs": {"firstLineIndent": 6} }));
    assert_eq!(paragraph(&mut doc, text, 0)["firstLineIndent"], 6.0, "the text using the style follows it");
    run(&mut doc, "text.paragraphStyle.set", json!({ "id": 2, "attrs": {"spaceAfter": 3}, "clear": ["startIndent"] }));
    let right = attrs(&mut doc, 2);
    assert!(right["spaceAfter"].as_f64() == Some(3.0) && right.get("startIndent").is_none(), "{right}");
    // Duplicate Style, applied to the third paragraph with its own formatting cleared.
    assert_eq!(run(&mut doc, "text.paragraphStyle.duplicate", json!({ "id": 2 })), json!({ "id": 3, "name": "Right copy" }));
    let overridden = |doc: &mut PhotoDocument| {
        run(doc, "text.paragraphStyle.list", json!({ "layer": text, "range": [20, 24] }))["current"]["paragraphOverride"].clone()
    };
    run(&mut doc, "text.setStyle", json!({ "layer": text, "range": [20, 24], "spaceBefore": 6 }));
    assert_eq!(overridden(&mut doc), true);
    run(&mut doc, "text.paragraphStyle.apply", json!({ "id": 3, "layer": text, "range": [20, 24], "clearOverrides": true }));
    assert_eq!(overridden(&mut doc), false, "the paragraph's own formatting is cleared");
    let third = paragraph(&mut doc, text, 2);
    assert_eq!((third["styleSheet"].clone(), third["spaceBefore"].clone()), (json!(3), json!(0.0)), "{third}");
    // Redefine Paragraph Style takes the other layer's new formatting into its style, and the first
    // paragraph, which uses the style too, follows; Clear Override puts the second paragraph back to
    // its style.
    run(&mut doc, "text.paragraphStyle.apply", json!({ "id": 1, "layer": other }));
    run(&mut doc, "text.setStyle", json!({ "layer": other, "endIndent": 5 }));
    run(&mut doc, "text.paragraphStyle.redefine", json!({ "layer": other }));
    assert_eq!(attrs(&mut doc, 1)["endIndent"].as_f64(), Some(5.0));
    assert_eq!(paragraph(&mut doc, text, 0)["endIndent"], 5.0);
    run(&mut doc, "text.setStyle", json!({ "layer": text, "range": [8, 13], "spaceAfter": 8 }));
    run(&mut doc, "text.paragraphStyle.clearOverride", json!({ "layer": text, "range": [8, 13] }));
    assert_eq!(paragraph(&mut doc, text, 1)["spaceAfter"], 3.0);
    // Delete Style: the text keeps its formatting, without the style.
    run(&mut doc, "text.paragraphStyle.new", json!({ "name": "Doomed", "attrs": {"align": "right"}, "fromSelection": false }));
    run(&mut doc, "text.paragraphStyle.apply", json!({ "id": 4, "layer": other }));
    assert_eq!(run(&mut doc, "text.paragraphStyle.delete", json!({ "id": 4 }))["deleted"], 4);
    let kept = paragraph(&mut doc, other, 0);
    assert_eq!((kept["styleSheet"].clone(), kept["align"].clone()), (Value::Null, json!("right")), "{kept}");
    let names: Vec<Value> =
        run(&mut doc, "text.paragraphStyle.list", json!({}))["styles"].as_array().unwrap().iter().map(|style| style["name"].clone()).collect();
    assert_eq!(names, ["Basic Paragraph", "Centered", "Right", "Right copy"]);
    select_top(&mut doc);
    // List Paragraph Styles only reads: `assert_styles_round_trip` compares its answers.
    assert_styles_round_trip(&mut doc);
}

#[test]
fn anti_aliasing_orientation_and_open_type_features_survive_save_and_reopen() {
    let mut doc = new_doc();
    let info = |doc: &mut PhotoDocument, id: i64| text_of(doc, id);
    // Each anti-aliasing method on a type layer of its own; Smooth, the default, on a layer made
    // with none.
    for (cell, (command, method)) in [
        ("text.antiAlias.none", "none"),
        ("text.antiAlias.sharp", "sharp"),
        ("text.antiAlias.crisp", "crisp"),
        ("text.antiAlias.strong", "strong"),
        ("text.antiAlias.smooth", "smooth"),
        ("text.antiAlias.windowsLcd", "windowsLcd"),
        ("text.antiAlias.windows", "windows"),
    ]
    .into_iter()
    .enumerate()
    {
        let (x, y) = cell_at(cell);
        let made = if method == "smooth" { "none" } else { "smooth" };
        run(&mut doc, "text.add", json!({ "text": "Aa", "x": x + 1, "y": y + 10, "antialias": made, "name": command }));
        let id = active(&doc);
        assert_eq!(run(&mut doc, command, json!({ "layer": id }))["antialias"], method);
        assert_eq!(info(&mut doc, id)["antialias"], method, "{command}");
    }
    // Vertical orientation for point and paragraph type; horizontal for vertical type.
    let vertical = type_in(&mut doc, "Ab", "Vertical", 7);
    run(&mut doc, "text.orientation.vertical", json!({ "layer": vertical }));
    assert_eq!(info(&mut doc, vertical)["orientation"], "vertical");
    run(&mut doc, "text.add", json!({ "text": "Box text", "frame": {"x": 48, "y": 2, "width": 14, "height": 44}, "name": "Vertical Box" }));
    let vertical_box = active(&doc);
    run(&mut doc, "text.orientation.vertical", json!({ "layer": vertical_box }));
    assert_eq!(info(&mut doc, vertical_box)["orientation"], "vertical");
    let (x, y) = cell_at(8);
    run(&mut doc, "text.add", json!({ "text": "Cd", "x": x + 8, "y": y + 1, "orientation": "vertical", "name": "Horizontal" }));
    let horizontal = active(&doc);
    run(&mut doc, "text.orientation.horizontal", json!({ "layer": horizontal }));
    assert_eq!(info(&mut doc, horizontal)["orientation"], "horizontal");
    // Each OpenType feature on a type layer of its own: standard ligatures, which are on by default,
    // turned off; every other feature turned on; and fractions for a part of the text.
    for (cell, (command, tag)) in [
        ("text.openType.standardLigatures", "liga"),
        ("text.openType.contextualAlternates", "calt"),
        ("text.openType.discretionaryLigatures", "dlig"),
        ("text.openType.swash", "swsh"),
        ("text.openType.oldstyle", "onum"),
        ("text.openType.stylisticAlternates", "salt"),
        ("text.openType.titlingAlternates", "titl"),
        ("text.openType.ornaments", "ornm"),
        ("text.openType.ordinals", "ordn"),
        ("text.openType.fractions", "frac"),
    ]
    .into_iter()
    .enumerate()
    {
        let id = type_in(&mut doc, "1/2 fi 1st", command, (cell + 9) % 16);
        let on = tag != "liga";
        let range = if tag == "frac" { json!([0, 3]) } else { json!([0, 10]) };
        assert_eq!(run(&mut doc, command, json!({ "layer": id, "on": on, "range": range })), json!({ "feature": tag, "on": on }));
        let style = info(&mut doc, id)["runs"][0]["style"].clone();
        let set = match tag {
            "liga" => style["ligatures"] == false,
            "dlig" => style["discretionaryLigatures"] == true,
            _ => style["features"].as_array().unwrap().iter().any(|feature| *feature == json!({ "tag": tag, "value": 1 })),
        };
        assert!(set, "{command}: {style}");
    }
    let fractions = active(&doc);
    assert_eq!(info(&mut doc, fractions)["runs"].as_array().unwrap().len(), 2, "fractions for a part of the text");
    select_top(&mut doc);
    assert_round_trip(&mut doc);
}
