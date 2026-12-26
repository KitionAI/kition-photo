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

/// 10,000 x 64 px with a small object whose filters' mask reaches over 9,000 px, cropped to 1 x 64.
fn cropped(delete: bool) -> Session {
    let mut s = Session::new();
    // What one block of memory holds in a browser.
    s.largest_block = Some(i32::MAX as u64);
    s.execute("file.new", json!({"width": 10_000, "height": 64, "background": "transparent"})).unwrap();
    s.execute("select.rect", json!({"x": 0, "y": 0, "width": 32, "height": 64})).unwrap();
    s.execute("edit.fill", json!({"color": {"rgb": "#336699"}})).unwrap();
    s.execute("edit.deselectAll", json!({})).unwrap();
    s.execute("layer.objectLayers.convertToObjectLayer", json!({})).unwrap();
    s.execute("select.rect", json!({"x": 0, "y": 0, "width": 9_000, "height": 64})).unwrap();
    s.execute("filter.blur.gaussianBlur", json!({"radius": 1})).unwrap();
    s.execute("edit.deselectAll", json!({})).unwrap();
    assert_eq!(mask(&s, &[10, 8_990, 9_010]), [1.0, 1.0, 0.0], "the control: the mask is as wide as the selection was");
    s.execute("image.crop", json!({"x": 0, "y": 0, "width": 1, "height": 64, "deleteCroppedPixels": delete})).unwrap();
    s
}

/// Crop left the mask of an object's filters whole: a size 1,000 times as wide made nine million
/// pixels of it, off the canvas, and took more memory than a browser has.
#[test]
fn a_crop_that_deletes_pixels_crops_the_filters_mask() {
    let mut s = cropped(true);
    assert_eq!(mask(&s, &[0, 1, 8_990]), [1.0, 0.0, 0.0], "the mask ends where the image does");
    s.execute("image.imageSize", json!({"width": 1_000, "height": 64})).unwrap();
    assert_eq!(mask(&s, &[0, 990, 1_100]), [1.0, 1.0, 0.0]);
    let (mut undone, mut whole) = (0, false);
    while !whole && s.undo() {
        undone += 1;
        whole = mask(&s, &[8_990]) == [1.0];
    }
    assert!(whole && undone == 2, "Undo of the size and of the crop brings the whole mask back");
}

/// Kept, what is off the canvas scales with it: past what there is room for, the size is refused
/// before anything is changed.
#[test]
fn a_size_there_is_no_room_for_off_the_canvas_is_refused() {
    let mut s = cropped(false);
    assert_eq!(mask(&s, &[10, 8_990]), [1.0, 1.0], "the control: the mask is still there");
    let before = s.active().unwrap().doc.clone();
    let refused = s.execute("image.imageSize", json!({"width": 1_000, "height": 64})).unwrap_err().to_string();
    assert!(refused.contains("megapixels") && refused.contains("past the canvas"), "{refused}");
    assert!(s.active().unwrap().doc == before);
    s.execute("image.imageSize", json!({"width": 2, "height": 64})).unwrap();
    assert_eq!(mask(&s, &[10, 17_980, 18_020]), [1.0, 1.0, 0.0], "a size there is room for scales it");
}
