//! The Export dialog's options through `file.export`: format, quality,
//! size as a scale or with or without its aspect ratio, transparency kept or flattened onto a
//! background colour, a parameter the format does not take refused, and the engine's clipboard as
//! a PNG for the system clipboard. Without `path` nothing is written and the document is unchanged.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use kition_kit::KitDocument;
use kition_photo_kit::PhotoDocument;
use serde_json::{Value, json};

/// A transparent 200 x 100 image with an opaque red block at (20, 10, 60, 40).
fn image() -> PhotoDocument {
    let mut doc = PhotoDocument::create("art.psd", 200, 100).unwrap();
    let background = doc.execute("file.inspect", json!({})).unwrap()["layers"][0]["id"].clone();
    let block = doc.execute("layer.new.layer", json!({ "name": "Block" })).unwrap()["layer"].clone();
    doc.execute("layer.delete", json!({ "layer": background })).unwrap();
    doc.execute("layer.select", json!({ "layer": block })).unwrap();
    doc.execute("select.rect", json!({ "x": 20, "y": 10, "width": 60, "height": 40 })).unwrap();
    doc.execute("edit.fill", json!({ "color": {"rgb": "#ff0000"} })).unwrap();
    doc.execute("edit.deselectAll", json!({})).unwrap();
    doc
}

fn bytes(answer: &Value) -> Vec<u8> {
    use base64::Engine as _;
    base64::engine::general_purpose::STANDARD.decode(answer["data"].as_str().unwrap()).unwrap()
}

fn decoded(answer: &Value) -> (u32, u32, Vec<u8>) {
    let image = kition_photo_codecs::decode(&bytes(answer)).unwrap();
    (image.width(), image.height(), image.to_rgba8())
}

fn pixel(rgba: &[u8], width: u32, x: u32, y: u32) -> [u8; 4] {
    let at = ((y * width + x) * 4) as usize;
    [rgba[at], rgba[at + 1], rgba[at + 2], rgba[at + 3]]
}

#[test]
fn each_format_answers_its_bytes_and_size() {
    let mut doc = image();
    let revision = doc.revision();
    for (format, mime, magic) in [
        ("png", "image/png", &b"\x89PNG"[..]),
        ("jpg", "image/jpeg", &b"\xff\xd8"[..]),
        ("webp", "image/webp", &b"RIFF"[..]),
        ("tiff", "image/tiff", &b"II"[..]),
    ] {
        let answer = doc.execute("file.export", json!({ "format": format })).unwrap();
        assert_eq!(answer["mime"], mime, "{format}");
        assert_eq!((answer["width"].as_u64(), answer["height"].as_u64()), (Some(200), Some(100)), "{format}");
        let data = bytes(&answer);
        assert!(data.starts_with(magic), "{format}");
        assert_eq!(answer["bytes"].as_u64(), Some(data.len() as u64));
    }
    assert_eq!(doc.revision(), revision, "exporting changes nothing");
}

#[test]
fn size_keeps_the_aspect_ratio_of_one_side_or_takes_both() {
    let mut doc = image();
    let half = doc.execute("file.export", json!({ "format": "png", "width": 100 })).unwrap();
    let (w, h, rgba) = decoded(&half);
    assert_eq!((w, h), (100, 50));
    assert_eq!(pixel(&rgba, w, 25, 15), [255, 0, 0, 255], "the block, halved");
    assert_eq!(pixel(&rgba, w, 80, 40)[3], 0, "transparent around it");
    let stretched = doc.execute("file.export", json!({ "format": "png", "width": 40, "height": 40 })).unwrap();
    let (w, h, _) = decoded(&stretched);
    assert_eq!((w, h), (40, 40));
    assert!(doc.execute("file.export", json!({ "format": "png", "width": 0 })).is_err());
    let scaled = doc.execute("file.export", json!({ "format": "png", "scale": 0.5 })).unwrap();
    assert_eq!(decoded(&scaled).0, 100, "scale 0.5 is half the image's size");
}

#[test]
fn quality_trades_bytes_for_fidelity() {
    let mut doc = image();
    doc.execute("filter.noise.addNoise", json!({ "amount": 0.4 })).ok();
    let low = doc.execute("file.export", json!({ "format": "jpg", "quality": 10 })).unwrap();
    let high = doc.execute("file.export", json!({ "format": "jpg", "quality": 95 })).unwrap();
    assert!(low["bytes"].as_u64() < high["bytes"].as_u64(), "{} vs {}", low["bytes"], high["bytes"]);
    let lossy = doc.execute("file.export", json!({ "format": "webp", "quality": 50 })).unwrap();
    let lossless = doc.execute("file.export", json!({ "format": "webp", "lossless": true })).unwrap();
    assert_eq!(decoded(&lossless).2, decoded(&doc.execute("file.export", json!({ "format": "png" })).unwrap()).2, "lossless WebP keeps every pixel");
    assert_ne!(lossy["data"], lossless["data"]);
}

#[test]
fn transparency_is_kept_or_flattened_onto_the_matte() {
    let mut doc = image();
    let kept = doc.execute("file.export", json!({ "format": "png" })).unwrap();
    let (w, _, rgba) = decoded(&kept);
    assert_eq!(pixel(&rgba, w, 150, 80)[3], 0);
    let matted = doc.execute("file.export", json!({ "format": "png", "background": {"rgb": "#00ff00"} })).unwrap();
    let (w, _, rgba) = decoded(&matted);
    assert_eq!(pixel(&rgba, w, 150, 80), [0, 255, 0, 255], "the matte under transparent pixels");
    assert_eq!(pixel(&rgba, w, 40, 20), [255, 0, 0, 255], "opaque pixels as they are");
    let jpeg = doc.execute("file.export", json!({ "format": "jpg", "background": {"rgb": "#0000ff"}, "quality": 100 })).unwrap();
    let (w, _, rgba) = decoded(&jpeg);
    let blue = pixel(&rgba, w, 150, 80);
    assert!(blue[2] > 240 && blue[0] < 16 && blue[1] < 16, "JPEG takes the matte: {blue:?}");
    let white = doc.execute("file.export", json!({ "format": "jpg" })).unwrap();
    let (w, _, rgba) = decoded(&white);
    assert!(pixel(&rgba, w, 150, 80).iter().take(3).all(|v| *v > 240), "and white without one");
    assert!(doc.execute("file.export", json!({ "format": "png", "background": "green" })).is_err());
}

#[test]
fn a_parameter_the_format_does_not_take_is_refused() {
    let mut doc = image();
    for bad in [
        json!({}),
        json!({ "format": "png", "quality": 50 }),
        json!({ "format": "tiff", "lossless": true }),
        json!({ "format": "jpg", "background": "transparent" }),
        json!({ "format": "png", "transparency": false }),
        json!({ "format": "png", "matte": {"rgb": "#000000"} }),
    ] {
        assert!(doc.execute("file.export", bad.clone()).is_err(), "{bad}");
    }
}

#[test]
fn a_path_writes_the_file_and_answers_where() {
    let mut doc = image();
    let file = std::env::temp_dir().join(format!("kition-photo-export-path-{}.png", std::process::id()));
    let _ = std::fs::remove_file(&file);
    let answer = doc.execute("file.export", json!({ "format": "png", "path": file.to_string_lossy() })).unwrap();
    assert_eq!(answer["path"], json!(file.to_string_lossy()));
    assert!(answer.get("data").is_none(), "the bytes went to the file");
    assert!(std::fs::read(&file).unwrap().starts_with(b"\x89PNG"));
    let _ = std::fs::remove_file(&file);
}

#[test]
fn the_clipboard_is_a_png_the_size_of_what_was_copied() {
    let mut doc = image();
    assert_eq!(doc.clipboard_image().unwrap(), Value::Null);
    doc.execute("select.rect", json!({ "x": 10, "y": 5, "width": 30, "height": 20 })).unwrap();
    doc.execute("edit.copyMerged", json!({})).unwrap();
    let answer = doc.clipboard_image().unwrap();
    let (w, h, rgba) = decoded(&answer);
    // The engine's clipboard holds the pixels the selection took: the block's part, (20, 10)–(40, 25).
    assert_eq!((w, h), (20, 15));
    assert!((0..h).all(|y| (0..w).all(|x| pixel(&rgba, w, x, y) == [255, 0, 0, 255])));
}

#[test]
fn ids_export_one_layer_alone_trimmed_to_its_pixels() {
    let mut doc = image();
    let block = doc.execute("file.inspect", json!({})).unwrap()["layers"][0]["id"].clone();
    let png = doc.execute("file.export", json!({ "format": "png", "ids": [block.to_string()] })).unwrap();
    let (w, h, rgba) = decoded(&png);
    assert_eq!((w, h), (60, 40), "the block alone, trimmed to its pixels");
    assert!(bytes(&png).starts_with(b"\x89PNG"));
    assert_eq!(pixel(&rgba, w, 0, 0), [255, 0, 0, 255]);
    let jpg = doc.execute("file.export", json!({ "format": "jpg", "ids": [block], "scale": 2 })).unwrap();
    assert_eq!(jpg["width"].as_u64(), Some(120), "at twice its size");
    assert!(bytes(&jpg).starts_with(b"\xff\xd8"));
    for bad in [json!([]), json!([block, block]), json!(["nine"]), json!([999_999]), json!("1")] {
        assert!(doc.execute("file.export", json!({ "format": "png", "ids": bad })).is_err(), "{bad}");
    }
}

#[test]
fn webp_is_lossless_or_lossy_at_a_quality() {
    let mut doc = image();
    doc.execute("filter.noise.addNoise", json!({ "amount": 0.4 })).ok();
    let lossless = bytes(&doc.execute("file.export", json!({ "format": "webp", "lossless": true })).unwrap());
    assert!(lossless.starts_with(b"RIFF") && &lossless[8..12] == b"WEBP");
    assert!(lossless.windows(4).any(|w| w == b"VP8L"), "lossless WebP uses VP8L");
    let low = bytes(&doc.execute("file.export", json!({ "format": "webp", "quality": 40 })).unwrap());
    assert!(low.windows(4).any(|w| w == b"VP8 "), "lossy WebP holds a VP8 frame");
    let high = bytes(&doc.execute("file.export", json!({ "format": "webp", "quality": 90 })).unwrap());
    assert!(high.windows(4).any(|w| w == b"VP8 "));
    assert_ne!(low, high, "another quality, another encoding");
    for quality in [0, 101] {
        assert!(doc.execute("file.export", json!({ "format": "webp", "quality": quality })).is_err(), "{quality}");
    }
}

#[test]
fn placed_movie_survives_reopen_and_composites_each_frame() {
    use base64::Engine as _;
    use kition_media_assembly::{Format, MovieWriter, RawFrames, SampleOptions, samples};
    let mut source = std::io::Cursor::new(Vec::new());
    let spec = RawFrames { size: [64, 32], fps: 24, count: 3, rgba: false, quality: 12 };
    let mut writer = MovieWriter::new(&mut source, &spec, None).unwrap();
    for rgb in [[240, 0, 0], [0, 240, 0], [0, 0, 240]] {
        writer.push(&rgb.repeat(64 * 32)).unwrap();
    }
    writer.finish().unwrap();
    let data = base64::engine::general_purpose::STANDARD.encode(source.into_inner());
    let mut doc = PhotoDocument::create("clip.kphoto", 64, 32).unwrap();
    assert!(doc.execute("file.export", json!({"format":"mp4"})).is_err());
    let placed = doc.execute("file.placeEmbedded", json!({"name":"clip.mp4","data":data})).unwrap();
    assert_eq!(placed["frames"], 3);
    let saved = doc.save_package().unwrap();
    let mut doc = PhotoDocument::open("clip.kphoto", &saved).unwrap();
    doc.execute("timeline.setFrame", json!({"frame":1})).unwrap();
    let before = doc.execute("timeline.info", json!({})).unwrap();
    let export = doc.execute("file.export", json!({"format":"mp4"})).unwrap();
    assert_eq!(before, doc.execute("timeline.info", json!({})).unwrap());
    assert_eq!(export["mime"], "video/mp4");
    let mut pixels = Vec::new();
    let report = samples(bytes(&export), SampleOptions { format: Format::Rgba, ..Default::default() }, &mut pixels).unwrap();
    assert_eq!((report.size, report.frames, report.duration), (Some([64, 32]), 3, 0.125));
    assert_eq!(pixels.len(), 3 * 64 * 32 * 4);
    for (channel, frame) in pixels.as_chunks::<{ 64 * 32 * 4 }>().0.iter().enumerate() {
        let pixel = &frame[4 * (16 * 64 + 32)..][..4];
        assert!(pixel[channel] > 180 && pixel[(channel + 1) % 3] < 50, "{pixel:?}");
    }
    for args in [json!({"format":"mp4","background":"transparent"}), json!({"format":"mp4","ids":[1]}), json!({"format":"mp4","width":63})] {
        assert!(doc.execute("file.export", args).is_err());
    }
    assert!(doc.execute("file.placeEmbedded", json!({"name":"broken.mp4","data":"AQID"})).is_err());
    assert_eq!(before, doc.execute("timeline.info", json!({})).unwrap());
}

fn tone() -> Vec<u8> {
    use kition_media_assembly::{Wave, wave};
    let pcm: Vec<u8> = (0..12000).flat_map(|i| (0.36 * (i as f64 * 0.12).sin()).to_le_bytes()).collect();
    let mut out = Vec::new();
    wave(pcm.as_slice(), &mut out, Wave { channels: 1, sample_rate: 48000, bits: 16 }).unwrap();
    out
}

#[test]
fn timeline_sound_survives_reopen_and_can_be_muted_or_replaced() {
    use base64::{Engine, engine::general_purpose::STANDARD};
    use kition_media_assembly::{Format, Mix, MovieWriter, RawFrames, SampleOptions, samples};
    let spec = RawFrames { size: [64, 32], fps: 12, count: 3, rgba: false, quality: 16 };
    let mut source = std::io::Cursor::new(Vec::new());
    let mut writer = MovieWriter::new(&mut source, &spec, Some(Mix::Wav { wav: tone().into(), bitrate: None })).unwrap();
    for rgb in [32, 128, 192] {
        writer.push(&[rgb; 64 * 32 * 3]).unwrap();
    }
    writer.finish().unwrap();
    let mut doc = PhotoDocument::create("sound.kphoto", 64, 32).unwrap();
    let placed = doc.execute("file.placeEmbedded", json!({"name":"clip.mp4","data":STANDARD.encode(source.into_inner())})).unwrap();
    let mut doc = PhotoDocument::open("sound.kphoto", &doc.save_package().unwrap()).unwrap();
    let opts = || SampleOptions { format: Format::F32le, ..Default::default() };
    let output = bytes(&doc.execute("file.export", json!({"format":"mp4"})).unwrap());
    let report = samples(output, opts(), std::io::sink()).unwrap();
    assert_eq!((report.track_count, report.frames), (2, 12000));
    assert!(report.true_peak_dbtp.unwrap() > -20.);
    let silent = bytes(&doc.execute("file.export", json!({"format":"mp4","sourceAudio":false})).unwrap());
    assert_eq!(samples(silent, SampleOptions::default(), std::io::sink()).unwrap().track_count, 1);
    doc.execute("layer.setProps", json!({"layer":placed["layer"],"hidden":true})).unwrap();
    let hidden = bytes(&doc.execute("file.export", json!({"format":"mp4"})).unwrap());
    assert_eq!(samples(hidden, SampleOptions::default(), std::io::sink()).unwrap().track_count, 1);
    let replaced = bytes(&doc.execute("file.export", json!({"format":"mp4","audio":[{"data":STANDARD.encode(tone()),"gain":0.25}]})).unwrap());
    let quieter = samples(replaced, opts(), std::io::sink()).unwrap();
    assert!(quieter.true_peak_dbtp.unwrap() < report.true_peak_dbtp.unwrap() - 8.);
    for args in [json!({"format":"png","audio":[]}), json!({"format":"mp4","sourceAudio":1}), json!({"format":"mp4","audio":[{"data":"!"}]})] {
        assert!(doc.execute("file.export", args).is_err());
    }
}
