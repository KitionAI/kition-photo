//! A `.kphoto` holds the image's content, not its history (kition-sdk data model 7.4; feature
//! `photo.file.content-only`): its KDM state entry (`content.json`) is the state alone, with no
//! version, origin or author, and none of the deleted or overwritten content; an unchanged image
//! saves to the same bytes, also once opened again; a file opened without a store is the same
//! document with the same object ids and edits; undo after a save takes back the last edit; and a
//! file opens on top of a stored KDM state.
//!
//! The needles below are written once each and share no run of four characters with anything else
//! in the image, so each literal is in the bytes that hold it: the test checks the session's
//! changes hold them (the control) before it checks the file does not.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing, clippy::panic)]

use kition_kit::KitDocument;
use kition_kit::kdm::{ActorId, KdmState, Version};
use kition_kit::session::KitModel;
use kition_photo_kit::PhotoDocument;
use serde_json::{Value, json};

const FILE: &str = "Poster.kphoto";
const TYPED_THEN_DELETED: &str = "Jx4Hb8Ty3Nc6";
const DELETED_LAYER: &str = "Qv7Zp9Wm2Rk5";
const OVERWRITTEN: &str = "Ug5Le1Fo0Dw4";
const NEEDLES: [&str; 3] = [TYPED_THEN_DELETED, DELETED_LAYER, OVERWRITTEN];

fn contains(bytes: &[u8], needle: &str) -> bool {
    let utf16: Vec<u8> = needle.encode_utf16().flat_map(u16::to_le_bytes).collect();
    bytes.windows(needle.len()).any(|window| window == needle.as_bytes()) || bytes.windows(utf16.len()).any(|window| window == utf16.as_slice())
}

/// The KDM state entry of a `.kphoto`.
fn content(file: &[u8]) -> Vec<u8> {
    kition_photo_format::read(file).unwrap().content
}

/// What a `.kphoto` holds, decompressed: its KDM state entry, `meta.json` and every other entry.
fn held(file: &[u8]) -> Vec<u8> {
    let parts = kition_photo_format::read(file).unwrap();
    let mut out = parts.content;
    out.extend(serde_json::to_vec(&parts.meta).unwrap());
    for (name, bytes) in parts.extra {
        out.extend(name.into_bytes());
        out.extend(bytes);
    }
    out
}

fn version(doc: &mut PhotoDocument) -> Version {
    Version::decode(&doc.version().unwrap()).unwrap()
}

/// The file as a host saves it.
fn host_save(doc: &PhotoDocument) -> Vec<u8> {
    doc.save(Some(FILE)).unwrap()
}

fn layer(answer: &Value) -> u64 {
    answer["layer"].as_u64().unwrap_or_else(|| panic!("no layer in {answer}"))
}

/// An image whose history holds typed-then-deleted text, a deleted layer and an overwritten layer
/// name; answers it, its type layer and the version its KDM state began at.
fn image_with_history() -> (PhotoDocument, u64, Vec<u8>) {
    let mut doc = PhotoDocument::create(FILE, 96, 64).unwrap();
    let began = doc.version().unwrap();
    let title = layer(&doc.execute("text.add", json!({ "x": 4, "y": 20, "text": "Kept", "fontSize": 12 })).unwrap());
    doc.execute("text.edit", json!({ "layer": title, "text": format!("Kept{TYPED_THEN_DELETED}") })).unwrap();
    doc.execute("text.edit", json!({ "layer": title, "text": "Kept" })).unwrap();
    let gone = layer(&doc.execute("layer.new.layer", json!({ "name": DELETED_LAYER })).unwrap());
    doc.execute("layer.delete", json!({ "layer": gone })).unwrap();
    let renamed = layer(&doc.execute("layer.new.layer", json!({ "name": OVERWRITTEN })).unwrap());
    doc.execute("layer.setProps", json!({ "layer": renamed, "name": "Paint" })).unwrap();
    (doc, title, began)
}

fn state(doc: &mut PhotoDocument) -> Value {
    let snapshot = doc.snapshot().unwrap();
    let mut state = KdmState::load(kition_photo_engine::kdm_model::PhotoModel::schema(), &snapshot, ActorId::random()).unwrap().state_json().unwrap();
    state.as_object_mut().unwrap().remove("version");
    state["objects"].clone()
}

fn names(doc: &PhotoDocument) -> Vec<String> {
    doc.inspect().unwrap()["layers"].as_array().unwrap().iter().map(|l| l["name"].as_str().unwrap().to_owned()).collect()
}

#[test]
fn the_file_holds_the_content_and_none_of_the_history() {
    let (mut doc, _, began) = image_with_history();
    let changes = doc.export_changes(&began).unwrap();
    for needle in NEEDLES {
        assert!(contains(&changes, needle), "the control: the session's changes hold {needle}");
    }
    let bytes = host_save(&doc);
    let inside = held(&bytes);
    for needle in NEEDLES {
        assert!(!contains(&inside, needle), "the file holds {needle}");
    }
    let entry: Value = serde_json::from_slice(&content(&bytes)).unwrap();
    let mut keys: Vec<&str> = entry.as_object().unwrap().keys().map(String::as_str).collect();
    keys.sort_unstable();
    assert_eq!(keys, ["docId", "kdm", "kit", "objects", "schemaVersion"], "the state alone: no version, no line of changes");
    assert!(!contains(&content(&bytes), "\"lineage\""), "the content names no line of changes");
    assert_eq!(entry["docId"], json!(doc.doc_id().unwrap()));
    let mut back = PhotoDocument::open(FILE, &bytes).unwrap();
    assert_eq!(state(&mut back), state(&mut doc), "the state is all there");
}

#[test]
fn an_unchanged_image_saves_to_the_same_bytes() {
    let (mut doc, _, _) = image_with_history();
    let first = host_save(&doc);
    let at = version(&mut doc);
    assert_eq!(host_save(&doc), first, "two saves with nothing between");
    assert_eq!(version(&mut doc), at, "a save writes no change");
    doc.mark_saved();
    assert_eq!(host_save(&doc), first, "and after the host stored the first");
    // Opened again, the file saves to its own bytes, and the layers keep their object ids.
    let opened = PhotoDocument::open(FILE, &first).unwrap();
    assert_eq!(content(&host_save(&opened)), content(&first), "the KDM state entry, from the file opened again");
    assert_eq!(host_save(&opened), first, "the whole file, from the file opened again");
    assert_eq!(opened.layer_object_ids(), doc.layer_object_ids(), "the same object ids");
}

#[test]
fn a_file_opened_without_a_store_is_the_same_document_and_edits() {
    let (mut doc, title, _) = image_with_history();
    let bytes = host_save(&doc);
    doc.mark_saved();
    let mut back = PhotoDocument::open(FILE, &bytes).unwrap();
    assert!(back.has_kdm_state());
    assert_eq!(back.doc_id(), doc.doc_id());
    assert_eq!(back.layer_object_ids(), doc.layer_object_ids(), "the same object ids");
    assert_eq!(state(&mut back), state(&mut doc), "the same state");
    back.execute("text.edit", json!({ "layer": title, "text": "Edited" })).unwrap();
    back.execute("layer.new.layer", json!({ "name": "New" })).unwrap();
    let saved = host_save(&back);
    let again = PhotoDocument::open(FILE, &saved).unwrap();
    assert_eq!(again.doc_id(), doc.doc_id());
    assert!(names(&again).contains(&"New".to_owned()), "{:?}", names(&again));
    assert_eq!(again.inspect().unwrap()["layers"].as_array().unwrap().iter().find(|l| l["id"] == title).unwrap()["text"]["text"], "Edited");
}

#[test]
fn undo_after_a_save_takes_back_the_last_edit() {
    let mut doc = PhotoDocument::create(FILE, 96, 64).unwrap();
    doc.execute("layer.new.layer", json!({ "name": "A" })).unwrap();
    let b = layer(&doc.execute("layer.new.layer", json!({ "name": "B" })).unwrap());
    host_save(&doc);
    doc.mark_saved();
    assert!(doc.inspect().unwrap()["canUndo"].as_bool().unwrap(), "a save is no undo step and clears none");
    doc.execute("edit.undo", json!({})).unwrap();
    assert!(!names(&doc).contains(&"B".to_owned()), "the undo took back the last layer: {:?}", names(&doc));
    assert!(doc.inspect().unwrap()["layers"].as_array().unwrap().iter().all(|l| l["id"] != b));
    doc.execute("edit.undo", json!({})).unwrap();
    assert!(!names(&doc).contains(&"A".to_owned()), "then the one before");
    doc.execute("edit.redo", json!({})).unwrap();
    assert!(names(&doc).contains(&"A".to_owned()));
}

#[test]
fn a_file_opens_on_the_stored_kdm_state_that_holds_its_version() {
    let (mut doc, _, _) = image_with_history();
    let bytes = host_save(&doc);
    doc.mark_saved();
    let stored = doc.snapshot().unwrap();
    let blobs = doc.blobs().unwrap();
    let mut opened = PhotoDocument::open_with_kdm_state(FILE, &bytes, &stored, &blobs).unwrap();
    assert_eq!(version(&mut opened), version(&mut doc), "the stored KDM state, as it was: the file holds its state");
    assert_eq!(host_save(&opened), bytes, "and saves the document it opened, to the same bytes");
    assert_eq!(version(&mut opened), version(&mut doc), "writing nothing");
}

#[test]
fn a_file_saved_elsewhere_opens_on_the_stored_kdm_state_by_its_state() {
    let (mut doc, title, _) = image_with_history();
    let stored = doc.snapshot().unwrap();
    let stored_at = version(&mut doc);
    let blobs = doc.blobs().unwrap();
    let bytes = host_save(&doc);
    doc.mark_saved();
    // Elsewhere, from the file alone: an edit, a new layer, a save.
    let mut elsewhere = PhotoDocument::open(FILE, &bytes).unwrap();
    elsewhere.execute("text.edit", json!({ "layer": title, "text": "Elsewhere" })).unwrap();
    elsewhere.execute("layer.new.layer", json!({ "name": "New" })).unwrap();
    let edited = host_save(&elsewhere);
    let mut opened = PhotoDocument::open_with_kdm_state(FILE, &edited, &stored, &blobs).unwrap();
    assert_eq!(opened.doc_id(), doc.doc_id());
    // The file's state, by object id: the whole canonical state, the deleted layer's tree node
    // included once (the stored KDM state keeps it and the state adds none of its own).
    assert_eq!(state(&mut opened), state(&mut elsewhere), "the file's state, by object id");
    assert_eq!(opened.layer_object_ids(), elsewhere.layer_object_ids(), "the same layers, by object id");
    assert_eq!(opened.inspect().unwrap()["layers"], elsewhere.inspect().unwrap()["layers"], "the file's state");
    let at = version(&mut opened);
    assert!(at.includes(&stored_at) && at != stored_at, "on top of the stored KDM state, its line of changes going on");
}

/// Pixels are stored once (case `photo.file.content-only/pixels-stored-once`): the file holds no
/// bytes, and its package (the copy that carries them) holds an image of N distinct tiles as N tile
/// assets, those the KDM state names; it holds no entry the KDM state does not name, and none twice.
#[test]
fn a_file_with_n_distinct_tiles_holds_n_pixel_entries_that_the_manifest_and_the_kdm_state_share() {
    use std::collections::BTreeSet;
    // 3 × 2 tiles of clouds, each tile its own pixels.
    let mut doc = PhotoDocument::create(FILE, 768, 512).unwrap();
    doc.execute("filter.render.clouds", json!({ "seed": 5 })).unwrap();
    let bytes = host_save(&doc);
    assert!(kition_photo_format::read(&bytes).unwrap().extra.is_empty(), "the file holds no bytes: the host keeps them");
    let tile_assets = |file: &[u8]| -> BTreeSet<String> {
        let parts = kition_photo_format::read(file).unwrap();
        for (name, _) in &parts.extra {
            assert!(name.starts_with("assets/"), "{name}");
        }
        kition_photo_format::packed_assets(&parts.extra)
            .into_iter()
            .filter(|(_, data)| data.starts_with(&[0x28, 0xb5, 0x2f, 0xfd]))
            .map(|(hash, _)| hash)
            .collect()
    };
    let package = doc.save_package().unwrap();
    let parts = kition_photo_format::read(&package).unwrap();
    assert_eq!(parts.content, content(&bytes), "the package holds the file's content");
    let tiles = tile_assets(&package);
    assert_eq!(tiles.len(), 6, "N distinct tiles, N tile assets");
    let stored: Vec<String> = parts.extra.iter().map(|(name, _)| name.clone()).collect();
    let unique: BTreeSet<&String> = stored.iter().collect();
    assert_eq!(unique.len(), stored.len(), "no asset is stored twice");
    let kdm_state = KdmState::load(kition_photo_engine::kdm_model::PhotoModel::schema(), &parts.content, ActorId::random()).unwrap();
    let by_kdm_state = kition_photo_engine::kdm_model::state_blobs(&kdm_state);
    let packed: BTreeSet<String> = kition_photo_format::packed_assets(&parts.extra).into_iter().map(|(hash, _)| hash).collect();
    assert_eq!(packed.len(), stored.len(), "every entry is an asset under its own hash");
    assert_eq!(packed, by_kdm_state, "the package holds what the KDM state names, and nothing else");

    // A copy of a layer adds no pixels: its tiles are the same assets.
    doc.execute("layer.duplicate", json!({})).unwrap();
    assert_eq!(tile_assets(&doc.save_package().unwrap()), tiles, "a duplicated layer shares its tiles");
}

/// A packaged `.kphoto` stays one when it opens on top of its stored KDM state, as when it opens
/// plainly: the next save carries every asset it names and the entries this build does not know, so
/// the file opens whole where no store has them.
#[test]
fn a_package_opened_with_its_stored_history_saves_as_a_package() {
    const NOTE: &str = "extensions/other.json";
    let mut made = PhotoDocument::create(FILE, 300, 280).unwrap();
    made.execute("layer.new.layer", json!({"name": "Ink"})).unwrap();
    made.execute("paint.stroke", json!({"points": [[10, 10], [290, 270]], "size": 12, "color": {"rgb": "#cc2200"}})).unwrap();
    let mut parts = kition_photo_format::read(&made.save_package().unwrap()).unwrap();
    parts.extra.push((NOTE.to_owned(), b"{}".to_vec()));
    parts.extra.sort();
    let file = kition_photo_format::write(&parts).unwrap();

    let snapshot = PhotoDocument::open(FILE, &file).unwrap().snapshot().unwrap();
    let mut doc = PhotoDocument::open_with_kdm_state(FILE, &file, &snapshot, &[]).unwrap();
    assert!(doc.has_kdm_state());
    let id = doc.inspect().unwrap()["layers"][0]["id"].as_u64().unwrap();
    doc.execute("layer.renameLayer", json!({"layer": id, "name": "Line"})).unwrap();
    let saved = host_save(&doc);
    let after = kition_photo_format::read(&saved).unwrap();
    assert!(kition_photo_format::is_package(&after.extra), "the saved file carries its assets");
    assert!(after.extra.iter().any(|(name, bytes)| name == NOTE && bytes == b"{}"), "and the entry it does not know");
    let assets = |extra: &[(String, Vec<u8>)]| kition_photo_format::packed_assets(extra).into_iter().map(|(hash, _)| hash).collect::<Vec<_>>();
    assert_eq!(assets(&after.extra), assets(&parts.extra));
    let alone = PhotoDocument::open(FILE, &saved).unwrap();
    assert!(alone.wanted_assets().is_empty(), "nothing is left for a store to bring");
}

/// What a written `.kphoto` needs of a host is read from the file: an edit made since names other
/// pixels, and the file still needs its own. A package needs none.
#[test]
fn a_written_file_names_the_assets_a_host_must_keep_for_it() {
    use std::collections::BTreeSet;
    let refs =
        |listed: &Value| -> BTreeSet<String> { listed.as_array().unwrap().iter().map(|asset| asset["asset"].as_str().unwrap().to_owned()).collect() };
    let mut doc = PhotoDocument::create(FILE, 300, 280).unwrap();
    doc.execute("edit.fill", json!({"color": {"rgb": "#cc2200"}})).unwrap();
    let file = host_save(&doc);
    let red = refs(&doc.assets_named(&file).unwrap());
    let state = KdmState::load(kition_photo_engine::kdm_model::PhotoModel::schema(), &content(&file), ActorId::random()).unwrap();
    let named: BTreeSet<String> = kition_photo_engine::kdm_model::state_blobs(&state).iter().map(|hash| format!("kition-asset:{hash}")).collect();
    assert_eq!(red, named, "what its content names");
    doc.execute("edit.fill", json!({"color": {"rgb": "#0044cc"}})).unwrap();
    let blue = refs(&doc.assets_named(&host_save(&doc)).unwrap());
    let listed = doc.assets_named(&file).unwrap();
    assert_eq!(refs(&listed), red, "the first file needs the first pixels");
    assert!(red != blue && !red.is_subset(&blue), "which the image no longer names: {red:?} {blue:?}");
    assert!(
        listed.as_array().unwrap().iter().all(|asset| asset["size"].as_u64().is_some_and(|size| size > 0)),
        "undo keeps them: they can still be put"
    );
    assert_eq!(doc.assets_named(&doc.save_package().unwrap()).unwrap(), json!([]), "a package carries its own");
}
