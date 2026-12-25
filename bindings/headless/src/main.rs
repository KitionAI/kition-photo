//! Kition Photo: the image editor as a Kition kit, headless, for Kition's agent and the
//! conformance suite (Kit Process Protocol over `kition-headless`, the same path every kit takes).
//!
//! Every document runs its commands through the automation engine's gate
//! ([`kition_photo_automation::workspace::authorize_engine_step`]): commands that reach the file
//! system on their own (an `.icc` path, a preferences section that names folders, plug-ins) are
//! refused, including nested `action.play` steps, and the ones it always refuses are not listed.
//! File parameters are typed (`kition_photo_kit::files`), so the commands that take them are not
//! offered to agents, and an agent's call (or anyone's but a person's) is refused them however it
//! arrives. The host owns every file (`kition-headless` says so through `kition_kit::host`): the
//! engine reads and writes no file by path, starts no program and scans no font folder, and reads a
//! linked object layer's source only through the host, never outside the workspace.
//!
//! No host gives this process fonts: its build compiles in the editor's Chinese and Korean fonts
//! (`build.rs`), so an agent's pictures show such type.
//!
//! The identity a file carries (`file.identity`, `file.fork`): a `.kphoto` embeds its KDM state's
//! content (`content.json`), so a byte copy is the same document and a fork holds a copy under a
//! new id ([`PhotoFiles`]); a PSD or PSB embeds none. No host keeps this process's assets, so every
//! `.kphoto` it writes is a package, carrying the bytes of the tiles and data its content names
//! (`kdm_model::kphoto::package_every_file`): an agent's file opens whole anywhere.
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::unimplemented, clippy::todo, clippy::unreachable)]

use std::sync::Arc;

use kition_headless::{EmbeddedKdmState, FileIdentity, Headless, KitInfo};
use kition_kit_server::{ErrorReason, RpcError};
use kition_photo_engine::kdm_model::kition_kit::kdm::Schema;
use kition_photo_engine::kdm_model::kition_kit::session::KitModel;

// `FONTS`: the editor's Chinese and Korean fonts the build compiled in, in its order.
include!(concat!(env!("OUT_DIR"), "/fonts.rs"));

/// Where this kit's files keep the document's KDM state (Kit Process Protocol section 5.6): a
/// `.kphoto`'s `content.json`, and a package's assets
/// (`kition_photo_engine::kition_photo_bridge::embedded_kdm_state` and `replace_kdm_state`).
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

fn main() -> std::process::ExitCode {
    kition_photo_kit::gate_commands(kition_photo_automation::workspace::authorize_engine_step);
    // Agents read the image in the form they write it (`kition_photo_kit::agent`).
    kition_photo_kit::agent::serve_agents();
    kition_photo_engine::kdm_model::kphoto::package_every_file(true);
    for font in FONTS {
        kition_photo_kit::add_font(font);
    }
    let kit = match KitInfo::from_manifest(include_str!("../../../kit.json"), kition_photo_kit::SANDBOXED, kition_photo_kit::EDITOR_STATE) {
        Ok(kit) => kit,
        Err(error) => {
            eprintln!("kit: {error}");
            return std::process::ExitCode::from(2);
        }
    };
    let backend = Headless::<kition_photo_kit::PhotoDocument>::with_kdm_state_port(kit.clone())
        .with_comment_members()
        .with_file_identity(FileIdentity::Embedded(Arc::new(PhotoFiles)));
    kition_headless::serve_backend(&kit, backend)
}
