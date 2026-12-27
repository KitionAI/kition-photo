//! Whether an image has something to save is whether its file holds what it is (KitCommon, engine contract
//! E4; the shared `kition_kit::session::SavedState`): an undo or a redo back to what the file holds leaves
//! nothing to save, also while a save that then fails was written; and what a host changes is no step of the
//! person's (KitModel M12a).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use kition_kit::KitDocument;
use kition_photo_engine::Origin;
use kition_photo_kit::PhotoDocument;
use serde_json::{Value, json};

fn image(name: &str) -> PhotoDocument {
    let mut doc = PhotoDocument::create(name, 120, 80).unwrap();
    run(&mut doc, "layer.new.layer", json!({ "name": "Ink" }));
    let bytes = doc.save(Some(name)).unwrap();
    PhotoDocument::open(name, &bytes).unwrap()
}

fn run(doc: &mut PhotoDocument, command: &str, params: Value) -> Value {
    doc.execute(command, params.clone()).unwrap_or_else(|error| panic!("{command} {params}: {error}"))
}

fn save(doc: &mut PhotoDocument) {
    doc.save(None).unwrap();
    doc.mark_saved();
}

/// The opacity of the layer "Ink", the image's top one.
fn opacity(doc: &PhotoDocument) -> f64 {
    doc.inspect().unwrap()["layers"][0]["opacity"].as_f64().unwrap()
}

fn faded(doc: &mut PhotoDocument, opacity: f64) {
    let layer = doc.inspect().unwrap()["layers"][0]["id"].clone();
    run(doc, "layer.setProps", json!({ "layer": layer, "opacity": opacity }));
}

#[test]
fn an_undo_or_a_redo_back_to_what_the_file_holds_leaves_nothing_to_save() {
    for name in ["Ink.kphoto", "Ink.psd"] {
        let mut doc = image(name);
        assert!(!doc.dirty(), "{name}: opened");
        faded(&mut doc, 0.5);
        assert!(doc.dirty(), "{name}: changed");
        assert!(doc.undo().unwrap().0);
        assert!(!doc.dirty(), "{name}: undone to its file");
        assert!(doc.redo().unwrap().0);
        assert!(doc.dirty(), "{name}: the change is there again");
        save(&mut doc);
        assert!(!doc.dirty(), "{name}: saved");
        assert!(doc.undo().unwrap().0);
        assert!(doc.dirty(), "{name}: the file holds what was undone");
        assert!(doc.redo().unwrap().0);
        assert!(!doc.dirty(), "{name}: again what its file holds");
    }
}

#[test]
fn a_save_that_fails_leaves_the_file_as_it_was() {
    let mut doc = image("Ink.kphoto");
    faded(&mut doc, 0.5);
    doc.save(None).unwrap();
    assert!(doc.undo().unwrap().0);
    assert!(doc.dirty(), "the bytes may reach the file yet");
    doc.save_dropped();
    assert!(!doc.dirty(), "they did not, and the image is what its file holds");
    // Changed since the undo, it is not.
    faded(&mut doc, 0.5);
    doc.save(None).unwrap();
    assert!(doc.undo().unwrap().0);
    faded(&mut doc, 0.25);
    doc.save_dropped();
    assert!(doc.dirty());
}

#[test]
fn a_change_of_the_host_is_no_step_of_the_persons_undo() {
    let mut doc = image("Ink.kphoto");
    faded(&mut doc, 0.5);
    let host = Origin::system("host");
    doc.execute_as("comment.add", json!({ "anchor": { "point": { "x": 5, "y": 5 } }, "body": "From the host" }), &host).unwrap();
    // The undo takes the person's own step back, and the host's change stays.
    assert!(doc.undo().unwrap().0);
    assert_eq!(opacity(&doc), 1.0);
    let listed = run(&mut doc, "comment.list", json!({}));
    assert_eq!(listed["threads"].as_array().unwrap().len(), 1, "{listed}");
    assert!(!doc.undo().unwrap().0, "nothing else is the person's to undo");
    assert_eq!(run(&mut doc, "comment.list", json!({})), listed);
}
