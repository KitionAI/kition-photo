//! Several edits that are one step: taken back whole when one of them fails, with nothing of them
//! left to redo, whether or not the image has a KDM state.

use std::sync::Arc;

use kition_photo_doc::{DocId, Document};
use kition_photo_ops::{History, LayerTarget};

use crate::{DocState, EngineError, Result, Session};

/// Where a step of several edits began ([`Session::begin_step`]).
pub struct StepStart {
    id: DocId,
    doc: Arc<Document>,
    history: History,
    layers: LayerTarget,
    coalesce: Option<String>,
    revision: u64,
    kdm_steps: u64,
    kdm_resets: u64,
}

impl Session {
    /// Where the active document is before a step of several edits, to go back to with
    /// [`Session::take_back`] when one fails. Call both as the origin the step runs as.
    pub fn begin_step(&mut self) -> Result<StepStart> {
        let origin = self.origin();
        let st = self.active_mut().ok_or(EngineError::NoDocument)?;
        // A change not written yet belongs to the step before this one.
        st.sync_kdm_loose(&origin)?;
        Ok(st.step_start())
    }

    /// Takes a failed step back: the image, its history and its layer targets are as they were at
    /// `start`, and the step is not one to redo.
    pub fn take_back(&mut self, start: StepStart) {
        if let Some(st) = self.active_mut().filter(|st| st.doc.id == start.id && st.revision != start.revision) {
            st.take_back(start);
        }
    }
}

impl DocState {
    pub(crate) fn step_start(&self) -> StepStart {
        StepStart {
            id: self.doc.id,
            doc: self.doc.clone(),
            history: self.history.clone(),
            layers: self.layer_target(),
            coalesce: self.coalesce.clone(),
            revision: self.revision,
            kdm_steps: self.kdm_steps,
            kdm_resets: self.kdm_resets,
        }
    }

    pub(crate) fn take_back(&mut self, start: StepStart) {
        let taken = u32::try_from(self.kdm_steps.saturating_sub(start.kdm_steps)).unwrap_or(u32::MAX);
        self.history = start.history;
        if self.kdm_resets != start.kdm_resets {
            // The KDM state that held the earlier steps is gone.
            self.history.mark_snapshot_steps();
        }
        self.doc = if taken > 0 {
            // The edits' writes are taken back on the KDM state, and are not steps to redo there.
            self.history.clear_redo();
            let doc = self.kdm_step(start.doc, taken, true);
            self.trim_kdm();
            doc
        } else {
            start.doc
        };
        self.coalesce = start.coalesce;
        crate::restore_target(self, start.layers);
        self.revision += 1;
        self.last_damage = None;
    }
}
