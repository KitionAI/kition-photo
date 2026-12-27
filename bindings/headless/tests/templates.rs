//! The template conformance check (`kition_headless::template_ready`, `KitTemplates 1.0` section
//! 12) on Kition Photo: its sample templates, instantiated through `template.instantiate` as a
//! host calls it, give documents that follow the rules. A `.kphoto` embeds its KDM state, so a new
//! document holds a copy under a new id (TI1); its comments, and a PSD's notes, are left out unless
//! the caller keeps them (TI5); a plain `.kphoto` whose tiles are attachments comes back as a
//! package holding them (TI3); a `.kphoto` package carries its tiles inside itself, so it needs no
//! objects. The PSD, whose Kition identity block names its document, holds a KDM state's id
//! without attachments. The engine's own `forkFile` and `instantiateFormat`, the page's steps, are
//! checked on every sample (`check_with_page`).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use std::sync::Arc;

use kition_headless::template_ready::{self, Object, Page, Template, TemplateProbe};
use kition_headless::{EmbeddedKdmState, FileIdentity, Headless, KitInfo};
use kition_kit::KitDocument;
use kition_kit::kdm::Schema;
use kition_kit::kdm::asset::asset_hash_of;
use kition_kit::session::KitModel;
use kition_kit_server::{ErrorReason, RpcError};
use kition_photo_engine::kition_photo_bridge;
use kition_photo_kit::PhotoDocument;
use serde_json::{Value, json};

const MANIFEST: &str = include_str!("../../../kit.json");

/// Where a Photo file keeps its KDM state: what the headless executable gives its backend.
struct PhotoFiles;

fn unsupported(error: impl std::fmt::Display) -> RpcError {
    RpcError::kit_detail(ErrorReason::UnsupportedFormat, error.to_string())
}

impl EmbeddedKdmState for PhotoFiles {
    fn schema(&self) -> Arc<Schema> {
        kition_photo_engine::kdm_model::PhotoModel::schema()
    }

    fn kdm_state(&self, file: &[u8]) -> Result<Option<Vec<u8>>, RpcError> {
        kition_photo_bridge::embedded_kdm_state(file).map_err(unsupported)
    }

    fn replace(&self, file: &[u8], snapshot: &[u8]) -> Result<Vec<u8>, RpcError> {
        kition_photo_bridge::replace_kdm_state(file, snapshot).map_err(unsupported)
    }
}

/// The comments a Photo file holds: a `.kphoto`'s `Comment` objects, a PSD's notes.
struct Probe;

impl TemplateProbe for Probe {
    fn comments(&self, file: &[u8], _format: &str) -> Result<usize, String> {
        kition_photo_bridge::comment_count(file).map_err(|error| error.to_string())
    }
}

fn comment(doc: &mut PhotoDocument, body: &str) {
    doc.execute("comment.add", json!({ "anchor": { "point": { "x": 8, "y": 8 } }, "body": body, "author": "person:ann", "name": "Ann" })).unwrap();
}

fn filled(doc: &mut PhotoDocument) {
    doc.execute("layer.new.layer", json!({ "name": "Mark" })).unwrap();
    doc.execute("select.rect", json!({ "x": 4, "y": 4, "width": 24, "height": 24 })).unwrap();
    doc.execute("edit.fill", json!({ "color": { "rgb": "#d02020" } })).unwrap();
    doc.execute("edit.deselectAll", json!({})).unwrap();
}

/// A `.kphoto` package (its tiles inside) with one comment.
fn commented() -> Vec<u8> {
    let mut doc = PhotoDocument::create("commented.kphoto", 64, 64).unwrap();
    filled(&mut doc);
    comment(&mut doc, "Keep the red mark");
    doc.save_package().unwrap()
}

/// A plain `.kphoto` whose tiles are attachments (`kition-asset:<hash>`), with one comment, and
/// the tiles' objects.
fn with_attachments() -> (Vec<u8>, Vec<(String, Object)>) {
    let mut doc = PhotoDocument::create("tiles.kphoto", 64, 64).unwrap();
    filled(&mut doc);
    comment(&mut doc, "Keep the red mark");
    let bytes = doc.save(None).unwrap();
    let assets = doc.new_assets();
    let objects: Vec<_> = assets
        .as_array()
        .unwrap()
        .iter()
        .map(|asset| {
            let reference = asset["asset"].as_str().unwrap();
            let mime = asset["mime"].as_str().unwrap_or("application/octet-stream").to_owned();
            (asset_hash_of(reference).unwrap().to_owned(), Object { bytes: doc.asset_bytes(reference), mime })
        })
        .collect();
    assert!(!objects.is_empty(), "the control: the image names attachments: {assets}");
    (bytes, objects)
}

/// A PSD with one note.
fn psd() -> Vec<u8> {
    let mut doc = PhotoDocument::create("review.psd", 64, 64).unwrap();
    filled(&mut doc);
    comment(&mut doc, "Crop tighter");
    doc.save(Some("review.psd")).unwrap()
}

#[test]
fn photo_instantiates_templates_by_the_rules() {
    let manifest: Value = serde_json::from_str(MANIFEST).unwrap();
    assert!(manifest["headless"]["features"].as_array().unwrap().iter().any(|feature| feature == "template.instantiate"));
    let (tiles, objects) = with_attachments();
    let templates = [
        Template::new("commented.kphoto", commented()).comments(1),
        Template::new("tiles.kphoto", tiles).objects(objects).comments(1),
        Template::new("review.psd", psd()).comments(1),
    ];
    let kit = || {
        let info = KitInfo::from_manifest(MANIFEST, kition_photo_kit::SANDBOXED, kition_photo_kit::EDITOR_STATE).unwrap();
        Headless::<PhotoDocument>::with_kdm_state_port(info).with_file_identity(FileIdentity::Embedded(Arc::new(PhotoFiles)))
    };
    if let Err(failures) = template_ready::check_with_page(MANIFEST, &templates, &Probe, Page::of::<PhotoDocument>(), kit) {
        panic!("{}", failures.join("\n"));
    }
}

/// The engine's own fork (the page's `forkFile`) gives a `.kphoto` a new id and leaves a PSD
/// another program wrote unchanged; its format function leaves comments out by default.
#[test]
fn the_engine_forks_and_drops_comments_as_headless_does() {
    let file = commented();
    let forked = PhotoDocument::fork_file(&file, "photo").unwrap();
    let id = |bytes: &[u8]| kition_photo_format::read(bytes).unwrap().meta.doc_id;
    assert_ne!(id(&forked), id(&file));
    let params = kition_kit::template::InstantiateFormatParams::default();
    let made = PhotoDocument::instantiate_format(&forked, "photo", &params).unwrap();
    assert_eq!(made.format, "photo");
    assert_eq!(kition_photo_bridge::comment_count(&made.bytes).unwrap(), 0);
    assert_eq!(id(&made.bytes), id(&forked), "dropping comments keeps the forked id");
    let kept = kition_kit::template::InstantiateFormatParams { comments: kition_kit::template::TemplateComments::Keep, ..params.clone() };
    assert_eq!(PhotoDocument::instantiate_format(&forked, "photo", &kept).unwrap().bytes, forked);
    let review = psd();
    let dropped = PhotoDocument::instantiate_format(&review, "psd", &params).unwrap();
    assert_eq!(kition_photo_bridge::comment_count(&review).unwrap(), 1);
    assert_eq!(kition_photo_bridge::comment_count(&dropped.bytes).unwrap(), 0);
    assert!(PhotoDocument::open("review.psd", &dropped.bytes).is_ok());
}
