//! An image closed and opened again from its file takes the editor state its host kept: what a run
//! that fails does to a clean image. The pixel selection comes back too, which no answer holds. (A
//! file of its own: the states of the images closed last are the process's, so no other test closes
//! images beside this one.)
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use kition_kit::KitDocument;
use kition_photo_kit::PhotoDocument;
use serde_json::{Value, json};

#[test]
fn an_image_opened_again_takes_the_state_of_the_one_that_was_closed() {
    let mut made = PhotoDocument::create("Again.psd", 64, 48).unwrap();
    made.execute("layer.new.layer", json!({ "name": "A" })).unwrap();
    made.execute("layer.new.layer", json!({ "name": "B" })).unwrap();
    let bytes = made.save(None).unwrap();
    drop(made);
    let open = |name: &str| PhotoDocument::open(name, &bytes).unwrap();

    let mut doc = open("Again.psd");
    let active = doc.inspect().unwrap()["layers"][0]["id"].as_u64().unwrap();
    doc.execute("layer.select", json!({ "layer": active })).unwrap();
    doc.execute("select.rect", json!({ "x": 3, "y": 4, "width": 5, "height": 6 })).unwrap();
    let saved = doc.editor_state();
    drop(doc);

    let mut again = open("Again.psd");
    assert_eq!(again.inspect().unwrap()["selectionArea"], Value::Null);
    again.restore_editor_state(&saved).unwrap();
    let inspected = again.inspect().unwrap();
    assert_eq!(inspected["activeLayer"], json!(active));
    assert_eq!(inspected["selectionArea"], json!({"x": 3, "y": 4, "width": 5, "height": 6}));
    assert!(!again.dirty(), "putting the state back is no edit");

    let refused = open("Other.psd").restore_editor_state(&saved).unwrap_err();
    assert!(refused.contains("no longer kept"), "{refused}");
    let refused = again.restore_editor_state(&json!({ "snapshot": "0000000000000000" })).unwrap_err();
    assert!(refused.contains("no longer kept"), "{refused}");
}
