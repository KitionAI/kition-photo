//! [`PhotoSession`]: one document's KDM state, its [`PhotoModel`] view and its blobs, for the
//! engine's command bridge.
//!
//! It is `kition_kit::session::KitSession<PhotoModel>`'s flow (transactions, per-person undo,
//! change exchange, a draft's merge and a restore with the repair ([`KitModel::validate`] and the
//! layer numbers) inside their one undo step, the view patched through [`KitModel::apply`]) on
//! concrete, `Send` parts: `KitSession` keeps its blobs as a
//! `Box<dyn BlobSink>`, which is not `Send`, and the engine's session must be (the headless kit
//! runs commands on a worker thread). Edits are diff-bridged: the engine changes
//! its own `Document`, and [`PhotoSession::record`] writes what changed as one transaction.
//!
//! **Layer numbers.** Layers that store no number (made through the object model, or written
//! before numbers were stored) get the one every read gives them in memory on open and from a `system` repair
//! after an ordinary import, undo and redo, and inside the step of a draft's merge or a restore; a
//! layer that lost a number another layer also stores gets its new one stored with the KDM state's
//! next edit.

use std::collections::BTreeSet;
use std::sync::Arc;

use kition_kit::kdm::live_port::LiveRequest;
use kition_kit::kdm::{ActorId, DocId, KdmError, KdmState, ObjectId, Origin, Tx, UndoOutcome, UndoScope, Version};
use kition_kit::session::{BlobSource, Damage, KitError, KitModel, MemoryBlobs};
use kition_photo_doc::{Document, Layer, LayerContent, LayerId};

use crate::blob_gc::{BlobIndex, Moved};
use crate::{Nodes, PhotoModel, Result, Sink, TileCache, kit_err, read, write, write_changes_with, write_document_with};

/// Why [`PhotoSession::import_changes`] refused changes, and what the refusal left.
#[derive(Debug)]
pub struct ImportError {
    pub error: KitError,
    /// The KDM state has no undo or redo steps left: steps taken before the import undo from the
    /// caller's own snapshots.
    pub steps_cleared: bool,
    /// The session could not be put back and holds part of what it refused: leave it.
    pub damaged: bool,
}

impl std::fmt::Display for ImportError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.error.fmt(f)
    }
}

/// One open document as a KDM state and the engine's view of it. See the module docs.
pub struct PhotoSession {
    kdm_state: KdmState,
    model: PhotoModel,
    blobs: MemoryBlobs,
    /// An undo group is open, and whether a transaction in it already made it an undo step.
    group: Option<bool>,
    /// Tiles already encoded, so a later write does not compress them again.
    tiles: TileCache,
    /// Which blobs are still needed ([`crate::blob_gc`]); the rest are dropped after each change.
    index: BlobIndex,
    /// The hashes [`PhotoSession::record`], [`PhotoSession::import_changes`],
    /// [`PhotoSession::undo`] and [`PhotoSession::redo`] added, each with the version right
    /// after it, for [`PhotoSession::blobs_since`]. Entries are chronological: a later entry's
    /// version always includes every earlier one's (same KDM state, only growing), so `since`
    /// cleanly splits the log into "already has" and "needs".
    ///
    /// This log and the blob store's garbage collector ([`crate::blob_gc`]) are kept separate on
    /// purpose, rather than making GC keep every blob a log entry still names: a blob a log
    /// entry listed can still be GC'd once no undo or redo step needs it, same as today.
    /// [`PhotoSession::blobs_since`] simply skips a hash no longer in the store, and
    /// [`PhotoSession::retain_steps`] drops an entry left with no hash still in the store, so the
    /// log never grows past what the live store can still answer for.
    blob_log: Vec<(Version, Vec<String>)>,
    /// The assets the view read without their bytes (a peer's new tiles, a document opened from
    /// its content): the editor reads them from the host ([`PhotoSession::wanted_assets`]).
    missing: BTreeSet<String>,
}

impl std::fmt::Debug for PhotoSession {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PhotoSession").field("doc", &self.kdm_state.doc_id()).field("actor", &self.kdm_state.actor()).finish_non_exhaustive()
    }
}

impl PhotoSession {
    /// A new KDM state holding `document`, written in its creating transaction (not an undo step).
    /// The view is `document` itself, with its own local layer ids.
    pub fn create(document: &Document) -> Result<Self> {
        Self::create_with_id(document, None)
    }

    /// [`PhotoSession::create`] with the document's identity a file carried (`doc_id`, a PSD's,
    /// H5); a new one when it is `None` or not a valid id.
    pub fn create_with_id(document: &Document, doc_id: Option<&str>) -> Result<Self> {
        let doc_id = doc_id.and_then(|id| DocId::parse(id).ok()).unwrap_or_default();
        let mut blobs = MemoryBlobs::default();
        let mut tiles = TileCache::default();
        let mut ids = kition_kit::session::IdMap::default();
        let mut nodes = Nodes::default();
        let (mut kdm_state, ()) = KdmState::create_with(PhotoModel::schema(), doc_id, ActorId::random(), &Origin::system("create"), |tx| {
            write_document_with(tx, document, &mut ids, &mut nodes, &mut Sink::new(&mut blobs, &mut tiles))?;
            Ok(())
        })
        .map_err(kit_err)?;
        kdm_state.take_changed();
        let index = BlobIndex::build(&kdm_state);
        Ok(Self {
            kdm_state,
            model: PhotoModel::from_parts(document.clone(), ids, nodes),
            blobs,
            group: None,
            tiles,
            index,
            blob_log: Vec::new(),
            missing: BTreeSet::new(),
        })
    }

    /// Opens a snapshot (or a full change export) of another KDM state as a new KDM state of a fresh
    /// actor. `blobs` must hold the blobs it references. A KDM state of another schema version is
    /// refused ([`crate::same_schema`]).
    pub fn open_snapshot(bytes: &[u8], blobs: MemoryBlobs) -> Result<Self> {
        let kdm_state = KdmState::load(PhotoModel::schema(), bytes, ActorId::random()).map_err(kit_err)?;
        if !crate::same_schema(&kdm_state) {
            return Err(KitError::new(format!(
                "the KDM state was written with another schema version ({}); this build reads version {}",
                kdm_state.min_schema_version(),
                kdm_state.schema().schema_version
            )));
        }
        Self::from_kdm_state(kdm_state, blobs)
    }

    /// [`PhotoSession::open_snapshot`] of a KDM state already loaded (and checked to be of this
    /// schema version).
    pub fn from_kdm_state(mut kdm_state: KdmState, blobs: MemoryBlobs) -> Result<Self> {
        kdm_state.take_changed();
        let model = PhotoModel::load(&kdm_state, &blobs)?;
        let index = BlobIndex::build(&kdm_state);
        let mut session =
            Self { kdm_state, model, blobs, group: None, tiles: TileCache::default(), index, blob_log: Vec::new(), missing: BTreeSet::new() };
        session.index.collect_garbage(&mut session.blobs);
        session.harvest();
        Ok(session)
    }

    /// Opens the KDM state a host stored for a document (`stored`, its history) with the document's
    /// file (`file`, the content snapshot a `.kphoto` holds) taken into it
    /// (`kition_kit::session::take_file`): nothing when the stored KDM state has the file's version;
    /// the changes the file holds beyond it when the file's history reaches it; otherwise (the file
    /// was saved elsewhere) the file's state, written by object id as one `system` transaction.
    /// Refuses a file of another document. `blobs` must hold what both reference. With
    /// `keep_comments` (the file is unchanged since the KDM state was stored) the stored KDM state's
    /// comment threads and comments stay (`kition_kit::session::take_file_keeping_comments`): a
    /// commenter's live there alone, since a read-only document's file is never written (Kit UI
    /// protocol UI-R7).
    pub fn open_stored_with_file(stored: &[u8], file: &[u8], blobs: MemoryBlobs, keep_comments: bool) -> Result<Self> {
        let mut kdm_state = KdmState::load(PhotoModel::schema(), stored, ActorId::random()).map_err(kit_err)?;
        let from_file = KdmState::load_content(PhotoModel::schema(), file, ActorId::random()).map_err(kit_err)?;
        if !crate::same_schema(&kdm_state) || !crate::same_schema(&from_file) {
            return Err(KitError::new("the KDM state was written with another schema version"));
        }
        if keep_comments {
            kition_kit::session::take_file_keeping_comments(&mut kdm_state, &from_file)?;
        } else {
            kition_kit::session::take_file(&mut kdm_state, &from_file)?;
        }
        kdm_state.take_changed();
        let model = PhotoModel::load(&kdm_state, &blobs)?;
        let index = BlobIndex::build(&kdm_state);
        let mut session =
            Self { kdm_state, model, blobs, group: None, tiles: TileCache::default(), index, blob_log: Vec::new(), missing: BTreeSet::new() };
        session.index.collect_garbage(&mut session.blobs);
        session.harvest();
        Ok(session)
    }

    /// What a `.kphoto` holds of the KDM state: its content (`KdmState::content_snapshot`, kition-sdk
    /// data model 7.4: the state alone, no history, no version, no author), and the blobs that
    /// state references, which a package carries ([`crate::kphoto`]). The same state gives the
    /// same bytes, whoever saves it.
    pub fn content(&self) -> Result<Content> {
        let blobs =
            crate::state_blobs(&self.kdm_state).into_iter().filter_map(|hash| self.blobs.0.get(&hash).cloned().map(|bytes| (hash, bytes))).collect();
        Ok(Content { content: self.kdm_state.content_snapshot().map_err(kit_err)?, blobs })
    }

    /// The view: the document as of the last record, undo, redo or import.
    pub fn document(&self) -> &Document {
        &self.model.document
    }

    pub fn model(&self) -> &PhotoModel {
        &self.model
    }

    /// Replaces the view's document without writing anything: for the engine to keep the view
    /// equal to its own document after it put per-person state (the selection) back on it. The
    /// replicated content must already be what the view holds.
    pub fn set_view(&mut self, document: Document) {
        self.model.document = document;
    }

    /// Writes what differs between the view and `after` as one transaction of `origin`, then
    /// makes `after` the view. Answers how many undo steps that made (0 when nothing replicated
    /// changed, or when the transaction joined an undo group that is already a step). On failure
    /// nothing is written and the view is unchanged, so the next record writes the change again.
    pub fn record(&mut self, origin: &Origin, after: &Document) -> Result<u32> {
        let mut ids = self.model.layers.clone();
        let mut nodes = self.model.nodes.clone();
        let before = self.kdm_state.version();
        let mut sink = Sink::new(&mut self.blobs, &mut self.tiles);
        let model = &self.model;
        let result = self.kdm_state.transact(origin, |tx| {
            let wrote = write_changes_with(tx, &model.document, after, &mut ids, &mut nodes, &mut sink)?;
            // An edit stores the numbers the last read gave layers that do not store them, so
            // they last.
            Ok(wrote && write::store_numbers(tx, model.unstored())?)
        });
        let changed = self.kdm_state.take_changed();
        let stored = match result {
            Ok(stored) => stored,
            Err(error) => {
                self.index.collect_garbage(&mut self.blobs);
                return Err(kit_err(error));
            }
        };
        let moved = self.index.update(&self.kdm_state, &changed);
        self.model.adopt(after.clone(), ids, nodes);
        if stored {
            self.model.stored();
        }
        let wrote = self.kdm_state.version() != before;
        let scope = UndoScope::of(origin.kind).filter(|_| wrote);
        let steps = match &mut self.group {
            _ if scope.is_none() => 0,
            None => 1,
            Some(counted) if !*counted => {
                *counted = true;
                1
            }
            Some(_) => 0,
        };
        self.log_added(moved.added.iter().cloned());
        if let Some(scope) = scope {
            if steps == 1 {
                self.index.push_step(scope, moved);
            } else {
                self.index.join_step(scope, moved);
            }
        }
        self.index.collect_garbage(&mut self.blobs);
        Ok(steps)
    }

    /// Starts an undo group (ending any open one first): the transactions until
    /// [`PhotoSession::end_undo_group`] undo as one step.
    pub fn begin_undo_group(&mut self) -> Result<()> {
        self.end_undo_group();
        self.kdm_state.begin_undo_group().map_err(kit_err)?;
        self.group = Some(false);
        Ok(())
    }

    pub fn end_undo_group(&mut self) {
        self.kdm_state.end_undo_group();
        self.group = None;
    }

    /// Undoes this KDM state's last undo step in `scope` (never imports or repairs, and never the
    /// other scope's steps, KitModel 1.1 M12a), repairs the result and patches the view. Answers
    /// whether there was one, and the damage.
    pub fn undo_in(&mut self, scope: UndoScope) -> Result<(bool, Damage)> {
        self.step_in(scope, true).map(|(outcome, damage)| (outcome.is_done(), damage))
    }

    pub fn redo_in(&mut self, scope: UndoScope) -> Result<(bool, Damage)> {
        self.step_in(scope, false).map(|(outcome, damage)| (outcome.is_done(), damage))
    }

    /// Undoes (`undo`) or redoes this KDM state's last step of `scope`, repairs the result and
    /// patches the view. Answers which steps the KDM state took off its stack ([`UndoOutcome`]: the
    /// steps it passed over, with nothing left to change, and the one it took back), so a history
    /// kept beside it (the engine's) stays in step, and the damage.
    pub fn step_in(&mut self, scope: UndoScope, undo: bool) -> Result<(UndoOutcome, Damage)> {
        if !(if undo { self.can_undo_in(scope) } else { self.can_redo_in(scope) }) {
            return Ok((UndoOutcome::default(), Damage::None));
        }
        self.group = None;
        let outcome = if undo { self.kdm_state.undo_in(scope) } else { self.kdm_state.redo_in(scope) }.map_err(kit_err)?;
        let (damage, moved) = self.settle();
        if outcome.steps() > 0 {
            self.log_added(moved.added.iter().cloned());
            if undo {
                self.index.undone(scope, outcome.steps(), outcome.is_done(), moved);
            } else {
                self.index.redone(scope, outcome.steps(), outcome.is_done(), moved);
            }
        }
        self.index.collect_garbage(&mut self.blobs);
        Ok((outcome, damage?))
    }

    /// Takes a draft's changes (made on a fork of this KDM state, `KdmState::fork` of
    /// [`PhotoSession::snapshot`]) in as one change of `origin` with the repair of the merged
    /// state in it ([`in_step`], `KdmState::merge_changes_repaired`): one undo step of the person
    /// (KitModel M12a, also for an agent's `origin`; none for a `system` or `import` one), whose
    /// one undo gives back the exact state before the merge and whose redo the merged one. Edits
    /// made here since the draft was made are kept; two sides that painted different tiles of one
    /// layer both stay (each tile is its own key of the layer's `tiles` map, rule D4), the same
    /// tile painted on both is refused. Patches the view as an import does; add the draft's blobs
    /// first ([`PhotoSession::add_blobs`]). A refused merge changes nothing. A merge the repair
    /// takes back entirely changes nothing either. Answers the undo scope the step was recorded in
    /// (`None`: no step) and the damage.
    pub fn merge_changes(&mut self, bytes: &[u8], origin: &Origin) -> Result<(Option<UndoScope>, Damage)> {
        self.end_undo_group();
        let before = self.kdm_state.version();
        let merged = self.kdm_state.merge_changes_repaired(bytes, origin, in_step).map_err(kit_err)?;
        if self.kdm_state.version() == before {
            return Ok((None, Damage::None));
        }
        let changed = self.kdm_state.take_changed();
        Ok((merged.scope, self.took(merged.scope, &changed)?))
    }

    /// What merging a draft's changes would change in the document now, the repair included as
    /// [`PhotoSession::merge_changes`] runs it (`KdmState::compare_changes_repaired`), so a draft's
    /// preview is what accepting it gives. Nothing changes; refuses what the merge refuses.
    pub fn compare_changes(&self, bytes: &[u8]) -> Result<kition_kit::kdm::diff::StateDiff> {
        self.kdm_state.compare_changes_repaired(bytes, in_step).map_err(kit_err)
    }

    /// The canonical state merging a draft's changes would give, the repair included
    /// (`KdmState::merged_state_repaired`); nothing changes.
    pub fn merged_state(&self, bytes: &[u8]) -> Result<serde_json::Value> {
        self.kdm_state.merged_state_repaired(bytes, in_step).map_err(kit_err)
    }

    /// Writes the state `snapshot` holds (a snapshot, or the content of this document, as a host's
    /// checkpoint keeps it) over the document as one change of `origin`, keyed by object id
    /// (`kition_kit::session::write_state`), the repair ([`in_step`]) in it: one undo step of
    /// `origin`'s scope whose undo gives back the exact state before. Nothing changes (no change,
    /// no step, the version stays) when the states are equal or the repair takes back all the
    /// restore wrote. Add the snapshot's blobs first. Refuses another document's snapshot and one of
    /// another schema version. Answers the undo scope of the step (`None`: no step) and the damage.
    pub fn restore_state(&mut self, snapshot: &[u8], origin: &Origin) -> Result<(Option<UndoScope>, Damage)> {
        let schema = <PhotoModel as KitModel>::schema();
        let loaded = KdmState::load(Arc::clone(&schema), snapshot, self.kdm_state.actor()).map_err(kit_err)?;
        if loaded.doc_id() != self.kdm_state.doc_id() {
            return Err(kit_err(KdmError::WrongDocument { expected: self.kdm_state.doc_id().to_string(), found: loaded.doc_id().to_string() }));
        }
        if !crate::same_schema(&loaded) {
            return Err(KitError::new("the saved state was written with another schema version"));
        }
        self.end_undo_group();
        let (now, then) = (kition_kit::session::state(&self.kdm_state)?, kition_kit::session::state(&loaded)?);
        if now == then {
            return Ok((None, Damage::None));
        }
        let changed: BTreeSet<ObjectId> =
            now.keys().chain(then.keys()).filter(|id| now.get(*id) != then.get(*id)).map(ObjectId::from_string).collect();
        let mut kit_error = None;
        let result = self.kdm_state.transact_unless_unchanged(origin, |tx| {
            kition_kit::session::write_state(tx, &schema, &now, &then).map_err(|error| {
                let message = error.to_string();
                kit_error = Some(error);
                KdmError::Engine(message)
            })?;
            in_step(tx, &changed)
        });
        let ((), wrote) = match (result, kit_error) {
            (_, Some(error)) => return Err(error),
            (result, None) => result.map_err(kit_err)?,
        };
        if !wrote {
            return Ok((None, Damage::None));
        }
        let scope = UndoScope::of(origin.kind);
        let changed = self.kdm_state.take_changed();
        Ok((scope, self.took(scope, &changed)?))
    }

    /// Brings the comment threads in line with the comments part the host stored
    /// ([`kition_kit::comments::reconciled`], `reconcileComments`): a PSD or `.kphoto` holds its
    /// comments, so its part is a mirror and only gives back the user ids the file cannot hold
    /// (authors', mentioned people's), by comment id. One `system` change labelled `comments`, no
    /// undo step; nothing changes when they already agree.
    pub fn reconcile_comments(&mut self, part: &kition_kit::kdm::comments_part::KitionComments) -> Result<Damage> {
        let schema = <PhotoModel as KitModel>::schema();
        let now = kition_kit::session::state(&self.kdm_state)?;
        let then = kition_kit::comments::reconciled(&now, &schema, part)?;
        if now == then {
            return Ok(Damage::None);
        }
        self.end_undo_group();
        let changed: BTreeSet<ObjectId> =
            now.keys().chain(then.keys()).filter(|id| now.get(*id) != then.get(*id)).map(ObjectId::from_string).collect();
        let mut kit_error = None;
        let result = self.kdm_state.transact_unless_unchanged(&Origin::system("comments"), |tx| {
            kition_kit::session::write_state(tx, &schema, &now, &then).map_err(|error| {
                let message = error.to_string();
                kit_error = Some(error);
                KdmError::Engine(message)
            })?;
            in_step(tx, &changed)
        });
        let ((), wrote) = match (result, kit_error) {
            (_, Some(error)) => return Err(error),
            (result, None) => result.map_err(kit_err)?,
        };
        if !wrote {
            return Ok(Damage::None);
        }
        let changed = self.kdm_state.take_changed();
        self.took(None, &changed)
    }

    /// Gives the threads of a document opened from a PSD what its notes cannot hold, from the
    /// comments part the host stored with it ([`crate::comments::given_back`]): the layers, area,
    /// quote and label of their anchors, whether they are resolved, and their replies apart. One
    /// `system` change labelled `comments`, no undo step; nothing changes when they already agree,
    /// and the file decides which threads there are and what they say.
    pub fn restore_threads(&mut self, part: &kition_kit::kdm::comments_part::KitionComments) -> Result<Damage> {
        let now = crate::comments::read(&self.kdm_state).map_err(kit_err)?;
        let objects: std::collections::HashMap<u64, String> = {
            let ids = self.model().ids();
            self.document().walk().into_iter().filter_map(|(_, _, layer)| Some((layer.id.0, ids.object(layer.id)?.as_str().to_owned()))).collect()
        };
        let known = |id: &str| objects.values().any(|object| object == id);
        let then = crate::comments::given_back(&now, part, known, |number| objects.get(&number).cloned());
        if now == then {
            return Ok(Damage::None);
        }
        self.end_undo_group();
        let ids = |threads: &[kition_photo_doc::CommentThread]| -> Vec<ObjectId> {
            threads
                .iter()
                .flat_map(|thread| std::iter::once(&thread.id).chain(thread.comments.iter().map(|comment| &comment.id)))
                .map(ObjectId::from_string)
                .collect()
        };
        let changed: BTreeSet<ObjectId> = ids(&now).into_iter().chain(ids(&then)).collect();
        let ((), wrote) = self
            .kdm_state
            .transact_unless_unchanged(&Origin::system("comments"), |tx| {
                crate::comments::write_changes(tx, &now, &then)?;
                in_step(tx, &changed)
            })
            .map_err(kit_err)?;
        if !wrote {
            return Ok(Damage::None);
        }
        let changed = self.kdm_state.take_changed();
        self.took(None, &changed)
    }

    /// After a merge or a restore that wrote `changed` as one step of `scope` (`None`: no step):
    /// the blob index and log follow, the blobs added for it are kept by the step, and the view
    /// is patched.
    fn took(&mut self, scope: Option<UndoScope>, changed: &BTreeSet<ObjectId>) -> Result<Damage> {
        let moved = self.index.update(&self.kdm_state, changed);
        self.log_added(moved.added.iter().cloned());
        if let Some(scope) = scope {
            self.index.push_step(scope, moved);
        }
        self.index.imported();
        self.index.collect_garbage(&mut self.blobs);
        self.refresh(changed)
    }

    /// Whether `scope` has an undo step to take: one of this KDM state's, not trimmed by
    /// [`PhotoSession::retain_steps`].
    pub fn can_undo_in(&self, scope: UndoScope) -> bool {
        self.kdm_state.can_undo_in(scope) && self.index.undo_steps(scope) > 0
    }

    pub fn can_redo_in(&self, scope: UndoScope) -> bool {
        self.kdm_state.can_redo_in(scope) && self.index.redo_steps(scope) > 0
    }

    /// Keeps only the newest `undo` undo steps and the next `redo` redo steps of `scope` reachable
    /// (the history's own limit) and drops the blobs only older steps needed. The KDM state has no
    /// limit of its own on its undo stack; past this one the steps are refused here, and what
    /// the KDM state still holds of them is a few small references, not pixels.
    pub fn retain_steps(&mut self, scope: UndoScope, undo: usize, redo: usize) {
        self.index.retain(scope, undo, redo);
        self.index.collect_garbage(&mut self.blobs);
        let blobs = &self.blobs;
        self.blob_log.retain(|(_, hashes)| hashes.iter().any(|hash| blobs.0.contains_key(hash)));
    }

    /// Undo and redo steps of `scope` reachable, as [`PhotoSession::retain_steps`] left them.
    pub fn steps(&self, scope: UndoScope) -> (usize, usize) {
        (self.index.undo_steps(scope), self.index.redo_steps(scope))
    }

    /// Imports remote or stored changes (ending any open undo group first, so it stays one
    /// step), repairs the merged state and patches the view.
    ///
    /// Refused changes change nothing (KitAgent A18: a failed call leaves the document as it
    /// was): ones the KDM state refuses itself (it then changes nothing), and ones the view cannot
    /// read or the repair cannot mend (a field set to a value the engine has no meaning for). For
    /// those, the KDM state is put back as it was before the import (`KdmState::fork_at`, inside the
    /// session's own log); that clears its undo and redo steps ([`ImportError::steps_cleared`]).
    pub fn import_changes(&mut self, bytes: &[u8]) -> std::result::Result<Damage, ImportError> {
        self.end_undo_group();
        let before = self.kdm_state.version();
        let view = (self.model.document.clone(), self.model.layers.clone(), self.model.nodes.clone());
        if let Err(error) = self.kdm_state.import_changes(bytes) {
            return Err(ImportError { error: kit_err(error), steps_cleared: false, damaged: false });
        }
        let (damage, moved) = self.settle();
        let damage = match damage {
            Ok(damage) => damage,
            Err(error) => {
                let damaged = !self.restore(&before, view);
                return Err(ImportError { error, steps_cleared: true, damaged });
            }
        };
        self.log_added(moved.added.iter().cloned());
        self.index.imported();
        self.index.collect_garbage(&mut self.blobs);
        Ok(damage)
    }

    /// Ordered submissions carry the repair on their agreed lineage. Refresh only a changed
    /// screen. Starting or acknowledging a prefix must leave the editor and its gesture alone.
    pub fn apply_live(&mut self, request: LiveRequest) -> Result<Damage> {
        let changed = request.apply(&mut self.kdm_state, in_step).map_err(kit_err)?;
        let mut dirty = self.kdm_state.take_changed();
        dirty.extend(changed);
        if dirty.is_empty() {
            return Ok(Damage::None);
        }
        let moved = self.index.update(&self.kdm_state, &dirty);
        self.log_added(moved.added.iter().cloned());
        let damage = self.refresh(&dirty)?;
        self.index.imported();
        self.index.collect_garbage(&mut self.blobs);
        Ok(damage)
    }

    /// Puts the session back as it was at `before` with the view `view`, after an import it
    /// refused: the KDM state holds the state at `before` under the same actor and on the same line
    /// of changes, without undo or redo steps. Answers whether it could (`before` is in the
    /// session's log).
    fn restore(&mut self, before: &Version, view: (Document, kition_kit::session::IdMap<kition_photo_doc::LayerId>, Nodes)) -> bool {
        let Ok(kdm_state) = self.kdm_state.fork_at(before, self.kdm_state.actor()) else { return false };
        self.kdm_state = kdm_state;
        self.group = None;
        let (document, layers, nodes) = view;
        self.model.adopt(document, layers, nodes);
        self.index = BlobIndex::build(&self.kdm_state);
        self.index.collect_garbage(&mut self.blobs);
        true
    }

    /// The blobs a peer at `since` needs to reach this session's current state: the
    /// deduplicated hashes [`PhotoSession::blob_log`] logged for a version `since` does not
    /// already include ([`Version::includes`]), filtered to blobs still in the store. An empty
    /// (zero) `since` instead answers every blob the *current* state references: the session's
    /// creating transaction (and a snapshot's) is never logged, so a peer starting from nothing
    /// needs this, not the log.
    pub fn blobs_since(&self, since: &Version) -> Vec<(String, Arc<[u8]>)> {
        if *since == Version::empty() {
            return self.index.referenced().into_iter().filter_map(|hash| self.blobs.0.get(&hash).cloned().map(|bytes| (hash, bytes))).collect();
        }
        let mut seen = BTreeSet::new();
        let mut out = Vec::new();
        for (version, hashes) in &self.blob_log {
            if since.includes(version) {
                continue;
            }
            for hash in hashes {
                if seen.insert(hash.clone())
                    && let Some(bytes) = self.blobs.0.get(hash)
                {
                    out.push((hash.clone(), bytes.clone()));
                }
            }
        }
        out
    }

    /// Appends a log entry for the hashes an operation added, at the version right after it
    /// (see [`PhotoSession::blob_log`]); does nothing if `added` is empty.
    fn log_added(&mut self, added: impl IntoIterator<Item = String>) {
        let added: Vec<String> = added.into_iter().collect();
        if !added.is_empty() {
            self.blob_log.push((self.kdm_state.version(), added));
        }
    }

    pub fn export_changes(&self, since: &Version) -> Result<Vec<u8>> {
        self.kdm_state.export_changes(since).map_err(kit_err)
    }

    pub fn version(&self) -> Version {
        self.kdm_state.version()
    }

    pub fn snapshot(&self) -> Result<Vec<u8>> {
        self.kdm_state.snapshot().map_err(kit_err)
    }

    pub fn state_hash(&self) -> Result<String> {
        self.kdm_state.state_hash().map_err(kit_err)
    }

    /// The KDM state alone.
    pub(crate) fn into_kdm_state(self) -> KdmState {
        self.kdm_state
    }

    pub fn kdm_state(&self) -> &KdmState {
        &self.kdm_state
    }

    /// The blobs the KDM state's tiles and embedded data reference.
    pub fn blobs(&self) -> &MemoryBlobs {
        &self.blobs
    }

    /// Adds blobs (from a peer, before importing its changes): kept until the next import.
    pub fn add_blobs(&mut self, blobs: &MemoryBlobs) {
        for (hash, bytes) in &blobs.0 {
            self.blobs.0.entry(hash.clone()).or_insert_with(|| bytes.clone());
        }
        self.index.protect(blobs.0.keys().cloned());
    }

    /// As `KitSession`'s: repairs what changed in a `system` transaction (not an undo step), then
    /// patches the view with both; the view follows the KDM state even if the repair fails. Also
    /// answers which blobs that moved (the blob index is updated either way).
    fn settle(&mut self) -> (Result<Damage>, Moved) {
        let mut changed = self.kdm_state.take_changed();
        let repaired = if changed.is_empty() {
            Ok(())
        } else {
            let mut kit_error = None;
            let result = self.kdm_state.transact(&Origin::system("repair"), |tx: &mut Tx<'_>| {
                PhotoModel::validate(tx, &changed).map(|_| ()).map_err(|error| {
                    let message = error.to_string();
                    kit_error = Some(error);
                    KdmError::Engine(message)
                })
            });
            match (result, kit_error) {
                (_, Some(error)) => Err(error),
                (result, None) => result.map_err(kit_err),
            }
            .and_then(|()| store_missing_numbers(&mut self.kdm_state))
        };
        changed.extend(self.kdm_state.take_changed());
        let moved = self.index.update(&self.kdm_state, &changed);
        let damage = self.refresh(&changed).and_then(|damage| repaired.map(|()| damage));
        (damage, moved)
    }

    fn refresh(&mut self, changed: &BTreeSet<ObjectId>) -> Result<Damage> {
        if changed.is_empty() {
            return Ok(Damage::None);
        }
        let blobs: &dyn BlobSource = &self.blobs;
        let damage = match self.model.apply(&self.kdm_state, changed, blobs) {
            Ok(damage) => Ok(damage),
            Err(_) => self.model.reload(&self.kdm_state, blobs).map(|()| Damage::Full),
        };
        self.harvest();
        damage
    }

    /// Takes what the reads since the last call found no bytes for into [`PhotoSession::missing`].
    fn harvest(&mut self) {
        self.missing.extend(crate::asset::take_missing());
        let blobs = &self.blobs;
        self.missing.retain(|hash| !blobs.0.contains_key(hash));
    }

    /// The hashes of the assets the current state names whose bytes the session was not given
    /// (a collaborator's new tiles, a document opened from its content): the editor reads them
    /// from the host's store and hands them over ([`PhotoSession::add_asset`]).
    pub fn wanted_assets(&self) -> Vec<String> {
        self.missing.iter().filter(|hash| self.index.is_referenced(hash)).cloned().collect()
    }

    /// Whether writing `after` would take pixels the session never received: the tiles it lacks read
    /// as empty, so an edit over them, a change of the whole image's shape, or one that rewrites or
    /// drops what holds them would store that emptiness in their place. Without missing tiles it
    /// answers at once.
    pub fn overwrites_missing(&self, after: &Document) -> Result<bool> {
        let wanted: BTreeSet<String> = self.wanted_assets().into_iter().collect();
        if wanted.is_empty() {
            return Ok(false);
        }
        let named = self.index.objects_naming(&wanted);
        let lacks_tiles = |object: &ObjectId| self.lacks_tiles(object, &named, &wanted);
        let part = |object: &ObjectId, field: &str| -> Option<ObjectId> {
            self.kdm_state.get(object, field).ok().and_then(|id| id.as_str().map(ObjectId::from_string))
        };
        let before = &self.model.document;
        let reshaped = before.size != after.size || before.mode != after.mode || before.depth != after.depth;
        let merged = gains_pixels(before, after);
        for (_, _, layer) in before.walk() {
            let Some(object) = self.model.layers.object(layer.id) else { continue };
            let lacks = self.lacks_pixels(layer, object, &named, &wanted)?;
            let mask_lacks = part(object, "mask").map_or(Ok(false), |surface| lacks_tiles(&surface))?;
            let Some(now) = after.layer(layer.id) else {
                // Deleted with what it lacks, or merged into others without it.
                if (lacks || mask_lacks) && merged {
                    return Ok(true);
                }
                continue;
            };
            let repainted = match (&layer.content, &now.content) {
                (LayerContent::Raster(old), LayerContent::Raster(new)) => old != new,
                (old, new) => std::mem::discriminant(old) != std::mem::discriminant(new),
            };
            let remasked = match (&layer.mask, &now.mask) {
                (Some(old), Some(new)) => old.surface != new.surface,
                // Applied to the pixels, not deleted.
                (Some(_), None) => repainted,
                (None, _) => false,
            };
            if lacks && (reshaped || repainted) || mask_lacks && (reshaped || remasked) {
                return Ok(true);
            }
            let refilmed = match (&layer.video, &now.video) {
                (Some(old), new) => new.as_ref().is_none_or(|new| new.frames != old.frames),
                (None, _) => false,
            };
            if reshaped || refilmed {
                for frame in self.kdm_state.list(object, "frames").map_err(kit_err)? {
                    if lacks_tiles(&frame)? {
                        return Ok(true);
                    }
                }
            }
        }
        // One changed channel writes them all again.
        if reshaped || before.channels != after.channels {
            for channel in self.kdm_state.list(&crate::image_id(), "channels").map_err(kit_err)? {
                if part(&channel, "surface").map_or(Ok(false), |surface| lacks_tiles(&surface))? {
                    return Ok(true);
                }
            }
        }
        Ok(false)
    }

    /// Whether some of the pixels of layer `id` have not arrived: a filter would take the blanks in
    /// their place for the picture.
    pub fn layer_lacks_pixels(&self, id: LayerId) -> Result<bool> {
        let wanted: BTreeSet<String> = self.wanted_assets().into_iter().collect();
        let Some((layer, object)) = self.model.document.layer(id).zip(self.model.layers.object(id)).filter(|_| !wanted.is_empty()) else {
            return Ok(false);
        };
        self.lacks_pixels(layer, object, &self.index.objects_naming(&wanted), &wanted)
    }

    /// Whether the content of `layer`, kept as `object`, names one of the `wanted` assets.
    fn lacks_pixels(&self, layer: &Layer, object: &ObjectId, named: &BTreeSet<ObjectId>, wanted: &BTreeSet<String>) -> Result<bool> {
        match &layer.content {
            LayerContent::Raster(_) => self.lacks_tiles(object, named, wanted),
            LayerContent::Smart(_) => Ok(named.contains(object)),
            _ => Ok(false),
        }
    }

    /// Whether a tile of `object` is one of the `wanted` assets. An object also names assets that are
    /// no pixels (a layer's kept PSD blocks).
    fn lacks_tiles(&self, object: &ObjectId, named: &BTreeSet<ObjectId>, wanted: &BTreeSet<String>) -> Result<bool> {
        if !named.contains(object) {
            return Ok(false);
        }
        let mut hashes = Vec::new();
        for (_, tile) in self.kdm_state.map_entries(object, "tiles").map_err(kit_err)? {
            crate::asset::collect(&tile, &mut hashes);
        }
        Ok(hashes.iter().any(|hash| wanted.contains(hash)))
    }

    /// Every asset the current state names whose bytes the session has, with its type (a tile's
    /// codec, or opaque bytes), sorted by hash: the editor keeps each in the host's store.
    pub fn assets(&self) -> Vec<(String, &'static str)> {
        let mut out: Vec<(String, &'static str)> = self
            .index
            .referenced()
            .into_iter()
            .filter_map(|hash| {
                let bytes = self.blobs.0.get(&hash)?;
                // A tile is zstd-encoded samples; nothing else the image keeps starts with zstd's magic.
                let mime = if bytes.starts_with(&[0x28, 0xb5, 0x2f, 0xfd]) { crate::asset::TILE_MIME } else { "application/octet-stream" };
                Some((hash, mime))
            })
            .collect();
        out.sort();
        out
    }

    /// The bytes of the asset `hash`, when the session has them.
    pub fn asset_bytes(&self, hash: &str) -> Option<Arc<[u8]>> {
        self.blobs.0.get(hash).cloned()
    }

    /// Gives the session an asset's bytes, read from the host's store (not an edit): the objects
    /// the view read without them are read again. Answers what changed on screen.
    pub fn add_asset(&mut self, hash: &str, bytes: Arc<[u8]>) -> Result<Damage> {
        self.add_assets(vec![(hash.to_owned(), bytes)])
    }

    /// [`PhotoSession::add_asset`] for many at once: what showed without them is read again once,
    /// not once per asset (a layer's tiles arrive together).
    pub fn add_assets(&mut self, assets: Vec<(String, Arc<[u8]>)>) -> Result<Damage> {
        let mut arrived = BTreeSet::new();
        for (hash, bytes) in assets {
            self.blobs.0.entry(hash.clone()).or_insert(bytes);
            if self.missing.remove(&hash) {
                arrived.insert(hash);
            } else {
                // Bytes that come before the change naming them (the host's store answered
                // first): kept until the next import takes it.
                self.index.protect([hash]);
            }
        }
        if arrived.is_empty() {
            return Ok(Damage::None);
        }
        let objects = self.index.objects_naming(&arrived);
        self.refresh(&objects)
    }
}

/// Whether any layer of `after` holds pixels it does not hold in `before`: a layer that goes while
/// others take pixels was merged into them, not deleted.
fn gains_pixels(before: &Document, after: &Document) -> bool {
    after.walk().iter().any(|(_, _, layer)| match (&layer.content, before.layer(layer.id).map(|old| &old.content)) {
        (LayerContent::Raster(new), Some(LayerContent::Raster(old))) => new != old,
        (LayerContent::Raster(new), _) => new.tiles().next().is_some(),
        (LayerContent::Smart(new), old) => !matches!(old, Some(LayerContent::Smart(old)) if old.source == new.source),
        _ => false,
    })
}

/// What a save writes of the KDM state ([`PhotoSession::content`]).
pub struct Content {
    /// The content (`content.json`).
    pub content: Vec<u8>,
    /// The blobs its state references (that the session holds).
    pub blobs: Vec<(String, Arc<[u8]>)>,
}

/// The repair as a draft's merge or a restore runs it inside its own change and undo step
/// (`KdmState::merge_changes_repaired`, `compare_changes_repaired`, `merged_state_repaired`, the
/// restore's transaction): [`KitModel::validate`] (a mask or channel naming a surface gone since)
/// and the number every read gives each layer that stores none (one the draft made through the
/// object model), so one undo gives back the exact state before and the preview of a draft is
/// what accepting it gives.
fn in_step(tx: &mut Tx<'_>, changed: &BTreeSet<ObjectId>) -> std::result::Result<(), KdmError> {
    PhotoModel::validate(tx, changed).map_err(|error| KdmError::Engine(error.to_string()))?;
    let numbers = read::number_repairs(&*tx)?;
    write::store_numbers(tx, &numbers)?;
    Ok(())
}

/// Stores, in a `system` transaction labelled `repair` (no undo step), the number every read gives
/// each layer that stores none ([`read::number_repairs`]); writes nothing when every layer stores
/// one. A function of the KDM state's state, as every repair, so every KDM state writes the same.
fn store_missing_numbers(kdm_state: &mut KdmState) -> Result<()> {
    let numbers = read::number_repairs(kdm_state).map_err(kit_err)?;
    if !numbers.is_empty() {
        kdm_state.transact(&Origin::system("repair"), |tx| write::store_numbers(tx, &numbers).map(|_| ())).map_err(kit_err)?;
    }
    Ok(())
}
