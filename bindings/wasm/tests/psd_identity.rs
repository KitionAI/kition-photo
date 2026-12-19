//! A PSD carries the document's identity (H5): Kition's private global block `kDId` holds the KDM
//! `docId`, written on every PSD save and read on open, so a PSD sent away and brought back, or
//! opened in another workspace, is the same document. The block is not the image's content: a
//! save after a reopen writes the same bytes, and the KDM state's kept PSD blocks never hold it.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing, clippy::panic)]

use kition_kit::KitDocument;
use kition_photo_kit::PhotoDocument;
use serde_json::json;

const FILE: &str = "Identity.psd";

fn edited() -> PhotoDocument {
    let mut doc = PhotoDocument::create(FILE, 96, 64).unwrap();
    doc.execute("layer.new.layer", json!({ "name": "Ink" })).unwrap();
    doc
}

fn has_block(bytes: &[u8]) -> bool {
    bytes.windows(4).any(|window| window == b"kDId")
}

#[test]
fn a_psd_keeps_the_document_id_across_save_and_open() {
    let mut a = edited();
    a.version().unwrap();
    let id = a.doc_id().expect("the KDM state's identity");
    let bytes = a.save(None).unwrap();
    assert!(has_block(&bytes), "the PSD holds the identity block");

    let mut b = PhotoDocument::open(FILE, &bytes).unwrap();
    assert_eq!(b.doc_id().as_deref(), Some(id.as_str()), "read on open, before any KDM state");
    b.version().unwrap();
    assert_eq!(b.doc_id().as_deref(), Some(id.as_str()), "the KDM state takes it");
    assert_eq!(b.save(None).unwrap(), bytes, "the block is not content: the same bytes again");
    b.execute("layer.new.layer", json!({ "name": "More" })).unwrap();
    let again = PhotoDocument::open(FILE, &b.save(None).unwrap()).unwrap();
    assert_eq!(again.doc_id().as_deref(), Some(id.as_str()), "an edit keeps it");
}

#[test]
fn a_psd_without_the_block_or_with_a_damaged_one_is_a_new_document() {
    let mut a = edited();
    a.version().unwrap();
    let bytes = a.save(None).unwrap();
    let at = bytes.windows(4).position(|window| window == b"kDId").unwrap();
    let mut damaged = bytes.clone();
    // The block's data follows its key and length: spoil the JSON.
    damaged[at + 8] = b'#';
    let mut b = PhotoDocument::open(FILE, &damaged).unwrap();
    assert_eq!(b.doc_id(), None, "a damaged block names no document");
    b.version().unwrap();
    assert_ne!(b.doc_id(), a.doc_id());
}

/// New makes a PSD (the format Kition Desktop creates, kit.json `creates`): the new document has
/// its identity before any edit or KDM state, its first save carries it, the file opens again as the
/// same document, its KDM state takes that id, and later saves keep it.
#[test]
fn a_new_psd_saves_and_reopens_as_the_same_document() {
    let new = PhotoDocument::create("Untitled photo.psd", 1920, 1080).unwrap();
    let id = new.doc_id().expect("a new document has its identity from the start");
    let bytes = new.save(None).unwrap();
    assert!(bytes.starts_with(b"8BPS"), "New writes a PSD");
    assert!(has_block(&bytes), "the first save holds the identity block");
    assert_eq!(new.save(None).unwrap(), bytes, "an unchanged new document saves the same bytes");

    let mut opened = PhotoDocument::open("Untitled photo.psd", &bytes).unwrap();
    assert_eq!(opened.doc_id().as_deref(), Some(id.as_str()), "the same document");
    opened.version().unwrap();
    assert_eq!(opened.doc_id().as_deref(), Some(id.as_str()), "its KDM state takes the id");
    opened.execute("layer.new.layer", json!({ "name": "Ink" })).unwrap();
    let again = PhotoDocument::open("Untitled photo.psd", &opened.save(None).unwrap()).unwrap();
    assert_eq!(again.doc_id().as_deref(), Some(id.as_str()), "an edit and a save keep it");

    let mut edited = PhotoDocument::create("Untitled photo.psd", 64, 64).unwrap();
    let first = edited.doc_id();
    edited.execute("layer.new.layer", json!({})).unwrap();
    edited.version().unwrap();
    assert_eq!(edited.doc_id(), first, "the KDM state made on the first edit takes the new document's id");
    assert_ne!(first.as_deref(), Some(id.as_str()), "each new document is its own");
}
