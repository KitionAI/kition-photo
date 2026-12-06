#![allow(clippy::unwrap_used, clippy::indexing_slicing, clippy::panic)]

use std::sync::Arc;

use kition_photo_color::{ColorMode, PixelFormat, SampleType};
use kition_photo_raster::Surface;

use super::*;

fn sample() -> Container {
    Container {
        meta: Meta { kdm: 1, schema_version: 1, doc_id: "doc".into(), ..Meta::default() },
        content: b"content bytes".to_vec(),
        extra: Vec::new(),
    }
}

/// The names of a file's entries, in order, read through the shared container.
fn names(bytes: &[u8]) -> Vec<String> {
    let parts = PHOTO.read(bytes).unwrap();
    ["mimetype", "meta.json", "content.json"].iter().map(|name| (*name).to_owned()).chain(parts.extra.into_iter().map(|(name, _)| name)).collect()
}

#[test]
fn a_file_round_trips_byte_for_byte() {
    let bytes = write(&sample()).unwrap();
    assert!(is_kphoto(&bytes));
    let back = read(&bytes).unwrap();
    assert_eq!(back.content, b"content bytes");
    assert_eq!((back.meta.format.as_str(), back.meta.kit.as_str(), back.meta.format_version), (FORMAT, KIT, FORMAT_VERSION));
    assert_eq!(write(&back).unwrap(), bytes, "the same parts are the same bytes");
}

/// The file holds the content and what identifies it: no image bytes outside a package (a tile
/// or blob entry, a manifest), which a save leaves out.
#[test]
fn the_file_holds_only_the_content_and_its_identity() {
    let hash = content_hash(b"tile");
    let extra =
        vec![(format!("tiles/{hash}"), b"tile".to_vec()), (format!("blobs/{hash}.zst"), b"blob".to_vec()), ("manifest.json".into(), b"{}".to_vec())];
    let bytes = write(&Container { extra, ..sample() }).unwrap();
    assert_eq!(names(&bytes), ["mimetype", "meta.json", "content.json"]);
}

/// An entry the kit does not know is kept byte for byte and written back after the content.
#[test]
fn unknown_entries_are_written_back_unchanged() {
    let file = Container { extra: vec![("notes/readme.txt".into(), b"kept".to_vec()), ("thumbnail.png".into(), vec![1, 2, 3])], ..sample() };
    let bytes = write(&file).unwrap();
    let back = read(&bytes).unwrap();
    assert_eq!(back.extra, file.extra);
    assert_eq!(write(&back).unwrap(), bytes);
}

#[test]
fn damaged_files_are_refused() {
    assert!(matches!(read(b"not a photo"), Err(ContainerError::NotOurs { code: "not-a-photo", .. })));
    let bytes = write(&sample()).unwrap();
    for cut in [10, bytes.len() / 2, bytes.len() - 1] {
        assert!(read(&bytes[..cut]).is_err(), "cut at {cut}");
    }
    let nameless = Container { meta: Meta { doc_id: String::new(), ..sample().meta }, ..sample() };
    assert!(matches!(read(&write(&nameless).unwrap()), Err(ContainerError::Damaged(_))), "a file that names no document");
    let slide = Format { kit: "kit.slide", ..PHOTO };
    assert!(matches!(read(&slide.write(&sample()).unwrap()), Err(ContainerError::Damaged(message)) if message.contains("kit.slide")));
    let other = Format { media_type: "application/vnd.kition.slide+zip", name: "kition.slide", ..PHOTO };
    assert!(matches!(read(&other.write(&sample()).unwrap()), Err(ContainerError::NotOurs { code: "not-a-photo", .. })));
}

/// A file with image bytes outside a package's `assets/` is damaged: the bytes are the host's.
#[test]
fn a_file_holding_tiles_or_blobs_is_damaged() {
    for name in ["tiles/abc", "blobs/abc.zst", "manifest.json"] {
        let bytes = PHOTO.write(&Container { extra: vec![(name.into(), b"bytes".to_vec())], ..sample() }).unwrap();
        assert!(matches!(read(&bytes), Err(ContainerError::Damaged(message)) if message.contains(name)), "{name}");
    }
}

#[test]
fn a_package_carries_its_assets_and_they_read_back_checked() {
    let tile = b"tile bytes".to_vec();
    let hash = content_hash(&tile);
    let mut container = sample();
    pack(&mut container, [(hash.clone(), tile.clone()), (content_hash(b"x"), Vec::new()), (content_hash(b"y"), b"not y".to_vec())]);
    let bytes = write(&container).unwrap();
    let back = read(&bytes).unwrap();
    assert!(is_package(&back.extra));
    assert_eq!(back.extra, vec![(format!("assets/{hash}"), tile.clone())], "an empty asset and bytes of another name are left out");
    assert_eq!(packed_assets(&back.extra), vec![(hash.clone(), tile)]);
    assert!(unpacked(&back.extra).is_empty());
    let mut again = back.clone();
    pack(&mut again, Vec::<(String, Vec<u8>)>::new());
    assert_eq!(write(&again).unwrap(), bytes, "packing nothing more changes nothing");
    assert!(packed_assets(&[(format!("assets/{hash}"), b"other".to_vec())]).is_empty(), "bytes that do not hash to their name");
}

#[test]
fn a_tile_decodes_to_its_samples() {
    for sample in [SampleType::U8, SampleType::U16, SampleType::F32] {
        let format = PixelFormat { mode: ColorMode::Rgb, sample, alpha: true };
        let mut surface = Surface::new(format);
        for at in 0..200 {
            surface.write_pixel(at, at / 2, &[at as f32 / 200.0, 0.5, 1.0, 1.0]);
        }
        let tile: Arc<_> = surface.tiles().next().unwrap().1.clone();
        let encoded = encode_tile(format, &tile);
        assert_eq!(encoded, encode_tile(format, &tile), "the same tile encodes to the same bytes");
        assert_eq!(decode_tile(format, &encoded).unwrap(), tile.bytes());
        assert!(decode_tile(format, &encoded[..encoded.len() / 2]).is_err());
    }
    assert!(is_hash(&content_hash(b"")));
    assert!(!is_hash("ABC"));
}
