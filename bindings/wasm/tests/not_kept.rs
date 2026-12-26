//! A save never writes less than the file it replaces held without the person knowing. What the
//! reader could not take of a file makes the image one that is not saved over it; what the person
//! makes that a PSD has no place for is saved without it and told by `check` and the editor's state;
//! and pixels that have not arrived are never written as blanks.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing, clippy::panic)]

use kition_kit::KitDocument;
use kition_photo_kit::PhotoDocument;
use serde_json::{Value, json};

/// A 1-bit Bitmap PSD of 16 x 2 px: black on the left, white on the right.
fn bitmap() -> Vec<u8> {
    let mut file = Vec::new();
    file.extend_from_slice(b"8BPS");
    file.extend_from_slice(&1u16.to_be_bytes());
    file.extend_from_slice(&[0; 6]);
    file.extend_from_slice(&1u16.to_be_bytes()); // channels
    file.extend_from_slice(&2u32.to_be_bytes()); // height
    file.extend_from_slice(&16u32.to_be_bytes()); // width
    file.extend_from_slice(&1u16.to_be_bytes()); // bits a channel
    file.extend_from_slice(&0u16.to_be_bytes()); // Bitmap
    file.extend_from_slice(&[0; 12]); // no colour data, resources or layers
    file.extend_from_slice(&0u16.to_be_bytes()); // the picture, raw
    file.extend_from_slice(&[0xff, 0x00, 0xff, 0x00]);
    file
}

/// What `check` tells of `code`.
fn told(doc: &PhotoDocument, code: &str) -> Vec<Value> {
    doc.check().into_iter().map(|found| serde_json::to_value(found).unwrap()).filter(|found| found["code"] == code).collect()
}

fn state(doc: &PhotoDocument, key: &str) -> Value {
    doc.inspect().unwrap()[key].clone()
}

#[test]
fn a_file_photo_reads_as_another_mode_is_not_saved_over() {
    let bytes = bitmap();
    let mut doc = PhotoDocument::open("scan.psd", &bytes).unwrap();
    assert_eq!(state(&doc, "unread")[0]["kind"], "colorMode");
    doc.execute("layer.new.layer", json!({"name": "Notes"})).unwrap();
    for name in [None, Some("scan.psd")] {
        let refused = doc.save(name).unwrap_err();
        assert!(refused.contains("scan.psd is not saved over") && refused.contains("Bitmap") && refused.contains(".kphoto"), "{refused}");
    }
    // The disk may hold these as one file with the one that was opened.
    for spelled in ["Scan.PSD", "SCAN.psd"] {
        for refused in [doc.save(Some(spelled)), doc.bytes_as(spelled)] {
            let refused = refused.map(drop).expect_err(spelled);
            assert!(refused.contains("is not saved over"), "{refused}");
        }
    }
    assert!(doc.dirty(), "the edit is still to be saved");
    let found = told(&doc, "photo.not-kept");
    assert!(found.len() == 1 && found[0]["message"].as_str().unwrap().contains("Bitmap"), "{found:?}");
    // Another file is written: the person's own stays as it is.
    let copy = PhotoDocument::open("scan copy.psd", &doc.save(Some("scan copy.psd")).unwrap()).unwrap();
    assert_eq!((state(&copy, "unread"), copy.inspect().unwrap()["layers"].as_array().unwrap().len()), (Value::Null, 2));
    copy.save(None).unwrap();
    let native = PhotoDocument::open("scan.kphoto", &doc.save(Some("scan.kphoto")).unwrap()).unwrap();
    assert!(told(&native, "photo.not-kept").is_empty());
}

/// Opened on the state the host stored for it, the file is the same one: still not saved over.
#[test]
fn the_same_file_on_its_stored_state_is_not_saved_over_either() {
    let bytes = bitmap();
    let mut first = PhotoDocument::open("scan.psd", &bytes).unwrap();
    first.execute("layer.new.layer", json!({"name": "Notes"})).unwrap();
    let (stored, blobs) = (first.snapshot().unwrap(), first.blobs().unwrap());
    for unchanged in [true, false] {
        let opened = PhotoDocument::open_with_kdm_state_keeping("scan.psd", &bytes, &stored, &blobs, unchanged).unwrap();
        assert!(opened.save(None).unwrap_err().contains("Bitmap"), "file unchanged: {unchanged}");
    }
}

#[test]
fn what_a_psd_has_no_place_for_is_told_and_the_rest_is_saved() {
    let mut doc = PhotoDocument::create("clip.psd", 64, 40).unwrap();
    assert!(told(&doc, "photo.not-kept").is_empty() && state(&doc, "notKept").is_null(), "nothing to tell of a new image");
    doc.execute("timeline.add", json!({"duration": 2, "fps": 24})).unwrap();
    let found = told(&doc, "photo.not-kept");
    assert!(found.len() == 1 && found[0]["message"].as_str().unwrap().contains("timeline"), "{found:?}");
    assert_eq!(state(&doc, "notKept")[0]["kind"], "timeline");
    let saved = doc.save(None).unwrap();
    assert!(state(&PhotoDocument::open("clip.psd", &saved).unwrap(), "notKept").is_null(), "the control: the file has no timeline");
    // A Kition Image keeps it, and says nothing.
    let native = PhotoDocument::open("clip.kphoto", &doc.save(Some("clip.kphoto")).unwrap()).unwrap();
    assert!(told(&native, "photo.not-kept").is_empty() && !native.inspect().unwrap()["timeline"].is_null());
}

/// What a copy leaves out goes by the copy's format: an open Kition Image keeps its timeline, and
/// says nothing of the PSD made of it.
#[test]
fn a_copy_tells_what_its_own_format_has_no_place_for() {
    let mut doc = PhotoDocument::create("clip.kphoto", 64, 40).unwrap();
    doc.execute("timeline.add", json!({"duration": 2, "fps": 24})).unwrap();
    assert!(state(&doc, "notKept").is_null(), "the control: its own file keeps all of it");
    for name in ["clip.psd", "Clip.PSB"] {
        assert_eq!(doc.not_kept_in(name).unwrap()[0]["kind"], "timeline", "{name}");
    }
    assert_eq!(doc.not_kept_in("clip copy.kphoto").unwrap(), Value::Null);
}

/// The image the editor opens to show itself has nothing to tell.
#[test]
fn the_sample_image_is_read_whole_and_kept_whole() {
    let doc = PhotoDocument::open("Sample.psd", include_bytes!("../../../web/public/sample/Sample.psd")).unwrap();
    assert!(state(&doc, "unread").is_null() && state(&doc, "notKept").is_null(), "{:?}", told(&doc, "photo.not-kept"));
    doc.save(None).unwrap();
    doc.save(Some("Sample.kphoto")).unwrap();
}

/// The image is here, its pixels are not (a host that has not brought them yet): no copy that
/// carries its own pixels is made of the blanks, for the editor and an agent alike.
#[test]
fn an_image_whose_pixels_have_not_arrived_is_not_exported() {
    let mut whole = PhotoDocument::create("poster.psd", 64, 40).unwrap();
    whole.execute("layer.new.layer", json!({"name": "Ink"})).unwrap();
    whole.execute("edit.fill", json!({"color": {"rgb": "#cc2200"}})).unwrap();
    let stored = whole.snapshot().unwrap();
    let mut doc = PhotoDocument::open_with_kdm_state_keeping("poster.psd", &[], &stored, &[], true).unwrap();
    let wanted = doc.wanted_assets();
    assert!(!wanted.is_empty(), "the control: its tiles are missing");
    let waits = |answer: Result<(), String>, what: &str| {
        let error = answer.expect_err(what);
        assert!(error.contains("have not loaded yet"), "{what}: {error}");
    };
    waits(doc.save(Some("copy.psb")).map(drop), "save as PSB");
    waits(doc.bytes_as("copy.png").map(drop), "save as PNG");
    waits(doc.export("png", &json!({})).map(drop), "the host's export");
    waits(doc.execute("file.export", json!({"format": "png"})).map(drop), "file.export");
    waits(doc.execute_as("file.export", json!({"format": "png"}), &kition_photo_engine::Origin::agent("a")).map(drop), "an agent's export");
    for reference in wanted {
        let bytes = whole.asset_bytes(&reference);
        doc.add_asset(&reference, &bytes).unwrap();
    }
    doc.save(None).unwrap();
    assert!(!doc.export("png", &json!({})).unwrap().is_empty());
}

/// Pixels nobody may have any more never keep the person's own file from being saved: it holds the
/// rest of the work, its stored state goes on naming them, and the save after they come has them.
#[test]
fn the_documents_own_file_is_saved_while_some_of_its_pixels_are_missing() {
    let mut whole = PhotoDocument::create("poster.psd", 64, 40).unwrap();
    whole.execute("layer.new.layer", json!({"name": "Ink"})).unwrap();
    let background = whole.new_assets();
    whole.execute("edit.fill", json!({"color": {"rgb": "#cc2200"}})).unwrap();
    let mut doc = PhotoDocument::open_with_kdm_state_keeping("poster.psd", &[], &whole.snapshot().unwrap(), &[], true).unwrap();
    for asset in background.as_array().unwrap() {
        let reference = asset["asset"].as_str().unwrap();
        doc.add_asset(reference, &whole.asset_bytes(reference)).unwrap();
    }
    let wanted = doc.wanted_assets();
    assert!(!wanted.is_empty(), "the control: the ink is missing");
    doc.execute("layer.new.layer", json!({"name": "Later work"})).unwrap();
    let lacking = doc.save(None).unwrap();
    let layers = |doc: &PhotoDocument| doc.inspect().unwrap()["layers"].as_array().unwrap().len();
    assert_eq!(layers(&PhotoDocument::open("poster.psd", &lacking).unwrap()), 3, "the work since is in the file");
    assert_eq!(doc.wanted_assets(), wanted, "and the image still asks for what is missing");
    // On its stored state the file as it was written is the document's own: no blank is taken in.
    let reopened = PhotoDocument::open_with_kdm_state("poster.psd", &lacking, &doc.snapshot().unwrap(), &[]).unwrap();
    assert_eq!((reopened.wanted_assets(), layers(&reopened)), (wanted.clone(), 3));
    for reference in wanted {
        doc.add_asset(&reference, &whole.asset_bytes(&reference)).unwrap();
    }
    assert_ne!(doc.save(None).unwrap(), lacking, "the save after they came has them");
}

/// A packaged Kition Image carries its pixels: its own file is saved whatever is missing; a copy of
/// it, which nothing would complete, is not made.
#[test]
fn a_package_that_lacks_pixels_is_saved_and_not_copied() {
    const FILE: &str = "poster.kphoto";
    let mut made = PhotoDocument::create(FILE, 64, 40).unwrap();
    made.execute("layer.new.layer", json!({"name": "Ink"})).unwrap();
    let (package, stored) = (made.save_package().unwrap(), made.snapshot().unwrap());
    let mut doc = PhotoDocument::open_with_kdm_state(FILE, &package, &stored, &[]).unwrap();
    let mut colleague = PhotoDocument::open_with_kdm_state(FILE, &package, &stored, &[]).unwrap();
    colleague.execute("edit.fill", json!({"color": {"rgb": "#cc2200"}})).unwrap();
    let version = doc.version().unwrap();
    doc.import_changes(&colleague.export_changes(&version).unwrap()).unwrap();
    let wanted = doc.wanted_assets();
    assert!(doc.carries_pixels() && !wanted.is_empty(), "the control: a package that lacks tiles");
    let saved = doc.save(None).unwrap();
    assert!(kition_photo_format::is_package(&kition_photo_format::read(&saved).unwrap().extra));
    let refused = doc.save(Some("copy.kphoto")).unwrap_err();
    assert!(refused.contains("have not loaded yet"), "{refused}");
    for reference in wanted {
        doc.add_asset(&reference, &colleague.asset_bytes(&reference)).unwrap();
    }
    let whole = PhotoDocument::open("copy.kphoto", &doc.save(Some("copy.kphoto")).unwrap()).unwrap();
    assert!(whole.wanted_assets().is_empty(), "with them here the copy carries them");
}
