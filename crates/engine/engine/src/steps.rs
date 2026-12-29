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
    other_history: History,
    layers: LayerTarget,
    coalesce: Option<String>,
    revision: u64,
    dirty: bool,
    kdm_steps: u64,
    kdm_resets: u64,
}

impl Session {
    /// Where the active document is before a step of several edits, which ends with
    /// [`Session::end_step`], or with [`Session::take_back`] when one of them fails. Call all of
    /// them as the origin the step runs as. The edits are written to the KDM state at the end: a
    /// step that fails has dropped no step to redo there, nor the oldest ones.
    pub fn begin_step(&mut self) -> Result<StepStart> {
        let origin = self.origin();
        let nested = self.writes_later();
        let st = self.active_mut().ok_or(EngineError::NoDocument)?;
        if !nested {
            // A change not written yet belongs to the step before this one.
            st.sync_kdm_loose(&origin)?;
        }
        let start = st.step_start();
        self.step_hold += 1;
        Ok(start)
    }

    /// Ends a step whose edits all succeeded, and writes them to the KDM state. One it refuses is
    /// taken back as a failed one is.
    pub fn end_step(&mut self, start: StepStart) -> Result<()> {
        self.step_hold = self.step_hold.saturating_sub(1);
        if self.writes_later() {
            return Ok(());
        }
        let origin = self.origin();
        if let Some(st) = self.active_mut().filter(|st| st.doc.id == start.id)
            && let Err(refused) = st.sync_kdm_step(&origin)
        {
            st.take_back(start);
            return Err(refused);
        }
        if self.depth == 0 { self.sync_kdm_after_command() } else { Ok(()) }
    }

    /// Whether the running edits are part of a step that is written to the KDM state at its end.
    pub(crate) fn writes_later(&self) -> bool {
        self.kdm_hold > 0 || self.step_hold > 0
    }

    /// Takes a failed step back: the image, its history and its layer targets are as they were at
    /// `start`, and the step is not one to redo.
    pub fn take_back(&mut self, start: StepStart) {
        self.step_hold = self.step_hold.saturating_sub(1);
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
            other_history: self.other_history.clone(),
            layers: self.layer_target(),
            coalesce: self.coalesce.clone(),
            revision: self.revision,
            dirty: self.is_dirty(),
            kdm_steps: self.kdm_steps,
            kdm_resets: self.kdm_resets,
        }
    }

    pub(crate) fn take_back(&mut self, start: StepStart) {
        let taken = u32::try_from(self.kdm_steps.saturating_sub(start.kdm_steps)).unwrap_or(u32::MAX);
        self.history = start.history;
        self.other_history = start.other_history;
        if self.kdm_resets != start.kdm_resets {
            // The KDM state that held the earlier steps is gone.
            self.history.mark_snapshot_steps();
            self.other_history.mark_snapshot_steps();
        }
        self.doc = if taken > 0 {
            // A part that was written (the step held several history steps) is taken back on the
            // KDM state, and is no step to redo there.
            self.history.clear_redo();
            let doc = self.kdm_step(start.doc, taken, true);
            self.trim_kdm();
            doc
        } else {
            // Nothing was: only the undo group its first edit opened ends.
            if let Some(kdm) = self.kdm.as_mut() {
                kdm.end_undo_group();
            }
            start.doc
        };
        self.coalesce = start.coalesce;
        crate::restore_target(self, start.layers);
        self.revision += 1;
        if !start.dirty {
            self.saved_revision = self.revision;
        }
        self.last_damage = None;
    }
}
