//! What a command reads goes back unchanged: a layer style, a gradient fill, a swatch, a brush tip,
//! a Hue/Saturation adjustment, a type layer's warp, a solid fill's colour, a channel, a paragraph
//! style, a shape's frame and stroke, a slice's frame, an artboard's frame, paragraph text's
//! frame, Pin Warp's pins, Adaptive Wide Angle's and Lens Correction's scale, each read and
//! written back through its command in the shape it was read, read again the same, and (for what
//! the document holds) saved as the same bytes.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing, clippy::panic)]

use kition_kit::KitDocument;
use kition_photo_kit::PhotoDocument;
use serde_json::{Map, Value, json};

fn new_doc() -> PhotoDocument {
    PhotoDocument::create("art.psd", 200, 160).unwrap()
}

fn run(doc: &mut PhotoDocument, command: &str, params: Value) -> Value {
    doc.execute(command, params).unwrap_or_else(|error| panic!("{command}: {error}"))
}

fn inspect(doc: &PhotoDocument) -> Value {
    doc.inspect().unwrap()
}

fn layer(doc: &PhotoDocument, id: &Value) -> Value {
    fn find(layers: &Value, id: &Value) -> Option<Value> {
        layers.as_array()?.iter().find_map(|layer| if &layer["id"] == id { Some(layer.clone()) } else { find(&layer["children"], id) })
    }
    find(&inspect(doc)["layers"], id).unwrap_or_else(|| panic!("no layer {id}"))
}

/// `read`'s members, without `drop`, with `extra` added: the parameters that write a read value back.
fn with(read: &Value, drop: &[&str], extra: Value) -> Value {
    let mut params: Map<String, Value> = read.as_object().unwrap_or_else(|| panic!("not an object: {read}")).clone();
    for key in drop {
        params.remove(*key);
    }
    params.extend(extra.as_object().unwrap().clone());
    Value::Object(params)
}

/// The saved file, to check that writing back what was read changed nothing the document holds.
fn saved(doc: &PhotoDocument) -> Vec<u8> {
    doc.save_package().unwrap()
}

/// A pixel layer with paint, the base of the layer tests.
fn painted(doc: &mut PhotoDocument) -> Value {
    let id = run(doc, "layer.new.layer", json!({ "name": "Paint" }))["layer"].clone();
    run(doc, "select.rect", json!({ "x": 40, "y": 30, "width": 80, "height": 60 }));
    run(doc, "edit.fill", json!({ "layer": id, "color": { "rgb": "#3366CC" } }));
    run(doc, "edit.deselectAll", json!({}));
    id
}

#[test]
fn every_effect_of_a_layer_style_goes_back_unchanged() {
    let mut doc = new_doc();
    let id = painted(&mut doc);
    for kind in ["dropShadow", "innerShadow", "outerGlow", "innerGlow", "bevelEmboss", "satin", "colorOverlay", "gradientOverlay", "stroke"] {
        run(&mut doc, &format!("layer.layerStyle.{kind}"), json!({ "layer": id }));
    }
    run(
        &mut doc,
        "layer.layerStyle.dropShadow",
        json!({ "layer": id, "color": { "rgb": "#102030" }, "opacity": 0.6, "angle": -45, "distance": 7, "size": 3 }),
    );
    run(&mut doc, "layer.layerStyle.stroke", json!({ "layer": id, "width": 4, "position": "inside", "color": { "cmyk": [0.1, 0.2, 0.3, 0.4] } }));
    let before = run(&mut doc, "layer.layerStyle.get", json!({ "layer": id }));
    let bytes = saved(&doc);
    let items = before["items"].as_array().unwrap();
    assert_eq!(items.len(), 9, "{before}");
    for item in items {
        let kind = item["kind"].as_str().unwrap();
        run(&mut doc, &format!("layer.layerStyle.{kind}"), with(&item["params"], &[], json!({ "layer": id, "hidden": item["hidden"] })));
    }
    assert_eq!(run(&mut doc, "layer.layerStyle.get", json!({ "layer": id })), before);
    assert!(saved(&doc) == bytes, "the saved file changed");
}

#[test]
fn a_gradient_fill_goes_back_unchanged() {
    let mut doc = new_doc();
    let id = run(
        &mut doc,
        "layer.newFillLayer.gradient",
        json!({ "from": { "rgb": "#FF0000" }, "to": { "rgb": "#0000FF" }, "angle": 30, "style": "radial" }),
    )["layer"]
        .clone();
    run(&mut doc, "gradient.fill.set", json!({ "layer": id, "scale": 0.8, "offset": [0.1, -0.2], "opacityStops": [[0, 1], [1, 0.25]] }));
    let before = run(&mut doc, "gradient.fill.get", json!({ "layer": id }));
    let bytes = saved(&doc);
    run(&mut doc, "gradient.fill.set", with(&before, &["layer"], json!({ "layer": id })));
    assert_eq!(run(&mut doc, "gradient.fill.get", json!({ "layer": id })), before);
    assert!(saved(&doc) == bytes, "the saved file changed");
}

#[test]
fn a_swatch_goes_back_unchanged() {
    let mut doc = new_doc();
    run(&mut doc, "swatch.add", json!({ "name": "Ink", "color": { "cmyk": [0.1, 0.9, 0.2, 0] }, "kind": "spot" }));
    let inks = |doc: &mut PhotoDocument| -> Vec<Value> {
        let listed = run(doc, "swatch.list", json!({}));
        listed["groups"]
            .as_array()
            .unwrap()
            .iter()
            .flat_map(|group| group["swatches"].as_array().unwrap().clone())
            .filter(|swatch| swatch["name"] == "Ink" || swatch["name"] == "Ink 2")
            .collect()
    };
    let read = inks(&mut doc);
    assert_eq!(read.len(), 1, "{read:?}");
    run(&mut doc, "swatch.add", read[0].clone());
    // Swatch names are unique, so the copy is "Ink 2"; everything else reads the same.
    let mut copy = read[0].clone();
    copy["name"] = json!("Ink 2");
    assert_eq!(inks(&mut doc), [read[0].clone(), copy], "the swatch added from what was read reads the same");
}

#[test]
fn a_brush_tip_goes_back_unchanged() {
    let mut doc = new_doc();
    run(&mut doc, "tool.setBrush", json!({ "size": 42, "hardness": 0.35, "spacing": 0.3, "opacity": 0.7, "flow": 0.8 }));
    let before = run(&mut doc, "brush.get", json!({}));
    run(&mut doc, "tool.setBrush", before.clone());
    assert_eq!(run(&mut doc, "brush.get", json!({})), before);
}

#[test]
fn a_hue_saturation_adjustment_goes_back_unchanged() {
    let mut doc = new_doc();
    painted(&mut doc);
    let id = run(&mut doc, "layer.newAdjustmentLayer.hueSaturation", json!({ "hue": -40, "saturation": 0.25, "lightness": -0.1 }))["layer"].clone();
    let before = layer(&doc, &id);
    let bytes = saved(&doc);
    run(&mut doc, "layer.setAdjustment", with(&before["adjustmentParams"], &[], json!({ "layer": id })));
    let after = layer(&doc, &id);
    assert_eq!((&after["adjustment"], &after["adjustmentParams"]), (&before["adjustment"], &before["adjustmentParams"]));
    assert!(saved(&doc) == bytes, "the saved file changed");
}

#[test]
fn a_type_layers_warp_goes_back_unchanged() {
    let mut doc = new_doc();
    let id = run(&mut doc, "text.add", json!({ "x": 20, "y": 80, "text": "Warped", "fontSize": 24 }))["layer"].clone();
    run(
        &mut doc,
        "text.warpText",
        json!({ "layer": id, "style": "flag", "bend": 0.4, "horizontalDistortion": -0.2, "verticalDistortion": 0.1, "orientation": "vertical" }),
    );
    let before = run(&mut doc, "text.info", json!({ "layer": id }));
    let bytes = saved(&doc);
    run(&mut doc, "text.warpText", with(&before["warp"], &[], json!({ "layer": id })));
    assert_eq!(run(&mut doc, "text.info", json!({ "layer": id })), before);
    assert!(saved(&doc) == bytes, "the saved file changed");
}

#[test]
fn a_solid_fills_colour_goes_back_unchanged() {
    let mut doc = new_doc();
    let id = run(&mut doc, "layer.newFillLayer.solidColor", json!({ "color": { "rgb": "#804020", "alpha": 0.5 } }))["layer"].clone();
    let before = layer(&doc, &id);
    let bytes = saved(&doc);
    run(&mut doc, "layer.fill.setSolidColor", json!({ "layer": id, "color": before["fillContent"] }));
    assert_eq!(layer(&doc, &id)["fillContent"], before["fillContent"]);
    assert!(saved(&doc) == bytes, "the saved file changed");
}

#[test]
fn a_channel_goes_back_unchanged() {
    let mut doc = new_doc();
    painted(&mut doc);
    run(&mut doc, "channel.new", json!({ "name": "Sky", "fill": "white", "color": { "rgb": "#00FF00" }, "opacity": 0.35, "indicates": "selected" }));
    let before = run(&mut doc, "channel.list", json!({}));
    let bytes = saved(&doc);
    let alpha = &before["alpha"][0];
    run(&mut doc, "channel.options", with(alpha, &["index", "hidden"], json!({ "channel": alpha["index"] })));
    assert_eq!(run(&mut doc, "channel.list", json!({})), before);
    assert!(saved(&doc) == bytes, "the saved file changed");
}

#[test]
fn a_paragraph_style_goes_back_unchanged() {
    let mut doc = new_doc();
    let made = run(
        &mut doc,
        "text.paragraphStyle.new",
        json!({ "name": "Body", "fromSelection": false, "attrs": { "align": "justify", "alignLast": "center", "firstLineIndent": 6, "spaceAfter": 4 } }),
    );
    let style = |doc: &mut PhotoDocument| -> Value {
        let listed = run(doc, "text.paragraphStyle.list", json!({}));
        listed["styles"].as_array().unwrap().iter().find(|style| style["id"] == made["id"]).cloned().unwrap()
    };
    let before = style(&mut doc);
    let bytes = saved(&doc);
    run(&mut doc, "text.paragraphStyle.set", json!({ "id": before["id"], "name": before["name"], "attrs": before["attrs"], "replace": true }));
    assert_eq!(style(&mut doc), before);
    assert!(saved(&doc) == bytes, "the saved file changed");
}

#[test]
fn a_shapes_frame_and_stroke_go_back_unchanged() {
    let mut doc = new_doc();
    let id = run(
        &mut doc,
        "shape.add",
        json!({ "kind": "rectangle", "frame": { "x": 30, "y": 20, "width": 90, "height": 50 }, "fill": { "rgb": "#FFCC00" }, "stroke": { "width": 3, "paint": { "rgb": "#000000" }, "opacity": 0.5, "align": "outside" } }),
    )["layer"]
        .clone();
    let before = run(&mut doc, "shape.info", json!({ "layer": id }));
    let bytes = saved(&doc);
    run(&mut doc, "shape.edit", json!({ "layer": id, "frame": before["live"]["frame"], "stroke": before["stroke"] }));
    assert_eq!(run(&mut doc, "shape.info", json!({ "layer": id })), before);
    assert!(saved(&doc) == bytes, "the saved file changed");
}

#[test]
fn a_slices_frame_goes_back_unchanged() {
    let mut doc = new_doc();
    let made = run(&mut doc, "slice.new", json!({ "frame": { "x": 12, "y": 8, "width": 64, "height": 40 }, "name": "Hero" }));
    let slice = |doc: &mut PhotoDocument| -> Value {
        let listed = run(doc, "slice.list", json!({}));
        listed["slices"].as_array().unwrap().iter().find(|slice| slice["number"] == made["number"]).cloned().unwrap()
    };
    let before = slice(&mut doc);
    let bytes = saved(&doc);
    run(&mut doc, "slice.set", json!({ "slice": made["slice"], "frame": before["frame"] }));
    assert_eq!(slice(&mut doc), before);
    assert!(saved(&doc) == bytes, "the saved file changed");
}

#[test]
fn an_artboards_frame_goes_back_unchanged() {
    let mut doc = new_doc();
    let id =
        run(&mut doc, "layer.new.artboard", json!({ "frame": { "x": 10, "y": 20, "width": 120, "height": 90 }, "name": "Board" }))["layer"].clone();
    let before = layer(&doc, &id);
    let bytes = saved(&doc);
    run(&mut doc, "layer.artboard.set", json!({ "layer": id, "frame": before["artboard"]["frame"] }));
    assert_eq!(layer(&doc, &id)["artboard"], before["artboard"]);
    assert!(saved(&doc) == bytes, "the saved file changed");
}

#[test]
fn paragraph_texts_frame_goes_back_unchanged() {
    let mut doc = new_doc();
    let id = run(
        &mut doc,
        "text.add",
        json!({ "frame": { "x": 15, "y": 25, "width": 140, "height": 90 }, "text": "A paragraph that wraps inside its frame.", "fontSize": 12 }),
    )["layer"]
        .clone();
    let before = run(&mut doc, "text.info", json!({ "layer": id }));
    assert_eq!(before["frame"], json!({ "x": 15.0, "y": 25.0, "width": 140.0, "height": 90.0 }), "{before}");
    let bytes = saved(&doc);
    run(&mut doc, "text.edit", json!({ "layer": id, "frame": before["frame"] }));
    assert_eq!(run(&mut doc, "text.info", json!({ "layer": id })), before);
    assert!(saved(&doc) == bytes, "the saved file changed");
}

/// An object layer made from a painted layer, with editable filter `command` added with `params`;
/// its filters as `inspect` reads them.
fn filtered_object_layer(doc: &mut PhotoDocument, command: &str, params: Value) -> (Value, Value) {
    let paint = painted(doc);
    let id = run(doc, "layer.objectLayers.convertToObjectLayer", json!({ "layer": paint }))["layer"].clone();
    run(doc, command, with(&params, &[], json!({ "layer": id })));
    let filters = layer(doc, &id)["editableFilters"].clone();
    assert_eq!(filters.as_array().map(Vec::len), Some(1), "{filters}");
    assert_eq!(filters[0]["command"], json!(command), "{filters}");
    (id, filters)
}

/// The editable filter's parameters as `inspect` read them, written back with
/// `layer.editableFilter.setParams`, read again the same and saved as the same bytes.
fn filter_params_go_back(doc: &mut PhotoDocument, id: &Value, before: &Value) {
    let bytes = saved(doc);
    run(doc, "layer.editableFilter.setParams", json!({ "layer": id, "index": 0, "params": before[0]["params"] }));
    assert_eq!(&layer(doc, id)["editableFilters"], before);
    assert!(saved(doc) == bytes, "the saved file changed");
}

#[test]
fn pin_warps_pins_go_back_unchanged() {
    let mut doc = new_doc();
    let pins = json!([
        { "src": [50, 40], "dst": [56, 44], "rotation": 30 },
        { "src": [110, 80], "dst": [110, 80], "depth": 1 },
        { "src": [80, 60], "dst": [82, 58] },
    ]);
    let (id, before) = filtered_object_layer(&mut doc, "layer.objectLayers.pinWarp", json!({ "pins": pins, "mode": "rigid" }));
    let read = &before[0]["params"]["pins"];
    assert_eq!(read[0]["rotation"].as_f64(), Some(30.0), "{read}");
    assert!(read.as_array().unwrap().iter().all(|pin| pin.get("rotate").is_none()), "{read}");
    filter_params_go_back(&mut doc, &id, &before);
}

#[test]
fn adaptive_wide_angles_scale_goes_back_unchanged() {
    let mut doc = new_doc();
    let (id, before) = filtered_object_layer(&mut doc, "filter.adaptiveWideAngle", json!({ "model": "perspective", "scale": 0.9 }));
    assert_eq!(before[0]["params"]["scale"].as_f64(), Some(0.9), "{before}");
    filter_params_go_back(&mut doc, &id, &before);
}

#[test]
fn lens_corrections_scale_goes_back_unchanged() {
    let mut doc = new_doc();
    let (id, before) = filtered_object_layer(&mut doc, "filter.lensCorrection", json!({ "scale": 0.8, "angle": 3 }));
    assert_eq!(before[0]["params"]["scale"].as_f64(), Some(0.8), "{before}");
    filter_params_go_back(&mut doc, &id, &before);
}
