//! An object layer whose source file is not on this computer: the PSD holds the picture it had, and
//! the image keeps showing it. A `.kphoto` keeps an object's source and draws it on opening, so it
//! cannot hold that picture: it is not written with the layer empty in its place.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing, clippy::panic)]

use kition_kit::KitDocument;
use kition_photo_engine::Session;
use kition_photo_engine::doc::{LayerContent, Rect, SmartSource};
use kition_photo_engine::object_layer_cmds;
use kition_photo_kit::PhotoDocument;
use serde_json::json;

const FILE: &str = "poster.psd";

/// A PSD with the object layer "Logo", a red square whose source is a file outside the PSD that is
/// not here.
fn psd() -> Vec<u8> {
    let mut bytes = embedded();
    // Its source is written as embedded data (`liFD`): made a file outside the PSD (`liFE`).
    let embedded: Vec<usize> = bytes.windows(4).enumerate().filter(|(_, word)| *word == b"liFD").map(|(at, _)| at).collect();
    assert_eq!(embedded.len(), 1);
    bytes[embedded[0]..][..4].copy_from_slice(b"liFE");
    bytes
}

/// The same PSD with the source in it.
fn embedded() -> Vec<u8> {
    let mut s = Session::new();
    s.execute("file.new", json!({"width": 96, "height": 64, "background": "white"})).unwrap();
    s.execute("layer.new.layer", json!({"name": "Logo"})).unwrap();
    s.execute("select.rect", json!({"x": 8, "y": 8, "width": 32, "height": 24})).unwrap();
    s.execute("edit.fill", json!({"color": {"rgb": "#cc0000"}})).unwrap();
    s.execute("edit.deselectAll", json!({})).unwrap();
    s.execute("layer.objectLayers.convertToObjectLayer", json!({})).unwrap();
    kition_photo_io::export(&s.active().unwrap().doc, FILE, &Default::default()).unwrap().bytes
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

/// Whether a source is here is known without drawing it: a small PSD can hold one of 12,000 x
/// 12,000 px, and drawing that took a block of 2.3 GB, which stopped a browser's engine in the save.
#[test]
fn a_kition_image_is_saved_without_drawing_the_sources() {
    let bytes = embedded();
    let file = kition_photo_io::import(FILE, &bytes).unwrap().document;
    let (_, _, logo) = file.walk().into_iter().find(|(_, _, layer)| layer.name == "Logo").unwrap();
    let LayerContent::Smart(object) = &logo.content else { panic!("an object: {}", logo.content.kind_name()) };
    let (_, source) = object_layer_cmds::source_bytes(&file.metadata, &object.source).expect("the source is in the PSD");
    let drawn = || object_layer_cmds::source_decode_count(&source, file.pixel_format());
    let doc = PhotoDocument::open(FILE, &bytes).unwrap();
    assert_eq!(drawn(), 0, "the control: the PSD's own picture shows");
    doc.bytes_as("poster.kphoto").unwrap();
    assert_eq!(drawn(), 0);
}

/// An embedded file of a kind nothing here reads is as good as gone: its layer would open empty too.
#[test]
fn an_object_of_an_unknown_kind_is_not_saved_away_either() {
    let mut s = Session::new();
    s.add_document(kition_photo_io::import(FILE, &embedded()).unwrap().document, None);
    let state = |s: &Session| s.active().unwrap().draws_its_objects().map_err(|error| error.to_string());
    state(&s).unwrap();
    s.edit("Source", |doc, _| {
        let logo = doc.walk().into_iter().find(|(_, _, layer)| layer.name == "Logo").unwrap().2.id;
        let LayerContent::Smart(object) = &mut doc.layer_mut(logo).unwrap().content else { panic!("an object") };
        object.source = SmartSource::Embedded { file_name: "logo.xyz".into(), bytes: b"a drawing of another program".to_vec().into() };
        Ok(())
    })
    .unwrap();
    assert!(state(&s).unwrap_err().contains("\"Logo\""));
}
