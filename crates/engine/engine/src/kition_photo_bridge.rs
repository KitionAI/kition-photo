//! `.kphoto` open and save with the document's KDM state.
//!
//! A `.kphoto` is the Kition document file whose `content.json` is the KDM state's content
//! ([`kdm_model::kphoto`]): opening one opens the KDM state from it through [`Session::open_file`],
//! so the document keeps its KDM identity and object ids across saves (its history stays with
//! the session and the host's store). Every saved document has a KDM state: one that has made none
//! yet saves through a fresh one, as a package. The file holds no bytes; a package carries them
//! (`assets/<sha256>`), and a document opened from a package saves as one again.

use std::sync::Arc;

use kition_photo_doc::LayerContent;

use crate::kdm_bridge::kdm_error;
use crate::{DocState, EngineError, MemoryBlobs, Result, Session};

/// The `.kphoto` reader and writer every import and export of this engine passes to
/// `kition_photo_io`: [`kdm_model::kphoto`]'s, with the rendered appearance the KDM state does not
/// hold (type, shape and object layers) rendered again on open, as [`Session::open_file`] does, so
/// a nested `.kphoto` (an object layer's contents) draws as it was saved.
pub const NATIVE: kition_photo_io::NativeFile = &EngineNative;

#[derive(Debug)]
struct EngineNative;

impl kition_photo_io::Native for EngineNative {
    fn open(&self, bytes: &[u8]) -> std::result::Result<kition_photo_doc::Document, String> {
        let mut document = kdm_model::kphoto::open_document(bytes).map_err(|error| error.to_string())?;
        crate::kdm_bridge::rebuild_caches(&mut document);
        Ok(document)
    }

    fn save(&self, document: &kition_photo_doc::Document) -> std::result::Result<Vec<u8>, String> {
        kition_photo_io::Native::save(&kdm_model::kphoto::NATIVE, document)
    }
}

/// `kition_photo_io`'s export options with the `.kphoto` writer ([`NATIVE`]).
pub fn export_options() -> kition_photo_io::ExportOptions {
    kition_photo_io::ExportOptions { native: Some(NATIVE), ..Default::default() }
}

/// The document a `.kphoto` holds, as this engine opens it ([`NATIVE`]: its rendered appearance
/// drawn again).
pub fn open_document(bytes: &[u8]) -> Result<kition_photo_doc::Document> {
    kition_photo_io::Native::open(NATIVE, bytes).map_err(EngineError::Other)
}

/// `document` as a `.kphoto` package ([`NATIVE`]: a fresh KDM state).
pub fn save_document(document: &kition_photo_doc::Document) -> Result<Vec<u8>> {
    kition_photo_io::Native::save(NATIVE, document).map_err(EngineError::Other)
}

/// [`kition_photo_io::import`] that opens a `.kphoto` too, through [`NATIVE`].
pub fn import(name: &str, bytes: &[u8]) -> std::result::Result<kition_photo_io::ImportResult, kition_photo_io::IoError> {
    kition_photo_io::import_native(name, bytes, &kition_photo_raster::Interrupt::NONE, Some(NATIVE))
}

/// Whether `name` names a `.kphoto` by its extension, as `kition_photo_io::import` decides.
pub fn is_kition_photo_name(name: &str) -> bool {
    name.rsplit(['/', '\\'])
        .next()
        .and_then(|base| base.rsplit_once('.'))
        .is_some_and(|(stem, ext)| !stem.is_empty() && ext.eq_ignore_ascii_case(kition_photo_format::EXTENSION))
}

/// The KDM state a file of this kit embeds, as its KDM content (`file.identity`, KitModel M7a):
/// a `.kphoto`'s `content.json`, which [`Session::open_file`] opens the document from, so a byte
/// copy of the file is the same document. A PSD or PSB embeds no KDM state, only the id its
/// identity block names (H5, [`crate::kdm_bridge::DOC_ID_BLOCK`]): its KDM state is one that holds
/// only that id (no content: the file is the content; opening it makes the KDM state under that id).
/// `None` for a PSD naming no document (another program's) and an empty file (one made for the
/// kit before it saved there). Other bytes, and a `.kphoto` that does not open (damaged, of
/// another schema version), are refused; never writes.
pub fn embedded_kdm_state(bytes: &[u8]) -> Result<Option<Vec<u8>>> {
    if bytes.is_empty() {
        return Ok(None);
    }
    if bytes.starts_with(b"8BPS") {
        use kdm_model::kition_kit::kdm::{ActorId, DocId, KdmState};
        use kdm_model::kition_kit::session::KitModel;
        let Some(id) = crate::kdm_bridge::psd_doc_id(bytes) else { return Ok(None) };
        let doc_id = DocId::parse(&id).map_err(kdm_error)?;
        let kdm_state = KdmState::create(kdm_model::PhotoModel::schema(), doc_id, ActorId::random()).map_err(kdm_error)?;
        return kdm_state.content_snapshot().map(Some).map_err(kdm_error);
    }
    if !kition_photo_format::is_kphoto(bytes) {
        return Err(EngineError::Other("not a Kition Photo document (.kphoto) or a PSD document (.psd, .psb)".into()));
    }
    let file = kition_photo_format::read(bytes).map_err(kdm_error)?;
    if !kdm_model::content_matches(&file.content) {
        return Err(EngineError::Other("damaged: the file's content is not a KDM state this build reads".into()));
    }
    Ok(Some(file.content))
}

/// What a `.kphoto` brings to the KDM state a host stored for it ([`embedded_bundle`]).
pub struct Embedded {
    /// The file's KDM state, as its content (`content.json`).
    pub content: Vec<u8>,
    /// The assets a package carries, with those a session of this process still holds
    /// ([`kdm_model::kphoto::recall`]).
    pub blobs: MemoryBlobs,
    /// The entries this build does not know, written back by a save.
    pub extra: Vec<(String, Vec<u8>)>,
    /// The file is a package: it saves as one again.
    pub package: bool,
}

/// What a `.kphoto` holds; `None` for any other bytes, or a `.kphoto` whose content is not a KDM
/// state this build reads.
pub fn embedded_bundle(bytes: &[u8]) -> Result<Option<Embedded>> {
    if !kition_photo_format::is_kphoto(bytes) {
        return Ok(None);
    }
    let file = kition_photo_format::read(bytes).map_err(kdm_error)?;
    if !kdm_model::content_matches(&file.content) {
        return Ok(None);
    }
    let mut blobs =
        MemoryBlobs(kition_photo_format::packed_assets(&file.extra).into_iter().map(|(hash, data)| (hash, Arc::<[u8]>::from(data))).collect());
    use kdm_model::kition_kit::kdm::{ActorId, KdmState};
    use kdm_model::kition_kit::session::KitModel;
    if let Ok(kdm_state) = KdmState::load_content(kdm_model::PhotoModel::schema(), &file.content, ActorId::random()) {
        for hash in kdm_model::state_blobs(&kdm_state) {
            if !blobs.0.contains_key(&hash)
                && let Some(data) = kdm_model::kphoto::recall(&hash)
            {
                blobs.0.insert(hash, data);
            }
        }
    }
    let package = kition_photo_format::is_package(&file.extra);
    Ok(Some(Embedded { content: file.content, blobs, extra: kition_photo_format::unpacked(&file.extra), package }))
}

/// `bytes` (a `.kphoto`) holding the document `snapshot` instead of its own (`file.fork`,
/// KitModel M7a): `content.json` is that document's content (no history) and `meta.json` names it,
/// so no earlier identity or history stays in the file; a package keeps the assets the snapshot's
/// state names, and the entries this build does not know are kept. A PSD or PSB naming a
/// document: its identity block names the snapshot's document instead, everything else as it was.
pub fn replace_kdm_state(bytes: &[u8], snapshot: &[u8]) -> Result<Vec<u8>> {
    use kdm_model::kition_kit::kdm::{ActorId, KdmState};
    use kdm_model::kition_kit::session::KitModel;
    let kdm_state = KdmState::load(kdm_model::PhotoModel::schema(), snapshot, ActorId::random()).map_err(kdm_error)?;
    if bytes.starts_with(b"8BPS") {
        return crate::kdm_bridge::psd_with_doc_id(bytes, &kdm_state.doc_id().to_string());
    }
    kdm_model::kphoto::with_kdm_state(bytes, &kdm_state).map_err(kdm_error)
}

/// `bytes` (a `.kphoto`, PSD or PSB) without the comments the file holds (`KitTemplates 1.0` TI5,
/// a document made from a template with `comments: "drop"`): a `.kphoto`'s comment threads and
/// comments leave its KDM state's content, a PSD's notes (its `Anno` block) leave the file, and
/// everything else stays as it was. A file that holds none comes back unchanged. A pure function;
/// the `.kphoto` part is the SDK's `drop_embedded_comments` with the container functions above.
pub fn without_comments(bytes: &[u8]) -> Result<Vec<u8>> {
    use kdm_model::kition_kit::session::KitModel;
    use kition_photo_io::annotations_map::ANNO;
    if bytes.starts_with(b"8BPS") {
        let mut file = kition_photo_psd::PsdFile::from_bytes(bytes).map_err(|error| EngineError::Other(format!("not a PSD: {error}")))?;
        if !file.global_blocks.iter().any(|block| block.key == ANNO) {
            return Ok(bytes.to_vec());
        }
        file.global_blocks.retain(|block| block.key != ANNO);
        return file.to_bytes().map_err(|error| EngineError::Other(format!("PSD: {error}")));
    }
    if !kition_photo_format::is_kphoto(bytes) {
        return Err(EngineError::Other("not a Kition Photo document (.kphoto) or a PSD document (.psd, .psb)".into()));
    }
    kdm_model::kition_kit::session::drop_embedded_comments(bytes, kdm_model::PhotoModel::schema(), embedded_kdm_state, replace_kdm_state)
        .map_err(EngineError::Other)
}

/// How many comments a `.kphoto`, PSD or PSB holds: a `.kphoto`'s comments (its KDM state's
/// `Comment` objects), a PSD's notes (its `Anno` block); 0 for a file that holds none.
pub fn comment_count(bytes: &[u8]) -> Result<usize> {
    use kdm_model::kition_kit::kdm::comment::COMMENT_TYPE;
    use kdm_model::kition_kit::kdm::{ActorId, KdmState};
    use kdm_model::kition_kit::session::KitModel;
    use kition_photo_io::annotations_map::{ANNO, parse_anno};
    if bytes.starts_with(b"8BPS") {
        let file = kition_photo_psd::PsdFile::from_bytes(bytes).map_err(|error| EngineError::Other(format!("not a PSD: {error}")))?;
        return Ok(file.global_block(&ANNO).and_then(|block| parse_anno(&block.data)).map_or(0, |notes| notes.len()));
    }
    let file = kition_photo_format::read(bytes).map_err(kdm_error)?;
    let kdm_state = KdmState::load_content(kdm_model::PhotoModel::schema(), &file.content, ActorId::random()).map_err(kdm_error)?;
    Ok(kdm_state.objects_of_type(COMMENT_TYPE).len())
}

impl Session {
    /// Opens any file `kition_photo_io::import` supports as a new document; a `.kphoto` opens its
    /// KDM state ([`kdm_model::kphoto::open`]: the file's content, the document's identity and
    /// object ids, no history), and a damaged one, or one of another schema version, is refused.
    /// Answers the new document's index (made active).
    pub fn open_file(&mut self, name: &str, bytes: &[u8]) -> Result<usize> {
        if is_kition_photo_name(name) || kition_photo_format::is_kphoto(bytes) {
            let opened = kdm_model::kphoto::open(bytes).map_err(kdm_error)?;
            let index = self.open_session(opened.session, name);
            if let Some(state) = self.docs.get_mut(index) {
                state.file_extra = opened.extra;
                state.file_package = opened.package;
            }
            return Ok(index);
        }
        let imported = kition_photo_io::import(name, bytes).map_err(|error| EngineError::Other(error.to_string()))?;
        let index = self.add_document(imported.document, Some(name.to_owned()));
        if let Some(state) = self.docs.get_mut(index) {
            state.unread = imported.unread;
        }
        Ok(index)
    }
}

impl DocState {
    /// Saves this document as a `.kphoto` with its KDM state: the KDM state's content, not its
    /// history (kition-sdk data model 7.4), the same bytes for the same state; no asset bytes,
    /// which the host keeps, unless the document was opened from a package. A document that has
    /// made no KDM state yet (and so gave the host no assets) saves through a fresh one under the
    /// identity its file carried, as a package. The history (undo steps, deleted layers' tiles)
    /// stays in the session and with the host.
    pub fn save_kphoto(&self) -> Result<Vec<u8>> {
        self.save_kphoto_as(self.file_package)
    }

    /// [`DocState::save_kphoto`] as a package, carrying the bytes of every asset the image names:
    /// for a process that has no host to keep them (a test's input, a sample).
    pub fn save_kphoto_package(&self) -> Result<Vec<u8>> {
        self.save_kphoto_as(true)
    }

    /// Whether the document's `.kphoto` carries its own pixels, needing no host to keep them: one
    /// opened from a package, and one that has made no KDM state yet ([`DocState::save_kphoto`]).
    pub fn saves_a_package(&self) -> bool {
        self.file_package || self.kdm().is_none()
    }

    fn save_kphoto_as(&self, package: bool) -> Result<Vec<u8>> {
        match self.kdm() {
            Some(kdm) => kdm_model::kphoto::write(kdm, &self.file_extra, package),
            None => kdm_model::kphoto::save(&self.doc, self.doc_id().as_deref()),
        }
        .map_err(kdm_error)
    }

    /// Refuses a save over the file the document was opened from while the document lacks some of
    /// what the file holds ([`DocState::unread`]): the file keeps it.
    pub fn keeps_file(&self, name: &str) -> Result<()> {
        if self.unread.is_empty() {
            return Ok(());
        }
        Err(EngineError::Other(format!(
            "{name} is not saved over, because the open image does not hold all that is in the file: {}. Save it as a Kition Image (.kphoto), or as a PSD under another name.",
            kition_photo_io::list_losses(&self.unread)
        )))
    }

    /// Refuses a `.kphoto` of an image from another file while an object layer shows a picture that
    /// cannot be drawn again: a `.kphoto` keeps an object's source and draws it on opening, so with
    /// the source not here (a linked file on another computer), or damaged, the layer would open empty
    /// or in part.
    pub fn draws_its_objects(&self) -> Result<()> {
        let mut read = std::collections::HashMap::new();
        let undrawn: Vec<String> = self
            .doc
            .walk()
            .into_iter()
            .filter(|(_, _, layer)| match &layer.content {
                LayerContent::Smart(object) => {
                    object.cache.as_ref().is_some_and(|picture| !picture.content_bounds().is_empty())
                        && !crate::object_layer_cmds::has_source(&self.doc, object, &mut read)
                }
                _ => false,
            })
            .map(|(_, _, layer)| format!("\"{}\"", layer.name))
            .collect();
        if undrawn.is_empty() {
            return Ok(());
        }
        Err(EngineError::Other(format!(
            "a Kition Image cannot keep the picture of {}: its source file is not here, cannot be read whole or holds the picture itself, and the layer would open empty or in part. Put the file back, or rasterize the layer, then save again.",
            undrawn.join(", ")
        )))
    }

    /// What the document holds that its file, a PSD, does not keep ([`kition_photo_io::not_in_psd`]);
    /// nothing for a `.kphoto`.
    pub fn not_kept(&self) -> Vec<kition_photo_io::Loss> {
        if self.psd_values { self.not_in_psd() } else { Vec::new() }
    }

    /// What a copy of the document named `name` leaves out, by the format of that name and not the
    /// document's own: a PSD or PSB has no place for some of it, a `.kphoto` holds it all.
    pub fn not_kept_in(&self, name: &str) -> Vec<kition_photo_io::Loss> {
        let lower = name.to_ascii_lowercase();
        if lower.ends_with(".psd") || lower.ends_with(".psb") { self.not_in_psd() } else { Vec::new() }
    }

    fn not_in_psd(&self) -> Vec<kition_photo_io::Loss> {
        let mut lost = kition_photo_io::not_in_psd(&self.doc);
        // The mode the file was opened in is told as what was not read.
        lost.retain(|loss| loss.kind != "colorMode" || !self.unread.iter().any(|unread| unread.kind == loss.kind && unread.name == loss.name));
        lost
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
        session.execute("paint.stroke", json!({"points": [[4, 4, 1], [50, 30, 1]], "size": 6, "color": {"rgb": "#ff0000"}})).unwrap();
    }

    /// A document that has made no KDM state yet saves through a fresh one, so every saved file
    /// names its document and its objects; no host holds its bytes, so the file is a package, and
    /// it opens whole in another session as that document.
    #[test]
    fn a_document_without_a_kdm_state_saves_with_one_as_a_package() {
        let mut a = Session::new();
        a.execute("file.new", json!({"width": 64, "height": 40, "background": "white"})).unwrap();
        assert!(a.active().unwrap().kdm().is_none(), "no KDM state was made yet");
        let bytes = a.active().unwrap().save_kphoto().unwrap();
        let file = kition_photo_format::read(&bytes).unwrap();
        assert!(!file.meta.doc_id.is_empty() && kdm_model::kdm_state_matches(&file.content), "the file holds a KDM state");
        assert!(kition_photo_format::is_package(&file.extra), "a package: no host holds the bytes");

        let mut b = Session::new();
        let index = b.open_file("round.kphoto", &bytes).unwrap();
        assert!(b.set_active(index));
        assert_eq!(b.active().unwrap().doc.size, a.active().unwrap().doc.size);
        assert_eq!(b.doc_id(), Some(file.meta.doc_id), "the document the file names");
        assert!(b.active().unwrap().kdm().unwrap().wanted_assets().is_empty(), "every byte came with the package");
        assert_eq!(b.active().unwrap().save_kphoto().unwrap(), bytes, "a document opened from a package saves as one, to its own bytes");
    }

    /// Edit, save, load: the reopened document is the same document (its `docId` and state), though
    /// the file holds its content and not its history or version (a reopen starts a new line of
    /// changes). Undo is this person's own editing session (`DocState::history`'s snapshots, which
    /// step the KDM state back); it is not part of the file, so a freshly reopened document starts
    /// with none of its own, cleanly: it is not stuck, it can take new edits (and undo those) right
    /// away. The document that saved it keeps its own undo history untouched by the save, and an
    /// unchanged document saves the same bytes again.
    #[test]
    fn a_kition_photo_with_a_kdm_state_keeps_its_identity_across_a_reload() {
        let mut a = Session::new();
        a.execute("file.new", json!({"width": 64, "height": 40, "background": "white"})).unwrap();
        painted(&mut a);
        let hash_before = a.state_hash().unwrap();
        let bytes = a.active().unwrap().save_kphoto().unwrap();
        let file = kition_photo_format::read(&bytes).unwrap();
        assert_eq!(Some(file.meta.doc_id.clone()), a.doc_id());
        assert!(!kition_photo_format::is_package(&file.extra), "the file holds no bytes: the host keeps them");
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
    /// is not read: no reader of an earlier form is kept, so the file is refused, as its identity
    /// too.
    #[test]
    fn a_kition_photo_with_a_kdm_state_of_another_schema_version_is_refused() {
        use kdm_model::kition_kit::kdm::{ActorId, DocId, KdmState, Origin as KdmOrigin};
        use kdm_model::kition_kit::session::{IdMap, KitModel};

        let mut a = Session::new();
        a.execute("file.new", json!({"width": 64, "height": 40, "background": "white"})).unwrap();
        painted(&mut a);
        let doc = a.active().unwrap().doc.clone();
        let mut schema = (*kdm_model::PhotoModel::schema()).clone();
        schema.schema_version = 3;
        let mut blobs = MemoryBlobs::default();
        let (old, ()) = KdmState::create_with(Arc::new(schema), DocId::new(), ActorId::random(), &KdmOrigin::system("create"), |tx| {
            kdm_model::write_document(tx, &doc, &mut IdMap::default(), &mut kdm_model::Nodes::default(), &mut blobs).map(|_| ())
        })
        .unwrap();
        let meta = kition_photo_format::Meta { kdm: 1, schema_version: 3, doc_id: old.doc_id().to_string(), ..Default::default() };
        let mut file = kition_photo_format::Container { meta, content: old.content_snapshot().unwrap(), extra: Vec::new() };
        kition_photo_format::pack(&mut file, blobs.0.iter().map(|(hash, data)| (hash.clone(), &data[..])));
        let bytes = kition_photo_format::write(&file).unwrap();
        assert!(embedded_kdm_state(&bytes).is_err(), "a KDM state of another schema version is not the document's identity");
        assert!(Session::new().open_file("old.kphoto", &bytes).is_err(), "nor does it open");
    }

    #[test]
    fn is_kition_photo_name_checks_the_extension() {
        assert!(is_kition_photo_name("doc.kphoto"));
        assert!(is_kition_photo_name("DOC.kphoto"));
        assert!(!is_kition_photo_name("doc.psd"));
        assert!(!is_kition_photo_name("kphoto"));
    }
}
