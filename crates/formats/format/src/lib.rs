//! # kition-photo-format
//!
//! The `.kphoto` file (architecture §9): kition-sdk's Kition document file (`KitModel` M25 to
//! M27), read and written by `kition-container` for Photo's format ([`PHOTO`]). A ZIP whose
//! entries are, in this order,
//!
//! | Entry | Compression | Content |
//! | --- | --- | --- |
//! | `mimetype` | STORE, first, no extra field | the ASCII bytes `application/vnd.kition.photo+zip` |
//! | `meta.json` | DEFLATE | [`Meta`] (`format` `kition.photo`, `formatVersion`, `kit` `kit.photo`, `kdm`, `schemaVersion`, `docId`) |
//! | `content.json` | DEFLATE (level 6) | the image's content: the KDM content encoding (kition-sdk data model 7.4), its state and nothing else |
//!
//! The content holds the document's id and its objects' ids, so a byte copy of the file is the
//! same document. The file holds no history, no person's view ([`view_state`] keeps that for the
//! host's `view-state` store), no preview, and no asset bytes: every tile and every other byte the
//! image names is an asset reference (`kition-asset:<sha256>`, `KitModel` M30) whose bytes the host
//! keeps. Any other entry with a safe name is kept byte for byte and written back
//! ([`Container::extra`]).
//!
//! A **package** is such a file with the bytes of the assets its content names beside it, under
//! `assets/<sha256>` ([`pack`], read back by [`packed_assets`]): a copy for a process that has no
//! host to keep the assets (an object layer's embedded contents, a sample, a test's input). A
//! tile's asset is its encoded bytes ([`encode_tile`]); any other asset is its bytes as they are.
//!
//! The reader refuses, opening nothing and never panicking, what `kition-container` refuses
//! (`not-a-photo`: no stored `mimetype` first entry naming Photo's media type, or a `meta.json`
//! naming another format; `damaged`: a missing part, an unsafe or duplicate entry name, encryption,
//! ZIP64, a limit broken; `too-new`: a newer `formatVersion`) and, on top of it, (`damaged`) a
//! `meta.json` naming another kit or no document, and any entry of the bytes an image keeps
//! outside a package's `assets/` (`tiles/`, `blobs/`, `manifest.json`); the writer leaves such an
//! entry out. The same parts give the same bytes.
//!
//! What the content holds is `kdm-model`'s business (`kdm_model::kphoto` opens and saves a
//! document); this crate knows the file's parts, the tile codec, saving a file to disk
//! ([`atomic`]) and the host's files ([`host_files`]).
#![forbid(unsafe_code)]
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::unimplemented, clippy::todo, clippy::unreachable)]

pub mod atomic;
mod finite;
pub mod host_files;
pub mod read;
mod tile;
pub mod view_state;

pub use atomic::atomic_write;
pub use kition_container::{Container, ContainerError, FORMAT_VERSION, Format, Meta};
pub use read::read_file;
pub use tile::{decode_tile, encode_tile, hash_bytes as content_hash, is_hash};

/// File extension of the native format.
pub const EXTENSION: &str = "kphoto";
/// The file's media type, also its `mimetype` entry.
pub const MIME: &str = "application/vnd.kition.photo+zip";
/// `meta.json`'s `format`.
pub const FORMAT: &str = "kition.photo";
/// `meta.json`'s `kit`.
pub const KIT: &str = "kit.photo";

/// Kition Photo's file format.
pub const PHOTO: Format = Format { media_type: MIME, name: FORMAT, kit: KIT, product: "Kition Photo", not_ours: "not-a-photo", too_new: "too-new" };

/// Where a package keeps the bytes of the assets its content names.
pub const PACKED: &str = "assets/";

/// Entries a `.kphoto` never holds: an image's bytes outside a package's `assets/`.
const RESERVED: [&str; 3] = ["tiles/", "blobs/", "manifest.json"];

fn reserved(name: &str) -> bool {
    RESERVED.iter().any(|prefix| name.starts_with(prefix))
}

/// Errors of the view state and the tile codec.
#[derive(Debug, thiserror::Error)]
pub enum FormatError {
    #[error("damaged: {0}")]
    Corrupt(String),
    #[error("I/O: {0}")]
    Io(#[from] std::io::Error),
    #[error("JSON: {0}")]
    Json(#[from] serde_json::Error),
}

impl FormatError {
    pub(crate) fn corrupt(msg: impl Into<String>) -> Self {
        FormatError::Corrupt(msg.into())
    }
}

pub type Result<T> = std::result::Result<T, FormatError>;

/// Whether the bytes start like a `.kphoto` file: a ZIP whose first local entry is a stored
/// `mimetype` holding Photo's media type.
pub fn is_kphoto(bytes: &[u8]) -> bool {
    PHOTO.is_container(bytes)
}

/// Reads a `.kphoto` file's parts. Never writes, never panics on bad input.
pub fn read(bytes: &[u8]) -> std::result::Result<Container, ContainerError> {
    let container = PHOTO.read(bytes)?;
    if container.meta.kit != KIT {
        return Err(ContainerError::Damaged(format!("meta.json names the kit {:?}, not {KIT}", container.meta.kit)));
    }
    if container.meta.doc_id.is_empty() {
        return Err(ContainerError::Damaged("meta.json names no document".into()));
    }
    if let Some((name, _)) = container.extra.iter().find(|(name, _)| reserved(name)) {
        return Err(ContainerError::Damaged(format!(
            "{name}: a .kphoto holds no image bytes outside a package's assets/ (they are the host's assets)"
        )));
    }
    Ok(container)
}

/// Writes a `.kphoto` file: the entries in the order of the crate docs, unknown entries last (a
/// `tiles/`, `blobs/` or `manifest.json` entry left out). `meta.format`, `meta.formatVersion` and
/// `meta.kit` are set here.
pub fn write(container: &Container) -> std::result::Result<Vec<u8>, ContainerError> {
    if container.extra.iter().any(|(name, _)| reserved(name)) {
        let extra = container.extra.iter().filter(|(name, _)| !reserved(name)).cloned().collect();
        return PHOTO.write(&Container { extra, ..container.clone() });
    }
    PHOTO.write(container)
}

/// `container` packed with `assets` (each `(sha256, bytes)`) beside its content, as
/// `assets/<sha256>` entries sorted by name; entries it already has, empty assets and bytes that
/// do not hash to their name are left out.
pub fn pack<B: AsRef<[u8]>>(container: &mut Container, assets: impl IntoIterator<Item = (String, B)>) {
    for (hash, bytes) in assets {
        let bytes = bytes.as_ref();
        let name = format!("{PACKED}{hash}");
        if !bytes.is_empty() && is_hash(&hash) && content_hash(bytes) == hash && !container.extra.iter().any(|(known, _)| *known == name) {
            container.extra.push((name, bytes.to_vec()));
        }
    }
    container.extra.sort_by(|a, b| a.0.cmp(&b.0));
}

/// Whether a file's entries (`extra`) make it a package: it carries an `assets/` entry.
pub fn is_package(extra: &[(String, Vec<u8>)]) -> bool {
    extra.iter().any(|(name, _)| name.starts_with(PACKED))
}

/// The assets a package carries (`assets/<sha256>`), as `(sha256, bytes)`; entries whose bytes do
/// not hash to their name are left out.
pub fn packed_assets(extra: &[(String, Vec<u8>)]) -> Vec<(String, Vec<u8>)> {
    extra
        .iter()
        .filter_map(|(name, bytes)| {
            let hash = name.strip_prefix(PACKED).filter(|hash| is_hash(hash))?;
            (content_hash(bytes) == hash).then(|| (hash.to_owned(), bytes.clone()))
        })
        .collect()
}

/// A file's entries without a package's `assets/`: what a save writes back as it came.
pub fn unpacked(extra: &[(String, Vec<u8>)]) -> Vec<(String, Vec<u8>)> {
    extra.iter().filter(|(name, _)| !name.starts_with(PACKED)).cloned().collect()
}

#[cfg(test)]
mod tests;
