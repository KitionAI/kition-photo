//! The seven comment commands as an agent runs them, in every kit alike (KitCommon CM-C2a), through
//! kition-sdk's shared contract (`kition_headless::comments_ready`) against the backend `kition-photo`
//! serves: a thread on a layer, moved to a part of the image, and `orphaned` once the layer is gone, in a
//! `.kphoto` and in a PSD, whose notes keep less than the threads (case `photo.review.comments/agent`).
#![allow(clippy::unwrap_used, clippy::panic)]

use std::path::Path;
use std::sync::Arc;

use kition_headless::comments_ready::{self, CommentPlace, CommentPlaces, Comments, Orphan, RunAsAgent, Selection};
use kition_headless::{EmbeddedKdmState, FileIdentity, Headless, KitInfo};
use kition_kit::KitDocument;
use kition_kit::comments::CommentMembers;
use kition_kit_server::{ErrorReason, RpcError};
use kition_photo_engine::kdm_model::kition_kit::kdm::Schema;
use kition_photo_engine::kdm_model::kition_kit::session::KitModel;
use kition_photo_kit::PhotoDocument;
use serde_json::{Value, json};

const MANIFEST: &str = include_str!("../../../kit.json");

/// Where a `.kphoto` keeps the document's content, as `kition-photo`'s `main.rs` serves it.
struct PhotoFiles;

fn unsupported(error: impl std::fmt::Display) -> RpcError {
    RpcError::kit_detail(ErrorReason::UnsupportedFormat, error.to_string())
}

impl EmbeddedKdmState for PhotoFiles {
    fn schema(&self) -> Arc<Schema> {
        kition_photo_engine::kdm_model::PhotoModel::schema()
    }

    fn kdm_state(&self, file: &[u8]) -> Result<Option<Vec<u8>>, RpcError> {
        kition_photo_engine::kition_photo_bridge::embedded_kdm_state(file).map_err(unsupported)
    }

    fn replace(&self, file: &[u8], snapshot: &[u8]) -> Result<Vec<u8>, RpcError> {
        kition_photo_engine::kition_photo_bridge::replace_kdm_state(file, snapshot).map_err(unsupported)
    }
}

fn kit() -> Headless<PhotoDocument> {
    let info = KitInfo::from_manifest(MANIFEST, kition_photo_kit::SANDBOXED, kition_photo_kit::EDITOR_STATE).unwrap();
    Headless::<PhotoDocument>::with_kdm_state_port(info).with_comment_members().with_file_identity(FileIdentity::Embedded(Arc::new(PhotoFiles)))
}

/// A layer made for it, over the image's Background, and a part of the image.
fn places(run: &mut RunAsAgent<'_>) -> Result<CommentPlaces, String> {
    let frame = json!({ "x": 10, "y": 10, "width": 40, "height": 30 });
    let made = run(
        "layer.add",
        json!({ "kind": "shape", "shape": "rectangle", "frame": frame, "fill": { "color": { "rgb": "#aa3388" } }, "name": "Card" }),
    )?;
    let layer = made["id"].clone();
    if !layer.is_string() {
        return Err(format!("layer.add answers no id: {made}"));
    }
    Ok(CommentPlaces {
        anchor: CommentPlace::new(json!({ "ids": [layer], "point": { "x": 50.0, "y": 10.0 }, "label": "Card" })),
        elsewhere: CommentPlace::new(
            json!({ "ids": ["image"], "point": { "x": 24.0, "y": 8.0 }, "area": { "x": 4.0, "y": 8.0, "width": 20.0, "height": 12.0 }, "label": "A corner" }),
        ),
        orphan: Orphan::After(vec![("edit.delete".to_owned(), json!({ "ids": [layer] }))]),
    })
}

/// Selects what an anchor is on as the person does: the layer, or the part of the image.
fn select(doc: &mut PhotoDocument, anchor: &Value) -> Result<(), String> {
    if anchor["area"].is_object() {
        doc.execute("select.rect", anchor["area"].clone())?;
        return Ok(());
    }
    let id = anchor["ids"][0].as_str().and_then(|id| id.strip_prefix("layer:")).and_then(|id| id.parse::<u64>().ok());
    let layer = id.ok_or_else(|| format!("no layer in {anchor}"))?;
    // Refused where no part is selected.
    doc.execute("edit.deselectAll", json!({})).ok();
    doc.execute("layer.select", json!({ "layer": layer }))?;
    Ok(())
}

#[test]
fn an_agents_comments_are_as_in_every_kit() {
    kition_photo_kit::gate_commands(kition_photo_automation::workspace::authorize_engine_step);
    kition_photo_kit::agent::serve_agents();
    kition_photo_engine::kdm_model::kphoto::package_every_file(true);
    let repo = Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."));
    for file in ["basic.kphoto", "basic.psd"] {
        let comments = Comments {
            file,
            places,
            select: Selection::By(select),
            role: |doc: &mut PhotoDocument, role| doc.set_comment_role(role),
            // A comment is one undo step of whoever wrote it.
            undoes: true,
        };
        if let Err(failures) = comments_ready::check(MANIFEST, repo, kit, comments) {
            panic!("{file}: {failures:#?}");
        }
    }
}
