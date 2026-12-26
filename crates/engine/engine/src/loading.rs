//! An image whose pixels have not all arrived (a `.kphoto` just opened, a collaborator's new tiles):
//! what the engine lacks reads as empty. An edit that would store that emptiness over them is
//! refused by [`crate::Session::edit`] ([`kdm_model::PhotoSession::overwrites_missing`]); a command
//! that makes new pixels of all the image has, or writes them to a file, is refused here.

use kition_photo_doc::{Document, LayerId};
use serde_json::Value;

pub use kdm_model::PIXELS_LOADING;

use crate::commands::layer_param;
use crate::kdm_bridge::kdm_error;
use crate::{DocState, EngineError, Result, Session};

/// Commands that take whole layers or the whole image into new pixels, another document, the
/// clipboard or a file; one ending in a dot, or named by several commands' beginning, stands for all
/// of them.
const TAKES_ALL: &[&str] = &[
    "channel.duplicate",
    "channel.merge",
    "channel.split",
    "edit.autoAlignLayers",
    "edit.autoBlendLayers",
    "edit.copy",
    "edit.cut",
    "edit.defineBrushPreset",
    "edit.definePattern",
    "file.automate.",
    "file.export",
    "file.generate.",
    "file.package",
    "file.print",
    "file.saveCopy",
    "file.scripts.",
    "history.newDocument",
    "image.applyImage",
    "image.calculations",
    "image.canvasSize",
    "image.crop",
    "image.duplicate",
    "image.imageRotation.",
    "image.imageSize",
    "image.mode.",
    "image.reframe",
    "image.revealAll",
    "image.rotat",
    "image.splitLayers",
    "image.trap",
    "image.trim",
    "layer.copyToDocument",
    "layer.duplicate",
    "layer.flattenImage",
    "layer.layerMask.apply",
    "layer.layerMask.fromTransparency",
    "layer.merge",
    "layer.new.layerVia",
    "layer.objectLayers.convertTo",
    "layer.objectLayers.newObjectLayerViaCopy",
    "layer.objectLayers.rasterize",
    "layer.rasterize.",
    "layer.stamp",
    "select.float",
];

/// Commands that make new pixels of the ones their layer has: over blanks they would change nothing
/// and still answer that they did.
const TAKES_LAYER: &[&str] = &["filter.", "image.adjustments."];

/// The layer a command takes: the one it names, by its typed id in an agent's form (`"id":
/// "layer:3"`, as [`crate::agent_cmds`] reads it) or as `layer` in the editor's, else the active one.
fn taken(s: &Session, params: &Value) -> Result<LayerId> {
    params.get("id").and_then(crate::agent_cmds::parse).map_or_else(|| layer_param(s, params), Ok)
}

/// Refuses command `id` while the active document lacks pixels it would take.
pub(crate) fn refuse(s: &Session, id: &str, params: &Value) -> Result<()> {
    let Some(state) = s.active() else { return Ok(()) };
    if TAKES_ALL.iter().any(|taking| id.starts_with(taking)) {
        return state.has_all_pixels();
    }
    let lacks = match (&state.kdm, taken(s, params)) {
        (Some(kdm), Ok(layer)) if TAKES_LAYER.iter().any(|taking| id.starts_with(taking)) => kdm.layer_lacks_pixels(layer).map_err(kdm_error)?,
        _ => false,
    };
    if lacks { Err(EngineError::Other(PIXELS_LOADING.into())) } else { Ok(()) }
}

impl DocState {
    /// Refuses while pixels or other parts of the image have not arrived: a file or a copy made now
    /// would hold blanks in their place.
    pub fn has_all_pixels(&self) -> Result<()> {
        let lacks = self.kdm.as_ref().is_some_and(|kdm| !kdm.wanted_assets().is_empty());
        if lacks { Err(EngineError::Other(PIXELS_LOADING.into())) } else { Ok(()) }
    }

    /// Refuses `after` when writing it would take pixels whose bytes have not arrived.
    pub(crate) fn keeps_missing_pixels(&self, after: &Document) -> Result<()> {
        match &self.kdm {
            Some(kdm) if kdm.overwrites_missing(after).map_err(kdm_error)? => Err(EngineError::Other(PIXELS_LOADING.into())),
            _ => Ok(()),
        }
    }
}
