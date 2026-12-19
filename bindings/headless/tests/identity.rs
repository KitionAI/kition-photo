//! `file.identity` and `file.fork` (Kit Process Protocol section 5.6, KitModel M7a)
//! through the real `kition-photo` process. A `.kphoto` embeds its KDM state's content
//! (`content.json`; a package carries the bytes it names under `assets/`), and the kit opens the
//! document from it, so a byte copy of a file is the same document. A host reads the identity a
//! file carries without opening it, and forks a file into a new document: a new docId, the same
//! layers, ids and pixels, the package's assets the fork's state names, and every other entry of
//! the file as it was. Neither file holds history (deleted content, bytes only an undo step kept):
//! a `.kphoto` holds its KDM state's content. A PSD or PSB embeds no KDM state: it carries no identity
//! and forks unchanged.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::time::Duration;

use kition_kit::KitDocument;
use kition_kit_host::{ClientError, HeadlessKit, LaunchOptions};
use kition_photo_kit::PhotoDocument;
use serde_json::{Value, json};

const LIMIT: Duration = Duration::from_secs(60);

/// Name of a layer deleted before the fork: in the source session's history, in neither file.
const SECRET: &str = "SECRET-DELETED-BEFORE-THE-FORK";

fn workspace(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("kition-photo-identity-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::canonicalize(dir).unwrap()
}

async fn launch(dir: &Path) -> HeadlessKit {
    let mut options = LaunchOptions::new(env!("CARGO_BIN_EXE_kition-photo"));
    options.workspace = Some(dir.to_path_buf());
    HeadlessKit::launch(options).await.unwrap()
}

fn filled(doc: &mut PhotoDocument, name: &str, color: &str, at: i32) {
    doc.execute("layer.new.layer", json!({ "name": name })).unwrap();
    doc.execute("select.rect", json!({ "x": at, "y": at, "width": 64, "height": 64 })).unwrap();
    doc.execute("edit.fill", json!({ "color": {"rgb": color} })).unwrap();
    doc.execute("edit.deselectAll", json!({})).unwrap();
}

/// Every entry of a file after `content.json`, by name.
fn entries(bytes: &[u8]) -> Vec<(String, Vec<u8>)> {
    kition_photo_format::read(bytes).unwrap().extra
}

/// Whether `name` is one of a package's assets (`assets/<sha256>`).
fn content_addressed(name: &str) -> bool {
    name.starts_with("assets/")
}

/// The assets a package holds.
fn kdm_state_blobs(bytes: &[u8]) -> BTreeSet<String> {
    entries(bytes).into_iter().filter(|(name, _)| content_addressed(name)).map(|(name, _)| name).collect()
}

/// A picture with a KDM state: two filled layers, then a third (named [`SECRET`]) filled and
/// deleted, saved as a `.kphoto` package (the kit's process has no store holding its bytes), with
/// an entry another program wrote.
fn picture() -> Vec<u8> {
    let mut doc = PhotoDocument::create("Plan.kphoto", 256, 256).unwrap();
    let began = doc.version().unwrap();
    filled(&mut doc, "Kept", "#d02020", 0);
    filled(&mut doc, "Also kept", "#2020d0", 96);
    filled(&mut doc, SECRET, "#20d020", 160);
    doc.execute("layer.delete", json!({})).unwrap();
    assert!(holds(&doc.export_changes(&began).unwrap(), SECRET), "the control: the session's changes hold the deleted layer");
    let saved = doc.save_package().unwrap();
    let mut parts = kition_photo_format::read(&saved).unwrap();
    assert_eq!(Some(parts.meta.doc_id.clone()), doc.doc_id(), "the file embeds the KDM state");
    parts.extra.push(("notes/kept.txt".into(), b"an entry another program wrote".to_vec()));
    kition_photo_format::write(&parts).unwrap()
}

/// Every object of the picture with its fields, by id: what must be equal in a fork.
async fn objects(kit: &HeadlessKit, path: &str) -> Value {
    let state = kit.open(path, false, LIMIT).await.unwrap();
    let document = state["documentId"].clone();
    let batch = |request: Value| {
        let mut request = request;
        request["documentId"] = document.clone();
        kit.request("model.batch", request, LIMIT)
    };
    let inventory = batch(json!({ "ops": [], "objects": true })).await.unwrap();
    let ids: Vec<Value> = inventory["objects"].as_array().unwrap().iter().map(|object| object["id"].clone()).collect();
    assert!(ids.len() >= 3, "the image and two layers: {inventory}");
    let load: Vec<Value> = ids.iter().map(|id| json!({ "target": id })).collect();
    let loaded = batch(json!({ "ops": [], "load": load })).await.unwrap();
    kit.request("file.close", json!({ "documentId": document }), LIMIT).await.unwrap();
    json!({ "objects": inventory["objects"], "loaded": loaded["loaded"] })
}

fn holds(bytes: &[u8], needle: &str) -> bool {
    bytes.windows(needle.len()).any(|window| window == needle.as_bytes())
}

/// What the kit said about a refusal (`error.data.detail`).
fn detail(error: &ClientError) -> String {
    error.data().and_then(|data| data["detail"].as_str()).unwrap_or_default().to_owned()
}

#[tokio::test]
async fn a_kphoto_tells_its_identity_and_forks_into_a_new_document_without_history() {
    let dir = workspace("embedded");
    std::fs::write(dir.join("Plan.kphoto"), picture()).unwrap();
    let kit = launch(&dir).await;
    assert!(kit.serves("file.identity"), "{}", kit.capabilities());

    // The identity the file carries, read without opening it, and the same for a byte copy.
    let source_id = kit.identity("Plan.kphoto", LIMIT).await.unwrap().doc_id.expect("a .kphoto with a KDM state has an identity");
    std::fs::copy(dir.join("Plan.kphoto"), dir.join("Copy.kphoto")).unwrap();
    assert_eq!(kit.identity("Copy.kphoto", LIMIT).await.unwrap().doc_id.as_deref(), Some(source_id.as_str()), "a byte copy is the same document");

    // A fork is a new document with the same objects, ids and values.
    let fork = kit.fork("Plan.kphoto", "Fork.kphoto", LIMIT).await.unwrap();
    let fork_id = fork.doc_id.clone().expect("the fork's identity");
    assert_ne!(fork_id, source_id);
    assert_eq!(fork.name, "Fork.kphoto");
    assert!(!fork.version.is_empty());
    assert_eq!(kit.identity("Fork.kphoto", LIMIT).await.unwrap().doc_id.as_deref(), Some(fork_id.as_str()), "the forked file carries the new id");
    assert_eq!(kit.identity("Plan.kphoto", LIMIT).await.unwrap().doc_id.as_deref(), Some(source_id.as_str()), "the source is unchanged");
    assert_eq!(objects(&kit, "Fork.kphoto").await, objects(&kit, "Plan.kphoto").await, "the same objects, ids and values");

    // The fork's KDM state travels as a whole (an agent's draft of it: `model.export`, then
    // `model.open`), though it starts at the fork and has no earlier changes.
    let state = kit.open("Fork.kphoto", true, LIMIT).await.unwrap();
    let exported = kit.request("model.export", json!({ "documentId": state["documentId"] }), LIMIT).await.unwrap();
    let mut open = json!({ "name": "Fork.kphoto", "snapshot": exported["changes"] });
    if let Some(blobs) = exported.get("blobs") {
        open["blobs"] = blobs.clone();
    }
    let draft = kit.request("model.open", open, LIMIT).await.unwrap();
    assert_ne!(draft["documentId"], state["documentId"], "{draft}");
    kit.request("file.close", json!({ "documentId": state["documentId"] }), LIMIT).await.unwrap();

    // The fork's file: the assets the fork's state names and no others; every other entry (the
    // unknown entry) as it was.
    let (source_bytes, fork_bytes) = (std::fs::read(dir.join("Plan.kphoto")).unwrap(), std::fs::read(dir.join("Fork.kphoto")).unwrap());
    let (source_blobs, fork_blobs) = (kdm_state_blobs(&source_bytes), kdm_state_blobs(&fork_bytes));
    assert!(
        !fork_blobs.is_empty() && fork_blobs.is_subset(&source_blobs),
        "the fork's blobs are the source's state's: {source_blobs:?} {fork_blobs:?}"
    );
    let others = |bytes: &[u8]| -> Vec<(String, Vec<u8>)> {
        entries(bytes).into_iter().filter(|(name, _)| name != "content.json" && !content_addressed(name)).collect()
    };
    assert_eq!(others(&fork_bytes), others(&source_bytes), "everything but the KDM state is kept");

    // The fork edits, saves and opens again as any picture, under its own id.
    let mut opened = PhotoDocument::open("Fork.kphoto", &fork_bytes).unwrap();
    filled(&mut opened, "New", "#808080", 32);
    std::fs::write(dir.join("Edited.kphoto"), opened.save(Some("Edited.kphoto")).unwrap()).unwrap();
    assert_eq!(kit.identity("Edited.kphoto", LIMIT).await.unwrap().doc_id.as_deref(), Some(fork_id.as_str()), "an edit of the fork is the fork");

    // No history: the deleted layer's name is in neither file (a `.kphoto` holds content only).
    assert!(!holds(&source_bytes, SECRET), "the source holds its content, not its history");
    assert!(!holds(&fork_bytes, SECRET), "deleted content does not travel");

    // A fork of a fork is a third document with the same content.
    let again = kit.fork("Fork.kphoto", "Again.kphoto", LIMIT).await.unwrap().doc_id.expect("the second fork's identity");
    assert!(again != source_id && again != fork_id, "{again}");
    assert_eq!(objects(&kit, "Again.kphoto").await, objects(&kit, "Plan.kphoto").await);

    // A fork never replaces a file.
    let taken = kit.fork("Plan.kphoto", "Fork.kphoto", LIMIT).await.unwrap_err();
    assert_eq!(taken.reason(), Some("file_conflict"), "{taken}");
    assert_eq!(std::fs::read(dir.join("Fork.kphoto")).unwrap(), fork_bytes, "the first fork is kept");
    kit.shutdown(Duration::from_secs(5)).await;
    let _ = std::fs::remove_dir_all(dir);
}

#[tokio::test]
async fn files_without_a_kdm_state_have_no_identity_and_bytes_of_no_picture_are_refused() {
    let dir = workspace("plain");
    let mut doc = PhotoDocument::create("Plain.psd", 128, 128).unwrap();
    doc.version().unwrap();
    filled(&mut doc, "Ink", "#d02020", 0);
    // A PSD another program wrote: no identity block.
    let mut picture = kition_photo_io::import("Plain.psd", &doc.save(Some("Plain.psd")).unwrap()).unwrap().document;
    picture.metadata.psd_global_blocks.retain(|(_, key, _)| *key != *b"kDId");
    let psd = kition_photo_io::export(&picture, "Plain.psd", &kition_photo_io::ExportOptions::default()).unwrap().bytes;
    assert!(!holds(&psd, "kDId"), "no identity block");
    // A `.kphoto` written from the picture without a session's KDM state (an export): every saved
    // `.kphoto` has a KDM state, a fresh one here, so it names a document.
    let options = kition_photo_io::ExportOptions { native: Some(kition_photo_engine::kition_photo_bridge::NATIVE), ..Default::default() };
    let bundle = kition_photo_io::export(&picture, "Plain.kphoto", &options).unwrap().bytes;
    let named = kition_photo_format::read(&bundle).unwrap().meta.doc_id;
    std::fs::write(dir.join("Plain.psd"), &psd).unwrap();
    std::fs::write(dir.join("Plain.kphoto"), &bundle).unwrap();
    // An empty file (one made for the kit before it saved a picture there).
    std::fs::write(dir.join("New.psd"), b"").unwrap();
    let kit = launch(&dir).await;

    assert_eq!(kit.identity("Plain.kphoto", LIMIT).await.unwrap().doc_id.as_deref(), Some(named.as_str()), "a .kphoto always holds a KDM state");
    for (name, bytes) in [("Plain.psd", psd.as_slice()), ("New.psd", b"".as_slice())] {
        assert_eq!(kit.identity(name, LIMIT).await.unwrap().doc_id, None, "{name} holds no KDM state");
        let target = format!("Copy of {name}");
        let fork = kit.fork(name, &target, LIMIT).await.unwrap();
        assert_eq!(fork.doc_id, None, "{name}");
        assert_eq!(std::fs::read(dir.join(&target)).unwrap(), bytes, "{name}: a file without a KDM state forks unchanged");
    }

    // Bytes that are no picture of this kit are refused, never answered with no identity.
    std::fs::write(dir.join("Text.kphoto"), b"words a person wrote elsewhere").unwrap();
    for refused in [kit.identity("Text.kphoto", LIMIT).await.unwrap_err(), kit.fork("Text.kphoto", "TextCopy.kphoto", LIMIT).await.unwrap_err()] {
        assert_eq!(refused.reason(), Some("unsupported_format"), "{refused}: {}", detail(&refused));
    }
    assert!(!dir.join("TextCopy.kphoto").exists());
    kit.shutdown(Duration::from_secs(5)).await;
    let _ = std::fs::remove_dir_all(dir);
}

/// A PSD Kition saved names its document in its identity block (H5) though it embeds no KDM state:
/// it and a byte copy are that document; its fork is a PSD naming a new id, with the same layers
/// and pixels and every other block as it was, that opens as the fork's document.
#[tokio::test]
async fn a_psd_naming_its_document_is_that_document_and_forks_under_a_new_id() {
    let dir = workspace("psd");
    let mut doc = PhotoDocument::create("Plan.psd", 128, 128).unwrap();
    let id = doc.doc_id().expect("a new picture names its document");
    filled(&mut doc, "Ink", "#d02020", 0);
    let psd = doc.save(Some("Plan.psd")).unwrap();
    std::fs::write(dir.join("Plan.psd"), &psd).unwrap();
    std::fs::copy(dir.join("Plan.psd"), dir.join("Copy.psd")).unwrap();
    let kit = launch(&dir).await;
    for name in ["Plan.psd", "Copy.psd"] {
        assert_eq!(kit.identity(name, LIMIT).await.unwrap().doc_id.as_deref(), Some(id.as_str()), "{name}");
    }

    let fork = kit.fork("Plan.psd", "Fork.psd", LIMIT).await.unwrap();
    let fork_id = fork.doc_id.clone().expect("the fork's identity");
    assert_ne!(fork_id, id);
    assert_eq!(kit.identity("Fork.psd", LIMIT).await.unwrap().doc_id.as_deref(), Some(fork_id.as_str()), "the forked file names the new id");
    assert_eq!(std::fs::read(dir.join("Plan.psd")).unwrap(), psd, "the source is unchanged");
    let forked = std::fs::read(dir.join("Fork.psd")).unwrap();
    assert!(forked.starts_with(b"8BPS"), "a fork of a PSD is a PSD");
    assert_eq!(forked.len(), psd.len(), "only the identity block's id changed");
    let differing: Vec<usize> = psd.iter().zip(&forked).enumerate().filter(|(_, (a, b))| a != b).map(|(at, _)| at).collect();
    let block = psd.windows(4).position(|window| window == b"kDId").expect("the identity block");
    assert!(differing.iter().all(|&at| at > block && at < block + 64), "every other byte as it was: {differing:?}");
    let opened = PhotoDocument::open("Fork.psd", &forked).unwrap();
    assert_eq!(opened.doc_id().as_deref(), Some(fork_id.as_str()), "opened, it is the fork's document");
    let opened_source = PhotoDocument::open("Plan.psd", &psd).unwrap();
    assert_eq!(opened.save(Some("Fork.psd")).unwrap().len(), opened_source.save(Some("Plan.psd")).unwrap().len(), "the same picture");
    kit.shutdown(Duration::from_secs(5)).await;
    let _ = std::fs::remove_dir_all(dir);
}
