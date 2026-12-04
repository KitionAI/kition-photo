//! References to assets the host keeps (the kit asset standard; Kit UI protocol section 7k,
//! `asset.put` and `asset.get`). Every binary the image names is an asset: each 256×256 tile of a
//! layer, mask, channel or video frame, a pattern's tiles, the ICC profile, EXIF, the PSD parts
//! kept verbatim (resources, global blocks, a layer's unknown blocks, the raw descriptors of type,
//! shape, smart object and style) and an embedded smart object's source file. The replica names
//! each `kition-asset:<sha256>` and never holds the bytes, so a change, a snapshot and a `.kphoto`
//! carry references only.
//!
//! The bytes are the host's (the workspace's `.kition/objects/` on the person's machine, the object
//! store on Kition One). The session keeps the ones it has by hash for this session only: those it
//! wrote, those a file brought, and those the editor read from the host and handed over
//! ([`crate::PhotoSession::add_asset`]). A tile whose bytes the session does not have yet is read
//! as empty (the editor asks the host for it, [`crate::PhotoSession::wanted_assets`]); writing over
//! it is refused until its bytes arrive, so a change made meanwhile never replaces pixels it could
//! not see.
//!
//! A reference is an [`AssetRef`]: `{"asset": "kition-asset:<sha256>", "hash", "mime", "size"}`,
//! the reference with what it says of the asset beside it (the kit asset standard, R3). The hash,
//! type and size in KDM's blob shape make the SDK read the value as one blob: a change shows it
//! changed whole, and an agent's premise guard reads a tile's bytes at an earlier basis through
//! the history's blob reads. A tile's type is the tile codec ([`TILE_MIME`]).

use std::cell::RefCell;
use std::collections::BTreeSet;
use std::sync::Arc;

use kition_kit::kdm::KdmError;
use kition_kit::session::{BlobSink, BlobSource};
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// The prefix of a reference to an asset the host keeps.
pub const ASSET_REF_PREFIX: &str = "kition-asset:";

/// The type of a tile's bytes: `.kphoto`'s tile codec ([`kition_photo_format::encode_tile`]).
pub const TILE_MIME: &str = "application/x-kition-photo-tile+zstd";

/// Whether `hash` is a SHA-256 as the host names assets: 64 lower-case hexadecimal characters.
pub fn is_asset_hash(hash: &str) -> bool {
    hash.len() == 64 && hash.bytes().all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

/// The reference that names the asset `hash`: `kition-asset:<hash>`.
pub fn asset_ref(hash: &str) -> String {
    format!("{ASSET_REF_PREFIX}{hash}")
}

/// The hash a reference names, when it names one.
pub fn asset_hash_of(reference: &str) -> Option<&str> {
    reference.strip_prefix(ASSET_REF_PREFIX).filter(|hash| is_asset_hash(hash))
}

/// A reference to one asset, with what it says of it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AssetRef {
    /// `kition-asset:<sha256>`.
    pub asset: String,
    /// The SHA-256 the reference names (KDM's blob shape).
    pub hash: String,
    pub mime: String,
    pub size: u64,
}

impl AssetRef {
    pub fn new(hash: &str, mime: &str, size: u64) -> Self {
        Self { asset: asset_ref(hash), hash: hash.to_owned(), mime: mime.to_owned(), size }
    }

    /// The hash it names, when the reference names one and agrees with `hash`.
    pub fn named(&self) -> Option<&str> {
        asset_hash_of(&self.asset).filter(|hash| *hash == self.hash)
    }
}

/// Every asset hash `value` names (an [`AssetRef`]'s), at any depth.
pub fn collect(value: &Value, out: &mut Vec<String>) {
    match value {
        Value::Object(map) => {
            if let Some(hash) = map.get("asset").and_then(Value::as_str).and_then(asset_hash_of) {
                out.push(hash.to_owned());
                return;
            }
            map.values().for_each(|item| collect(item, out));
        }
        Value::Array(items) => items.iter().for_each(|item| collect(item, out)),
        _ => {}
    }
}

/// Keeps `bytes` in the session's store and answers the reference to them.
pub(crate) fn embed(blobs: &mut dyn BlobSink, bytes: &[u8], mime: &str) -> AssetRef {
    if let Some(known) = placeholder_of(bytes) {
        return known;
    }
    let blob = blobs.put(bytes, mime);
    AssetRef::new(&blob.hash, &blob.mime, blob.size)
}

/// The bytes `asset` names. When the session does not have them yet they read as a placeholder
/// that stands for the reference: written back unchanged ([`embed`]), so an edit made meanwhile
/// keeps the reference, and noted as wanted ([`take_missing`]).
pub(crate) fn fetch(blobs: &dyn BlobSource, asset: &AssetRef) -> Result<Arc<[u8]>, KdmError> {
    let hash = asset.named().ok_or_else(|| KdmError::Engine(format!("`{}` is not an asset reference", asset.asset)))?;
    Ok(match blobs.get(hash) {
        Some(bytes) => bytes,
        None => {
            missing(hash);
            let mut bytes = PLACEHOLDER.to_vec();
            bytes.extend_from_slice(&serde_json::to_vec(asset).map_err(|error| KdmError::Engine(error.to_string()))?);
            Arc::from(bytes)
        }
    })
}

/// The bytes of the tile `asset` names, or `None` (noted as wanted) when the session lacks them.
pub(crate) fn fetch_tile(blobs: &dyn BlobSource, asset: &AssetRef) -> Result<Option<Arc<[u8]>>, KdmError> {
    let hash = asset.named().ok_or_else(|| KdmError::Engine(format!("`{}` is not an asset reference", asset.asset)))?;
    Ok(match blobs.get(hash) {
        Some(bytes) => Some(bytes),
        None => {
            missing(hash);
            None
        }
    })
}

const PLACEHOLDER: &[u8] = b"kition-asset-pending:";

/// Whether `bytes` are a placeholder, and the reference it stands for.
fn placeholder_of(bytes: &[u8]) -> Option<AssetRef> {
    serde_json::from_slice::<AssetRef>(bytes.strip_prefix(PLACEHOLDER)?).ok().filter(|asset| asset.named().is_some())
}

/// Whether `bytes` stand for an asset whose bytes have not arrived (never parse those).
pub fn is_placeholder(bytes: &[u8]) -> bool {
    bytes.starts_with(PLACEHOLDER)
}

thread_local! {
    static MISSING: RefCell<BTreeSet<String>> = const { RefCell::new(BTreeSet::new()) };
}

fn missing(hash: &str) {
    MISSING.with(|set| set.borrow_mut().insert(hash.to_owned()));
}

/// The hashes reads on this thread found no bytes for since the last call.
pub(crate) fn take_missing() -> BTreeSet<String> {
    MISSING.with(|set| std::mem::take(&mut *set.borrow_mut()))
}

#[cfg(test)]
mod tests {
    use super::*;

    const HASH: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

    #[test]
    fn references_name_a_lower_case_sha256() {
        assert_eq!(asset_hash_of(&asset_ref(HASH)), Some(HASH));
        assert_eq!(asset_hash_of("kition-asset:abc"), None);
        assert_eq!(asset_hash_of(&format!("kition-asset:{}", HASH.to_uppercase())), None);
        assert_eq!(asset_hash_of(HASH), None, "a bare hash is not a reference");
    }

    /// An asset read before its bytes arrived is written back as the same reference.
    #[test]
    fn a_pending_asset_is_written_back_as_its_reference() {
        let known = AssetRef::new(HASH, "application/octet-stream", 7);
        let mut store = kition_kit::session::MemoryBlobs::default();
        let bytes = fetch(&store, &known).unwrap();
        assert!(is_placeholder(&bytes));
        assert!(take_missing().contains(HASH));
        assert_eq!(embed(&mut store, &bytes, "application/octet-stream"), known);
        assert!(store.0.is_empty(), "nothing was stored for it");
    }
}
