//! A dialog's values shown without running its command (`src/glimpse.rs`): the document, its
//! history and its revision stay as they are, the canvas draws the copy, OK leaves exactly what
//! was shown, and hostile input is an error, never a panic.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use kition_kit::KitDocument;
use kition_photo_kit::PhotoDocument;
use serde_json::{Value, json};

const W: u32 = 640;
const H: u32 = 480;

/// A picture with a soft gradient and some grain.
fn image() -> PhotoDocument {
    let mut doc = PhotoDocument::create("art.psd", W, H).unwrap();
    for (x, y, color) in [(0, 0, "#d04020"), (320, 0, "#2060c0"), (0, 240, "#30a050"), (320, 240, "#e0c040")] {
        doc.execute("select.rect", json!({ "x": x, "y": y, "width": 320, "height": 240 })).unwrap();
        doc.execute("edit.fill", json!({ "color": {"rgb": color} })).unwrap();
    }
    doc.execute("edit.deselectAll", json!({})).unwrap();
    doc.execute("filter.blur.gaussianBlur", json!({ "radius": 30 })).unwrap();
    doc
}

fn whole(doc: &PhotoDocument) -> Vec<u8> {
    doc.render(0.0, 0.0, 1.0, W, H).unwrap()
}

/// The image at half size, as a canvas zoomed to 50 % draws it.
fn half(doc: &PhotoDocument) -> Vec<u8> {
    doc.render_area(0, 0, W as i32, H as i32, W / 2, H / 2).unwrap()
}

fn state(doc: &PhotoDocument) -> (u64, usize) {
    (doc.revision(), doc.inspect().unwrap()["history"].as_array().unwrap().len())
}

/// The largest and the mean difference of two pictures' samples.
fn difference(a: &[u8], b: &[u8]) -> (u8, f64) {
    assert_eq!(a.len(), b.len());
    let all: Vec<u8> = a.iter().zip(b).map(|(a, b)| a.abs_diff(*b)).collect();
    (all.iter().copied().max().unwrap(), all.iter().map(|v| f64::from(*v)).sum::<f64>() / all.len() as f64)
}

fn levels(gamma: f64) -> Value {
    json!([{ "command": "image.adjustments.levels", "params": { "gamma": gamma } }])
}

#[test]
fn values_at_rest_show_what_ok_leaves() {
    let mut doc = image();
    let (before, at) = (whole(&doc), state(&doc));
    assert_eq!(doc.glimpse_show(&json!({ "steps": levels(1.8) })).unwrap(), 1);
    let shown = whole(&doc);
    assert_ne!(shown, before);
    assert_eq!(state(&doc), at, "nothing has run");
    // Other values take the place of the first ones, never go on top of them.
    doc.glimpse_show(&json!({ "steps": levels(0.6) })).unwrap();
    doc.glimpse_show(&json!({ "steps": levels(1.8) })).unwrap();
    assert_eq!(whole(&doc), shown);
    // Cancel.
    doc.glimpse_end(false);
    assert_eq!(whole(&doc), before);
    // OK.
    doc.glimpse_show(&json!({ "steps": levels(1.8) })).unwrap();
    doc.execute("image.adjustments.levels", json!({ "gamma": 1.8 })).unwrap();
    doc.glimpse_end(true);
    assert_eq!(whole(&doc), shown);
    assert_eq!(state(&doc).1, at.1 + 1, "one step");
}

/// A slice at a time, what was shown stays until all of it is there; then it is what OK leaves.
#[test]
fn values_at_rest_are_worked_out_a_slice_at_a_time() {
    let mut doc = image();
    let at = state(&doc);
    let steps = json!([{ "command": "filter.sharpen.unsharpMask", "params": { "amount": 2.0, "radius": 5 } }]);
    doc.glimpse_show(&json!({ "steps": steps })).unwrap();
    let exact = whole(&doc);
    doc.glimpse_end(false);
    doc.glimpse_show(&json!({ "steps": steps, "view": [0, 0, W, H], "reduction": 2 })).unwrap();
    let small = half(&doc);
    let request = json!({ "steps": steps, "slice": 1 });
    let mut turns = 1;
    while doc.glimpse_show(&request).unwrap() == 0 {
        assert_eq!(half(&doc), small, "the small picture stays");
        turns += 1;
        assert!(turns < 50);
    }
    assert!(turns >= 6, "six tiles, one at a time: {turns}");
    assert_eq!(whole(&doc), exact);
    assert_eq!(state(&doc), at);
    doc.execute("filter.sharpen.unsharpMask", steps[0]["params"].clone()).unwrap();
    doc.glimpse_end(true);
    assert_eq!(whole(&doc), exact);
    for slice in [json!(0), json!(-1), json!("much"), json!(1e30)] {
        let _ = doc.glimpse_show(&json!({ "steps": levels(1.2), "slice": slice }));
    }
}

#[test]
fn moving_values_show_at_the_canvas_size_or_only_where_it_looks() {
    let mut doc = image();
    let at = state(&doc);
    let steps = json!([{ "command": "filter.blur.gaussianBlur", "params": { "radius": 12 } }]);
    doc.glimpse_show(&json!({ "steps": steps })).unwrap();
    let (exact, exact_half) = (whole(&doc), half(&doc));
    // At half size: close to the exact picture as the canvas shows it.
    let view = json!([0, 0, W, H]);
    assert_eq!(doc.glimpse_show(&json!({ "steps": steps, "view": view, "reduction": 2 })).unwrap(), 2);
    let (most, mean) = difference(&half(&doc), &exact_half);
    assert!(most <= 8 && mean < 1.0, "{most} {mean}");
    // Fewer pixels than the canvas has, for a slow command: drawn enlarged.
    let k = doc.glimpse_show(&json!({ "steps": steps, "view": view, "reduction": 2, "pixels": 10_000 })).unwrap();
    assert!(k > 2 && u64::from(W / k * (H / k)) <= 10_000, "{k}");
    let (most, mean) = difference(&half(&doc), &exact_half);
    assert!(most <= 24 && mean < 2.0, "{most} {mean}");
    // At full size only the area looked at is worked out, and that exactly.
    doc.glimpse_show(&json!({ "steps": steps, "view": [100, 80, 260, 200], "reduction": 1 })).unwrap();
    let area = doc.render_area(100, 80, 260, 200, 160, 120).unwrap();
    let row = |y: usize| &exact[((80 + y) * W as usize + 100) * 4..][..160 * 4];
    let wanted: Vec<u8> = (0..120).flat_map(|y| row(y).to_vec()).collect();
    assert_eq!(area, wanted);
    assert_eq!(state(&doc), at);
}

#[test]
fn a_layer_style_shows_at_the_canvas_size() {
    let mut doc = image();
    doc.execute("layer.new.layer", json!({ "name": "Ink" })).unwrap();
    doc.execute("select.rect", json!({ "x": 200, "y": 160, "width": 200, "height": 160 })).unwrap();
    doc.execute("edit.fill", json!({ "color": {"rgb": "#ffffff"} })).unwrap();
    doc.execute("edit.deselectAll", json!({})).unwrap();
    let steps = json!([{ "command": "layer.layerStyle.dropShadow", "params": { "distance": 24, "size": 16 } }]);
    doc.glimpse_show(&json!({ "steps": steps })).unwrap();
    let exact = half(&doc);
    doc.glimpse_show(&json!({ "steps": steps, "view": [0, 0, W, H], "reduction": 2 })).unwrap();
    let (most, mean) = difference(&half(&doc), &exact);
    assert!(most <= 24 && mean < 1.0, "{most} {mean}");
}

#[test]
fn an_edit_takes_the_shown_copy_away() {
    let mut doc = image();
    doc.glimpse_show(&json!({ "steps": levels(2.0) })).unwrap();
    // Somebody else's edit: the copy stands for a document that is no more.
    doc.execute("image.adjustments.invert", json!({})).unwrap();
    let mut other = image();
    other.execute("image.adjustments.invert", json!({})).unwrap();
    assert_eq!(whole(&doc), whole(&other));
}

#[test]
fn encoding_ahead_ends_and_changes_nothing() {
    let mut doc = image();
    let (before, at) = (whole(&doc), state(&doc));
    doc.glimpse_show(&json!({ "steps": levels(1.3) })).unwrap();
    let mut calls = 1;
    while doc.encode_ahead(2, calls == 1) {
        calls += 1;
        assert!(calls < 100);
    }
    assert!(calls >= 3, "six tiles, two at a time: {calls}");
    doc.glimpse_end(false);
    assert!(!doc.encode_ahead(100, true));
    assert_eq!((whole(&doc), state(&doc)), (before, at));
}

#[test]
fn hostile_requests_are_refused_and_leave_what_was_shown() {
    let mut doc = image();
    doc.glimpse_show(&json!({ "steps": levels(1.8) })).unwrap();
    let (shown, at) = (whole(&doc), state(&doc));
    let many: Vec<Value> = (0..40).map(|_| levels(1.0)[0].clone()).collect();
    for request in [
        json!(null),
        json!({}),
        json!({ "steps": [] }),
        json!({ "steps": many }),
        json!({ "steps": [{}] }),
        json!({ "steps": [{ "command": "no.such.command" }] }),
        json!({ "steps": [{ "command": "image.adjustments.levels", "params": { "gamma": "much" } }] }),
        json!({ "steps": [{ "command": "image.adjustments.levels", "params": { "nothing": 1 } }] }),
        json!({ "steps": levels(1.2), "view": [0, 0, 10] }),
        json!({ "steps": levels(1.2), "view": ["a", 0, 10, 10] }),
    ] {
        assert!(doc.glimpse_show(&request).is_err(), "{request}");
        assert_eq!(whole(&doc), shown, "{request}");
    }
    // Areas and sizes far off show something, or refuse, and never panic.
    for view in
        [json!([-5000, -5000, 90_000, 90_000]), json!([700, 700, 900, 900]), json!([i32::MIN, i32::MIN, i32::MAX, i32::MAX]), json!([30, 30, 10, 10])]
    {
        for (reduction, pixels) in [(1, 1e9), (3, 1.0), (4_000_000_000_u64, 0.0), (0, -5.0)] {
            let _ = doc.glimpse_show(&json!({ "steps": levels(1.2), "view": view, "reduction": reduction, "pixels": pixels }));
            let _ = half(&doc);
        }
    }
    doc.glimpse_end(false);
    assert_eq!(state(&doc), at);
}
