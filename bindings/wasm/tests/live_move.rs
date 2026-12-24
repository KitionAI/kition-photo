//! Live moves (`src/drag.rs`): while the Move tool drags, the canvas shows the document as the
//! release will leave it, stacking and blending included, and only the answered area differs from
//! the frame before; the document itself stays as it is until the release.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use kition_kit::KitDocument;
use kition_photo_kit::PhotoDocument;
use serde_json::{Value, json};

const W: u32 = 160;
const H: u32 = 100;

/// White, a red "Low" square with a drop shadow, and above it a blue "High" square that multiplies.
fn image() -> (PhotoDocument, u64, u64) {
    let mut doc = PhotoDocument::create("art.psd", W, H).unwrap();
    let mut square = |name: &str, x: u32, color: &str| {
        let id = doc.execute("layer.new.layer", json!({ "name": name })).unwrap()["layer"].as_u64().unwrap();
        doc.execute("select.rect", json!({ "x": x, "y": 30, "width": 30, "height": 30 })).unwrap();
        doc.execute("edit.fill", json!({ "color": {"rgb": color} })).unwrap();
        doc.execute("edit.deselectAll", json!({})).unwrap();
        id
    };
    let low = square("Low", 10, "#ff4000");
    let high = square("High", 80, "#4080ff");
    doc.execute("layer.setProps", json!({ "layer": high, "blend": "multiply" })).unwrap();
    doc.execute("layer.select", json!({ "layer": low })).unwrap();
    doc.execute("layer.layerStyle.dropShadow", json!({})).unwrap();
    (doc, low, high)
}

fn pixels(doc: &PhotoDocument) -> Vec<u8> {
    doc.render(0.0, 0.0, 1.0, W, H).unwrap()
}

/// Every pixel that differs between two pictures lies in `area`.
fn differ_within(a: &[u8], b: &[u8], area: [i32; 4]) -> bool {
    a.chunks(4).zip(b.chunks(4)).enumerate().all(|(i, (p, q))| {
        let (x, y) = ((i as u32 % W) as i32, (i as u32 / W) as i32);
        p == q || (x >= area[0] && y >= area[1] && x < area[2] && y < area[3])
    })
}

/// Drags `request` through three offsets and releases with `commit`: every frame is the picture
/// the release at that offset leaves, and the document changes only at the release.
fn shows_what_the_release_leaves(request: &Value, setup: impl Fn(&mut PhotoDocument, u64, u64), commit: impl Fn(&mut PhotoDocument, i32, i32)) {
    let ready = || {
        let (mut doc, low, high) = image();
        setup(&mut doc, low, high);
        doc
    };
    let mut doc = ready();
    let (still, revision) = (pixels(&doc), doc.revision());
    let mut last = still.clone();
    for (dx, dy) in [(12, 0), (75, -10), (-30, 25)] {
        let area = doc.drag_show(request, dx, dy).unwrap();
        let shown = pixels(&doc);
        assert_ne!(shown, last);
        assert!(differ_within(&last, &shown, area), "only {area:?} changed at ({dx}, {dy})");
        let mut released = ready();
        commit(&mut released, dx, dy);
        assert_eq!(shown, pixels(&released), "the frame at ({dx}, {dy}) is what the release leaves");
        last = shown;
    }
    assert_eq!(doc.revision(), revision, "the document is untouched");
    let area = doc.drag_end();
    assert_eq!(pixels(&doc), still);
    assert!(differ_within(&last, &still, area));
    // A release with the preview still up: the canvas shows the document at once.
    doc.drag_show(request, 5, 5).unwrap();
    commit(&mut doc, 5, 5);
    let after = pixels(&doc);
    doc.drag_end();
    assert_eq!(pixels(&doc), after);
}

fn translate(doc: &mut PhotoDocument, dx: i32, dy: i32) {
    doc.execute("layer.translate", json!({ "dx": dx, "dy": dy })).unwrap();
}

#[test]
fn a_dragged_layer_shows_in_its_place_in_the_stack() {
    // Low goes under High, which multiplies over it, with its shadow.
    shows_what_the_release_leaves(&json!({}), |_, _, _| {}, translate);
}

#[test]
fn every_selected_layer_and_a_group_move_together() {
    let both = |doc: &mut PhotoDocument, _: u64, high: u64| {
        doc.execute("layer.select", json!({ "layer": high, "mode": "add" })).unwrap();
    };
    shows_what_the_release_leaves(&json!({}), both, translate);
    shows_what_the_release_leaves(
        &json!({}),
        |doc, low, high| {
            both(doc, low, high);
            doc.execute("layer.groupLayers", json!({})).unwrap();
        },
        translate,
    );
}

#[test]
fn a_copy_moves_and_the_original_stays() {
    shows_what_the_release_leaves(
        &json!({ "copy": true }),
        |_, _, _| {},
        |doc, dx, dy| {
            doc.execute("layer.duplicate", json!({})).unwrap();
            translate(doc, dx, dy);
        },
    );
}

#[test]
fn selected_pixels_show_cut_and_moved_and_move_again_whole() {
    let select = |doc: &mut PhotoDocument, low: u64, _: u64| {
        doc.execute("layer.select", json!({ "layer": low })).unwrap();
        doc.execute("select.rect", json!({ "x": 15, "y": 35, "width": 20, "height": 20, "ellipse": true })).unwrap();
    };
    let commit = |doc: &mut PhotoDocument, copy: bool, dx: i32, dy: i32| {
        doc.execute("select.float", json!({ "dx": dx, "dy": dy, "copy": copy })).unwrap();
        doc.execute("select.drop", json!({})).unwrap();
    };
    shows_what_the_release_leaves(&json!({ "pixels": true }), select, |doc, dx, dy| commit(doc, false, dx, dy));
    shows_what_the_release_leaves(&json!({ "pixels": true, "copy": true }), select, |doc, dx, dy| commit(doc, true, dx, dy));
    // A second drag of the piece dropped before.
    let moved_once = |doc: &mut PhotoDocument, low: u64, high: u64| {
        select(doc, low, high);
        commit(doc, false, 20, 0);
    };
    shows_what_the_release_leaves(&json!({ "pixels": true }), moved_once, |doc, dx, dy| commit(doc, false, dx, dy));
}

#[test]
fn a_locked_layer_and_hostile_requests_are_refused_and_show_nothing() {
    let (mut doc, low, _) = image();
    let still = pixels(&doc);
    for request in [json!({ "layers": [9999] }), json!({ "layers": ["low"] }), json!({ "layers": [] }), json!({ "pixels": true })] {
        assert!(doc.drag_show(&request, 5, 5).is_err(), "{request}");
        assert_eq!(pixels(&doc), still);
    }
    doc.execute("layer.setProps", json!({ "layer": low, "locks": { "position": true } })).unwrap();
    assert!(doc.drag_show(&json!({}), 5, 5).is_err());
    assert_eq!(pixels(&doc), still);
    assert_eq!(doc.drag_end(), [0; 4]);
    // Offsets no canvas has move everything out of sight, without a panic.
    doc.execute("layer.setProps", json!({ "layer": low, "locks": { "position": false } })).unwrap();
    for (dx, dy) in [(i32::MAX, i32::MAX), (i32::MIN, i32::MIN)] {
        let _ = doc.drag_show(&json!({}), dx, dy);
        let _ = pixels(&doc);
    }
}
