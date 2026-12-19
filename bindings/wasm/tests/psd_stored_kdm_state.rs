//! A PSD carries no KDM state of its own, so a host hands back the one it stored for it whatever the
//! file's stamp (Kit UI protocol UI-R1). The file is always the document: an unchanged PSD opens on
//! the stored KDM state as it was, and a PSD another program wrote since opens with what it holds,
//! taken into the stored KDM state as one `import` change (same document, its line going on).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing, clippy::panic)]

use kition_kit::KitDocument;
use kition_kit::kdm::Version;
use kition_photo_kit::PhotoDocument;
use serde_json::json;

const FILE: &str = "replica.psd";

fn version(doc: &mut PhotoDocument) -> Version {
    Version::decode(&doc.version().unwrap()).unwrap()
}

fn layers(doc: &PhotoDocument) -> usize {
    doc.inspect().unwrap()["layers"].as_array().unwrap().len()
}

/// A PSD as another program leaves it: a background and one pixel layer, no Kition bundle.
fn plain_psd() -> Vec<u8> {
    let mut doc = PhotoDocument::create(FILE, 96, 64).unwrap();
    doc.execute("layer.new.layer", json!({ "name": "Ink" })).unwrap();
    doc.save(None).unwrap()
}

/// The PSD opened and edited in the kit, saved, and its KDM state as the host stored it with the
/// saved bytes: the file, the snapshot, the blobs, and the document.
fn saved_with_kdm_state() -> (Vec<u8>, Vec<u8>, Vec<u8>, PhotoDocument) {
    let mut doc = PhotoDocument::open(FILE, &plain_psd()).unwrap();
    doc.execute("layer.new.layer", json!({ "name": "Kit" })).unwrap();
    // A type layer: reading a PSD back does not give its KDM state state exactly.
    doc.execute("text.add", json!({ "x": 4, "y": 20, "text": "Kept", "fontSize": 12 })).unwrap();
    assert_eq!(layers(&doc), 4, "the control: four layers before the save");
    let bytes = doc.save(Some(FILE)).unwrap();
    doc.mark_saved();
    let stored = doc.snapshot().unwrap();
    let blobs = doc.blobs().unwrap();
    (bytes, stored, blobs, doc)
}

#[test]
fn an_unchanged_psd_opens_on_its_stored_kdm_state_as_it_was() {
    let (bytes, stored, blobs, mut doc) = saved_with_kdm_state();
    let mut opened = PhotoDocument::open_with_kdm_state(FILE, &bytes, &stored, &blobs).unwrap();
    assert_eq!(layers(&opened), 4);
    assert_eq!(opened.doc_id(), doc.doc_id(), "the same document");
    assert_eq!(version(&mut opened), version(&mut doc), "the stored KDM state, writing nothing");
    assert!(!opened.dirty(), "nothing to save");
}

#[test]
fn a_psd_written_by_another_program_opens_with_what_it_holds() {
    let (_, stored, blobs, mut doc) = saved_with_kdm_state();
    let stored_at = version(&mut doc);
    let changed = plain_psd();
    let mut opened = PhotoDocument::open_with_kdm_state(FILE, &changed, &stored, &blobs).unwrap();
    assert_eq!(layers(&opened), 2, "the file's two layers, not the stored KDM state's four");
    assert_eq!(opened.inspect().unwrap()["layers"], PhotoDocument::open(FILE, &changed).unwrap().inspect().unwrap()["layers"], "what the file holds");
    assert_eq!(opened.doc_id(), doc.doc_id(), "the same document");
    let at = version(&mut opened);
    assert!(at.includes(&stored_at) && at != stored_at, "on top of the stored KDM state, its line of changes going on");
    assert!(!opened.dirty(), "the file's own content: nothing to save");
}
