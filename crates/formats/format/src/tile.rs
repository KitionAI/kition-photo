//! A tile's bytes as the image stores them: canonical little-endian samples, zstd-compressed, named
//! by the SHA-256 of those encoded bytes (the asset reference `kition-asset:<sha256>` of the tile,
//! `application/x-kition-photo-tile+zstd`). The KDM state, the host's asset store and a package's
//! `assets/<sha256>` entry all hold these same bytes under the same name.

use std::io::Read;

use kition_photo_color::{PixelFormat, SampleType};
use kition_photo_geom::TILE_SIZE;
use kition_photo_raster::Tile;
use sha2::Digest;

use crate::{FormatError, Result};

/// The SHA-256 of `bytes`, lower-case hex: the name of a tile's or any other asset's bytes.
pub fn hash_bytes(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let digest = sha2::Sha256::digest(bytes);
    let mut out = String::with_capacity(64);
    for byte in digest {
        out.push(char::from(HEX[usize::from(byte >> 4)]));
        out.push(char::from(HEX[usize::from(byte & 15)]));
    }
    out
}

/// Whether `text` is a lower-case hex SHA-256, the only name an asset has.
pub fn is_hash(text: &str) -> bool {
    text.len() == 64 && text.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

fn swap_to_le(bytes: &mut [u8], sample: SampleType) {
    if cfg!(target_endian = "big") {
        match sample {
            SampleType::U8 => {}
            SampleType::U16 => bytes.as_chunks_mut::<2>().0.iter_mut().for_each(|c| c.reverse()),
            SampleType::F32 => bytes.as_chunks_mut::<4>().0.iter_mut().for_each(|c| c.reverse()),
        }
    }
}

fn tile_len(format: &PixelFormat) -> usize {
    (TILE_SIZE * TILE_SIZE) as usize * format.bytes_per_pixel()
}

fn tile_le(tile: &Tile, sample: SampleType) -> std::borrow::Cow<'_, [u8]> {
    if cfg!(target_endian = "big") {
        let mut bytes = tile.bytes().to_vec();
        swap_to_le(&mut bytes, sample);
        std::borrow::Cow::Owned(bytes)
    } else {
        std::borrow::Cow::Borrowed(tile.bytes())
    }
}

/// zstd-decompresses `data`, which must hold exactly `expected` bytes.
pub(crate) fn decompress(data: &[u8], expected: usize, what: &str) -> Result<Vec<u8>> {
    let mut decoder = ruzstd::decoding::StreamingDecoder::new(data).map_err(|e| FormatError::corrupt(format!("{what}: zstd: {e}")))?;
    let mut out = Vec::with_capacity(expected.min(64 << 20));
    (&mut decoder).take(expected as u64 + 1).read_to_end(&mut out).map_err(|e| FormatError::corrupt(format!("{what}: zstd: {e}")))?;
    if out.len() != expected {
        return Err(FormatError::corrupt(format!("{what}: expected {expected} bytes, got {}", out.len())));
    }
    Ok(out)
}

/// Encodes one tile as the image stores it and names it: canonical little-endian sample bytes,
/// zstd-compressed.
pub fn encode_tile(format: PixelFormat, tile: &Tile) -> Vec<u8> {
    ruzstd::encoding::compress_to_vec(&tile_le(tile, format.sample)[..], ruzstd::encoding::CompressionLevel::Fastest)
}

/// Reverses [`encode_tile`]: zstd-decompresses and swaps back to native-endian sample bytes
/// (`tile.bytes_mut()`'s length, `TILE_SIZE² × format.bytes_per_pixel()`).
pub fn decode_tile(format: PixelFormat, bytes: &[u8]) -> Result<Vec<u8>> {
    let mut data = decompress(bytes, tile_len(&format), "tile")?;
    swap_to_le(&mut data, format.sample);
    Ok(data)
}
