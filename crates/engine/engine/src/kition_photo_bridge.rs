//! `.kphoto` open and save with the document's KDM replica.
//!
//! The native bundle stores the replica's content (`content.json`, `Replica::content_snapshot`)
//! and the blobs it references next to the usual manifest and tiles (`kition_photo_format`).
//! Opening a bundle that has one opens the replica from it through [`Session::open_snapshot`], so
//! the document keeps its KDM identity and object ids across saves (its history stays with the
//! session and the host's store); a bundle without one (or any other format) opens and saves exactly
//! as before, and the replica is then made lazily on the first shared edit (see [`crate::kdm_bridge`]).

use std::sync::Arc;

use crate::kdm_bridge::kdm_error;
use crate::{DocState, EngineError, MemoryBlobs, Result, Session};

/// Whether `name` names a `.kphoto` bundle by its extension, as `kition_photo_io::import` decides.
pub fn is_kition_photo_name(name: &str) -> bool {
    name.rsplit(['/', '\\'])
        .next()
        .and_then(|base| base.rsplit_once('.'))
        .is_some_and(|(stem, ext)| !stem.is_empty() && ext.eq_ignore_ascii_case(kition_photo_format::EXTENSION))
}

/// The replica a file of this kit embeds, as its KDM content (`file.identity`, KitModel M7a):
/// a `.kphoto` bundle's `content.json`, which [`Session::open_file`] opens the document from, so a byte
/// copy of the bundle is the same document. A PSD or PSB embeds no replica, only the id its
/// identity block names (H5, [`crate::kdm_bridge::DOC_ID_BLOCK`]): its replica is one that holds
/// only that id (no content: the file is the content; opening it makes the replica under that id).
/// `None` for a bundle saved without a replica or with a replica of another schema version (opened
/// from its manifest as a new document), a PSD naming no document (another program's), and an
/// empty file (one made for the kit before it saved there). Other bytes are not one of the kit's
/// files and are refused; never writes.
pub fn embedded_replica(bytes: &[u8]) -> Result<Option<Vec<u8>>> {
    if bytes.is_empty() {
        return Ok(None);
    }
    if bytes.starts_with(b"8BPS") {
        use kdm_model::kition_kit::kdm::{ActorId, DocId, Replica};
        use kdm_model::kition_kit::session::KitModel;
        let Some(id) = crate::kdm_bridge::psd_doc_id(bytes) else { return Ok(None) };
        let doc_id = DocId::parse(&id).map_err(kdm_error)?;
        let replica = Replica::create(kdm_model::PhotoModel::schema(), doc_id, ActorId::random()).map_err(kdm_error)?;
        return replica.content_snapshot().map(Some).map_err(kdm_error);
    }
    if !kition_photo_format::is_kphoto(bytes) {
        return Err(EngineError::Other("not a Kition Photo document (.kphoto) or a PSD document (.psd, .psb)".into()));
    }
    Ok(kition_photo_format::read_kdm_content(bytes).map_err(kdm_error)?.filter(|content| kdm_model::replica_matches(content)))
}

/// A `.kphoto` bundle's replica entry (its content) and the blobs it references, when it
/// has one of this schema version; `None` for any other bytes.
pub fn embedded_bundle(bytes: &[u8]) -> Result<Option<(Vec<u8>, MemoryBlobs)>> {
    if !kition_photo_format::is_kphoto(bytes) {
        return Ok(None);
    }
    let Some(bundle) = kition_photo_format::read_kdm(bytes).map_err(kdm_error)? else { return Ok(None) };
    if !kdm_model::replica_matches(&bundle.content) {
        return Ok(None);
    }
    let blobs = MemoryBlobs(bundle.blobs.into_iter().map(|(hash, data)| (hash, Arc::<[u8]>::from(data))).collect());
    Ok(Some((bundle.content, blobs)))
}

/// `bytes` (a `.kphoto` bundle with a replica) holding the document `snapshot` instead of its own
/// (`file.fork`, KitModel M7a): `content.json` is that document's content (no history),
/// and the replica's blobs are only the ones its current state references, so no earlier identity
/// or history (a deleted layer's tiles, what an undo step kept) stays in the file. The manifest,
/// tiles, previews and entries this build does not know are kept: they hold the same image. A PSD
/// or PSB naming a document: its identity block names the snapshot's document instead, everything
/// else as it was.
pub fn replace_replica(bytes: &[u8], snapshot: &[u8]) -> Result<Vec<u8>> {
    use kdm_model::kition_kit::kdm::{ActorId, Replica};
    use kdm_model::kition_kit::session::KitModel;
    let replica = Replica::load(kdm_model::PhotoModel::schema(), snapshot, ActorId::random()).map_err(kdm_error)?;
    if bytes.starts_with(b"8BPS") {
        return crate::kdm_bridge::psd_with_doc_id(bytes, &replica.doc_id().to_string());
    }
    let content = replica.content_snapshot().map_err(kdm_error)?;
    let keep = kdm_model::state_blobs(&replica);
    kition_photo_format::replace_kdm(bytes, &content, &|hash| keep.contains(hash)).map_err(kdm_error)
}

impl Session {
    /// Opens any file `kition_photo_io::import` supports as a new document; a `.kphoto` whose
    /// bundle holds a KDM replica of this schema version opens it with [`Session::open_snapshot`]
    /// instead (the file's content: the document's identity and object ids, no history).
    /// A replica of another schema
    /// version is not read: the document is rebuilt from the bundle's manifest, as one saved
    /// without a replica. Answers the new document's index (made active).
    pub fn open_file(&mut self, name: &str, bytes: &[u8]) -> Result<usize> {
        if (is_kition_photo_name(name) || kition_photo_format::is_kphoto(bytes))
            && let Some(bundle) = kition_photo_format::read_kdm(bytes).map_err(kdm_error)?
            && kdm_model::replica_matches(&bundle.content)
        {
            let blobs = MemoryBlobs(bundle.blobs.into_iter().map(|(hash, data)| (hash, Arc::<[u8]>::from(data))).collect());
            return self.open_snapshot(&bundle.content, blobs, name);
        }
        let mut imported = kition_photo_io::import(name, bytes).map_err(|error| EngineError::Other(error.to_string()))?;
        // A native bundle without a replica may omit rendered previews too. Resolve only
        // missing caches, through the host's lender when files belong to the host.
        if self.host_files_only && (is_kition_photo_name(name) || kition_photo_format::is_kphoto(bytes)) {
            crate::kdm_bridge::rebuild_caches(&mut imported.document);
        }
        Ok(self.add_document(imported.document, Some(name.to_owned())))
    }
}

impl DocState {
    /// Saves this document as a `.kphoto` bundle, with its KDM replica if it has made one yet
    /// (see [`DocState::kdm`]); one that hasn't saves without it (and gets one lazily on its first
    /// shared edit). The bundle holds the replica's content, not its history (kition-sdk data
    /// model 7.4): `content.json` is the state alone, the same bytes for the same state, and of
    /// its blobs only those the current state references. The history (undo steps, deleted
    /// layers' tiles) stays in the session and with the host.
    pub fn save_kphoto(&self) -> Result<Vec<u8>> {
        let doc = &self.doc;
        let kdm = match self.kdm() {
            Some(kdm) => {
                let content = kdm.content().map_err(kdm_error)?;
                Some(kition_photo_format::KdmSave { content: content.content, blobs: content.blobs })
            }
            None => None,
        };
        kition_photo_format::save_to_bytes(doc, &kition_photo_format::SaveOptions { kdm }).map_err(|error| EngineError::Other(error.to_string()))
    }

    /// This person's view of the image, which the file does not hold (the selection, the quick
    /// mask, collapsed groups, the timeline's playhead, the last applied comp), as the
    /// host's `view-state` store keeps it ([`kition_photo_format::view_state`]).
    pub fn view_state(&self) -> kition_photo_format::view_state::ViewState {
        kition_photo_format::view_state::view_state(&self.doc)
    }

    /// Puts a view the host kept ([`DocState::view_state`]'s) back on the image: no edit, no undo
    /// step, the revision and the saved state stay. A damaged value is an error and changes
    /// nothing; one of another version is ignored.
    pub fn put_view_state(&mut self, state: &serde_json::Value, bytes: &[u8]) -> Result<()> {
        let mut doc = (*self.doc).clone();
        kition_photo_format::view_state::put_view_state(&mut doc, state, bytes).map_err(|error| EngineError::Other(error.to_string()))?;
        if let Some(kdm) = self.kdm.as_mut() {
            kdm.set_view(doc.clone());
        }
        self.doc = Arc::new(doc);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn painted(session: &mut Session) {
        session.execute("layer.new.layer", json!({"name": "Ink"})).unwrap();
        session.execute("paint.stroke", json!({"points": [[4, 4, 1], [50, 30, 1]], "size": 6, "color": "#ff0000"})).unwrap();
    }

    #[test]
    fn a_kition_photo_without_a_replica_round_trips_as_before() {
        let mut a = Session::new();
        a.execute("file.new", json!({"width": 64, "height": 40, "background": "white"})).unwrap();
        let bytes = a.active().unwrap().save_kphoto().unwrap();
        assert!(kition_photo_format::read_kdm(&bytes).unwrap().is_none(), "no replica was ever made");

        let mut b = Session::new();
        let index = b.open_file("round.kphoto", &bytes).unwrap();
        assert!(b.set_active(index));
        assert_eq!(b.active().unwrap().doc.size, a.active().unwrap().doc.size);
    }

    /// Edit, save, load: the reopened document is the same document (its `docId` and state), though
    /// the file holds its content and not its history or version (a reopen starts a new line of
    /// changes). Undo is this person's own editing session (`DocState::history`'s snapshots, which
    /// step the replica back); it is not part of the file, so a freshly reopened document starts
    /// with none of its own, cleanly: it is not stuck, it can take new edits (and undo those) right
    /// away. The document that saved it keeps its own undo history untouched by the save, and an
    /// unchanged document saves the same bytes again.
    #[test]
    fn a_kition_photo_with_a_replica_keeps_its_identity_across_a_reload() {
        let mut a = Session::new();
        a.execute("file.new", json!({"width": 64, "height": 40, "background": "white"})).unwrap();
        painted(&mut a);
        let hash_before = a.state_hash().unwrap();
        let bytes = a.active().unwrap().save_kphoto().unwrap();
        assert!(kition_photo_format::read_kdm(&bytes).unwrap().is_some());
        assert_eq!(a.active().unwrap().save_kphoto().unwrap(), bytes, "saved again unchanged: the same bytes");

        let mut b = Session::new();
        let index = b.open_file("round.kphoto", &bytes).unwrap();
        assert!(b.set_active(index));
        assert_eq!(b.doc_id(), a.doc_id(), "the same document");
        assert_eq!(b.state_hash().unwrap(), hash_before);
        assert_eq!(b.active().unwrap().save_kphoto().unwrap(), bytes, "the reopened document saves the file's own bytes");

        assert!(!b.undo(), "history restarts cleanly: nothing of b's own to undo yet");
        painted(&mut b);
        assert!(b.undo(), "b can undo its own edits right away");

        assert!(a.undo(), "saving did not disturb a's own undo history");
    }

    /// A `.kphoto` whose `content.json` was written with another schema version (an older build's)
    /// is not read as a replica: the document opens from the bundle's manifest, as a new
    /// replica, and the old one is not its identity.
    #[test]
    fn a_kition_photo_with_a_replica_of_another_schema_version_opens_from_its_manifest() {
        use kdm_model::kition_kit::kdm::{ActorId, DocId, Origin as KdmOrigin, Replica};
        use kdm_model::kition_kit::session::{IdMap, KitModel};

        let mut a = Session::new();
        a.execute("file.new", json!({"width": 64, "height": 40, "background": "white"})).unwrap();
        painted(&mut a);
        let doc = a.active().unwrap().doc.clone();
        let mut schema = (*kdm_model::PhotoModel::schema()).clone();
        schema.schema_version = 3;
        let mut blobs = MemoryBlobs::default();
        let (old, ()) = Replica::create_with(Arc::new(schema), DocId::new(), ActorId::random(), &KdmOrigin::system("create"), |tx| {
            kdm_model::write_document(tx, &doc, &mut IdMap::default(), &mut kdm_model::Nodes::default(), &mut blobs).map(|_| ())
        })
        .unwrap();
        let kdm = kition_photo_format::KdmSave {
            content: old.content_snapshot().unwrap(),
            blobs: blobs.0.iter().map(|(hash, data)| (hash.clone(), data.clone())).collect(),
        };
        let bytes = kition_photo_format::save_to_bytes(&doc, &kition_photo_format::SaveOptions { kdm: Some(kdm) }).unwrap();
        assert!(kition_photo_format::read_kdm(&bytes).unwrap().is_some(), "the bundle holds the old replica");
        assert_eq!(embedded_replica(&bytes).unwrap(), None, "a replica of another schema version is not the document's identity");

        let mut b = Session::new();
        let index = b.open_file("old.kphoto", &bytes).unwrap();
        assert!(b.set_active(index));
        assert_eq!(b.active().unwrap().doc.size, doc.size);
        assert_eq!(b.active().unwrap().doc.layers.len(), doc.layers.len());
        assert_ne!(b.doc_id(), Some(old.doc_id().to_string()), "a new replica");
        b.execute("layer.new.layer", json!({"name": "After"})).unwrap();
        assert!(b.state_hash().is_ok(), "the new replica takes edits");
    }

    #[test]
    fn is_kition_photo_name_checks_the_extension() {
        assert!(is_kition_photo_name("doc.kphoto"));
        assert!(is_kition_photo_name("DOC.kphoto"));
        assert!(!is_kition_photo_name("doc.psd"));
        assert!(!is_kition_photo_name("kphoto"));
    }
}
