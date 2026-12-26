//! Opening and saving a `.kphoto` (architecture §9): the Kition document file
//! ([`kition_photo_format`]) whose `content.json` is the image's KDM state content, so every saved
//! image has a KDM state and every file names its document and its objects.
//!
//! - [`write`] saves a session's KDM state: its content, `meta.json`'s copies of its identity, the
//!   entries the file had that this build does not know, and, for a package, the bytes of every
//!   asset the content names (`assets/<sha256>`). A plain file holds no bytes: the host keeps
//!   them (the session's [`PhotoSession::assets`]).
//! - [`save`] saves a document that has no KDM state yet: it makes a fresh one (under the identity
//!   the document's file carried, if any) and writes it as a package, since no host holds its
//!   bytes.
//! - [`open`] opens a file as a session on a new line of changes, with the bytes a package
//!   carries and those named by a plain file this process wrote ([`recall`]): a file saved and
//!   opened again in one process finds its bytes as it would in the host's store. What is still missing
//!   the session reports as wanted ([`PhotoSession::wanted_assets`]).
//! - [`package_every_file`] makes every file a package, for a process without a host store (the
//!   headless kit).
//! - [`NATIVE`] is the reader and writer `kition-photo-io` takes for a `.kphoto` (an import, an
//!   export, a nested `.kphoto` in a PSD's object layer).

use std::collections::{BTreeMap, HashMap};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

use kition_kit::kdm::{ActorId, KdmError, KdmState};
use kition_kit::session::{KitError, KitModel, MemoryBlobs};
use kition_photo_doc::Document;
use kition_photo_format::{Container, ContainerError, Meta};

use crate::{PhotoModel, PhotoSession, Result};

/// A `.kphoto` opened ([`open`]).
pub struct Opened {
    /// The image as a KDM state on a new line of changes.
    pub session: PhotoSession,
    /// The file's entries this build does not know, kept to be written back ([`write`]).
    pub extra: Vec<(String, Vec<u8>)>,
    /// The file was a package: it saves as one again.
    pub package: bool,
}

/// Every `.kphoto` this process writes is a package ([`package_every_file`]).
static EVERY_FILE_A_PACKAGE: AtomicBool = AtomicBool::new(false);

/// Makes every `.kphoto` this process writes a package (`on`), or only those [`write`] is asked
/// for: for a process that has no host to keep the assets, as the headless kit, whose files an
/// agent reads, copies and opens elsewhere.
pub fn package_every_file(on: bool) {
    EVERY_FILE_A_PACKAGE.store(on, Ordering::Relaxed);
}

/// The bytes of the assets plain files this process wrote name, by hash. In the page (wasm) only
/// as long as a session holds them: the editor's host keeps every asset, and the page saves after
/// each edit, so holding them would keep every tile ever saved. In a native process (a test, an
/// example, a tool) for the process's life, so a plain file it wrote opens whole in it later; the
/// headless kit writes packages only, which need none of this.
#[cfg(target_arch = "wasm32")]
type Held = std::sync::Weak<[u8]>;
#[cfg(not(target_arch = "wasm32"))]
type Held = Arc<[u8]>;

fn held() -> &'static Mutex<HashMap<String, Held>> {
    static HELD: OnceLock<Mutex<HashMap<String, Held>>> = OnceLock::new();
    HELD.get_or_init(Default::default)
}

/// Keeps `assets` findable by [`recall`] (see [`Held`]).
fn remember(assets: &[(String, Arc<[u8]>)]) {
    let Ok(mut held) = held().lock() else { return };
    #[cfg(target_arch = "wasm32")]
    {
        held.retain(|_, known| known.strong_count() > 0);
        for (hash, bytes) in assets {
            held.insert(hash.clone(), Arc::downgrade(bytes));
        }
    }
    #[cfg(not(target_arch = "wasm32"))]
    for (hash, bytes) in assets {
        held.entry(hash.clone()).or_insert_with(|| bytes.clone());
    }
}

/// The bytes of the asset `hash`, when a plain file this process wrote named them (see [`Held`]).
pub fn recall(hash: &str) -> Option<Arc<[u8]>> {
    let held = held().lock().ok()?;
    #[cfg(target_arch = "wasm32")]
    return held.get(hash)?.upgrade();
    #[cfg(not(target_arch = "wasm32"))]
    held.get(hash).cloned()
}

fn file_error(error: ContainerError) -> KitError {
    KitError::new(error.to_string())
}

/// `session`'s KDM state as a `.kphoto`: its content, `meta.json`'s copies of its identity, `extra`
/// (a file's entries this build does not know, a package's `assets/` left out), and with
/// `package` (or in a process where [`package_every_file`]) the bytes of every asset the content
/// names. The same state gives the same bytes.
pub fn write(session: &PhotoSession, extra: &[(String, Vec<u8>)], package: bool) -> Result<Vec<u8>> {
    let package = package || EVERY_FILE_A_PACKAGE.load(Ordering::Relaxed);
    let content = session.content()?;
    if !package {
        remember(&content.blobs);
    }
    let kdm_state = session.kdm_state();
    let meta = Meta {
        kdm: kition_kit::kdm::KDM_VERSION,
        schema_version: kdm_state.schema().schema_version,
        doc_id: kdm_state.doc_id().to_string(),
        ..Meta::default()
    };
    let mut container = Container { meta, content: content.content, extra: kition_photo_format::unpacked(extra) };
    if package {
        kition_photo_format::pack(&mut container, content.blobs.iter().map(|(hash, bytes)| (hash.clone(), &bytes[..])));
    }
    kition_photo_format::write(&container).map_err(file_error)
}

/// `document`, which has no KDM state yet, as a package: a fresh KDM state under `doc_id` (the
/// identity its file carried; a new one when `None`) with the bytes of every asset it names.
pub fn save(document: &Document, doc_id: Option<&str>) -> Result<Vec<u8>> {
    write(&PhotoSession::create_with_id(document, doc_id)?, &[], true)
}

/// Opens a `.kphoto` (see the module docs). Refuses what [`kition_photo_format::read`] refuses,
/// content of another schema version (`too-new` when newer), a host's snapshot (the content with
/// its `version`) in the content's place (`damaged`) and a `meta.json` naming another
/// document than the content.
pub fn open(bytes: &[u8]) -> Result<Opened> {
    let file = kition_photo_format::read(bytes).map_err(file_error)?;
    let kdm_state = KdmState::load_content(PhotoModel::schema(), &file.content, ActorId::random()).map_err(|error| match error {
        KdmError::NewerSchema { .. } => KitError::new(format!("too-new: {error}")),
        other => KitError::new(format!("damaged: {other}")),
    })?;
    if !crate::same_schema(&kdm_state) {
        return Err(KitError::new(format!(
            "damaged: the content was written with another schema version ({}); this build reads version {}",
            kdm_state.min_schema_version(),
            kdm_state.schema().schema_version
        )));
    }
    let doc_id = kdm_state.doc_id().to_string();
    if file.meta.doc_id != doc_id {
        return Err(KitError::new(format!("damaged: meta.json names document {}, the content {doc_id}", file.meta.doc_id)));
    }
    let package = kition_photo_format::is_package(&file.extra);
    let mut blobs = MemoryBlobs::default();
    for (hash, bytes) in kition_photo_format::packed_assets(&file.extra) {
        blobs.0.insert(hash, Arc::from(bytes));
    }
    for hash in crate::state_blobs(&kdm_state) {
        if !blobs.0.contains_key(&hash)
            && let Some(bytes) = recall(&hash)
        {
            blobs.0.insert(hash, bytes);
        }
    }
    let session = PhotoSession::from_kdm_state(kdm_state, blobs)?;
    reserve_ids(session.document());
    Ok(Opened { session, extra: kition_photo_format::unpacked(&file.extra), package })
}

/// Layers made after an open take ids none of the opened layers has: the process's counter of
/// unnumbered ids moves past the largest such id the file stored (an id far past it, more than
/// ten million, is left alone: it is no counter's).
fn reserve_ids(document: &Document) {
    let max = document.walk().into_iter().map(|(_, _, layer)| layer.id.0).max().unwrap_or(0);
    let probe = kition_photo_doc::next_unnumbered_id();
    if max >= probe && max - probe <= 10_000_000 {
        kition_photo_doc::ensure_ids_above(max);
    }
}

/// The document a `.kphoto` holds ([`open`]).
pub fn open_document(bytes: &[u8]) -> Result<Document> {
    Ok(open(bytes)?.session.document().clone())
}

/// The assets `bytes` (a `.kphoto`) names and does not carry, each one's type by its hash: what a
/// store must hold for this file to open whole, whatever its image has become since it was written.
pub fn named_assets(bytes: &[u8]) -> Result<BTreeMap<String, String>> {
    let file = kition_photo_format::read(bytes).map_err(file_error)?;
    let content: serde_json::Value = serde_json::from_slice(&file.content).map_err(|error| KitError::new(format!("damaged: {error}")))?;
    let mut named = BTreeMap::new();
    crate::asset::collect_types(&content, &mut named);
    for (name, _) in &file.extra {
        if let Some(hash) = name.strip_prefix(kition_photo_format::PACKED) {
            named.remove(hash);
        }
    }
    Ok(named)
}

/// `bytes` (a `.kphoto`) holding `kdm_state`'s content instead of its own (`file.fork`): `meta.json`
/// names `kdm_state`'s document, and of a package's assets only those `kdm_state`'s state names stay;
/// the other entries the file had stay as they were.
pub fn with_kdm_state(bytes: &[u8], kdm_state: &KdmState) -> Result<Vec<u8>> {
    let mut file = kition_photo_format::read(bytes).map_err(file_error)?;
    let keep = crate::state_blobs(kdm_state);
    file.extra.retain(|(name, _)| name.strip_prefix(kition_photo_format::PACKED).is_none_or(|hash| keep.contains(hash)));
    file.meta.doc_id = kdm_state.doc_id().to_string();
    file.meta.schema_version = kdm_state.schema().schema_version;
    file.content = kdm_state.content_snapshot().map_err(crate::kit_err)?;
    kition_photo_format::write(&file).map_err(file_error)
}

/// The `.kphoto` reader and writer `kition-photo-io` takes ([`kition_photo_io::Native`]): it opens
/// a file as [`open_document`] does and saves a document as [`save`] does, a package.
#[derive(Debug)]
pub struct Kphoto;

/// [`Kphoto`], for `kition_photo_io`'s options.
pub static NATIVE: Kphoto = Kphoto;

impl kition_photo_io::Native for Kphoto {
    fn open(&self, bytes: &[u8]) -> std::result::Result<Document, String> {
        open_document(bytes).map_err(|error| error.to_string())
    }

    fn save(&self, document: &Document) -> std::result::Result<Vec<u8>, String> {
        save(document, None).map_err(|error| error.to_string())
    }
}
