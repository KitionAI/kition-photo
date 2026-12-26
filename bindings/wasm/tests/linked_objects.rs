//! An object layer whose source file is not on this computer: the PSD holds the picture it had, and
//! the image keeps showing it. A `.kphoto` keeps an object's source and draws it on opening, so it
//! cannot hold that picture: it is not written with the layer empty in its place.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing, clippy::panic)]

use kition_kit::KitDocument;
use kition_photo_engine::Session;
use kition_photo_engine::doc::{LayerContent, Rect};
use kition_photo_kit::PhotoDocument;
use serde_json::json;

const FILE: &str = "poster.psd";

/// A PSD with the object layer "Logo", a red square whose source is a file outside the PSD that is
/// not here.
fn psd() -> Vec<u8> {
    let mut s = Session::new();
    s.execute("file.new", json!({"width": 96, "height": 64, "background": "white"})).unwrap();
    s.execute("layer.new.layer", json!({"name": "Logo"})).unwrap();
    s.execute("select.rect", json!({"x": 8, "y": 8, "width": 32, "height": 24})).unwrap();
    s.execute("edit.fill", json!({"color": {"rgb": "#cc0000"}})).unwrap();
    s.execute("edit.deselectAll", json!({})).unwrap();
    s.execute("layer.objectLayers.convertToObjectLayer", json!({})).unwrap();
    let mut bytes = kition_photo_io::export(&s.active().unwrap().doc, FILE, &Default::default()).unwrap().bytes;
    // Its source is written as embedded data (`liFD`): made a file outside the PSD (`liFE`).
    let embedded: Vec<usize> = bytes.windows(4).enumerate().filter(|(_, word)| *word == b"liFD").map(|(at, _)| at).collect();
    assert_eq!(embedded.len(), 1);
    bytes[embedded[0]..][..4].copy_from_slice(b"liFE");
    bytes
}

/// Whether the red square shows, in the bytes of a PSD or in `doc`.
fn shows(bytes: &[u8]) -> bool {
    let doc = kition_photo_io::import(FILE, bytes).unwrap().document;
    let logo = doc.walk().into_iter().find(|(_, _, layer)| layer.name == "Logo").unwrap().2.clone();
    let LayerContent::Smart(object) = &logo.content else { panic!("still an object: {}", logo.content.kind_name()) };
    object.cache.as_ref().is_some_and(|picture| picture.content_bounds() == Rect::new(8, 8, 40, 32))
}

#[test]
fn an_object_whose_file_is_gone_is_not_saved_away_in_a_kition_image() {
    let bytes = psd();
    assert!(shows(&bytes), "the control: the PSD holds the picture");
    let mut doc = PhotoDocument::open(FILE, &bytes).unwrap();
    let refused = doc.bytes_as("poster.kphoto").unwrap_err();
    assert!(refused.contains("\"Logo\""), "{refused}");
    assert!(doc.save(Some("poster.kphoto")).is_err());
    assert!(shows(&doc.save(None).unwrap()), "its own format keeps the picture");
    // Rasterized, the picture is the layer's own pixels.
    let logo = doc.inspect().unwrap()["layers"].as_array().unwrap().iter().find(|layer| layer["name"] == "Logo").unwrap()["id"].clone();
    doc.execute("layer.objectLayers.rasterize", json!({"layer": logo})).unwrap();
    let native = doc.save(Some("poster.kphoto")).unwrap();
    PhotoDocument::open("poster.kphoto", &native).unwrap();
}

/// The host hands back the KDM state it stored for the PSD, which has no picture for the object:
/// the file has it, and the next save writes it again.
#[test]
fn the_picture_stays_when_the_psd_opens_on_its_stored_state() {
    let mut first = PhotoDocument::open(FILE, &psd()).unwrap();
    first.execute("layer.new.layer", json!({"name": "Notes"})).unwrap();
    let bytes = first.save(None).unwrap();
    first.mark_saved();
    let (stored, blobs) = (first.snapshot().unwrap(), first.blobs().unwrap());
    for unchanged in [true, false] {
        let mut opened = PhotoDocument::open_with_kdm_state_keeping(FILE, &bytes, &stored, &blobs, unchanged).unwrap();
        assert!(!opened.dirty(), "nothing to save");
        opened.execute("layer.new.layer", json!({"name": "More"})).unwrap();
        assert!(shows(&opened.save(None).unwrap()), "saved with the picture (file unchanged: {unchanged})");
    }
}
