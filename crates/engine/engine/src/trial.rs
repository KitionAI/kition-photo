//! Trying commands out on a copy of the document, for a dialog's preview: the document, its
//! history, its KDM state and everything a command leaves in the session stay as they are, so
//! nothing has to be taken back, and nothing is encoded for a step nobody keeps.
//!
//! While a value moves, a try-out may cut corners ([`Trial`]): the document reduced to the size it
//! is shown at ([`Reducer`]), and only the part on the screen. Once the value rests it runs in
//! full, and the pixels it made are kept: the command that then runs for good on the same pixels
//! with the same settings takes them instead of computing them again ([`once`]).

use std::cell::RefCell;
use std::sync::Arc;

use kition_photo_compose::proxy::averaged;
use kition_photo_doc::{Document, Size};
use kition_photo_geom::{Affine, Rect};
use kition_photo_ops::History;
use kition_photo_raster::Surface;
use serde_json::Value;

use crate::image_cmds::{for_each_layer, for_each_surface, scale_effects};
use crate::layer_multi_cmds::surfaces_equal;
use crate::{DocState, EngineError, Result, Session};

/// How a try-out may cut corners.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Trial {
    /// The document handed in is this many times smaller than the one it stands for (1: the
    /// document itself): a command takes its lengths in pixels that much shorter.
    pub reduction: u32,
    /// Only these pixels of the document handed in are looked at (`None`: all of them).
    pub window: Option<Rect>,
}

impl Trial {
    /// Everything as the command run for good does it.
    pub const EXACT: Trial = Trial { reduction: 1, window: None };
}

/// Whether `command` changes no pixels itself: it sets what the compositor draws from (layer
/// styles, a new adjustment or fill layer), so it runs on the document as it is, and the reduced
/// picture is made of the document it leaves.
pub fn leaves_pixels(command: &str) -> bool {
    ["layer.layerStyle.", "layer.newAdjustmentLayer.", "layer.newFillLayer."].iter().any(|family| command.starts_with(family))
}

impl DocState {
    /// This document's state around `doc`, with an empty history and never a KDM state.
    fn around(&self, doc: Arc<Document>) -> Self {
        Self { synced: doc.clone(), doc, history: History::default(), other_history: History::default(), kdm_blocked: true, ..self.clone() }
    }
}

impl Session {
    /// The document `steps` (command and params) leave of `doc`, a copy of the active document or
    /// a reduction of it. A command that can't work on a reduction as `trial` asks is refused.
    pub fn try_out(&mut self, doc: &Arc<Document>, trial: Trial, steps: &[(String, Value)]) -> Result<Arc<Document>> {
        let index = self.active.ok_or(EngineError::NoDocument)?;
        let own = self.docs.get_mut(index).ok_or(EngineError::NoDocument)?;
        let copy = own.around(doc.clone());
        let own = std::mem::replace(own, copy);
        let journal = self.journal.len();
        let fade = self.edit_state.fade.clone();
        self.trial = Some(trial);
        let done = steps.iter().try_for_each(|(command, params)| {
            self.trial_reduced = false;
            self.execute(command, params.clone())?;
            if trial.reduction > 1 && !self.trial_reduced && !leaves_pixels(command) {
                return Err(not_reduced(command));
            }
            Ok(())
        });
        self.trial = None;
        self.journal.truncate(journal);
        self.edit_state.fade = fade;
        let tried = match self.docs.get_mut(index) {
            Some(copy) => std::mem::replace(copy, own),
            None => return Err(EngineError::NoDocument),
        };
        done.map(|()| tried.doc)
    }

    /// The try-out the running command is part of, for a command that heeds it: one that answers
    /// here takes its lengths `reduction` times shorter.
    pub(crate) fn heeded_trial(&mut self) -> Option<Trial> {
        self.trial_reduced = true;
        self.trial
    }
}

pub(crate) fn not_reduced(command: &str) -> EngineError {
    EngineError::Other(format!("`{command}` shows only at full size"))
}

/// What a command made of a surface in an exact try-out.
struct Tried {
    label: String,
    params: Value,
    selection: Option<Surface>,
    before: Surface,
    after: Surface,
}

thread_local! {
    static TRIED: RefCell<Option<Tried>> = const { RefCell::new(None) };
}

/// Forgets the pixels the last exact try-out made.
pub fn forget() {
    TRIED.with(|tried| tried.borrow_mut().take());
}

/// The settings among `params`: whose layer and which history step are not.
fn settings(params: &Value) -> Value {
    let mut params = params.clone();
    if let Value::Object(fields) = &mut params {
        fields.retain(|key, _| key != "layer" && key != "coalesce");
    }
    params
}

/// Runs `compute` on `surface`, once for a try-out and the run for good that follows it: an exact
/// `trial` keeps the pixels it made, and a run of the same command (`label`, `params`) on the same
/// pixels inside the same selection takes them.
pub(crate) fn once(
    trial: Option<Trial>,
    label: &str,
    params: &Value,
    selection: Option<&Surface>,
    surface: &mut Surface,
    compute: impl FnOnce(&mut Surface) -> Result<()>,
) -> Result<()> {
    if trial.is_some_and(|trial| trial != Trial::EXACT) {
        return compute(surface);
    }
    let same_selection = |a: Option<&Surface>, b: Option<&Surface>| match (a, b) {
        (None, None) => true,
        (Some(a), Some(b)) => surfaces_equal(a, b),
        _ => false,
    };
    let known = TRIED.with(|tried| {
        tried
            .borrow()
            .as_ref()
            .filter(|tried| tried.label == label && surfaces_equal(&tried.before, surface) && same_selection(tried.selection.as_ref(), selection))
            .filter(|tried| tried.params == settings(params))
            .map(|tried| tried.after.clone())
    });
    if let Some(after) = known {
        *surface = after;
        return Ok(());
    }
    let before = trial.is_some().then(|| surface.clone());
    compute(surface)?;
    if let Some(before) = before {
        let kept = Tried { label: label.to_owned(), params: settings(params), selection: selection.cloned(), before, after: surface.clone() };
        TRIED.with(|tried| *tried.borrow_mut() = Some(kept));
    }
    Ok(())
}

/// Reductions of documents by one factor, remembering each surface's: the next document (with one
/// slider moved) shares nearly all of them.
pub struct Reducer {
    k: u32,
    known: Vec<(Surface, Surface)>,
}

impl Reducer {
    pub fn new(k: u32) -> Self {
        Self { k: k.max(1), known: Vec::new() }
    }

    /// How many times smaller its documents are.
    pub fn reduction(&self) -> u32 {
        self.k
    }

    /// `area` of the document in the reduced one, whole pixels around it.
    pub fn area(&self, area: Rect) -> Rect {
        let k = self.k.min(1 << 20) as i32;
        let up = |v: i32| v.div_euclid(k) + i32::from(v.rem_euclid(k) != 0);
        Rect::new(area.x0.div_euclid(k), area.y0.div_euclid(k), up(area.x1), up(area.y1))
    }

    /// `doc` at 1/k of its size: every surface the mean of its pixels, layer styles, vector masks
    /// and the rest of its geometry as much smaller. The layers keep their ids.
    pub fn reduce(&mut self, doc: &Document) -> Document {
        let mut out = doc.clone();
        if self.k == 1 {
            return out;
        }
        let canvas = doc.bounds();
        let mut used = Vec::new();
        let mut reduced = |surface: &mut Surface| {
            let small = match used.iter().chain(&self.known).find(|(full, _)| surfaces_equal(full, surface)) {
                Some((_, small)) => small.clone(),
                None => averaged(surface, self.k, canvas),
            };
            used.push((std::mem::replace(surface, small.clone()), small));
        };
        for_each_surface(&mut out.layers, true, &mut |surface, _| reduced(surface));
        for channel in out.channels.iter_mut().chain(out.quick_mask.as_mut()) {
            reduced(&mut channel.surface);
        }
        out.selection.iter_mut().for_each(&mut reduced);
        // What the last document had stays for the next one: an effect turned off and on again.
        let before = std::mem::replace(&mut self.known, used);
        let now = self.known.len();
        self.known.extend(before.into_iter().take(now));
        let by = 1.0 / f64::from(self.k);
        #[allow(clippy::cast_possible_truncation)]
        for_each_layer(&mut out.layers, &mut |layer| scale_effects(&mut layer.effects, by as f32));
        crate::canvas_geom::transform_geometry(&mut out, &Affine { m: [by, 0.0, 0.0, by, 0.0, 0.0] });
        out.size = Size::new(doc.size.width.div_ceil(self.k), doc.size.height.div_ceil(self.k));
        out
    }
}

#[cfg(test)]
#[path = "trial_tests.rs"]
mod tests;
