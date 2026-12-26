//! The mask of an object layer's editable filters is in document pixels: a command that scales or
//! moves the image's pixels scales and moves it with them, so the filters stay on what they were on.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing, clippy::panic)]

use kition_photo_doc::LayerContent;
use kition_photo_engine::Session;
use serde_json::json;

/// 100 x 100 px, an object layer blurred on its left half.
fn image() -> Session {
    let mut s = Session::new();
    s.execute("file.new", json!({"width": 100, "height": 100, "background": "white"})).unwrap();
    s.execute("layer.new.layer", json!({"name": "Photo"})).unwrap();
    s.execute("edit.fill", json!({"color": {"rgb": "#336699"}})).unwrap();
    s.execute("layer.objectLayers.convertToObjectLayer", json!({})).unwrap();
    s.execute("select.rect", json!({"x": 0, "y": 0, "width": 50, "height": 100})).unwrap();
    s.execute("filter.blur.gaussianBlur", json!({"radius": 2})).unwrap();
    s.execute("edit.deselectAll", json!({})).unwrap();
    s
}

/// The filter mask at each of `xs`, halfway down.
fn mask(s: &Session, xs: &[i32]) -> Vec<f32> {
    let doc = &s.active().unwrap().doc;
    let object = doc.walk().into_iter().find_map(|(_, _, layer)| match &layer.content {
        LayerContent::Smart(object) => Some(object),
        _ => None,
    });
    let surface = &object.unwrap().filter_mask.as_ref().expect("the selection became the filters' mask").surface;
    xs.iter().map(|x| surface.sample_channel(*x, 50, 0).round()).collect()
}

#[test]
fn image_size_scales_the_filters_mask_with_the_image() {
    let mut s = image();
    assert_eq!(mask(&s, &[10, 45, 55, 90]), [1.0, 1.0, 0.0, 0.0]);
    s.execute("image.imageSize", json!({"width": 200, "height": 200})).unwrap();
    assert_eq!(mask(&s, &[20, 90, 110, 180]), [1.0, 1.0, 0.0, 0.0], "still the left half");
    assert!(s.undo());
    assert_eq!(mask(&s, &[10, 45, 55, 90]), [1.0, 1.0, 0.0, 0.0]);
}

#[test]
fn canvas_size_and_crop_move_the_filters_mask_with_the_image() {
    let mut s = image();
    s.execute("image.canvasSize", json!({"width": 200, "height": 100, "origin": "right"})).unwrap();
    assert_eq!(mask(&s, &[110, 145, 155, 190]), [1.0, 1.0, 0.0, 0.0], "moved with the picture");
    s.execute("image.crop", json!({"x": 100, "y": 0, "width": 100, "height": 100})).unwrap();
    assert_eq!(mask(&s, &[10, 45, 55, 90]), [1.0, 1.0, 0.0, 0.0]);
}
