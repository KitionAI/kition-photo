//! Shape layers built from several shapes: `shape.add` adds to an
//! existing shape layer through `addTo` (an id with `op`, or `{layer, op}`), an even-odd fill rule
//! cuts holes, and the bounds are exactly the drawn pixels.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use kition_kit::KitDocument;
use kition_photo_kit::PhotoDocument;
use serde_json::{Value, json};

fn run(image: &mut PhotoDocument, command: &str, params: Value) -> Value {
    image.execute(command, params).unwrap_or_else(|error| panic!("{command}: {error}"))
}

fn layer_count(image: &PhotoDocument) -> usize {
    image.inspect().unwrap()["layers"].as_array().unwrap().len()
}

/// The pixel at (x, y) of the image (RGBA).
fn pixel(image: &PhotoDocument, x: u32, y: u32) -> [u8; 4] {
    let rgba = image.render(f64::from(x), f64::from(y), 1.0, 1, 1).unwrap();
    [rgba[0], rgba[1], rgba[2], rgba[3]]
}

#[test]
fn add_to_takes_the_layer_id_and_the_operation() {
    // `addTo` is the shape layer's id and `operation` sits beside it; the object form
    // `{"layer": id, "operation": …}` is a second spelling and is refused.
    for object_form in [true, false] {
        let mut image = PhotoDocument::create("shapes.psd", 64, 64).unwrap();
        let made = run(
            &mut image,
            "shape.add",
            json!({ "kind": "rectangle", "frame": {"x": 0, "y": 0, "width": 40, "height": 40}, "fill": {"rgb": "#ff0000"} }),
        );
        let id = made["layer"].clone();
        let layers = layer_count(&image);
        let mut params = json!({ "kind": "rectangle", "frame": {"x": 10, "y": 10, "width": 10, "height": 10} });
        if object_form {
            params["addTo"] = json!({ "layer": id.clone(), "operation": "subtract" });
            assert!(image.execute("shape.add", params).is_err(), "the object form is refused");
            assert_eq!(layer_count(&image), layers, "no new layer");
            continue;
        }
        params["addTo"] = id.clone();
        params["operation"] = json!("subtract");
        let added = run(&mut image, "shape.add", params);
        assert_eq!(added["layer"], id, "added to the same layer: {added}");
        assert_eq!(layer_count(&image), layers, "no new layer");
        assert_eq!(added["path"]["subpaths"].as_array().unwrap().len(), 2, "{added}");
        assert_eq!(added["path"]["subpaths"][1]["operation"], "subtract", "{added}");
        assert_eq!(pixel(&image, 15, 15), [255, 255, 255, 255], "the subtracted square is a hole");
        assert_eq!(pixel(&image, 5, 5), [255, 0, 0, 255]);
    }
}

#[test]
fn even_odd_cuts_holes() {
    let mut image = PhotoDocument::create("donut.psd", 64, 64).unwrap();
    let path = json!({ "fillRule": "evenOdd", "subpaths": [
        { "knots": [[0, 0], [40, 0], [40, 40], [0, 40]] },
        { "knots": [[10, 10], [30, 10], [30, 30], [10, 30]] },
    ] });
    let made = run(&mut image, "shape.add", json!({ "kind": "path", "path": path, "fill": {"rgb": "#0000ff"} }));
    assert_eq!(made["path"]["fillRule"], "evenOdd");
    assert_eq!(pixel(&image, 20, 20), [255, 255, 255, 255], "even-odd: the inner square is a hole");
    assert_eq!(pixel(&image, 5, 5), [0, 0, 255, 255]);

    // shape.edit switches the rule of an existing shape.
    let plain = json!({ "subpaths": [
        { "knots": [[0, 0], [40, 0], [40, 40], [0, 40]] },
        { "knots": [[10, 10], [30, 10], [30, 30], [10, 30]] },
    ] });
    let mut image = PhotoDocument::create("donut.psd", 64, 64).unwrap();
    let id = run(&mut image, "shape.add", json!({ "kind": "path", "path": plain, "fill": {"rgb": "#0000ff"} }))["layer"].clone();
    assert_eq!(pixel(&image, 20, 20), [0, 0, 255, 255], "non-zero: filled");
    run(&mut image, "shape.edit", json!({ "layer": id, "fillRule": "evenOdd" }));
    assert_eq!(pixel(&image, 20, 20), [255, 255, 255, 255], "even-odd after shape.edit: a hole");
}

#[test]
fn bounds_are_the_drawn_pixels() {
    let mut image = PhotoDocument::create("bounds.psd", 64, 64).unwrap();
    let made = run(
        &mut image,
        "shape.add",
        json!({ "kind": "rectangle", "frame": {"x": 4, "y": 6, "width": 20, "height": 10}, "fill": {"rgb": "#000000"} }),
    );
    assert_eq!(made["area"], json!({"x": 4, "y": 6, "width": 20, "height": 10}), "{made}");
    // Subtracting the right half leaves the left half.
    let cut = run(
        &mut image,
        "shape.add",
        json!({ "kind": "rectangle", "frame": {"x": 14, "y": 0, "width": 40, "height": 40}, "addTo": made["layer"], "operation": "subtract" }),
    );
    assert_eq!(cut["area"], json!({"x": 4, "y": 6, "width": 10, "height": 10}), "{cut}");
    let inspect = image.inspect().unwrap();
    assert_eq!(inspect["layers"][0]["area"], json!({"x": 4, "y": 6, "width": 10, "height": 10}));
}
