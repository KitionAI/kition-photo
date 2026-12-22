//! The KHP Agent-ready phases (KHP `spec/conformance.md`) through kition-sdk's shared check
//! (`kition_headless::agent_ready`), against the backend `kition-photo` serves over the Kit
//! Protocol, on the fixtures in `conformance/`.
//!
//! kit.json still claims `basic`: `file.render` answers `scale` as a pair, one number per axis,
//! where the host's preview has one number, so `khp check` finds `photo_inspect`'s preview not of
//! its output schema. Everything else of the tier is kept here, so the manifest is read as if it
//! claimed the tier.
#![allow(clippy::unwrap_used)]

use std::path::Path;
use std::sync::Arc;

use kition_headless::{EmbeddedKdmState, FileIdentity, Headless, KitInfo};
use kition_kit_server::{ErrorReason, RpcError};
use kition_photo_engine::kdm_model::kition_kit::kdm::Schema;
use kition_photo_engine::kdm_model::kition_kit::session::KitModel;
use kition_photo_kit::PhotoDocument;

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

#[test]
fn passes_the_shared_agent_ready_check() {
    kition_photo_kit::gate_commands(kition_photo_automation::workspace::authorize_engine_step);
    kition_photo_kit::agent::serve_agents();
    kition_photo_engine::kdm_model::kphoto::package_every_file(true);
    let mut claimed: serde_json::Value = serde_json::from_str(MANIFEST).unwrap();
    claimed["level"] = "agent-ready".into();
    let repo = Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../.."));
    let failures = kition_headless::agent_ready::check(&claimed.to_string(), repo, kit).err().unwrap_or_default();
    assert!(failures.is_empty(), "{failures:#?}");
}
