//! Kition's collaboration members (engine contract 2): the document as
//! a KDM state.
//!
//! The engine keeps its own `Session` (lazy KDM state creation, blob GC, per-person undo on the
//! KDM state), not a `kition_kit::session::KitSession`, so `kition_kit::export_kit_session!` does
//! not apply here; these members are added by hand with the exact JS names and shapes
//! `kition-sdk`'s `session::web` gives (`crates/kition-kit/src/session/web.rs`), so Kition's
//! host code is the same for every kit. The wasm bindings live in [`crate::web`].
//!
//! A change carries no bytes (H3, H4): every tile and every other binary the image names is an
//! asset the host keeps (`kition-asset:<sha256>`, the kit asset standard), so the blob bundles of
//! the SDK's contract (`blobs`, `blobsSince`, `addBlobs`) are always empty. The editor keeps the
//! image's new assets in the host's store ([`PhotoDocument::new_assets`],
//! [`PhotoDocument::asset_bytes`]) and hands the engine the bytes it lacks
//! ([`PhotoDocument::wanted_assets`], [`PhotoDocument::add_asset`]).

use std::sync::Arc;

use kition_kit::kdm::Schema;
use kition_kit::kdm::asset::{AssetRef, asset_hash_of, asset_ref};
use kition_kit::kdm::tool_ids::ToolIds;
use kition_kit::session::KitModel;
use kition_kit::session::model::{Exchange, KdmStatePort};
use kition_kit::{KitCommand, KitDocument};
use kition_photo_engine::comments_cmds::{comment_id, thread_id};
use kition_photo_engine::doc::Document;
use kition_photo_engine::kdm_model::PhotoModel;
use kition_photo_engine::{Damage, MemoryBlobs, Origin, UndoScope, Version};
use serde_json::{Value, json};

use crate::PhotoDocument;

impl PhotoDocument {
    /// Opens a file with the KDM state a host stored for it (its history; the Kit UI protocol's
    /// `kdm_state` capability): the document is the KDM state's, so it keeps its KDM identity across
    /// saves. A format that cannot carry a KDM state (PSD) opens on the stored KDM state with what the
    /// file holds written over it as one `import` change, nothing when the file is the one the
    /// KDM state was saved with (the host hands the KDM state over whatever the file's stamp, UI-R1).
    /// A `.kphoto` holds the document's content
    /// (its content snapshot, no history): when it is the same document, the file is taken into
    /// the stored KDM state (`kition_kit::session::take_file`: nothing, the changes it holds beyond
    /// the KDM state, or its state by object id when it was saved elsewhere). A KDM state that does
    /// not open (damaged, another schema) is ignored and the file opens as [`KitDocument::open`]
    /// opens it. The file wins in the comments too: [`Self::open_with_kdm_state_keeping`] keeps the
    /// stored ones when the file is unchanged since.
    pub fn open_with_kdm_state(name: &str, bytes: &[u8], snapshot: &[u8], blobs: &[u8]) -> Result<Self, String> {
        Self::open_with_kdm_state_keeping(name, bytes, snapshot, blobs, false)
    }

    /// [`Self::open_with_kdm_state`], with `file_unchanged` (the frame's `fileUnchanged`, the fifth
    /// argument of `openWithKdmState`): the file is as it was when the KDM state was stored, so the
    /// KDM state's comment threads and comments are the document's and stay. A commenter's live
    /// there alone, since a read-only document's file is never written (Kit UI protocol UI-R7). A
    /// `.kphoto` is taken in with `kition_kit::session::take_file_keeping_comments`; a PSD is not
    /// read again (the stored KDM state holds what it holds, plus the comments). A file changed
    /// since wins whole, its comments with it.
    pub fn open_with_kdm_state_keeping(name: &str, bytes: &[u8], snapshot: &[u8], blobs: &[u8], file_unchanged: bool) -> Result<Self, String> {
        let mut read = FileRead::default();
        let restored = decode_assets(blobs).and_then(|handed| {
            let mut session = crate::new_session();
            // The new document is the active one, as after `open`, and is saved to `name`.
            let file = kition_photo_engine::kition_photo_bridge::embedded_bundle(bytes).ok().flatten();
            let carried = file.is_some();
            match file {
                Some(mut file) => {
                    file.blobs.0.extend(handed.0);
                    session.open_stored_with_file(snapshot, file, name, file_unchanged).map_err(|error| error.to_string())?;
                }
                None => {
                    // A PSD brings its own pixels: the bytes of the tiles it decodes to, so the
                    // stored KDM state shows what the file holds before the host's store answers.
                    read = file_read(name, bytes);
                    let mut assets = std::mem::take(&mut read.assets);
                    assets.0.extend(handed.0);
                    session.open_snapshot(snapshot, assets, name).map_err(|error| error.to_string())?;
                }
            }
            if let Some(state) = session.active_mut() {
                state.path = Some(name.to_owned());
                if let Some(doc) = &read.doc {
                    state.keep_rendered(doc);
                }
            }
            Ok((session, carried))
        });
        let Ok((session, carried)) = restored else { return Self::open(name, bytes) };
        let mut opened = Self::saved_as(session, name);
        opened.hold_unread(&read.unread);
        // A PSD carries no KDM state: the host hands back the stored one whatever the file's stamp
        // (UI-R1), and the file is the document. The file the KDM state was saved with saves to the
        // same bytes, and changes nothing; any other is taken in as one `import` change (reading
        // a PSD back is not exact for every layer, so its content is compared as the saved bytes).
        // A file unchanged since the KDM state was stored is the KDM state's, whose comments stay.
        if !carried && !file_unchanged && opened.written_as(name).ok().as_deref() != Some(bytes) {
            let file = Self::open(name, bytes)?;
            // The comment threads the file still holds as the stored KDM state has them keep what
            // their notes cannot hold (their layers, area, quote, label and replies).
            let mut fresh = (*file.state()?.doc).clone();
            if let Ok(stored) = opened.state() {
                kition_photo_io::annotations_map::keep_stored_threads(&stored.doc.comments, &mut fresh.comments);
            }
            let taken = match (opened.session.reconcile_reread(&fresh), opened.session.active_mut()) {
                (Ok(()), Some(state)) => {
                    // What it took is the file's own content: nothing to save.
                    state.saved_to(name.to_owned());
                    true
                }
                _ => false,
            };
            if !taken {
                return Ok(file);
            }
        }
        Ok(opened)
    }

    /// Whether the document has made its KDM state yet: it makes one lazily, on the first shared
    /// edit or when asked for it ([`PhotoDocument::version`] and the rest).
    pub fn has_kdm_state(&self) -> bool {
        self.state().is_ok_and(|state| state.kdm().is_some())
    }

    /// The active document's KDM state version (empty before it has made one).
    pub fn version(&mut self) -> Result<Vec<u8>, String> {
        Ok(self.session.version().map_err(|error| error.to_string())?.encode())
    }

    /// The active document's changes since `since` (empty bytes: every change).
    pub fn export_changes(&mut self, since: &[u8]) -> Result<Vec<u8>, String> {
        let since = if since.is_empty() { Version::empty() } else { Version::decode(since).map_err(|error| error.to_string())? };
        self.session.export_changes(&since).map_err(|error| error.to_string())
    }

    /// Imports a peer's (or stored) changes; add their blobs first with
    /// [`PhotoDocument::add_blobs`]. Answers what went stale on screen.
    pub fn import_changes(&mut self, bytes: &[u8]) -> Result<Damage, String> {
        use kition_kit::kdm::live_port::LiveRequest;
        if let Some(request) = LiveRequest::from_import(bytes) {
            let receive = matches!(request, LiveRequest::Receive(..));
            let person = receive.then(|| self.take_editor_state());
            let damage = self.session.apply_live(request).map_err(|e| e.to_string())?;
            self.received_view = person;
            if receive {
                self.follow_live_stroke();
            }
            return Ok(damage);
        }
        self.session.import_changes(bytes).map_err(|error| error.to_string())
    }

    /// The active document's KDM state as a snapshot, for a peer to open as a new KDM state of the
    /// same document ([`PhotoDocument::open`\]'ing the saved bytes does the same for a `.kphoto`).
    pub fn snapshot(&mut self) -> Result<Vec<u8>, String> {
        self.session.snapshot().map_err(|error| error.to_string())
    }

    /// Undoes the active document's last local step on its KDM state. `done` is `false`, not an
    /// error, when there is nothing to undo.
    pub fn undo(&mut self) -> Result<(bool, Damage), String> {
        let done = self.session.undo();
        Ok((done, if done { self.step_damage()? } else { Damage::None }))
    }

    pub fn redo(&mut self) -> Result<(bool, Damage), String> {
        let done = self.session.redo();
        Ok((done, if done { self.step_damage()? } else { Damage::None }))
    }

    /// The damage of the step [`PhotoDocument::undo`] or [`PhotoDocument::redo`] just took:
    /// `last_damage`'s rect, or everything changed when it did not track one exactly.
    fn step_damage(&self) -> Result<Damage, String> {
        let state = self.state()?;
        Ok(match state.last_damage {
            None => Damage::Full,
            Some(rect) => Damage::Rects(vec![[rect.x0, rect.y0, rect.x1, rect.y1]]),
        })
    }

    pub fn can_undo(&self) -> bool {
        self.session.is_enabled("edit.undo")
    }

    pub fn can_redo(&self) -> bool {
        self.session.is_enabled("edit.redo")
    }

    /// Runs a command as `origin` (a person, an agent): the KDM state records it as theirs, and it
    /// undoes as that KDM state's own step. Contract 1's [`KitDocument::execute`](kition_kit::KitDocument::execute)
    /// is this with the local person.
    pub fn execute_as(&mut self, command: &str, params: Value, origin: &Origin) -> Result<Value, String> {
        self.run(command, params, Some(origin))
    }

    /// Takes an agent's draft (its changes since it was made from [`PhotoDocument::snapshot`]) in
    /// as one undo step of the person who accepts it (`mergeChanges`, as `export_kit_session!`
    /// answers it; KitModel M12a: the person's step even for an agent's `origin`, which is what the
    /// host passes): the image follows, the person's one Undo takes the whole draft back and keeps
    /// what they did meanwhile, and the History panel lists the step as "Merge Draft". Edits on
    /// different tiles of one layer both stay; one tile painted on both sides is refused, naming
    /// the layer and the tile. Add the draft's blobs first ([`PhotoDocument::add_blobs`]). Answers
    /// `{"damage", "summary", "scope"}`: `summary` what the merge and its repair changed
    /// (`StateDiff`, read only at the objects they wrote, `KdmState::diff_since`), `scope` the undo
    /// scope of its step (`"person"`, `null` when it changed nothing). A refused merge changes
    /// nothing and fails with the KDM's message.
    pub fn merge_changes(&mut self, bytes: &[u8], origin: &Origin) -> Result<Value, String> {
        let since = self.session.version().map_err(|error| error.to_string())?;
        let scope = self.session.merge_changes(bytes, origin).map_err(|error| error.to_string())?;
        let kdm_state = self.state()?.kdm().ok_or("the document left its KDM state")?.kdm_state();
        let summary = kdm_state.diff_since(&since).map_err(|error| error.to_string())?;
        let damage = if kdm_state.version() == since { Damage::None } else { Damage::Full };
        Ok(json!({ "damage": damage, "summary": summary.to_json(), "scope": scope.map(UndoScope::as_str) }))
    }

    /// What merging a draft's changes would change in the image now, as `StateDiff` JSON, the
    /// repair included as [`PhotoDocument::merge_changes`] runs it (the draft's preview is what
    /// accepting it gives); nothing changes. Refuses what the merge refuses.
    pub fn compare_changes(&self, bytes: &[u8]) -> Result<Value, String> {
        let kdm = self.state()?.kdm().ok_or("the image has no KDM state, so no draft of it")?;
        Ok(kdm.compare_changes(bytes).map_err(|error| error.to_string())?.to_json())
    }

    /// Writes the state a saved version holds (`snapshot`: a KDM snapshot or this document's
    /// content, as a host's checkpoint keeps it; the Kit UI protocol's `kdmState/restore`) over the
    /// image as one undo step of `origin`'s scope, labelled "Restore Version", whose Undo gives back
    /// the exact image before. Nothing changes when the image already holds it. Add the snapshot's
    /// blobs first. Another document's snapshot is refused. Answers the damage.
    pub fn restore_state(&mut self, snapshot: &[u8], origin: &Origin) -> Result<Damage, String> {
        let since = self.session.version().map_err(|error| error.to_string())?;
        self.session.restore_state(snapshot, origin).map_err(|error| error.to_string())?;
        let changed = self.session.version().map_err(|error| error.to_string())? != since;
        Ok(if changed { Damage::Full } else { Damage::None })
    }

    /// What changed since the version `since` (empty bytes: since the KDM state began), a receipt as
    /// `export_kit_session!`'s `changesSince` answers it: `{"changes": StateDiff}`, or `{"changes":
    /// null, "unavailable": "<why>"}` when the KDM state's log does not hold `since` (or the image has
    /// no KDM state yet), never an empty change set in its place.
    pub fn changes_since(&self, since: &[u8]) -> Value {
        let Some(kdm) = self.state().ok().and_then(|state| state.kdm()) else {
            return json!({ "changes": null, "unavailable": "the image has no KDM state yet" });
        };
        let kdm_state = kdm.kdm_state();
        let since = if since.is_empty() { Ok(Version::empty()) } else { Version::decode(since) };
        match since.and_then(|since| kdm_state.changes_since(&since)) {
            Ok(changes) => json!({ "changes": changes.to_recorded_json(kdm_state.schema()) }),
            Err(error) => json!({ "changes": null, "unavailable": error.to_string() }),
        }
    }

    /// An agent's reply (JSON text) with every object id it holds as a value or a key named as
    /// the tool interface names it (a layer's number, KitObjectModel OM9); unchanged without a
    /// KDM state or when it names no object. Only the objects the reply names are read
    /// (`ToolIds::show_reply`), never the whole image's tool ids: the editor sends every
    /// `ai/inspect`, `document/check` and `ai/run` reply through it.
    pub fn model_reply(&self, value: &str) -> Result<String, String> {
        let value: Value = serde_json::from_str(value).map_err(|error| format!("the reply is not JSON: {error}"))?;
        let Some(kdm) = self.state().ok().and_then(|state| state.kdm()) else { return Ok(value.to_string()) };
        Ok(ToolIds::show_reply(kdm.kdm_state(), &value).to_string())
    }

    /// `model/describe` (KitObjectModel 1.0) as JSON, through the change exchange the headless kit
    /// serves it with. A failure's message is the error's JSON (`{"code", "index", "message"}`).
    pub fn model_describe(&mut self) -> Result<Value, String> {
        Exchange::new().describe(self).map_err(|failure| failure.to_json().to_string())
    }

    /// `model/batch`: the request and the answer as JSON; a failure's message is the error's JSON
    /// (`{"code", "index", "message"}`).
    pub fn model_batch(&mut self, request: &str) -> Result<Value, String> {
        let request: Value = serde_json::from_str(request)
            .map_err(|failure| json!({ "code": "invalid-op", "index": null, "message": format!("the batch is not JSON: {failure}") }).to_string())?;
        Exchange::new().batch(self, &request, false).map_err(|failure| failure.to_json().to_string())
    }

    /// The blobs a change needs: none, an empty bundle. Every tile and binary the image names is
    /// an asset the host keeps (`kition-asset:<sha256>`), and every KDM state reads the bytes by hash
    /// from the host ([`PhotoDocument::add_asset`]).
    pub fn blobs(&mut self) -> Result<Vec<u8>, String> {
        Ok(Vec::new())
    }

    /// Takes asset bytes a host hands over beside changes it passes on (an agent's draft made by
    /// the headless kit, a stored checkpoint): `(hash, length, bytes) * N`, each checked against
    /// its hash. They are assets, as [`PhotoDocument::add_asset`] takes them; this engine never
    /// sends any ([`PhotoDocument::blobs_since`] answers none).
    pub fn add_blobs(&mut self, bytes: &[u8]) -> Result<(), String> {
        self.add_assets(bytes).map(|_| ())
    }

    /// Gives the engine the bytes of many assets at once, read from the host's store (not an
    /// edit): `(64-byte hex hash, u64 LE length, bytes) * N`, each checked against its hash. What
    /// showed without them is read again once. Answers what went stale on screen.
    pub fn add_assets(&mut self, bundle: &[u8]) -> Result<Damage, String> {
        let assets: Vec<(String, Arc<[u8]>)> = decode_assets(bundle)?.0.into_iter().collect();
        self.listed_assets.borrow_mut().extend(assets.iter().map(|(hash, _)| hash.clone()));
        self.session.add_assets(assets).map_err(|error| error.to_string())
    }

    /// The blobs newly needed since `since`: none, an empty bundle (see [`PhotoDocument::blobs`]),
    /// so a live batch carries references only.
    pub fn blobs_since(&mut self, _since: &[u8]) -> Result<Vec<u8>, String> {
        Ok(Vec::new())
    }

    /// The assets the image names whose bytes the engine has and that this call has not listed
    /// before, as asset references (`KitModel` M30, `[{"asset", "mime", "size"}]`) sorted by
    /// reference: the editor keeps each in the host's store
    /// (`asset.put`, with [`PhotoDocument::asset_bytes`]) so other KDM states and later sessions read
    /// them from there. One the editor could not keep goes back on the list
    /// ([`PhotoDocument::assets_not_kept`]).
    pub fn new_assets(&self) -> Value {
        let mut listed = self.listed_assets.borrow_mut();
        let mut out = Vec::new();
        for (hash, mime) in self.session.assets() {
            if listed.insert(hash.clone()) {
                let size = self.session.asset_bytes(&hash).map(|bytes| bytes.len() as u64);
                let asset = AssetRef { size, ..AssetRef::new(&hash, mime) };
                out.push(serde_json::to_value(asset).unwrap_or(Value::Null));
            }
        }
        Value::Array(out)
    }

    /// The assets `file`, the bytes of a `.kphoto`, names without carrying them, as
    /// [`PhotoDocument::new_assets`] lists them; `size` only of those the engine has. Read from the
    /// file itself: the editor keeps these in the host's store before it writes the file, and an
    /// edit made meanwhile names others.
    pub fn assets_named(&self, file: &[u8]) -> Result<Value, String> {
        let named = kition_photo_engine::kdm_model::kphoto::named_assets(file).map_err(|error| error.to_string())?;
        let listed = named.into_iter().map(|(hash, mime)| {
            let size = self.session.asset_bytes(&hash).map(|bytes| bytes.len() as u64);
            serde_json::to_value(AssetRef { size, ..AssetRef::new(&hash, &mime) }).unwrap_or(Value::Null)
        });
        Ok(Value::Array(listed.collect()))
    }

    /// Puts assets the editor could not keep back on [`PhotoDocument::new_assets`]' list.
    pub fn assets_not_kept(&self, references: &[String]) {
        let mut listed = self.listed_assets.borrow_mut();
        for reference in references {
            if let Some(hash) = asset_hash_of(reference) {
                listed.remove(hash);
            }
        }
    }

    /// The bytes of the asset `reference` names, when the engine has them (empty otherwise).
    pub fn asset_bytes(&self, reference: &str) -> Vec<u8> {
        asset_hash_of(reference).and_then(|hash| self.session.asset_bytes(hash)).map(|bytes| bytes.to_vec()).unwrap_or_default()
    }

    /// The references of the assets the image shows without their bytes (a collaborator's new
    /// tiles, an image opened from its content): the editor reads them from the host's store and
    /// hands them over ([`PhotoDocument::add_asset`]).
    pub fn wanted_assets(&self) -> Vec<String> {
        self.session.wanted_assets().iter().map(|hash| asset_ref(hash)).collect()
    }

    /// Gives the engine the bytes of the asset `reference` names, read from the host's store; not
    /// an edit. Bytes that do not hash to the reference are refused. Answers what went stale on
    /// screen.
    pub fn add_asset(&mut self, reference: &str, bytes: &[u8]) -> Result<Damage, String> {
        let hash =
            asset_hash_of(reference).ok_or_else(|| format!("invalid-params: {reference:?} is not a kition-asset:<sha256> reference"))?.to_owned();
        if kition_kit::session::sha256_hex(bytes) != hash {
            return Err(format!("invalid-params: the bytes do not hash to {hash}"));
        }
        self.listed_assets.borrow_mut().insert(hash.clone());
        self.session.add_asset(&hash, Arc::from(bytes)).map_err(|error| error.to_string())
    }

    /// Each layer's KDM object id by its local id (as `inspect()` lists layers), as JSON
    /// `{ "<layer>": "<objectId>" }`: the same object id on every KDM state of the document, so a
    /// lease on a layer (`layer:<objectId>`, Kit UI protocol section 7b) means the same layer to
    /// everyone. Empty before the document has made a KDM state.
    pub fn layer_object_ids(&self) -> Value {
        let mut out = serde_json::Map::new();
        let Ok(state) = self.state() else { return Value::Object(out) };
        let Some(kdm) = state.kdm() else { return Value::Object(out) };
        let ids = kdm.model().ids();
        for (_, _, layer) in state.doc.walk() {
            if let Some(object) = ids.object(layer.id) {
                out.insert(layer.id.0.to_string(), Value::String(object.to_string()));
            }
        }
        Value::Object(out)
    }

    /// Object identity and ownership for leases, presence and history outlines. Tool IDs
    /// address the local command API. Only KDM state IDs cross the host connection.
    pub fn collaboration_scene(&mut self) -> Result<Value, String> {
        self.session.version().map_err(|err| err.to_string())?;
        let state = self.state()?;
        let kdm = state.kdm().ok_or("missing KDM state")?;
        let kdm_state = kdm.kdm_state();
        let root = kdm_state.root_id().ok_or("missing image")?;
        let mut layers = Vec::new();
        let mut parents = Vec::new();
        for (_, depth, layer) in state.doc.walk() {
            let id = kdm.model().ids().object(layer.id).ok_or("layer has no KDM state object")?;
            parents.truncate(depth);
            let parent = parents.last().unwrap_or(&root);
            layers.push(json!({
                "local": layer.id.0, "id": id.as_str(), "parent": parent.as_str(),
                "group": layer.children().is_some(),
                "mask": kdm_state.get(id, "mask").map_err(|e| e.to_string())?,
                "text": kdm_state.get(id, "text").map_err(|e| e.to_string())?,
                "styles": kdm_state.list(id, "styles").map_err(|e| e.to_string())?.iter().map(ToString::to_string).collect::<Vec<_>>(),
                "frames": kdm_state.list(id, "frames").map_err(|e| e.to_string())?.iter().map(ToString::to_string).collect::<Vec<_>>(),
                "link": layer.link_group,
            }));
            parents.push(id.clone());
        }
        let mut lists = serde_json::Map::new();
        for field in ["channels", "comps", "paths", "patterns"] {
            let mut entries = Vec::new();
            for id in kdm_state.list(&root, field).map_err(|e| e.to_string())? {
                entries.push(json!({
                    "id":id.as_str(), "surface":kdm_state.get(&id, "surface").ok(),
                    "key":kdm_state.get(&id, "key").ok(), "number":kdm_state.get(&id, "number").ok(),
                    "name":kdm_state.get(&id, "name").ok(), "position":kdm_state.get(&id, "position").ok()
                }));
            }
            lists.insert(field.into(), Value::Array(entries));
        }
        // A comment is held by its thread.
        let threads: serde_json::Map<String, Value> = state
            .doc
            .comments
            .iter()
            .flat_map(|thread| thread.comments.iter().map(|comment| (comment_id(comment), json!(thread_id(thread)))))
            .collect();
        Ok(json!({ "root": root.as_str(), "layers": layers, "lists":lists, "threads": threads,
            "active":state.active_layer.map(|l| l.0), "selected":state.selected_layers.iter().map(|l| l.0).collect::<Vec<_>>(),
            "frame":state.doc.timeline.as_ref().map_or(0, |t| t.current)
        }))
    }

    /// The active document's KDM identity, `None` before it has made a KDM state (it makes one
    /// lazily, on the first shared edit or when asked for one of its other collaboration
    /// members; this one never forces that).
    pub fn doc_id(&self) -> Option<String> {
        self.session.doc_id()
    }

    /// How many times the document left its KDM state because it refused a write or an undo (a
    /// document it cannot hold, or a bug). The document keeps working, undoing from its own
    /// history; the next shared edit makes a fresh KDM state, which collaborators must resync
    /// (its full [`PhotoDocument::snapshot`]). Hosts watch this.
    pub fn kdm_resets(&self) -> u32 {
        self.state().map_or(0, |state| u32::try_from(state.kdm_resets()).unwrap_or(u32::MAX))
    }
}

/// The document's KDM state for a headless kit (`kition_headless::Headless::with_kdm_state_port`):
/// the object model over its change exchange, the KDM state methods with the blobs their changes
/// reference, and commands as the caller runs them (KHP A11).
impl KdmStatePort for PhotoDocument {
    fn model_schema(&self) -> Arc<Schema> {
        <PhotoModel as KitModel>::schema()
    }

    fn model_export(&mut self, since: &[u8]) -> Result<Vec<u8>, String> {
        self.export_changes(since)
    }

    fn model_import(&mut self, bytes: &[u8]) -> Result<(), String> {
        self.import_changes(bytes).map(|_| ())
    }

    /// The headless kit has no asset service of its host yet: its host hands it the bytes of the
    /// assets a change names here, as a bundle (`(hash, length, bytes) * N`), and takes the bytes
    /// of the ones it made from [`KdmStatePort::model_blobs_since`]. The changes themselves carry
    /// references only, as everywhere.
    fn model_add_blobs(&mut self, blobs: &[u8]) -> Result<(), String> {
        let blobs = decode_assets(blobs)?;
        self.session.add_blobs(&blobs).map_err(|error| error.to_string())
    }

    fn model_blobs_since(&mut self, since: &[u8]) -> Result<Vec<u8>, String> {
        let since = if since.is_empty() { Version::empty() } else { Version::decode(since).map_err(|error| error.to_string())? };
        let blobs = self.session.blobs_since(&since).map_err(|error| error.to_string())?;
        Ok(encode_assets(&blobs))
    }

    fn model_command(&mut self, command: &str, params: Value, origin: &Origin) -> Result<Value, String> {
        self.execute_as(command, params, origin)
    }

    fn model_commands(&self) -> Vec<KitCommand> {
        self.commands()
    }

    /// A sync room's document from its snapshot and blobs: strictly, so a KDM state that does not
    /// open is an error, never an empty image (a server checks changes against what this opens).
    fn model_open_kdm_state(name: &str, snapshot: &[u8], blobs: &[u8]) -> Result<Self, String> {
        let blobs = decode_assets(blobs)?;
        let mut session = crate::new_session();
        session.open_snapshot(snapshot, blobs, name).map_err(|error| error.to_string())?;
        if let Some(state) = session.active_mut() {
            state.path = Some(name.to_owned());
        }
        Ok(Self::saved_as(session, name))
    }
}

/// Encodes asset bytes for the headless kit's host ([`KdmStatePort::model_blobs_since`]):
/// `(64-byte ASCII-hex hash, u64 LE length, bytes) * N`.
fn encode_assets(blobs: &MemoryBlobs) -> Vec<u8> {
    let mut out = Vec::new();
    for (hash, data) in &blobs.0 {
        out.extend_from_slice(hash.as_bytes());
        out.extend_from_slice(&(data.len() as u64).to_le_bytes());
        out.extend_from_slice(data);
    }
    out
}

/// Reverses [`encode_assets`], checking every hash against its bytes; truncated, malformed or
/// mislabelled input is an error, never a panic.
fn decode_assets(bytes: &[u8]) -> Result<MemoryBlobs, String> {
    let mut map = std::collections::HashMap::new();
    let mut i = 0usize;
    while i < bytes.len() {
        let hash_end = i.checked_add(64).ok_or("asset bundle: overflow")?;
        let hash = bytes.get(i..hash_end).ok_or("truncated asset bundle: hash")?;
        let hash = std::str::from_utf8(hash).map_err(|_| "asset bundle: hash is not ASCII".to_owned())?.to_owned();
        let len_end = hash_end.checked_add(8).ok_or("asset bundle: overflow")?;
        let len_bytes: [u8; 8] =
            bytes.get(hash_end..len_end).ok_or("truncated asset bundle: length")?.try_into().map_err(|_| "asset bundle: length".to_owned())?;
        let len = usize::try_from(u64::from_le_bytes(len_bytes)).map_err(|_| "asset bundle: length too large".to_owned())?;
        let data_end = len_end.checked_add(len).ok_or("asset bundle: overflow")?;
        let data = bytes.get(len_end..data_end).ok_or("truncated asset bundle: data")?;
        if kition_kit::session::sha256_hex(data) != hash {
            return Err(format!("asset bundle: the bytes do not hash to {hash}"));
        }
        map.insert(hash, Arc::from(data));
        i = data_end;
    }
    Ok(MemoryBlobs(map))
}

/// What a file brings of its own when it opens on a stored KDM state.
#[derive(Default)]
struct FileRead {
    /// The bytes of the assets it decodes to: a PSD's tiles and kept parts.
    assets: MemoryBlobs,
    /// What of it the image lacks.
    unread: Vec<kition_photo_io::Loss>,
    /// The image it holds, with the pictures of its object layers.
    doc: Option<Arc<Document>>,
}

/// Reads a file for [`FileRead`]; empty when it does not open.
fn file_read(name: &str, bytes: &[u8]) -> FileRead {
    let Ok(mut file) = PhotoDocument::open(name, bytes) else { return FileRead::default() };
    let mut read =
        file.state().map(|state| FileRead { unread: state.unread.clone(), doc: Some(state.doc.clone()), ..Default::default() }).unwrap_or_default();
    if file.version().is_ok() {
        read.assets = file.session.blobs().cloned().unwrap_or_default();
    }
    read
}

/// The comment members (`reconcileComments`, `setCommentRole`, `setCommentName`), exported by
/// `kition_kit::export_comment_members!` beside `export_kit_document!`.
impl kition_kit::comments::CommentMembers for PhotoDocument {
    /// Brings the comment threads in line with the comments part `part` the host stored (Kit UI
    /// protocol UI-R8): a PSD's or `.kphoto`'s part is a mirror and only gives back user ids.
    fn reconcile_comments(&mut self, part: &kition_kit::kdm::comments_part::KitionComments) -> Result<Value, String> {
        self.session.reconcile_comments(part).map(|damage| serde_json::to_value(damage).unwrap_or(Value::Null)).map_err(|error| error.to_string())
    }

    /// What the person the editor serves may do with comments (KitCommon CM-C12).
    fn set_comment_role(&mut self, role: kition_kit::comments::Role) {
        self.session.comment_role = role;
    }

    /// The display name of the person the editor serves: a comment whose author is only that name
    /// is theirs (KitCommon CM-C12, `kition_kit::comments::is_own`).
    fn set_comment_name(&mut self, name: &str) {
        self.session.comment_name = (!name.trim().is_empty()).then(|| name.to_owned());
    }
}

#[cfg(test)]
mod tests {
    use kition_kit::KitDocument;
    use serde_json::json;

    use super::*;

    fn fixture() -> Vec<u8> {
        let mut doc = PhotoDocument::create("new.psd", 48, 32).unwrap();
        doc.execute("layer.new.layer", json!({"name": "Ink"})).unwrap();
        kition_photo_io::export(&doc.state().unwrap().doc, "fixture.psd", &kition_photo_io::ExportOptions::default()).unwrap().bytes
    }

    fn stroke(doc: &mut PhotoDocument) {
        doc.execute("paint.stroke", json!({"points": [[4, 4, 1], [20, 10, 1]], "size": 4, "color": {"rgb": "#ff0000"}})).unwrap();
    }

    #[test]
    fn version_and_snapshot_force_a_kdm_state_lazily() {
        let mut doc = PhotoDocument::open("fixture.psd", &fixture()).unwrap();
        assert!(!doc.has_kdm_state(), "opening a PSD makes no KDM state");
        let version = doc.version().unwrap();
        assert!(doc.has_kdm_state());
        assert_eq!(doc.version().unwrap(), version, "asking twice makes no further KDM state");
        let snap = doc.snapshot().unwrap();
        assert!(!snap.is_empty());
    }

    #[test]
    fn undo_redo_report_done_and_damage() {
        let mut doc = PhotoDocument::open("fixture.psd", &fixture()).unwrap();
        assert!(!doc.can_undo());
        stroke(&mut doc);
        assert!(doc.can_undo());
        let (done, damage) = doc.undo().unwrap();
        assert!(done);
        assert_ne!(damage, Damage::None);
        assert!(!doc.can_undo());
        assert!(doc.can_redo());
        let (done, _) = doc.redo().unwrap();
        assert!(done);
        // Undoing with nothing to undo is a normal `false`, not an error.
        doc.undo().unwrap();
        let (done, damage) = doc.undo().unwrap();
        assert!(!done);
        assert_eq!(damage, Damage::None);
    }

    #[test]
    fn execute_as_records_the_given_origin() {
        let mut doc = PhotoDocument::open("fixture.psd", &fixture()).unwrap();
        let origin = Origin::person("user:agent-1");
        doc.execute_as("paint.stroke", json!({"points": [[1, 1, 1], [10, 10, 1]], "size": 3, "color": {"rgb": "#00ff00"}}), &origin).unwrap();
        assert!(doc.can_undo());
    }

    /// Every KDM state of a document names each layer by the same object id, whatever local id its
    /// own view gave the layer: what a layer lease's scope is built from.
    #[test]
    fn layer_object_ids_are_the_same_on_every_kdm_state() {
        let mut a = PhotoDocument::open("fixture.psd", &fixture()).unwrap();
        assert_eq!(a.layer_object_ids(), json!({}), "no KDM state, no object ids");
        a.version().unwrap();
        let ids_a = a.layer_object_ids();
        let ids_a = ids_a.as_object().unwrap();
        assert_eq!(ids_a.len(), 2, "the Background and Ink: {ids_a:?}");
        let mut b = PhotoDocument::open_with_kdm_state("fixture.psd", &fixture(), &a.snapshot().unwrap(), &a.blobs().unwrap()).unwrap();
        let ids_b = b.layer_object_ids();
        let objects = |ids: &serde_json::Map<String, Value>| {
            let mut found: Vec<String> = ids.values().map(|value| value.as_str().unwrap().to_owned()).collect();
            found.sort();
            found
        };
        assert_eq!(objects(ids_a), objects(ids_b.as_object().unwrap()));
        // The active layer (Ink) has the same object id on both.
        let active = |doc: &PhotoDocument| doc.inspect().unwrap()["activeLayer"].as_u64().unwrap().to_string();
        assert_eq!(ids_a[&active(&a)], b.layer_object_ids()[&active(&b)]);
        stroke(&mut b);
        assert_eq!(objects(ids_a), objects(b.layer_object_ids().as_object().unwrap()), "painting keeps the layer's object");
    }

    /// The asset bundle a host hands the engine (and the headless kit hands its host) round-trips,
    /// and truncated input is an error, never a panic.
    #[test]
    fn asset_bundles_round_trip_and_reject_truncated_input() {
        let mut a = MemoryBlobs::default();
        a.0.insert(kition_kit::session::sha256_hex(b"hello"), Arc::from(b"hello".as_slice()));
        a.0.insert(kition_kit::session::sha256_hex(b""), Arc::from(b"".as_slice()));
        let b = decode_assets(&encode_assets(&a)).unwrap();
        assert_eq!(b.0.len(), 2);
        assert_eq!(b.0.get(&kition_kit::session::sha256_hex(b"hello")).map(|v| v.as_ref()), Some(b"hello".as_ref()));
        assert!(decode_assets(&[1, 2, 3]).is_err());
        assert!(decode_assets(&"a".repeat(64).into_bytes()).is_err(), "hash with no length");
        let mut malformed = "a".repeat(64).into_bytes();
        malformed.extend_from_slice(&u64::MAX.to_le_bytes());
        assert!(decode_assets(&malformed).is_err(), "a length claiming more data than exists");
    }

    /// Changes carry no blobs: the bundles this engine answers are empty, and bytes handed to it
    /// are taken only as assets that hash right.
    #[test]
    fn the_blob_bundles_are_empty_and_bytes_are_refused() {
        let mut a = PhotoDocument::open("fixture.psd", &fixture()).unwrap();
        stroke(&mut a);
        assert!(a.blobs().unwrap().is_empty());
        assert!(a.blobs_since(&[]).unwrap().is_empty());
        assert!(a.add_blobs(&[]).is_ok());
        assert!(a.add_blobs(&[1, 2, 3]).is_err());
        let mut handed = MemoryBlobs::default();
        handed.0.insert("0".repeat(64), Arc::from(&b"not these bytes"[..]));
        assert!(a.add_blobs(&encode_assets(&handed)).is_err(), "bytes that do not hash to their name");
        let kept = a.session.blobs().unwrap().clone();
        assert!(a.add_blobs(&encode_assets(&kept)).is_ok(), "asset bytes handed over");
        assert!(!PhotoDocument::open_with_kdm_state("fixture.psd", &fixture(), &a.snapshot().unwrap(), &[1]).unwrap().has_kdm_state());
    }

    /// A PSD saved with its KDM state reopens as that KDM state: same version, same state, the same
    /// pixels, not dirty, and it takes new edits (which undo) at once.
    #[test]
    fn a_psd_reopens_with_its_stored_kdm_state() {
        let mut a = PhotoDocument::open("art.psd", &fixture()).unwrap();
        stroke(&mut a);
        let bytes = a.save(None).unwrap();
        let (snapshot, blobs) = (a.snapshot().unwrap(), a.blobs().unwrap());
        let version = a.version().unwrap();

        let mut b = PhotoDocument::open_with_kdm_state("art.psd", &bytes, &snapshot, &blobs).unwrap();
        assert!(b.has_kdm_state());
        assert_eq!(b.version().unwrap(), version);
        assert_eq!(b.session.state_hash().unwrap(), a.session.state_hash().unwrap());
        assert_eq!(b.render(0.0, 0.0, 1.0, 48, 32).unwrap(), a.render(0.0, 0.0, 1.0, 48, 32).unwrap());
        assert!(!b.dirty());
        assert!(!b.can_undo());
        stroke(&mut b);
        assert!(b.dirty());
        assert_ne!(b.version().unwrap(), version);
        assert!(b.undo().unwrap().0);
        assert_eq!(b.save(None).unwrap()[..4], *b"8BPS", "it still saves as PSD");
    }

    /// A damaged KDM state, or a blob bundle that is not empty (changes carry none), never stop the
    /// file from opening: it opens plainly, never as a blank image. A stored KDM state without bytes
    /// opens with the pixels the file brings.
    #[test]
    fn a_damaged_stored_kdm_state_opens_the_file_plainly() {
        let bytes = fixture();
        let mut a = PhotoDocument::open("art.psd", &bytes).unwrap();
        let snapshot = a.snapshot().unwrap();
        for (snapshot, blobs) in [(&b"not a snapshot"[..], &[][..]), (&snapshot[..], &[1u8, 2, 3][..])] {
            let doc = PhotoDocument::open_with_kdm_state("art.psd", &bytes, snapshot, blobs).unwrap();
            assert_eq!((doc.width(), doc.height()), (48, 32));
            assert!(!doc.has_kdm_state(), "the file opened plainly");
        }
        let doc = PhotoDocument::open_with_kdm_state("art.psd", &bytes, &snapshot, &[]).unwrap();
        assert!(doc.wanted_assets().is_empty(), "the file brought every tile");
        assert_eq!(doc.render(0.0, 0.0, 1.0, 48, 32).unwrap(), a.render(0.0, 0.0, 1.0, 48, 32).unwrap(), "never a blank image");
        assert!(PhotoDocument::open_with_kdm_state("art.psd", b"not a psd", b"not a snapshot", &[]).is_err());
    }

    /// What the host's asset store does between two documents: `to` is handed, from `from`, the
    /// bytes of the assets it shows without them.
    fn hand_over(from: &PhotoDocument, to: &mut PhotoDocument) {
        for reference in to.wanted_assets() {
            let bytes = from.asset_bytes(&reference);
            if !bytes.is_empty() {
                to.add_asset(&reference, &bytes).unwrap();
            }
        }
    }

    /// B opens A's `.kphoto` with the KDM state A's host stored for it (`openWithKdmState`), so both
    /// are on one line of changes. A paints some more; `B.importChanges(A.exportChanges(B.version()))`,
    /// with the blobs the change needs transferred through [`PhotoDocument::blobs`] /
    /// [`PhotoDocument::add_blobs`], brings B to A's state.
    #[test]
    fn a_document_takes_changes_through_export_and_import_changes() {
        let mut a = PhotoDocument::create("shared.kphoto", 48, 32).unwrap();
        a.execute("layer.new.layer", json!({"name": "Ink"})).unwrap();
        stroke(&mut a);
        let bytes = a.save(None).unwrap();
        assert!(!a.version().unwrap().is_empty(), "painting made a KDM state");

        let mut b = PhotoDocument::open_with_kdm_state("shared.kphoto", &bytes, &a.snapshot().unwrap(), &a.blobs().unwrap()).unwrap();
        assert_eq!(b.version().unwrap(), a.version().unwrap(), "b starts from a's own KDM state");

        a.execute("paint.stroke", json!({"points": [[30, 5, 1], [40, 25, 1]], "size": 5, "color": {"rgb": "#0000ff"}})).unwrap();

        let since = b.version().unwrap();
        let changes = a.export_changes(&since).unwrap();
        b.add_blobs(&a.blobs().unwrap()).unwrap();
        b.import_changes(&changes).unwrap();

        assert_eq!(a.session.state_hash().unwrap(), b.session.state_hash().unwrap());
        assert_eq!(a.version().unwrap(), b.version().unwrap());
    }

    /// A live change names the tiles it made and carries none of their bytes (H4): the peer that
    /// takes it shows them once the host's store hands them over, and then holds what the author
    /// holds.
    #[test]
    fn a_change_carries_tile_references_and_the_peer_reads_their_bytes_from_the_store() {
        let mut a = PhotoDocument::create("shared.kphoto", 48, 32).unwrap();
        a.execute("layer.new.layer", json!({"name": "Ink"})).unwrap();
        stroke(&mut a);
        let bytes = a.save(None).unwrap();

        let mut b = PhotoDocument::open_with_kdm_state("shared.kphoto", &bytes, &a.snapshot().unwrap(), &[]).unwrap();
        assert_eq!(b.version().unwrap(), a.version().unwrap());
        assert!(b.wanted_assets().is_empty(), "the file brought its tiles");

        for (x, color) in [(5, "#ff0000"), (10, "#00ff00"), (15, "#0000ff")] {
            a.execute("paint.stroke", json!({"points": [[x, 5, 1], [x + 2, 8, 1]], "size": 3, "color": {"rgb": color}})).unwrap();
        }
        let since = b.version().unwrap();
        let changes = a.export_changes(&since).unwrap();
        assert!(a.blobs_since(&since).unwrap().is_empty(), "the change carries no bytes");
        let fresh = a.new_assets();
        assert!(fresh.as_array().is_some_and(|list| !list.is_empty()), "the author has new tiles to keep in the host's store");
        b.import_changes(&changes).unwrap();
        assert!(!b.wanted_assets().is_empty(), "the peer wants the new tiles");
        hand_over(&a, &mut b);
        assert!(b.wanted_assets().is_empty());
        assert_eq!(a.session.state_hash().unwrap(), b.session.state_hash().unwrap());
        assert_eq!(a.render(0.0, 0.0, 1.0, 48, 32).unwrap(), b.render(0.0, 0.0, 1.0, 48, 32).unwrap());
    }

    /// A peer opened from a snapshot alone (a sync room's document) reads every tile from the
    /// host's store, and then draws what the author draws.
    #[test]
    fn a_peer_from_a_snapshot_reads_every_tile_from_the_store() {
        let mut a = PhotoDocument::create("shared.kphoto", 48, 32).unwrap();
        a.execute("layer.new.layer", json!({"name": "Ink"})).unwrap();
        stroke(&mut a);
        let mut b = <PhotoDocument as KdmStatePort>::model_open_kdm_state("peer.kphoto", &a.snapshot().unwrap(), &[]).unwrap();
        assert!(b.has_kdm_state());
        assert!(!b.wanted_assets().is_empty());
        hand_over(&a, &mut b);
        assert_eq!(a.render(0.0, 0.0, 1.0, 48, 32).unwrap(), b.render(0.0, 0.0, 1.0, 48, 32).unwrap());
    }

    /// `docId` is `None` before a KDM state exists (and asking does not make one), then the
    /// KDM state's own identity once there is one, shared by a peer opened from its snapshot.
    #[test]
    fn doc_id_is_none_until_a_kdm_state_exists_then_matches_a_peer() {
        let mut a = PhotoDocument::open("fixture.psd", &fixture()).unwrap();
        assert!(a.doc_id().is_none(), "no KDM state yet");
        assert!(!a.has_kdm_state(), "doc_id did not force one");

        stroke(&mut a);
        let id = a.doc_id();
        assert!(id.is_some());
        assert_eq!(a.doc_id(), id, "stable across further calls");

        let b = PhotoDocument::open_with_kdm_state("fixture.psd", &fixture(), &a.snapshot().unwrap(), &a.blobs().unwrap()).unwrap();
        assert_eq!(b.doc_id(), id, "a peer of the same KDM document shares its identity");
    }

    // The draft and restore members (engine contract K3a): `mergeChanges`, `compareChanges`,
    // `restoreState`, `changesSince`, `modelReply`, `modelDescribe`, `modelBatch`.

    use kition_kit::kdm::{ActorId, KdmState, ObjectId};

    fn agent() -> Origin {
        Origin::agent("agent:test")
    }

    fn hash(doc: &mut PhotoDocument) -> String {
        doc.session.state_hash().unwrap()
    }

    fn history(doc: &PhotoDocument) -> Vec<String> {
        doc.inspect().unwrap()["history"].as_array().unwrap().iter().map(|label| label.as_str().unwrap().to_owned()).collect()
    }

    /// The colour the image shows at `(x, y)`: `'r'`, `'g'` or `'b'` where one channel leads,
    /// `'w'` for white, else `'?'`.
    fn pixel(doc: &PhotoDocument, x: i32, y: i32) -> char {
        let p = doc.render_area(x, y, x + 1, y + 1, 1, 1).unwrap();
        match (p[0] > 200, p[1] > 200, p[2] > 200) {
            (true, true, true) => 'w',
            (true, false, false) => 'r',
            (false, true, false) => 'g',
            (false, false, true) => 'b',
            _ => '?',
        }
    }

    /// An image wider than one 256-pixel tile with a layer "Ink" on top of a white background.
    fn wide() -> PhotoDocument {
        let mut doc = PhotoDocument::create("art.kphoto", 600, 300).unwrap();
        doc.execute("layer.new.layer", json!({"name": "Ink"})).unwrap();
        doc
    }

    /// An agent's draft of `doc` as it is now (a document opened from its snapshot, as the editor
    /// makes one), and the version it was made at.
    fn draft_of(doc: &mut PhotoDocument) -> (PhotoDocument, Vec<u8>) {
        let since = doc.version().unwrap();
        let mut draft = <PhotoDocument as KdmStatePort>::model_open_kdm_state("art.kphoto", &doc.snapshot().unwrap(), &doc.blobs().unwrap()).unwrap();
        hand_over(doc, &mut draft);
        (draft, since)
    }

    /// The draft's changes since `since`; `doc` holds the draft's new tiles first, as the host's
    /// store does once the draft's editor kept them.
    fn changes_of(doc: &mut PhotoDocument, draft: &mut PhotoDocument, since: &[u8]) -> Vec<u8> {
        let kept = draft.session.blobs().unwrap().clone();
        doc.session.add_blobs(&kept).unwrap();
        draft.export_changes(since).unwrap()
    }

    /// A stroke of the person's, or the agent's fill of the same 40 x 40 area of the active layer
    /// (strokes are the person's; an agent paints with `edit.fill {id, region}`).
    fn paint(doc: &mut PhotoDocument, origin: &Origin, from: [i32; 2], color: &str) {
        let [x, y] = from;
        if origin.kind == kition_kit::kdm::OriginKind::Agent {
            let id = doc.state().unwrap().active_layer.unwrap().0;
            let fill = json!({"id": format!("layer:{id}"), "region": {"frame": {"x": x, "y": y, "width": 40, "height": 40}}, "fill": {"color": {"rgb": color}}});
            doc.execute_as("edit.fill", fill, origin).unwrap();
            return;
        }
        doc.execute_as("paint.stroke", json!({"points": [[x, y, 1], [x + 40, y + 40, 1]], "size": 8, "color": {"rgb": color}}), origin).unwrap();
    }

    /// The person paints one tile of Ink while the agent's draft paints another tile of the same
    /// layer; the person accepts the draft: both strokes show, the merge is one step of the
    /// person's ("Merge Draft"), the agent's undo does not take it, and one Undo gives back the
    /// exact image before (the person's stroke stays), one Redo the merge.
    #[test]
    fn merge_changes_keeps_two_tiles_of_one_layer_as_one_step_of_the_person() {
        let mut doc = wide();
        let (mut draft, since) = draft_of(&mut doc);
        paint(&mut draft, &agent(), [400, 200], "#0000ff");
        paint(&mut doc, &kition_photo_engine::kdm_bridge::local_person(), [20, 20], "#ff0000");
        let (before, before_pixels, before_history) = (hash(&mut doc), doc.render(0.0, 0.0, 1.0, 600, 300).unwrap(), history(&doc));
        let changes = changes_of(&mut doc, &mut draft, &since);
        let preview = doc.compare_changes(&changes).unwrap();

        let answer = doc.merge_changes(&changes, &agent()).unwrap();
        assert_eq!(answer["scope"], "person", "{answer}");
        assert_eq!(answer["summary"], preview, "the preview is what the merge changed");
        assert_eq!(pixel(&doc, 420, 220), 'b', "the draft's stroke");
        assert_eq!(pixel(&doc, 40, 40), 'r', "the person's stroke");
        assert_eq!(history(&doc).last().map(String::as_str), Some("Merge Draft"));
        assert_eq!(history(&doc).len(), before_history.len() + 1);
        assert!(!doc.session.undo_in(Some(UndoScope::Agent)), "the agent's undo does not take the person's merge");
        let after = hash(&mut doc);

        assert!(doc.undo().unwrap().0);
        assert_eq!(hash(&mut doc), before, "one Undo gives back the exact state before the merge");
        assert_eq!(doc.render(0.0, 0.0, 1.0, 600, 300).unwrap(), before_pixels, "and the image");
        assert_eq!(history(&doc), before_history);
        assert!(doc.redo().unwrap().0);
        assert_eq!(hash(&mut doc), after, "one Redo the merge");
        assert_eq!(pixel(&doc, 420, 220), 'b');
    }

    /// One tile painted in the draft and by the person with different pixels: the merge is refused,
    /// naming the layer and the tile, and changes nothing.
    #[test]
    fn merge_changes_refuses_one_tile_painted_on_both_sides_naming_the_layer_and_tile() {
        let mut doc = wide();
        let (mut draft, since) = draft_of(&mut doc);
        paint(&mut draft, &agent(), [20, 20], "#0000ff");
        paint(&mut doc, &kition_photo_engine::kdm_bridge::local_person(), [30, 30], "#ff0000");
        let (before, version, labels) = (hash(&mut doc), doc.version().unwrap(), history(&doc));
        let changes = changes_of(&mut doc, &mut draft, &since);
        let ink = doc.inspect().unwrap()["activeLayer"].as_u64().unwrap().to_string();
        let object = doc.layer_object_ids()[&ink].as_str().unwrap().to_owned();

        let refused = doc.merge_changes(&changes, &agent()).unwrap_err();
        assert!(refused.contains(&format!("{object}.tiles[\"0,0\"]")), "the refusal names the layer and the tile: {refused}");
        assert!(doc.compare_changes(&changes).is_err(), "the preview refuses what the merge refuses");
        assert_eq!(hash(&mut doc), before, "a refused merge changes nothing");
        assert_eq!(doc.version().unwrap(), version);
        assert_eq!(history(&doc), labels);
        assert_eq!(pixel(&doc, 50, 50), 'r', "the person's stroke stays");
    }

    /// The object id of the mask of the layer whose engine id is `layer`.
    fn mask_of(doc: &PhotoDocument, layer: u64) -> Option<String> {
        let object = doc.layer_object_ids()[&layer.to_string()].as_str()?.to_owned();
        let kdm_state = doc.state().unwrap().kdm().unwrap().kdm_state();
        kdm_state.get(&ObjectId::from_string(object), "mask").unwrap().as_str().map(str::to_owned)
    }

    /// A draft written straight to a KDM state of `doc` (as the object model writes one), by the agent.
    fn raw_draft(doc: &mut PhotoDocument, write: impl FnOnce(&mut kition_kit::kdm::Tx<'_>) -> Result<(), kition_kit::kdm::KdmError>) -> Vec<u8> {
        let mut kdm_state = KdmState::load(PhotoModel::schema(), &doc.snapshot().unwrap(), ActorId::random()).unwrap();
        let since = kdm_state.version();
        kdm_state.transact(&agent(), write).unwrap();
        kdm_state.export_changes(&since).unwrap()
    }

    /// The draft deletes a mask's surface and leaves the layer naming it: the repair inside the
    /// merge clears the layer's mask; the preview (`compareChanges`, and the merged state) is what
    /// the merge gives, the image reads a layer without a mask, and one Undo gives back the mask.
    #[test]
    fn the_preview_and_the_merge_run_the_repair_in_one_step() {
        let mut doc = wide();
        doc.execute("layer.layerMask.revealAll", json!({})).unwrap();
        let ink = doc.inspect().unwrap()["activeLayer"].as_u64().unwrap();
        let surface = mask_of(&doc, ink).expect("Ink has a mask");
        let changes = raw_draft(&mut doc, |tx| tx.delete(&ObjectId::from_string(surface.clone())));
        let before = hash(&mut doc);
        let preview = doc.compare_changes(&changes).unwrap();
        let merged = doc.session.merged_state(&changes).unwrap();

        let answer = doc.merge_changes(&changes, &agent()).unwrap();
        assert_eq!(answer["scope"], "person");
        assert_eq!(mask_of(&doc, ink), None, "the repair cleared the layer's mask inside the merge");
        assert_eq!(merged, doc.state().unwrap().kdm().unwrap().kdm_state().state_json().unwrap(), "the preview's state is the merged one");
        assert_eq!(answer["summary"], preview);
        assert!(doc.inspect().unwrap()["layers"].to_string().contains("Ink"));
        let after = hash(&mut doc);
        assert!(doc.undo().unwrap().0);
        assert_eq!(hash(&mut doc), before, "one Undo gives back the exact state, mask and all");
        assert_eq!(mask_of(&doc, ink).as_deref(), Some(surface.as_str()));
        assert!(doc.redo().unwrap().0);
        assert_eq!(hash(&mut doc), after);
    }

    /// The person deletes a layer's mask (a named step); the agent's draft gave another layer that
    /// mask meanwhile: merged, the repair clears the reference again, so the merge changes nothing.
    /// Nothing is recorded: the state, the version, the KDM state's undo depth and the history stay,
    /// and the next Undo takes back the person's delete, exactly.
    #[test]
    fn a_merge_the_repair_cancels_records_nothing() {
        let mut doc = wide();
        let ink = doc.inspect().unwrap()["activeLayer"].as_u64().unwrap();
        doc.execute("layer.layerMask.revealAll", json!({})).unwrap();
        doc.execute("layer.new.layer", json!({"name": "Other"})).unwrap();
        let other = doc.inspect().unwrap()["activeLayer"].as_u64().unwrap();
        let surface = mask_of(&doc, ink).expect("Ink has a mask");
        let other_object = doc.layer_object_ids()[&other.to_string()].as_str().unwrap().to_owned();
        let changes = raw_draft(&mut doc, |tx| tx.set(&ObjectId::from_string(other_object.clone()), "mask", json!(surface)));
        let before_delete = hash(&mut doc);
        doc.execute("layer.layerMask.delete", json!({"layer": ink})).unwrap();
        assert_eq!(mask_of(&doc, ink), None);
        let (before, version, labels) = (hash(&mut doc), doc.version().unwrap(), history(&doc));
        let depth = doc.state().unwrap().kdm().unwrap().kdm_state().undo_depth(UndoScope::Person);

        let answer = doc.merge_changes(&changes, &agent()).unwrap();
        assert_eq!(answer["scope"], Value::Null, "no step: {answer}");
        assert_eq!(answer["damage"], json!(Damage::None));
        assert_eq!(hash(&mut doc), before);
        assert_eq!(doc.version().unwrap(), version, "the version stays");
        assert_eq!(doc.state().unwrap().kdm().unwrap().kdm_state().undo_depth(UndoScope::Person), depth);
        assert_eq!(history(&doc), labels, "the history has no step for it");
        assert_eq!(mask_of(&doc, other), None);
        assert!(doc.undo().unwrap().0);
        assert_eq!(hash(&mut doc), before_delete, "the next Undo takes back the person's delete");
        assert_eq!(mask_of(&doc, ink).as_deref(), Some(surface.as_str()));
    }

    /// A version restored over a later edit is one step ("Restore Version") whose Undo gives back
    /// the exact state before and whose Redo the restored one; the file's content restores the same
    /// way; restoring what the image already holds records nothing.
    #[test]
    fn restore_state_is_one_exact_undo_step() {
        let mut doc = wide();
        paint(&mut doc, &kition_photo_engine::kdm_bridge::local_person(), [20, 20], "#ff0000");
        let (saved, saved_hash) = (doc.snapshot().unwrap(), hash(&mut doc));
        let content = kition_photo_format::read(&doc.save(None).unwrap()).unwrap().content;
        paint(&mut doc, &kition_photo_engine::kdm_bridge::local_person(), [400, 200], "#0000ff");
        let before = hash(&mut doc);

        let damage = doc.restore_state(&saved, &kition_photo_engine::kdm_bridge::local_person()).unwrap();
        assert_ne!(damage, Damage::None);
        assert_eq!(hash(&mut doc), saved_hash, "the saved version's state");
        assert_eq!(pixel(&doc, 420, 220), 'w', "the later stroke is gone");
        assert_eq!(history(&doc).last().map(String::as_str), Some("Restore Version"));
        assert!(doc.undo().unwrap().0);
        assert_eq!(hash(&mut doc), before, "one Undo gives back the exact state before the restore");
        assert_eq!(pixel(&doc, 420, 220), 'b');
        assert!(doc.redo().unwrap().0);
        assert_eq!(hash(&mut doc), saved_hash);

        let labels = history(&doc);
        assert_eq!(doc.restore_state(&content, &kition_photo_engine::kdm_bridge::local_person()).unwrap(), Damage::None, "already there");
        assert_eq!(history(&doc), labels, "nothing recorded");
        assert!(doc.undo().unwrap().0);
        assert_eq!(
            doc.restore_state(&content, &kition_photo_engine::kdm_bridge::local_person()).unwrap(),
            Damage::Full,
            "the file's content restores too"
        );
        assert_eq!(hash(&mut doc), saved_hash);

        let other = PhotoDocument::create("other.kphoto", 8, 8).unwrap().snapshot().unwrap();
        assert!(doc.restore_state(&other, &kition_photo_engine::kdm_bridge::local_person()).is_err(), "another document's state is refused");
    }

    #[test]
    fn changes_since_answers_a_receipt_or_why_not() {
        let fresh = PhotoDocument::create("art.kphoto", 600, 300).unwrap();
        assert_eq!(fresh.changes_since(&[])["changes"], Value::Null, "no KDM state yet");
        let mut doc = wide();
        let since = doc.version().unwrap();
        paint(&mut doc, &kition_photo_engine::kdm_bridge::local_person(), [20, 20], "#ff0000");
        let receipt = doc.changes_since(&since);
        assert!(receipt["changes"].is_object(), "{receipt}");
        assert!(receipt["changes"].to_string().contains("tiles"), "the stroke's tiles: {receipt}");
        let now = doc.version().unwrap();
        let unchanged = doc.changes_since(&now);
        assert!(unchanged["changes"].is_object(), "{unchanged}");
        let elsewhere = PhotoDocument::create("other.kphoto", 8, 8).unwrap().version().unwrap();
        let refused = doc.changes_since(&elsewhere);
        assert_eq!(refused["changes"], Value::Null, "{refused}");
        assert!(refused["unavailable"].is_string());
    }

    /// `modelReply` names the one layer a reply holds by its tool id (`layer:<number>`), as the whole
    /// document's tool ids name it, and leaves a reply naming no object as it was.
    #[test]
    fn model_reply_names_only_the_objects_the_reply_holds() {
        let mut doc = wide();
        for n in 0..40 {
            doc.execute("layer.new.layer", json!({"name": format!("L{n}")})).unwrap();
        }
        doc.version().unwrap();
        let layer = doc.inspect().unwrap()["activeLayer"].as_u64().unwrap();
        let object = doc.layer_object_ids()[&layer.to_string()].as_str().unwrap().to_owned();
        let kdm_state = doc.state().unwrap().kdm().unwrap().kdm_state();
        let full = ToolIds::of_kdm_state(kdm_state);
        let want = full.show(&ObjectId::from_string(object.clone()));
        let reply = doc.model_reply(&json!({"target": object, "note": "kept"}).to_string()).unwrap();
        let reply: Value = serde_json::from_str(&reply).unwrap();
        assert_eq!(reply["target"], json!(want), "the same id as the full read");
        assert_eq!(reply["target"], json!(format!("layer:{layer}")));
        assert_eq!(reply["note"], "kept");
        let plain = json!({"answer": 42, "text": "no ids here"});
        assert_eq!(serde_json::from_str::<Value>(&doc.model_reply(&plain.to_string()).unwrap()).unwrap(), plain);
        assert!(doc.model_reply("not json").is_err());
    }

    #[test]
    fn model_describe_and_model_batch_go_through_the_object_model() {
        let mut doc = wide();
        let described = doc.model_describe().unwrap();
        assert!(described.to_string().contains("Layer"), "{described}");
        let layer = doc.inspect().unwrap()["activeLayer"].as_u64().unwrap();
        let answer = doc
            .model_batch(&json!({"ops": [{"op": "set", "target": format!("layer:{layer}"), "field": "name", "value": "Batched"}]}).to_string())
            .unwrap();
        assert!(answer.is_object(), "{answer}");
        assert!(doc.inspect().unwrap()["layers"].to_string().contains("Batched"), "the batch renamed the layer");
        let refused = doc.model_batch("not json").unwrap_err();
        assert!(refused.contains("invalid-op"), "{refused}");
    }
}
