//! The canvas's picture is worked out only where the image has changed (`src/kept.rs`): whatever
//! ran in between, it is the very picture an engine that kept none draws.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use kition_kit::KitDocument;
use kition_photo_kit::PhotoDocument;
use serde_json::{Value, json};

const W: i32 = 900;
const H: i32 = 700;

/// The canvas's requests: the whole image at a third (reaching past its edges, as whole steps
/// do), and a part at full size.
const VIEWS: [([i32; 4], [u32; 2]); 2] = [([0, 0, 900, 702], [300, 234]), ([100, 50, 700, 450], [600, 400])];

fn drawn(doc: &PhotoDocument, ([x0, y0, x1, y1], [w, h]): ([i32; 4], [u32; 2])) -> Vec<u8> {
    doc.render_area(x0, y0, x1, y1, w, h).unwrap()
}

/// Runs `steps`, asking for `view` after each, and compares it with what a request drawn anew gives.
fn stays_true(steps: &[(&str, Value)], view: ([i32; 4], [u32; 2])) {
    let mut doc = PhotoDocument::create("art.psd", W as u32, H as u32).unwrap();
    drawn(&doc, view);
    for (command, params) in steps {
        doc.execute(command, params.clone()).unwrap_or_else(|error| panic!("{command}: {error}"));
        let kept = drawn(&doc, view);
        // Another view takes the kept picture's place.
        doc.render_area(0, 0, W - 1, H - 1, 610, 410).unwrap();
        assert!(kept == drawn(&doc, view), "after {command} {params}");
    }
}

fn steps() -> Vec<(&'static str, Value)> {
    vec![
        ("filter.noise.addNoise", json!({ "amount": 0.4, "seed": 5 })),
        ("paint.stroke", json!({ "points": [[100, 100], [240, 180]], "size": 40, "color": {"rgb": "#d04020"} })),
        ("select.rect", json!({ "x": 300, "y": 200, "width": 200, "height": 150 })),
        ("layer.new.layerViaCopy", json!({})),
        ("layer.renameLayer", json!({ "name": "Copy" })),
        ("layer.translate", json!({ "dx": 130, "dy": 420 })),
        ("layer.layerStyle.dropShadow", json!({ "distance": 30, "size": 20 })),
        ("layer.setProps", json!({ "opacity": 0.6 })),
        ("layer.setProps", json!({ "blend": "multiply" })),
        ("edit.undo", json!({})),
        ("layer.layerMask.revealAll", json!({})),
        ("paint.stroke", json!({ "target": "mask", "points": [[450, 640], [600, 690]], "size": 60, "color": {"rgb": "#000000"} })),
        ("layer.groupLayers", json!({})),
        ("layer.layerStyle.outerGlow", json!({ "size": 25 })),
        ("layer.newAdjustmentLayer.levels", json!({ "gamma": 1.6 })),
        ("layer.setProps", json!({ "hidden": true })),
        ("edit.undo", json!({})),
        ("layer.new.layer", json!({})),
        ("paint.stroke", json!({ "points": [[850, 690], [880, 695]], "size": 50, "color": {"rgb": "#2060c0"} })),
        ("edit.undo", json!({})),
        ("edit.undo", json!({})),
        ("edit.redo", json!({})),
        ("image.adjustments.invert", json!({})),
        ("edit.selectAll", json!({})),
        ("edit.deselectAll", json!({})),
        ("image.imageRotation.rotate180", json!({})),
        ("edit.undo", json!({})),
    ]
}

#[test]
fn the_whole_image_reduced_stays_true() {
    stays_true(&steps(), VIEWS[0]);
}

#[test]
fn a_part_at_full_size_stays_true() {
    stays_true(&steps(), VIEWS[1]);
}
