//! The command bridge to the document's KDM state.
//!
//! Every open document has a [`kdm_model::PhotoSession`]: the KDM state is the shared document's
//! source of truth, and [`DocState::doc`] is the engine's view of it. Commands run exactly as
//! before on the in-memory `Document`; [`crate::Session::edit`] then writes what changed as one
//! transaction ([`kdm_model::write_changes`], against the view as last written, so changes a
//! command made outside `edit` are written too). Changes made outside any edit (view-like
//! document state that is not a history step) are written after the command as a `system`
//! transaction, which is not an undo step.
//!
//! Undo is per person: each history step remembers how many KDM state undo steps it took
//! ([`kition_photo_ops::HistoryState::external`]), and Edit › Undo undoes those on the KDM state, which
//! keeps edits imported from collaborators. The selection and the quick mask are this person's
//! own state: never written, restored from the history snapshot on undo and redo.

use std::cell::Cell;
use std::collections::HashMap;
use std::sync::Arc;

use kdm_model::PhotoSession;
use kdm_model::kition_kit::session::SavedState;
use kition_photo_doc::{Document, Layer, LayerContent, LayerId, ObjectLayer};

use kition_photo_ops::SNAPSHOT_STEP;

use crate::{Damage, DocState, EngineError, MemoryBlobs, Origin, Result, Session, UndoScope, Version};

/// The origin of the local person's commands.
pub fn local_person() -> Origin {
    Origin::person("person:local")
}

pub(crate) fn kdm_error(error: impl std::fmt::Display) -> EngineError {
    EngineError::Other(format!("document KDM state: {error}"))
}

/// What the document's file holds of its KDM state (`kition_kit::session::SavedState`): an undo, a redo or a
/// change of another editor that gives what the file holds leaves nothing unsaved. Pixels are held by hash there,
/// so keeping it keeps none. While there is no KDM state nothing shared was edited.
#[derive(Default)]
pub(crate) struct FileState {
    state: Option<SavedState>,
    /// The save whose answer has not come.
    gave: Cell<Option<Gave>>,
    /// The document's revision when it was last compared with the file: a later change is not told to `state`.
    compared: Option<u64>,
}

/// A save that gave its bytes and was not answered yet.
#[derive(Clone, Copy)]
struct Gave {
    /// The document's revision when it gave them.
    revision: u64,
    /// [`FileState::state`] knows of them: the KDM state they were made of, or one of the same document, is still here.
    known: bool,
}

impl std::fmt::Debug for FileState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FileState").field("unsaved", &self.state.as_ref().map(SavedState::unsaved)).finish_non_exhaustive()
    }
}

impl FileState {
    /// The file holds what `kdm` does.
    pub(crate) fn opened(kdm: Option<&PhotoSession>) -> Self {
        Self { state: kdm.map(|kdm| SavedState::opened(kdm.kdm_state())), ..Self::default() }
    }

    /// The bytes given last are in the file. Answers whether the document, at `revision` now, is what they hold.
    /// `unheld`: no KDM state can hold it, so nothing compares it with them: only the one they were made of is.
    pub(crate) fn saved(&mut self, kdm: Option<&PhotoSession>, revision: u64, unheld: bool) -> bool {
        let gave = self.gave.take();
        match (&mut self.state, kdm) {
            // The bytes of a document no KDM state held, which it is no longer.
            (Some(_), Some(_)) if gave.is_some_and(|gave| !gave.known) => false,
            (Some(state), Some(kdm)) => {
                state.saved(kdm.kdm_state());
                !state.unsaved()
            }
            _ => {
                *self = Self::opened(kdm);
                !unheld || gave.is_none_or(|gave| gave.revision == revision)
            }
        }
    }
}

impl DocState {
    /// A save gave the bytes of the document for the file; its answer is [`DocState::saved_to`], or
    /// [`DocState::save_dropped`].
    pub fn save_gave(&self) {
        let known = match (&self.file.state, &self.kdm) {
            (Some(state), Some(kdm)) => {
                state.gave(kdm.kdm_state());
                true
            }
            _ => false,
        };
        self.file.gave.set(Some(Gave { revision: self.revision, known }));
    }

    /// The bytes the last save gave did not reach the file: it holds what it held before, and a document undone
    /// to that while they were written is saved.
    pub fn save_dropped(&mut self) {
        self.file.gave.take();
        let compared = self.file.compared == Some(self.revision);
        if let Some(state) = &mut self.file.state {
            if !compared {
                state.changed();
            }
            state.dropped();
            if compared && !state.unsaved() {
                self.saved_revision = self.revision;
            }
        }
    }

    /// The document stepped on its KDM state: when that is what the file holds, nothing is unsaved.
    pub(crate) fn stepped(&mut self) {
        if let (Some(state), Some(kdm)) = (&mut self.file.state, &self.kdm) {
            state.stepped(kdm.kdm_state());
            if !state.unsaved() {
                self.saved_revision = self.revision;
            }
            self.file.compared = Some(self.revision);
        }
    }

    /// The document's KDM state, if it has one.
    pub fn kdm(&self) -> Option<&PhotoSession> {
        self.kdm.as_ref()
    }

    /// A new history step starts: a coalescing one opens an undo group its later edits join;
    /// any other ends the open group.
    pub(crate) fn begin_kdm_step(&mut self, coalescing: bool) {
        let Some(kdm) = self.kdm.as_mut() else { return };
        if coalescing {
            if kdm.begin_undo_group().is_err() {
                kdm.end_undo_group();
            }
        } else {
            kdm.end_undo_group();
        }
    }

    /// Whether a change of `origin` is a step to undo. One of a host (`system`, `import`) is nobody's, and the steps
    /// before it, undone on the KDM state, keep it; without a KDM state they undo from their snapshots, which would
    /// take it back, so it is a step there, but for one written into them ([`Session::edit_kept`]).
    pub(crate) fn keeps_steps(&self, origin: &Origin) -> bool {
        UndoScope::of(origin.kind).is_some() || self.kdm_blocked || self.kdm_unbacked
    }

    /// Writes `change` into the snapshot of every step. The steps on the KDM state keep it there, and undo from
    /// their snapshots once the document leaves it ([`DocState::detach_kdm`]).
    pub(crate) fn write_into_steps(&mut self, change: &dyn Fn(&mut Document)) {
        self.history.rewrite(change);
        self.other_history.rewrite(change);
    }

    /// How many times the document left its KDM state because the KDM state refused a write or an
    /// undo (a document it cannot hold, or a bug). The document keeps working, undoing from its
    /// history snapshots; the next edit makes a fresh KDM state, which is a new KDM document:
    /// collaborators need its full [`Session::snapshot`] to join again. Hosts watch this.
    pub fn kdm_resets(&self) -> u64 {
        self.kdm_resets
    }

    /// Writes what an edit changed since the last sync as one transaction of `origin`, making
    /// the KDM state first if there is none yet. Answers the undo steps that took. A change over
    /// pixels that have not arrived is taken back and refused ([`crate::loading`]).
    pub(crate) fn sync_kdm(&mut self, origin: &Origin) -> Result<u32> {
        self.sync_kdm_with(origin, true)
    }

    fn sync_kdm_with(&mut self, origin: &Origin, edit: bool) -> Result<u32> {
        if Arc::ptr_eq(&self.synced, &self.doc) {
            return Ok(0);
        }
        if let Err(refused) = self.keeps_missing_pixels(&self.doc) {
            let mut kept = (*self.synced).clone();
            kept.name.clone_from(&self.doc.name);
            kept.selection.clone_from(&self.doc.selection);
            kept.quick_mask.clone_from(&self.doc.quick_mask);
            self.doc = Arc::new(kept);
            self.revision += 1;
            self.last_damage = None;
            crate::fix_active(self);
            return Err(refused);
        }
        // Every layer the KDM state stores carries its number in this document.
        self.number_layers();
        if self.kdm.is_none() {
            // Nothing shared changed (a selection): no KDM state is needed yet.
            if same_shared(&self.synced, &self.doc) {
                self.synced = self.doc.clone();
                return Ok(0);
            }
            // After a reset, only an edit makes the new KDM state (an undo goes on from snapshots).
            // The first KDM state holds the document as last synced, and this change is written on
            // top of it as this step; after a reset it holds the document as it is now, and the
            // steps before (taken without a KDM state) undo from their snapshots.
            let base = if self.kdm_unbacked { self.doc.clone() } else { self.synced.clone() };
            if (self.kdm_unbacked && !edit) || !self.create_kdm(&base) {
                self.kdm_unbacked = true;
                self.synced = self.doc.clone();
                return Ok(0);
            }
        }
        // In the same transaction as the layer's change.
        follow_threads(self.kdm.as_ref(), &self.synced, &mut self.doc);
        let Some(kdm) = self.kdm.as_mut() else { return Ok(0) };
        match kdm.record(origin, &self.doc) {
            Ok(steps) => {
                self.synced = self.doc.clone();
                self.kdm_steps += u64::from(steps);
                Ok(steps)
            }
            Err(_) => {
                self.detach_kdm();
                Ok(0)
            }
        }
    }

    /// A KDM state holding `base` (the document as last synced: the change being synced is then
    /// written on top of it, as this step). Refused for a layer tree deeper than a KDM state holds.
    fn create_kdm(&mut self, base: &Arc<Document>) -> bool {
        if self.kdm_blocked || too_deep(base) {
            return false;
        }
        match PhotoSession::create_with_id(base, self.file_doc_id.as_deref()) {
            Ok(kdm) => {
                // Without a KDM state nothing shared was edited, so it starts as what the file holds; one made
                // after a reset does not.
                let state = if self.kdm_unbacked { SavedState::new_document() } else { SavedState::opened(kdm.kdm_state()) };
                // Bytes given before are those of this state, unless the document changed since without one.
                let unchanged = |gave: &Gave| gave.revision == self.revision && same_shared(&self.synced, base);
                if let Some(gave) = self.file.gave.get().filter(|gave| !self.kdm_unbacked || unchanged(gave)) {
                    state.gave(kdm.kdm_state());
                    self.file.gave.set(Some(Gave { known: true, ..gave }));
                }
                self.file.state = Some(state);
                if self.kdm_unbacked {
                    // Steps taken without a KDM state (after a reset) undo from their snapshots.
                    self.history.mark_snapshot_steps();
                    self.other_history.mark_snapshot_steps();
                    self.kdm_unbacked = false;
                    self.kdm_snapshot_steps = true;
                }
                self.kdm = Some(kdm);
                self.synced = base.clone();
                true
            }
            Err(_) => {
                self.kdm_blocked = true;
                false
            }
        }
    }

    /// The KDM state, made from the current document if there is none yet (for the change
    /// exchange: a host asks for it before any edit).
    pub(crate) fn ensure_kdm(&mut self) -> Option<&mut PhotoSession> {
        if self.kdm.is_none() {
            let base = self.doc.clone();
            self.create_kdm(&base);
        }
        self.kdm.as_mut()
    }

    /// The KDM state refused the document: leave it (see [`DocState::kdm_resets`]).
    fn detach_kdm(&mut self) {
        self.kdm = None;
        // The answer to a save under way is about the document as it was then.
        let gave = self.file.gave.get().map(|gave| Gave { known: false, ..gave });
        self.file = FileState { gave: Cell::new(gave), ..FileState::default() };
        self.kdm_resets += 1;
        self.kdm_unbacked = true;
        self.synced = self.doc.clone();
    }

    /// Lets the KDM state forget undo and redo steps the history no longer holds, and the blobs
    /// only they needed.
    pub(crate) fn trim_kdm(&mut self) {
        let (undo, redo) = (self.history.external_undo_steps(), self.history.external_redo_steps());
        let other = (self.other_history.external_undo_steps(), self.other_history.external_redo_steps());
        if let Some(kdm) = self.kdm.as_mut() {
            kdm.retain_steps(self.history_scope, undo, redo);
            kdm.retain_steps(other_scope(self.history_scope), other.0, other.1);
        }
    }

    /// Makes `history` the one of `scope`.
    /// A coalescing gesture never spans two scopes: its open KDM state undo group ends here.
    pub(crate) fn use_scope(&mut self, scope: UndoScope) {
        if self.history_scope != scope {
            self.coalesce = None;
            if let Some(kdm) = self.kdm.as_mut() {
                kdm.end_undo_group();
            }
            std::mem::swap(&mut self.history, &mut self.other_history);
            self.history_scope = scope;
        }
    }

    /// Writes changes made outside any edit (state a command keeps current without a history
    /// step of its own, such as layer-based slices) as part of the current history step, as the
    /// snapshot history did: undoing the step takes them back too. Right after an undo, they are
    /// a `system` transaction instead, which is no undo step and keeps the redo states.
    pub(crate) fn sync_kdm_loose(&mut self, origin: &Origin) -> Result<()> {
        let origin = if self.history.can_redo() { Origin::system("view") } else { origin.clone() };
        let steps = self.sync_kdm_with(&origin, false)?;
        self.history.add_current_external(steps);
        self.trim_kdm();
        Ok(())
    }

    /// Writes what a step of several edits changed ([`Session::end_step`]) as its history step's.
    /// One that recorded none changed only what is kept outside an edit
    /// ([`DocState::sync_kdm_loose`]).
    pub(crate) fn sync_kdm_step(&mut self, origin: &Origin) -> Result<()> {
        if self.history.can_redo() {
            return self.sync_kdm_loose(origin);
        }
        let steps = self.sync_kdm(origin)?;
        self.history.add_current_external(steps);
        self.trim_kdm();
        Ok(())
    }

    /// Whether the KDM state can take `steps` undo (or redo) steps for the next history step.
    pub(crate) fn kdm_can_step(&self, steps: u32, undo: bool) -> bool {
        match &self.kdm {
            Some(kdm) if steps > 0 && steps != SNAPSHOT_STEP => {
                if undo {
                    kdm.can_undo_in(self.history_scope)
                } else {
                    kdm.can_redo_in(self.history_scope)
                }
            }
            _ => true,
        }
    }

    /// Undoes (or redoes) `steps` KDM state steps and answers the document to make current: the
    /// KDM state's, with the selection and quick mask of `snapshot` (the history state stepped
    /// to). Without a KDM state, `snapshot` itself; for a snapshot step too, which is then written
    /// to the KDM state as a change that is no undo step.
    pub(crate) fn kdm_step(&mut self, snapshot: Arc<Document>, steps: u32, undo: bool) -> Arc<Document> {
        let Some(kdm) = self.kdm.as_mut() else { return snapshot };
        if steps == SNAPSHOT_STEP {
            if kdm.record(&Origin::system("snapshot step"), &snapshot).is_err() {
                self.doc = snapshot.clone();
                self.detach_kdm();
            }
            self.synced = snapshot.clone();
            return snapshot;
        }
        // A call may pass over steps with nothing left to change (`UndoOutcome`: their objects
        // gone since): they count towards this step's, so the history stays in step.
        let mut left = steps as usize;
        while left > 0 {
            match kdm.step_in(self.history_scope, undo) {
                Ok((outcome, _)) if outcome.is_done() => left = left.saturating_sub(outcome.steps()),
                Ok(_) => break,
                Err(_) => {
                    // The view may no longer match the KDM state: leave it, and step from the
                    // snapshots, which are this person's own history.
                    self.detach_kdm();
                    return snapshot;
                }
            }
        }
        let mut doc = kdm.document().clone();
        doc.selection.clone_from(&snapshot.selection);
        doc.quick_mask.clone_from(&snapshot.quick_mask);
        // With no collaborator's edit in between, the KDM state comes back to the snapshot: keep
        // the snapshot itself (its tiles are shared with the history, and its rendered caches
        // are the ones the document had).
        let doc = if same_but_caches(&doc, &snapshot) {
            kdm.set_view((*snapshot).clone());
            snapshot
        } else {
            rebuild_caches(&mut doc);
            kdm.set_view(doc.clone());
            Arc::new(doc)
        };
        self.synced = doc.clone();
        doc
    }

    /// After an import: the document follows the KDM state, and the view state that named a
    /// layer deleted remotely moves to a neighbour.
    fn follow_kdm(&mut self) {
        let Some(kdm) = self.kdm.as_mut() else { return };
        let mut doc = kdm.document().clone();
        if doc.size == self.doc.size {
            doc.selection.clone_from(&self.doc.selection);
            doc.quick_mask.clone_from(&self.doc.quick_mask);
        }
        rebuild_caches(&mut doc);
        kdm.set_view(doc.clone());
        let old = std::mem::replace(&mut self.doc, Arc::new(doc));
        self.synced = self.doc.clone();
        self.coalesce = None;
        if self.kdm_snapshot_steps {
            // Restoring a snapshot now would take the collaborator's change back.
            self.history.clear();
            self.other_history.clear();
            self.kdm_snapshot_steps = false;
            self.trim_kdm();
        }
        if self.active_layer.is_some_and(|id| self.doc.layer(id).is_none()) {
            self.active_layer = self.active_layer.and_then(|id| neighbour(&old, &self.doc, id));
        }
        crate::fix_active(self);
        crate::mask_view_cmds::fix(self);
        self.revision += 1;
        self.last_damage = None;
    }
}

impl DocState {
    /// Takes the pictures of the object layers this document could not draw from `from`, the same
    /// image as its file holds it: a PSD keeps the picture of an object whose source is not here,
    /// a KDM state does not, and the next save would write the layer empty.
    pub fn keep_rendered(&mut self, from: &Document) {
        let drawn: HashMap<LayerId, &ObjectLayer> = objects(from).into_iter().filter(|(_, object)| object.cache.is_some()).collect();
        if drawn.is_empty() {
            return;
        }
        let picture = |id: LayerId, object: &ObjectLayer| {
            if object.cache.is_some() {
                return None;
            }
            let drawn = drawn.get(&id)?;
            (object.source == drawn.source && object.transform == drawn.transform).then_some(drawn.cache.as_ref()?)
        };
        // The document is copied only when something is taken into it.
        if objects(&self.doc).into_iter().all(|(id, object)| picture(id, object).is_none()) {
            return;
        }
        let mut doc = (*self.doc).clone();
        crate::image_cmds::for_each_layer(&mut doc.layers, &mut |layer| {
            let id = layer.id;
            if let LayerContent::Smart(object) = &mut layer.content
                && let Some(picture) = picture(id, object)
            {
                object.cache = Some(picture.clone());
            }
        });
        if let Some(kdm) = &mut self.kdm {
            kdm.set_view(doc.clone());
        }
        self.doc = Arc::new(doc);
        self.synced = self.doc.clone();
    }
}

/// The object layers of `doc`, in one pass over its layers.
fn objects(doc: &Document) -> Vec<(LayerId, &ObjectLayer)> {
    let mut found = Vec::new();
    let mut left: Vec<&Layer> = doc.layers.iter().collect();
    while let Some(layer) = left.pop() {
        if let LayerContent::Smart(object) = &layer.content {
            found.push((layer.id, object));
        }
        left.extend(layer.children().unwrap_or_default());
    }
    found
}

/// Whether a layer tree is deeper than a KDM state holds.
fn too_deep(doc: &Document) -> bool {
    doc.walk().iter().any(|(path, _, _)| path.len() > kition_photo_doc::MAX_GROUP_DEPTH)
}

/// A thread on a layer follows its layer, as the document that `kdm` holds changed from `before` to `after`
/// ([`crate::comments_cmds::follow_layers`]).
pub(crate) fn follow_threads(kdm: Option<&PhotoSession>, before: &Document, after: &mut Arc<Document>) {
    let Some(kdm) = kdm else { return };
    let ids = kdm.model().ids();
    let moves = crate::comments_cmds::follow_layers(before, after, |layer| ids.object(layer).map(|id| id.as_str().to_owned()));
    if !moves.is_empty() {
        let doc = Arc::make_mut(after);
        for (index, point) in moves {
            doc.comments[index].anchor.point = point;
        }
    }
}

/// Whether two documents hold the same shared state: equal apart from rendered caches and this
/// person's own state (the selection, the quick mask, the view's identity and title).
fn same_shared(a: &Document, b: &Document) -> bool {
    let strip = |doc: &Document| {
        let mut doc = doc.clone();
        doc.selection = None;
        doc.quick_mask = None;
        doc.name = String::new();
        doc.id = kition_photo_doc::DocId(0);
        doc
    };
    same_but_caches(&strip(a), &strip(b))
}

/// Whether two documents are equal apart from rendered caches (which the KDM state does not hold).
fn same_but_caches(a: &Document, b: &Document) -> bool {
    a == b || without_caches(a) == without_caches(b)
}

/// `doc` without its rendered caches.
pub(crate) fn without_caches(doc: &Document) -> Document {
    fn layers(list: &mut [kition_photo_doc::Layer], depth: usize) {
        for layer in list {
            layer.fill_cache = None;
            match &mut layer.content {
                kition_photo_doc::LayerContent::Text(t) => t.cache = None,
                kition_photo_doc::LayerContent::Shape(sh) => sh.cache = None,
                kition_photo_doc::LayerContent::Smart(sm) => sm.cache = None,
                kition_photo_doc::LayerContent::Group(g) if depth < kition_photo_doc::MAX_GROUP_DEPTH => layers(&mut g.children, depth + 1),
                _ => {}
            }
        }
    }
    let mut doc = doc.clone();
    layers(&mut doc.layers, 0);
    doc
}

/// Renders the type, shape and object layers the KDM state brought without their rendered
/// appearance (it is not replicated; a layer whose content did not change keeps the view's).
/// Only the caches change. Answers whether any was rendered.
pub(crate) fn rebuild_caches(doc: &mut Document) -> bool {
    let missing: Vec<LayerId> = doc
        .walk()
        .into_iter()
        .filter(|(_, _, l)| match &l.content {
            kition_photo_doc::LayerContent::Text(t) => t.cache.is_none(),
            kition_photo_doc::LayerContent::Shape(sh) => sh.cache.is_none(),
            kition_photo_doc::LayerContent::Smart(sm) => sm.cache.is_none(),
            _ => false,
        })
        .map(|(_, _, l)| l.id)
        .collect();
    let mut rendered = false;
    for id in missing {
        let Some(mut layer) = doc.layer(id).cloned() else { continue };
        let cache = match &mut layer.content {
            kition_photo_doc::LayerContent::Text(t) => {
                crate::type_cmds::refresh(doc, t);
                t.cache.take()
            }
            kition_photo_doc::LayerContent::Shape(sh) => {
                crate::vector_cmds::refresh_shape(doc, sh);
                sh.cache.take()
            }
            kition_photo_doc::LayerContent::Smart(_) => {
                // A missing source (an unavailable linked file) leaves it unrendered.
                let _ = crate::object_layer_cmds::refresh_layer(doc, &mut layer);
                match &mut layer.content {
                    kition_photo_doc::LayerContent::Smart(sm) => sm.cache.take(),
                    _ => None,
                }
            }
            _ => None,
        };
        if cache.is_none() {
            continue;
        }
        match doc.layer_mut(id).map(|l| &mut l.content) {
            Some(kition_photo_doc::LayerContent::Text(t)) => t.cache = cache,
            Some(kition_photo_doc::LayerContent::Shape(sh)) => sh.cache = cache,
            Some(kition_photo_doc::LayerContent::Smart(sm)) => sm.cache = cache,
            _ => continue,
        }
        rendered = true;
    }
    rendered
}

/// The layer nearest `gone` in `old`'s stacking order (below it first) that `now` still has.
fn neighbour(old: &Document, now: &Document, gone: LayerId) -> Option<LayerId> {
    let order: Vec<LayerId> = old.walk().into_iter().map(|(_, _, l)| l.id).collect();
    let at = order.iter().position(|id| *id == gone)?;
    let below = order.get(..at).unwrap_or_default().iter().rev();
    let above = order.get(at + 1..).unwrap_or_default().iter();
    below.chain(above).copied().find(|id| now.layer(*id).is_some())
}

impl Session {
    /// Who the running command acts for: the origin of [`Session::execute_as`], or the local
    /// person.
    pub fn origin(&self) -> Origin {
        self.origin.clone().unwrap_or_else(local_person)
    }

    /// [`Session::execute`] as `origin` (a person, an agent): the KDM state records its edits as
    /// theirs, and they undo as that KDM state's steps.
    pub fn execute_as(&mut self, id: &str, params: serde_json::Value, origin: &Origin) -> Result<serde_json::Value> {
        let previous = self.set_origin(Some(origin.clone()));
        let r = self.execute(id, params);
        self.set_origin(previous);
        r
    }

    /// Sets who the following commands act for (`None`: the local person); answers the previous
    /// setting, to put back. For front ends that run commands through their own entry points.
    pub fn set_origin(&mut self, origin: Option<Origin>) -> Option<Origin> {
        let previous = std::mem::replace(&mut self.origin, origin);
        let scope = scope_of(&self.origin());
        for st in &mut self.docs {
            st.use_scope(scope);
        }
        previous
    }

    /// [`Session::undo`] in `scope` (`None`: the caller's, engine rule E14a).
    pub fn undo_in(&mut self, scope: Option<UndoScope>) -> bool {
        self.in_scope(scope, Self::undo)
    }

    /// [`Session::redo`] in `scope` (`None`: the caller's).
    pub fn redo_in(&mut self, scope: Option<UndoScope>) -> bool {
        self.in_scope(scope, Self::redo)
    }

    fn in_scope(&mut self, scope: Option<UndoScope>, step: fn(&mut Self) -> bool) -> bool {
        let own = scope_of(&self.origin());
        let scope = scope.unwrap_or(own);
        for st in &mut self.docs {
            st.use_scope(scope);
        }
        let done = step(self);
        for st in &mut self.docs {
            st.use_scope(own);
        }
        done
    }

    /// Writes what the finished command changed outside an edit, in every document (a command
    /// can change another document than the active one). A step of several commands writes at its
    /// end ([`Session::end_step`]).
    pub(crate) fn sync_kdm_after_command(&mut self) -> Result<()> {
        if self.writes_later() {
            return Ok(());
        }
        let origin = self.origin();
        let mut result = Ok(());
        for st in &mut self.docs {
            result = result.and(st.sync_kdm_loose(&origin));
        }
        result
    }

    /// The active document's KDM state, made now if it has none yet.
    pub(crate) fn active_kdm(&mut self) -> Result<&mut PhotoSession> {
        let origin = self.origin();
        let st = self.active_mut().ok_or(EngineError::NoDocument)?;
        st.sync_kdm_loose(&origin)?;
        st.ensure_kdm().ok_or_else(|| EngineError::Other("the document can't be held in a KDM state (layer groups nested too deep?)".into()))
    }

    /// The ordered port calls this for start, receive and accept. Only a receive replaces
    /// the engine's screen. An acknowledgement changes the basis of the next submission.
    pub fn apply_live(&mut self, request: kdm_model::kition_kit::kdm::live_port::LiveRequest) -> Result<Damage> {
        let receive = matches!(request, kdm_model::kition_kit::kdm::live_port::LiveRequest::Receive(..));
        let damage = self.active_kdm()?.apply_live(request).map_err(kdm_error)?;
        if receive {
            let st = self.active_mut().ok_or(EngineError::NoDocument)?;
            st.follow_kdm();
            st.stepped();
        }
        Ok(damage)
    }

    /// Imports a collaborator's (or stored) changes into the active document's KDM state. Their
    /// blobs must be added first ([`Session::add_blobs`]). The document follows; edits not
    /// written yet are written first, so nothing local is lost. Refused changes leave the
    /// document as it was (KitAgent A18); the steps before then undo from their snapshots if the
    /// KDM state lost its own.
    pub fn import_changes(&mut self, bytes: &[u8]) -> Result<Damage> {
        if self.active_job().is_some() {
            return Err(EngineError::Other("a background job is running on the document".into()));
        }
        let result = self.active_kdm()?.import_changes(bytes);
        let st = self.active_mut().ok_or(EngineError::NoDocument)?;
        match result {
            Ok(damage) => {
                st.follow_kdm();
                Ok(damage)
            }
            Err(refused) => {
                if refused.damaged {
                    // The KDM state holds part of what it refused: the document stays as it was
                    // and leaves it.
                    st.detach_kdm();
                } else if refused.steps_cleared {
                    st.history.mark_snapshot_steps();
                    st.other_history.mark_snapshot_steps();
                    st.kdm_snapshot_steps = true;
                }
                Err(kdm_error(refused))
            }
        }
    }

    /// Takes an agent's draft (its changes since it was made from this document's
    /// [`Session::snapshot`]) in as one step of the person who accepts it
    /// (`kdm_model::PhotoSession::merge_changes`; KitModel M12a: the person's step even when
    /// `origin` is the agent's): the document follows the KDM state as after an import, and the
    /// person's history takes one step labelled "Merge Draft" whose undo takes the whole draft
    /// back, exactly, and leaves what the person did meanwhile. Edits not written yet are written
    /// first. Add the draft's blobs first ([`Session::add_blobs`]). A refused merge changes
    /// nothing; a merge that changes nothing records nothing. Answers the scope the step went to.
    pub fn merge_changes(&mut self, bytes: &[u8], origin: &Origin) -> Result<Option<UndoScope>> {
        self.take_in_step("Merge Draft", |kdm| kdm.merge_changes(bytes, origin))
    }

    /// Writes the state a saved version holds (`snapshot`: a snapshot or a file's content of this
    /// document, as a host's checkpoint keeps it) over the document as one step of `origin`'s
    /// scope labelled "Restore Version" (`kdm_model::PhotoSession::restore_state`), whose undo
    /// gives back the exact state before. Nothing changes when the document already holds it.
    /// Add the snapshot's blobs first. Answers the scope the step went to.
    pub fn restore_state(&mut self, snapshot: &[u8], origin: &Origin) -> Result<Option<UndoScope>> {
        self.take_in_step("Restore Version", |kdm| kdm.restore_state(snapshot, origin))
    }

    /// Brings the active document's comment threads in line with the comments part the host
    /// stored (`reconcileComments`, `kdm_model::PhotoSession::reconcile_comments`): the part of a
    /// PSD or `.kphoto` is a mirror and gives back what the file cannot hold: the user ids, and for
    /// a PSD what a note has no place for (`kdm_model::PhotoSession::restore_threads`: a thread's
    /// layers, area, quote, label, `resolved` and replies). The document follows the KDM state; no
    /// history step. A document without a KDM state and without threads, given a part
    /// without threads, changes nothing and makes none.
    pub fn reconcile_comments(&mut self, part: &kdm_model::kition_kit::kdm::comments_part::KitionComments) -> Result<Damage> {
        if self.active_job().is_some() {
            return Err(EngineError::Other("a background job is running on the document".into()));
        }
        let st = self.active().ok_or(EngineError::NoDocument)?;
        if part.threads.is_empty() && st.kdm().is_none() && st.doc.comments.is_empty() {
            return Ok(Damage::None);
        }
        let notes = st.psd_values;
        let clean = !st.is_dirty();
        let kdm = self.active_kdm()?;
        let version = kdm.version();
        let mut damage = kdm.reconcile_comments(part).map_err(kdm_error)?;
        if notes {
            damage = damage.merge(kdm.restore_threads(part).map_err(kdm_error)?);
        }
        // Threads draw nothing, so a change of them alone is no damage: the version tells it.
        if kdm.version() != version {
            let st = self.active_mut().ok_or(EngineError::NoDocument)?;
            st.follow_kdm();
            if let (Some(state), Some(kdm)) = (&mut st.file.state, &st.kdm) {
                state.took_in(kdm.kdm_state(), clean);
            }
            // What is stored beside the file is nothing to save, unless a save under way may yet write it as it was.
            if clean && st.file.state.as_ref().is_none_or(|state| !state.unsaved()) {
                st.saved_revision = st.revision;
            }
        }
        Ok(damage)
    }

    /// What merging a draft's changes would change in the active document now, its repair
    /// included (`kdm_model::PhotoSession::compare_changes`): the draft's preview. Nothing changes.
    pub fn compare_changes(&mut self, bytes: &[u8]) -> Result<kdm_model::kition_kit::kdm::diff::StateDiff> {
        self.active_kdm()?.compare_changes(bytes).map_err(kdm_error)
    }

    /// The canonical state merging a draft's changes would give, its repair included; nothing
    /// changes.
    pub fn merged_state(&mut self, bytes: &[u8]) -> Result<serde_json::Value> {
        self.active_kdm()?.merged_state(bytes).map_err(kdm_error)
    }

    /// Runs `take` (a merge or a restore of the active document's KDM state, one change with its
    /// repair in it) and, when it recorded an undo step, records the same step in the history of
    /// that scope, labelled `label`: the document before as its snapshot, one KDM state step. The
    /// document follows the KDM state. Nothing is recorded when nothing changed.
    fn take_in_step(
        &mut self,
        label: &str,
        take: impl FnOnce(&mut PhotoSession) -> kdm_model::kition_kit::session::Result<(Option<UndoScope>, Damage)>,
    ) -> Result<Option<UndoScope>> {
        if self.active_job().is_some() {
            return Err(EngineError::Other("a background job is running on the document".into()));
        }
        let origin = self.origin();
        let own = scope_of(&origin);
        let st = self.active_mut().ok_or(EngineError::NoDocument)?;
        st.sync_kdm_loose(&origin)?;
        st.coalesce = None;
        let before = st.doc.clone();
        let prior = st.layer_target();
        let kdm =
            st.ensure_kdm().ok_or_else(|| EngineError::Other("the document can't be held in a KDM state (layer groups nested too deep?)".into()))?;
        kdm.end_undo_group();
        let version = kdm.version();
        let (scope, _) = take(&mut *kdm).map_err(kdm_error)?;
        if kdm.version() == version {
            return Ok(None);
        }
        st.follow_kdm();
        if let Some(scope) = scope {
            st.use_scope(scope);
            st.history.set_current_layers(prior);
            let layers = st.layer_target();
            st.history.record(label, before, layers);
            st.history.set_current_external(1);
            st.history.trim(&st.doc);
            st.use_scope(own);
            st.trim_kdm();
        }
        Ok(scope)
    }

    /// Applies only the file difference, outside both undo histories, retaining local steps. A PSD's note holds one text
    /// at a point: a thread the file still holds as this document's keeps what its note cannot hold (its replies apart,
    /// its layers, area, quote, label and that it is resolved).
    pub fn reconcile_reread(&mut self, fresh: &Document) -> Result<()> {
        if self.active_job().is_some() {
            return Err(EngineError::Other("a background job is running on the document".into()));
        }
        let st = self.active_mut().ok_or(EngineError::NoDocument)?;
        if st.kdm_snapshot_steps {
            return Err(EngineError::Other("snapshot history cannot reconcile a file reread".into()));
        }
        let mut noted;
        let fresh = if st.psd_values && !fresh.comments.is_empty() {
            noted = fresh.clone();
            kition_photo_io::annotations_map::keep_stored_threads(&st.doc.comments, &mut noted.comments);
            &noted
        } else {
            fresh
        };
        let kdm = st.ensure_kdm().ok_or_else(|| EngineError::Other("the document cannot be held in a KDM state".into()))?;
        kdm.record(&Origin::new(kdm_model::kition_kit::kdm::OriginKind::Import, "file reread"), fresh).map_err(kdm_error)?;
        st.follow_kdm();
        Ok(())
    }

    /// The active document's changes since `since` (`Version::empty()` for all of them).
    pub fn export_changes(&mut self, since: &Version) -> Result<Vec<u8>> {
        self.active_kdm()?.export_changes(since).map_err(kdm_error)
    }

    /// The active document's KDM state version.
    pub fn version(&mut self) -> Result<Version> {
        Ok(self.active_kdm()?.version())
    }

    /// The active document's KDM state as a snapshot, for a new KDM state ([`Session::open_snapshot`]).
    pub fn snapshot(&mut self) -> Result<Vec<u8>> {
        self.active_kdm()?.snapshot().map_err(kdm_error)
    }

    /// SHA-256 of the active document's replicated state: equal on KDM states that converged.
    pub fn state_hash(&mut self) -> Result<String> {
        self.active_kdm()?.state_hash().map_err(kdm_error)
    }

    /// The blobs the active document's KDM state references or can still bring back (for a peer
    /// to [`Session::add_blobs`]).
    pub fn blobs(&mut self) -> Result<&MemoryBlobs> {
        Ok(self.active_kdm()?.blobs())
    }

    /// Adds a peer's blobs to the active document's KDM state, kept until its next import.
    pub fn add_blobs(&mut self, blobs: &MemoryBlobs) -> Result<()> {
        self.active_kdm()?.add_blobs(blobs);
        Ok(())
    }

    /// The active document's KDM state blobs a peer at `since` still needs (`Version::empty()`
    /// for every blob the current state references): for live sync, so a change ships only the
    /// blobs it needs rather than the whole store ([`Session::blobs`]).
    pub fn blobs_since(&mut self, since: &Version) -> Result<MemoryBlobs> {
        Ok(MemoryBlobs(self.active_kdm()?.blobs_since(since).into_iter().collect()))
    }

    /// The assets the active document's KDM state names whose bytes it has, with their types
    /// (`kdm_model::PhotoSession::assets`): the editor keeps each in the host's store. None
    /// before the document has made a KDM state (this never forces one).
    pub fn assets(&self) -> Vec<(String, &'static str)> {
        self.active().and_then(DocState::kdm).map(PhotoSession::assets).unwrap_or_default()
    }

    /// The bytes of the asset `hash`, when the active document has them.
    pub fn asset_bytes(&self, hash: &str) -> Option<Arc<[u8]>> {
        self.active()?.kdm()?.asset_bytes(hash)
    }

    /// The hashes of the assets the active document shows without their bytes (the editor reads
    /// them from the host's store, [`Session::add_asset`]).
    pub fn wanted_assets(&self) -> Vec<String> {
        self.active().and_then(DocState::kdm).map(PhotoSession::wanted_assets).unwrap_or_default()
    }

    /// Gives the active document an asset's bytes read from the host's store (not an edit): what
    /// showed without them is read again and the document follows. Answers the damage.
    pub fn add_asset(&mut self, hash: &str, bytes: Arc<[u8]>) -> Result<Damage> {
        self.add_assets(vec![(hash.to_owned(), bytes)])
    }

    /// [`Session::add_asset`] for many at once, read again once.
    pub fn add_assets(&mut self, assets: Vec<(String, Arc<[u8]>)>) -> Result<Damage> {
        let st = self.active_mut().ok_or(EngineError::NoDocument)?;
        let Some(kdm) = st.kdm.as_mut() else { return Ok(Damage::None) };
        let damage = kdm.add_assets(assets).map_err(kdm_error)?;
        if damage != Damage::None {
            st.follow_kdm();
        }
        Ok(damage)
    }

    /// The active document's KDM identity, the one its PSD carried before it has made a KDM state,
    /// else `None` before it has made one (it makes one
    /// lazily; this never forces that, unlike [`Session::version`] and the rest).
    pub fn doc_id(&self) -> Option<String> {
        self.active()?.doc_id()
    }

    /// Opens the KDM state a host stored for a `.kphoto` (`stored`, its history) with what the file
    /// holds taken into it (`kdm_model::PhotoSession::open_stored_with_file`), as a new document
    /// made active; it saves as the file it is, a package again and with the entries this build does
    /// not know. `keep_comments`: the stored KDM state's comments stay (the file is unchanged since it
    /// was stored).
    pub fn open_stored_with_file(
        &mut self,
        stored: &[u8],
        file: crate::kition_photo_bridge::Embedded,
        name: &str,
        keep_comments: bool,
    ) -> Result<usize> {
        let kdm = PhotoSession::open_stored_with_file(stored, &file.content, file.blobs, keep_comments).map_err(kdm_error)?;
        let index = self.open_session(kdm, name);
        if let Some(state) = self.docs.get_mut(index) {
            state.file_extra = file.extra;
            state.file_package = file.package;
        }
        Ok(index)
    }

    /// Opens another KDM state's snapshot as a new document (a new KDM state of the same KDM
    /// document, so the two exchange changes) and makes it active.
    pub fn open_snapshot(&mut self, bytes: &[u8], blobs: MemoryBlobs, name: &str) -> Result<usize> {
        let kdm = PhotoSession::open_snapshot(bytes, blobs).map_err(kdm_error)?;
        Ok(self.open_session(kdm, name))
    }

    pub(crate) fn open_session(&mut self, mut kdm: PhotoSession, name: &str) -> usize {
        let mut doc = kdm.document().clone();
        // The KDM state holds no rendered appearance of type, shape and object layers: render
        // it, so the image opened from a `.kphoto` draws and measures as the one saved did.
        if rebuild_caches(&mut doc) {
            kdm.set_view(doc.clone());
        }
        doc.name = name.to_string();
        self.add_document_with(doc, None, Some(kdm))
    }
}

/// The undo scope `origin`'s steps join (KitModel 1.1 M12a): the agents' for an agent, else the
/// person's (imports and repairs are no undo steps and record nothing in a history).
pub(crate) fn scope_of(origin: &Origin) -> UndoScope {
    UndoScope::of(origin.kind).unwrap_or(UndoScope::Person)
}

fn other_scope(scope: UndoScope) -> UndoScope {
    match scope {
        UndoScope::Person => UndoScope::Agent,
        UndoScope::Agent => UndoScope::Person,
    }
}

/// The PSD global block (signature `8BIM`) that carries the document's identity, its KDM `docId`
/// (H5): `{"docId": "<uuid>"}`. Kition's own and hidden; it is not part of the image (a fingerprint
/// would drop it when another program rewrites the file, the identity stays as long as the file
/// keeps its private blocks). Read on open ([`take_doc_id`]), written on every PSD save
/// ([`DocState::psd_bytes`]).
pub const DOC_ID_BLOCK: [u8; 4] = *b"kDId";

/// Takes the identity block out of `doc`'s kept PSD blocks: the `docId` it names, when valid.
pub fn take_doc_id(doc: &mut Document) -> Option<String> {
    let blocks = &mut doc.metadata.psd_global_blocks;
    let at = blocks.iter().position(|(_, key, _)| *key == DOC_ID_BLOCK)?;
    let (_, _, data) = blocks.remove(at);
    blocks.retain(|(_, key, _)| *key != DOC_ID_BLOCK);
    doc_id_in_block(&data)
}

/// The `docId` an identity block's data names, when valid.
fn doc_id_in_block(data: &[u8]) -> Option<String> {
    let text = std::str::from_utf8(data).ok()?.trim_end_matches('\0');
    let value: serde_json::Value = serde_json::from_str(text).ok()?;
    let id = value.get("docId")?.as_str()?;
    kdm_model::kition_kit::kdm::DocId::parse(id).ok().map(|id| id.to_string())
}

/// An identity block's data naming `id`, padded to four bytes.
fn doc_id_block_data(id: &str) -> Result<Vec<u8>> {
    let mut data = serde_json::to_vec(&serde_json::json!({ "docId": id })).map_err(kdm_error)?;
    data.resize(data.len().div_ceil(4) * 4, b' ');
    Ok(data)
}

/// The document id a PSD or PSB names in its identity block ([`DOC_ID_BLOCK`]), read from the
/// file's structure without decoding the image; `None` when it names none (a file another program
/// wrote) or is not a PSD.
pub fn psd_doc_id(bytes: &[u8]) -> Option<String> {
    let file = kition_photo_psd::PsdFile::from_bytes(bytes).ok()?;
    doc_id_in_block(&file.global_block(&DOC_ID_BLOCK)?.data)
}

/// `bytes` (a PSD or PSB naming a document) naming `id` instead: only the identity block's data
/// changes; every other block, resource, layer and the image are written back as they were read.
/// Errs when the file names no document (such a file is its own fork) or is not a PSD.
pub fn psd_with_doc_id(bytes: &[u8], id: &str) -> Result<Vec<u8>> {
    let mut file = kition_photo_psd::PsdFile::from_bytes(bytes).map_err(|error| EngineError::Other(format!("not a PSD: {error}")))?;
    let block = file
        .global_blocks
        .iter_mut()
        .find(|block| block.key == DOC_ID_BLOCK)
        .filter(|block| doc_id_in_block(&block.data).is_some())
        .ok_or_else(|| EngineError::Other("the PSD names no document".into()))?;
    block.data = doc_id_block_data(id)?;
    block.padding = None;
    file.to_bytes().map_err(|error| EngineError::Other(format!("PSD: {error}")))
}

impl DocState {
    /// The document's KDM identity: its KDM state's, else the one its PSD carried.
    pub fn doc_id(&self) -> Option<String> {
        match self.kdm() {
            Some(kdm) => Some(kdm.kdm_state().doc_id().to_string()),
            None => self.file_doc_id.clone(),
        }
    }

    /// Gives a new document its identity before it has a KDM state, so its first save already
    /// carries it (a PSD's [`DOC_ID_BLOCK`]) and the KDM state made later takes the same `docId`:
    /// a new file saved and opened again is the same document. Keeps an identity it already has.
    pub fn name_new_document(&mut self) {
        if self.doc_id().is_none() {
            self.file_doc_id = Some(kdm_model::kition_kit::kdm::DocId::new().to_string());
        }
    }

    /// The document as a PSD or PSB (`target` names which), with its identity in Kition's private
    /// block ([`DOC_ID_BLOCK`]) when it has one.
    pub fn psd_bytes(&self, target: &str) -> Result<Vec<u8>> {
        let mut doc = (*self.doc).clone();
        doc.metadata.psd_global_blocks.retain(|(_, key, _)| *key != DOC_ID_BLOCK);
        if let Some(id) = self.doc_id() {
            doc.metadata.psd_global_blocks.push((*b"8BIM", DOC_ID_BLOCK, Arc::new(doc_id_block_data(&id)?)));
        }
        kition_photo_io::export(&doc, target, &crate::kition_photo_bridge::export_options())
            .map(|exported| exported.bytes)
            .map_err(|error| EngineError::Other(format!("{target}: {error}")))
    }
}
