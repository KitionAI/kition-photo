//! A surface's pixels as `tiles` map entries: one asset per 256×256 tile, keyed `"x,y"`, its value
//! the reference to it ([`AssetRef`], `kition-asset:<sha256>`). The bytes are the
//! tile in `.kphoto`'s tile codec ([`kition_photo_format::encode_tile`]).

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::{Arc, Weak};

use kition_kit::kdm::asset::AssetRef;
use kition_kit::kdm::{KdmError, KdmState, ObjectId, Tx};
use kition_kit::session::{BlobSink, BlobSource};

use crate::asset::TILE_MIME;
use kition_photo_color::PixelFormat;
use kition_photo_geom::TileCoord;
use kition_photo_raster::{Surface, Tile};
use serde_json::Value;

use crate::kdm_err;

type KdmResult<T> = Result<T, KdmError>;

fn tile_key(coord: TileCoord) -> String {
    format!("{},{}", coord.tx, coord.ty)
}

fn parse_key(key: &str) -> KdmResult<TileCoord> {
    let (tx, ty) = key.split_once(',').ok_or_else(|| KdmError::Engine(format!("bad tile key `{key}`")))?;
    Ok(TileCoord { tx: tx.parse().map_err(kdm_err)?, ty: ty.parse().map_err(kdm_err)? })
}

/// Encodes each distinct tile once, across writes: a solid fill shares one `Arc<Tile>` across
/// every tile it covers, a duplicated layer shares its original's tiles, and an unchanged
/// video frame keeps its tiles, so none of them is compressed again. Keyed by the tile's address,
/// checked against a weak handle (a freed tile's address can be reused), its format, and the
/// blob still being in the store.
#[derive(Default)]
pub struct TileCache {
    map: HashMap<usize, (Weak<Tile>, PixelFormat, AssetRef)>,
    inserts: usize,
}

impl TileCache {
    /// The reference to `tile`'s bytes, kept in `blobs` (encoded once per distinct tile).
    pub(crate) fn reference(&mut self, format: PixelFormat, tile: &Arc<Tile>, blobs: &mut dyn BlobSink) -> AssetRef {
        let key = Arc::as_ptr(tile) as usize;
        if let Some((weak, cached_format, asset)) = self.map.get(&key)
            && *cached_format == format
            && weak.upgrade().is_some_and(|alive| Arc::ptr_eq(&alive, tile))
            && asset.hash().is_some_and(|hash| blobs.get(hash).is_some())
        {
            return asset.clone();
        }
        let encoded = encoded_ahead(format, tile).unwrap_or_else(|| kition_photo_format::encode_tile(format, tile));
        let blob = blobs.put(&encoded, TILE_MIME);
        if let Some(hash) = blob.hash() {
            remember(hash, format, tile);
        }
        self.map.insert(key, (Arc::downgrade(tile), format, blob.clone()));
        self.inserts += 1;
        if self.inserts >= 4096 {
            self.inserts = 0;
            self.map.retain(|_, (weak, _, _)| weak.strong_count() > 0);
        }
        blob
    }
}

/// A tile, its format and its bytes as they will be stored.
type Ahead = (Weak<Tile>, PixelFormat, Vec<u8>);

thread_local! {
    /// The tiles [`encode_ahead`] encoded and nothing has written yet, by their address (the weak
    /// handle keeps it from being used again).
    static AHEAD: RefCell<HashMap<usize, Ahead>> = RefCell::default();
}

/// Encodes `tile` before it is written, while nobody waits for it: a write that follows on this
/// thread takes these bytes, the same it would have made. They go when the tile does.
pub fn encode_ahead(format: PixelFormat, tile: &Arc<Tile>) {
    let address = Arc::as_ptr(tile) as usize;
    AHEAD.with_borrow_mut(|ahead| {
        if ahead.get(&address).is_none_or(|(_, of, _)| *of != format) {
            ahead.retain(|_, (weak, _, _)| weak.strong_count() > 0);
            ahead.insert(address, (Arc::downgrade(tile), format, kition_photo_format::encode_tile(format, tile)));
        }
    });
}

/// The bytes [`encode_ahead`] made of `tile`, given away.
fn encoded_ahead(format: PixelFormat, tile: &Arc<Tile>) -> Option<Vec<u8>> {
    let (_, of, encoded) = AHEAD.with_borrow_mut(|ahead| ahead.remove(&(Arc::as_ptr(tile) as usize)))?;
    (of == format).then_some(encoded)
}

/// The tiles in memory whose stored bytes are known, by the hash of those bytes.
#[derive(Default)]
struct Known {
    map: HashMap<String, (Weak<Tile>, PixelFormat)>,
    inserts: usize,
}

thread_local! {
    static KNOWN: RefCell<Known> = RefCell::default();
}

/// Notes that `tile` is what the bytes of `hash` decode to. The weak handle neither keeps the
/// tile nor follows it when its pixels change (`Arc::make_mut` leaves weak handles behind).
fn remember(hash: &str, format: PixelFormat, tile: &Arc<Tile>) {
    KNOWN.with_borrow_mut(|known| {
        known.map.insert(hash.to_owned(), (Arc::downgrade(tile), format));
        known.inserts += 1;
        if known.inserts >= 4096 {
            known.inserts = 0;
            known.map.retain(|_, (weak, _)| weak.strong_count() > 0);
        }
    });
}

/// The tile the bytes of `hash` decode to, when somebody still has it: an undo reads a layer
/// whose tiles are nearly all in the view it leaves or the one it returns to.
fn remembered(hash: &str, format: PixelFormat) -> Option<Arc<Tile>> {
    KNOWN.with_borrow(|known| known.map.get(hash).filter(|(_, of)| *of == format).and_then(|(weak, _)| weak.upgrade()))
}

/// Where a write puts blobs: the store, and the tile cache that saves re-encoding.
pub struct Sink<'a> {
    pub(crate) blobs: &'a mut dyn BlobSink,
    pub(crate) cache: &'a mut TileCache,
}

impl<'a> Sink<'a> {
    pub fn new(blobs: &'a mut dyn BlobSink, cache: &'a mut TileCache) -> Self {
        Self { blobs, cache }
    }

    pub(crate) fn tile(&mut self, format: PixelFormat, tile: &Arc<Tile>) -> KdmResult<Value> {
        serde_json::to_value(self.cache.reference(format, tile, self.blobs)).map_err(kdm_err)
    }
}

impl BlobSource for Sink<'_> {
    fn get(&self, hash: &str) -> Option<Arc<[u8]>> {
        self.blobs.get(hash)
    }
}

impl BlobSink for Sink<'_> {
    fn put(&mut self, bytes: &[u8], mime: &str) -> AssetRef {
        self.blobs.put(bytes, mime)
    }
}

/// Writes every tile of `surface` onto `owner`'s `tiles` map (full write: used by
/// [`crate::write_document`] and whenever a surface is created fresh).
pub(crate) fn write_all(tx: &mut Tx<'_>, owner: &ObjectId, surface: &Surface, blobs: &mut Sink<'_>) -> KdmResult<()> {
    for (coord, tile) in surface.tiles() {
        let blob = blobs.tile(surface.format(), tile)?;
        tx.map_set(owner, "tiles", &tile_key(*coord), blob)?;
    }
    Ok(())
}

/// Why a write over pixels whose bytes have not arrived is refused.
pub const PIXELS_LOADING: &str = "some of the image's pixels have not loaded yet: try again when they have";

/// Writes only the tiles that differ between `before` and `after` (pointer identity first, a
/// byte compare only when the pointers differ), plus deletes for tiles `after` dropped. Answers
/// whether it wrote anything.
pub(crate) fn write_diff(tx: &mut Tx<'_>, owner: &ObjectId, before: &Surface, after: &Surface, blobs: &mut Sink<'_>) -> KdmResult<bool> {
    let mut wrote = false;
    let format = after.format();
    for (coord, tile) in after.tiles() {
        let unchanged = before.tile(*coord).is_some_and(|prior| Arc::ptr_eq(prior, tile) || prior == tile);
        if unchanged {
            continue;
        }
        let key = tile_key(*coord);
        // A tile whose bytes this session has not received was read as empty: replacing it would
        // drop pixels nobody here could see. Refused until they arrive.
        if before.tile(*coord).is_none()
            && let Ok(current) = tx.map_get(owner, "tiles", &key)
            && let Ok(current) = serde_json::from_value::<AssetRef>(current)
            && current.hash().is_some_and(|hash| blobs.get(hash).is_none())
        {
            return Err(KdmError::Engine(PIXELS_LOADING.into()));
        }
        let blob = blobs.tile(format, tile)?;
        tx.map_set(owner, "tiles", &key, blob)?;
        wrote = true;
    }
    for (coord, _) in before.tiles() {
        if after.tile(*coord).is_none() {
            tx.map_delete(owner, "tiles", &tile_key(*coord))?;
            wrote = true;
        }
    }
    Ok(wrote)
}

fn decode(format: PixelFormat, hash: &str, bytes: &[u8]) -> KdmResult<Arc<Tile>> {
    let pixels = kition_photo_format::decode_tile(format, bytes).map_err(kdm_err)?;
    let mut scratch = Surface::new(format);
    let origin = TileCoord { tx: 0, ty: 0 };
    let target = scratch.tile_mut(origin).bytes_mut();
    if target.len() != pixels.len() {
        return Err(KdmError::Engine(format!("tile {hash} has the wrong size")));
    }
    target.copy_from_slice(&pixels);
    scratch.tile(origin).cloned().ok_or_else(|| KdmError::Engine("tile not created".into()))
}

/// Rebuilds a surface from `owner`'s `tiles` map (a committed KDM state).
/// Tiles with the same blob decode once and share one `Arc<Tile>`, as they did when written (a
/// solid fill's tiles), so a reload does not multiply their memory.
pub(crate) fn read_all(
    kdm_state: &KdmState,
    owner: &ObjectId,
    format: PixelFormat,
    default_pixel: &[f32],
    blobs: &dyn BlobSource,
) -> KdmResult<Surface> {
    let mut surface = Surface::with_default(format, default_pixel);
    let mut decoded: HashMap<String, Arc<Tile>> = HashMap::new();
    let mut placed = Vec::new();
    for (key, value) in kdm_state.map_entries(owner, "tiles")? {
        let coord = parse_key(&key)?;
        let reference: AssetRef = serde_json::from_value(value).map_err(|_| KdmError::Engine(format!("tile `{key}` is not an asset reference")))?;
        let hash = reference.hash().ok_or_else(|| KdmError::Engine(format!("tile `{key}` is not an asset reference")))?;
        let tile = match decoded.get(hash) {
            Some(tile) => tile.clone(),
            None => {
                // Not arrived yet: the default pixel until the editor hands the bytes over.
                let Some(bytes) = crate::asset::fetch_tile(blobs, &reference)? else { continue };
                let tile = match remembered(hash, format) {
                    Some(tile) => tile,
                    None => {
                        let tile = decode(format, hash, &bytes)?;
                        remember(hash, format, &tile);
                        tile
                    }
                };
                decoded.insert(hash.to_owned(), tile.clone());
                tile
            }
        };
        placed.push((coord, tile));
    }
    surface.put_tiles(placed);
    Ok(surface)
}

#[cfg(test)]
mod tests {
    use super::*;
    use kition_photo_geom::Rect;

    fn tile(shade: f32) -> Arc<Tile> {
        let mut surface = Surface::new(PixelFormat::RGBA8);
        surface.write_region(Rect::from_xywh(3, 5, 1, 1), &[shade, 0.5, 0.25, 1.0]);
        surface.tiles().next().unwrap().1.clone()
    }

    /// A tile encoded ahead gives the bytes a write makes, once, and to its own format only.
    #[test]
    fn bytes_encoded_ahead_go_to_the_write() {
        let (a, b) = (tile(0.2), tile(0.8));
        encode_ahead(PixelFormat::RGBA8, &a);
        encode_ahead(PixelFormat::RGBA8, &a);
        encode_ahead(PixelFormat::RGBA8, &b);
        assert_eq!(encoded_ahead(PixelFormat::RGBA8, &a), Some(kition_photo_format::encode_tile(PixelFormat::RGBA8, &a)));
        assert_eq!(encoded_ahead(PixelFormat::RGBA8, &a), None, "given away");
        assert_eq!(encoded_ahead(PixelFormat::GRAY8, &b), None, "another format's");
        assert_eq!(AHEAD.with_borrow(HashMap::len), 0);
    }

    /// A stored tile somebody still has is that tile; one whose pixels changed since, or that
    /// nobody has, is not.
    #[test]
    fn a_tile_in_memory_is_not_decoded_again() {
        let mut a = tile(0.4);
        remember("a", PixelFormat::RGBA8, &a);
        assert!(remembered("a", PixelFormat::RGBA8).is_some_and(|known| Arc::ptr_eq(&known, &a)));
        assert!(remembered("a", PixelFormat::GRAY8).is_none(), "another format's");
        assert!(remembered("b", PixelFormat::RGBA8).is_none(), "other bytes");
        Arc::make_mut(&mut a).bytes_mut()[0] ^= 1;
        assert!(remembered("a", PixelFormat::RGBA8).is_none(), "its pixels changed");
        let b = tile(0.6);
        remember("b", PixelFormat::RGBA8, &b);
        drop(b);
        assert!(remembered("b", PixelFormat::RGBA8).is_none(), "gone");
    }

    /// The bytes of tiles nobody has any more make room for the next.
    #[test]
    fn bytes_of_a_dropped_tile_go() {
        encode_ahead(PixelFormat::RGBA8, &tile(0.1));
        let kept = tile(0.3);
        encode_ahead(PixelFormat::RGBA8, &kept);
        assert_eq!(AHEAD.with_borrow(HashMap::len), 1);
    }
}
