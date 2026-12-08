//! `inspect` shows what fill and shape layers draw and where, and
//! every command answers its area in the same {x, y, width, height} form `inspect` uses.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use kition_kit::KitDocument;
use kition_photo_kit::PhotoDocument;
use serde_json::{Value, json};

fn run(image: &mut PhotoDocument, command: &str, params: Value) -> Value {
    image.execute(command, params).unwrap_or_else(|error| panic!("{command}: {error}"))
}

fn layer(image: &PhotoDocument, id: &Value) -> Value {
    fn find(layers: &Value, id: &Value) -> Option<Value> {
        layers.as_array()?.iter().find_map(|layer| if &layer["id"] == id { Some(layer.clone()) } else { find(&layer["children"], id) })
    }
    let inspect = image.inspect().unwrap();
    find(&inspect["layers"], id).unwrap_or_else(|| panic!("no layer {id} in {inspect}"))
}

#[test]
fn fill_layers_show_their_fill_and_bounds() {
    let mut image = PhotoDocument::create("fills.psd", 64, 48).unwrap();
    let solid = run(&mut image, "layer.newFillLayer.solidColor", json!({ "color": {"rgb": "#336699"} }))["layer"].clone();
    let shown = layer(&image, &solid);
    assert_eq!(shown["fillContent"], json!({"rgb": "#336699"}), "{shown}");
    assert_eq!(shown["area"], json!({"x": 0, "y": 0, "width": 64, "height": 48}), "a fill layer covers the canvas: {shown}");

    let gradient = run(
        &mut image,
        "layer.newFillLayer.gradient",
        json!({ "from": {"rgb": "#000000"}, "to": {"rgb": "#ffffff"}, "angle": 0, "style": "radial" }),
    )["layer"]
        .clone();
    let shown = layer(&image, &gradient);
    let fill = &shown["fillContent"]["gradient"];
    assert_eq!(fill["stops"], json!([[0.0, {"rgb": "#000000"}], [1.0, {"rgb": "#FFFFFF"}]]), "{shown}");
    assert_eq!(fill["style"], "radial", "{shown}");

    // Masked by the selection, or by a path as its vector mask: the bounds are the mask's.
    run(&mut image, "select.rect", json!({ "x": 8, "y": 4, "width": 20, "height": 10 }));
    let masked = run(&mut image, "layer.newFillLayer.solidColor", json!({ "color": {"rgb": "#ff0000"} }))["layer"].clone();
    assert_eq!(layer(&image, &masked)["area"], json!({"x": 8, "y": 4, "width": 20, "height": 10}));
    run(&mut image, "edit.deselectAll", json!({}));
    let path = json!({ "subpaths": [{ "knots": [[10, 20], [40, 20], [40, 30], [10, 30]] }] });
    let shaped = run(&mut image, "layer.newFillLayer.solidColor", json!({ "color": {"rgb": "#00ff00"}, "path": path }))["layer"].clone();
    assert_eq!(layer(&image, &shaped)["area"], json!({"x": 10, "y": 20, "width": 30, "height": 10}));
}

#[test]
fn shape_layers_show_their_fill_and_stroke() {
    let mut image = PhotoDocument::create("shapes.psd", 64, 48).unwrap();
    let made = run(
        &mut image,
        "shape.add",
        json!({ "kind": "ellipse", "frame": {"x": 4, "y": 4, "width": 30, "height": 20}, "fill": {"rgb": "#ff0000"}, "stroke": { "width": 2, "paint": {"rgb": "#0000ff"} } }),
    );
    let shown = layer(&image, &made["layer"]);
    assert_eq!(shown["shape"]["fill"], json!({"rgb": "#FF0000"}), "{shown}");
    assert_eq!(shown["shape"]["stroke"]["paint"], json!({"rgb": "#0000FF"}), "{shown}");
    assert_eq!(shown["shape"]["kind"], "ellipse", "{shown}");
    assert_eq!(shown["area"], made["area"], "shape.add and inspect agree");
}

#[test]
fn commands_answer_bounds_as_inspect_does() {
    let mut image = PhotoDocument::create("bounds.psd", 200, 160).unwrap();
    // A render filter on a new layer.
    let drawn = run(&mut image, "filter.render.pictureFrame", json!({ "frameStyle": "dots", "newLayer": true }));
    assert_eq!(drawn["area"], layer(&image, &drawn["layer"])["area"], "{drawn}");
    // Type: text.add and text.info.
    let typed = run(&mut image, "text.add", json!({ "x": 20, "y": 60, "text": "Bounds", "fontSize": 24 }));
    let shown = layer(&image, &typed["layer"]);
    assert_eq!(typed["area"], shown["area"], "text.add {typed} vs inspect {shown}");
    let info = run(&mut image, "text.info", json!({ "layer": typed["layer"] }));
    assert_eq!(info["area"], shown["area"], "text.info vs inspect");
}
