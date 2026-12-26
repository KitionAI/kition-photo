//! The image as a flat file with the Export dialog's options: format, quality, size and
//! background for `file.export`, which the editor's Export dialog and the agent's `<prefix>_export`
//! call, for the whole image or one layer (`ids`); and the engine's clipboard as a PNG, which the editor puts on the
//! system clipboard after Copy. Nothing here writes a file or changes the document.

use kition_photo_engine::Session;
use kition_photo_engine::doc::{ColorMode, Document, Layer, LayerContent, PixelFormat, Rect, Size, Surface};
use serde_json::{Value, json};

/// The formats `file.export` writes, with their MIME types: the manifest's `exports`.
pub const FORMATS: [(&str, &str); 5] =
    [("png", "image/png"), ("jpg", "image/jpeg"), ("webp", "image/webp"), ("tiff", "image/tiff"), ("mp4", "video/mp4")];

/// The largest side an export may have, as Image Size's own limit keeps a resample bounded.
const MAX_SIDE: u32 = 30_000;

/// `quality` when a call gives none, for jpg and lossy webp alike: the schema's default, which the
/// export dialog shows and sends.
const DEFAULT_QUALITY: f64 = 90.0;

/// The formats `quality` applies to (WebP only when it is not `lossless`).
const LOSSY: [&str; 2] = ["jpg", "webp"];

/// What `file.export` was asked for.
#[derive(Clone, Debug, PartialEq)]
pub struct Options {
    pub format: &'static str,
    pub mime: &'static str,
    /// JPEG and lossy WebP quality, 1–100.
    pub quality: u8,
    /// WebP: lossless instead of `quality`.
    pub lossless: bool,
    /// The output size; `None` keeps the image's.
    pub size: Option<(u32, u32)>,
    /// Keep the transparent pixels (PNG, WebP, TIFF with `background` absent or `"transparent"`);
    /// otherwise, and always for JPEG, the image is flattened onto `matte`.
    pub transparency: bool,
    /// The colour under transparent pixels when they are not kept (`background`), straight RGB 0–1.
    pub matte: [f32; 3],
    pub soundtrack: Value,
}

fn number(params: &Value, key: &str) -> Result<Option<f64>, String> {
    match params.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(value) => value.as_f64().filter(|v| v.is_finite()).map(Some).ok_or_else(|| format!("`{key}` must be a number")),
    }
}

fn given(params: &Value, key: &str) -> bool {
    params.get(key).is_some_and(|value| !value.is_null())
}

/// The formats `file.export` takes, as an error message lists them.
fn format_list() -> String {
    FORMATS.iter().map(|(format, _)| *format).collect::<Vec<_>>().join(", ")
}

/// Reads `file.export`'s parameters for an image of `width` × `height` (`path` is the caller's):
/// `format` is required; `scale` sizes both sides, or `width` and `height` do, a missing side
/// keeping the aspect ratio of the other; a parameter that does not apply to `format` is refused.
pub fn options(params: &Value, width: u32, height: u32) -> Result<Options, String> {
    let asked = match params.get("format") {
        Some(Value::String(format)) => format.as_str(),
        None | Some(Value::Null) => return Err(format!("`format` is required: one of {}", format_list())),
        Some(other) => return Err(format!("`format` must be one of {}, not {other}", format_list())),
    };
    let (format, mime) =
        FORMATS.iter().copied().find(|(format, _)| *format == asked).ok_or_else(|| format!("Photo exports {}, not {asked}", format_list()))?;
    let lossless = match params.get("lossless") {
        None | Some(Value::Null) => false,
        Some(_) if format != "webp" => return Err(format!("`lossless` applies to webp only, not {format}")),
        Some(Value::Bool(lossless)) => *lossless,
        Some(other) => return Err(format!("`lossless` must be true or false, not {other}")),
    };
    if given(params, "quality") && (!LOSSY.contains(&format) || lossless) {
        return Err(format!("`quality` applies to jpg and lossy webp only, not {}", if lossless { "lossless webp" } else { format }));
    }
    let quality = number(params, "quality")?.unwrap_or(DEFAULT_QUALITY);
    if !(1.0..=100.0).contains(&quality) {
        return Err("`quality` must be from 1 to 100".to_owned());
    }
    let side = |key: &str| -> Result<Option<u32>, String> {
        match number(params, key)? {
            None => Ok(None),
            Some(v) if (1.0..=f64::from(MAX_SIDE)).contains(&v.round()) => Ok(Some(v.round() as u32)),
            Some(_) => Err(format!("`{key}` must be from 1 to {MAX_SIDE} pixels")),
        }
    };
    let (w, h) = (side("width")?, side("height")?);
    let (ow, oh) = (f64::from(width.max(1)), f64::from(height.max(1)));
    let scaled = |v: f64| (v.round().max(1.0) as u32).min(MAX_SIDE);
    let size = match (number(params, "scale")?, w, h) {
        (Some(_), Some(_), _) | (Some(_), _, Some(_)) => return Err("give `scale` or `width` and `height`, not both".to_owned()),
        (Some(scale), None, None) => {
            let (sw, sh) = ((ow * scale).round(), (oh * scale).round());
            if scale <= 0.0 || sw > f64::from(MAX_SIDE) || sh > f64::from(MAX_SIDE) {
                return Err(format!("`scale` must be above 0 and keep each side within {MAX_SIDE} pixels"));
            }
            Some((scaled(sw), scaled(sh)))
        }
        (None, None, None) => None,
        (None, Some(w), Some(h)) => Some((w, h)),
        (None, Some(w), None) => Some((w, scaled(f64::from(w) * oh / ow))),
        (None, None, Some(h)) => Some((scaled(f64::from(h) * ow / oh), h)),
    }
    .filter(|&(w, h)| (w, h) != (width, height));
    let (transparency, matte) = match params.get("background") {
        None | Some(Value::Null) => (!matches!(format, "jpg" | "mp4"), [1.0; 3]),
        Some(Value::String(text)) if text == "transparent" => {
            if format == "mp4" {
                return Err("MP4 needs an opaque background".into());
            }
            if format == "jpg" {
                return Err(r##"jpg has no transparency: give `background` as a colour object such as {"rgb": "#RRGGBB"}"##.to_owned());
            }
            (true, [1.0; 3])
        }
        Some(v @ Value::Object(_)) => {
            let c: kition_photo_engine::doc::Color = serde_json::from_value(v.clone()).map_err(|e| format!("`background`: {e}"))?;
            (false, c.to_rgb().map(|x| x.clamp(0.0, 1.0)))
        }
        Some(other) => {
            return Err(format!(r##"`background` must be a colour object such as {{"rgb": "#RRGGBB"}} or "transparent", not {other}"##));
        }
    };
    let mut soundtrack = json!({});
    for key in ["audio", "sourceAudio"] {
        if let Some(value) = params.get(key) {
            if format != "mp4" {
                return Err(format!("`{key}` applies to mp4 only"));
            }
            soundtrack[key] = value.clone();
        }
    }
    Ok(Options { format, mime, quality: quality.round() as u8, lossless, size, transparency, matte, soundtrack })
}

/// The largest canvas an export resizes to: the resized image and the pixels of the file made from
/// it are held at once, so each has half of what one image may take.
const LARGEST_RESIZE: u64 = kition_photo_io::room::LARGEST_BLOCK / 2;

/// `doc` resized to `size` (bicubic, every layer, as Image Size does), refused when its canvas needs
/// more than `largest` bytes.
fn resized(doc: &Document, (width, height): (u32, u32), largest: u64) -> Result<Document, String> {
    kition_photo_io::room::Canvas::of(doc).sized(Size::new(width, height)).check(largest)?;
    let mut scratch = Session::new();
    scratch.add_document(doc.clone(), None);
    scratch.execute("image.imageSize", json!({"width": width, "height": height, "resample": "bicubic"})).map_err(|error| error.to_string())?;
    scratch.active().map(|state| (*state.doc).clone()).ok_or_else(|| "the resized image is gone".to_owned())
}

/// `doc` flattened onto `matte`: one opaque layer with the composite over the colour, rendered a
/// band at a time, so a large image never stands in memory as floats.
fn matted(doc: &Document, matte: [f32; 3]) -> Document {
    let format = doc.pixel_format();
    let opaque = PixelFormat::new(format.mode, format.sample, true);
    let surface = kition_photo_compose::flatten_to_surface(doc, opaque, Some(matte));
    let mut out = Document::new(doc.name.clone(), doc.size, doc.mode, doc.depth);
    out.resolution_dpi = doc.resolution_dpi;
    out.icc_profile = doc.icc_profile.clone();
    out.metadata = doc.metadata.clone();
    out.layers.push(Layer::new("Background", LayerContent::Raster(surface)));
    out
}

/// The encoded file and its size in pixels.
pub struct Exported {
    pub bytes: Vec<u8>,
    pub width: u32,
    pub height: u32,
}

/// `doc` as a flat file with `options`.
pub fn export(doc: &Document, options: &Options) -> Result<Exported, String> {
    if options.format == "mp4" {
        return movie(doc, options);
    }
    let mut sized = match options.size {
        Some(size) => Some(resized(doc, size, LARGEST_RESIZE)?),
        None => None,
    };
    // JPEG has no alpha, and the export mattes it onto white by itself; any other colour, or a
    // format with alpha whose transparency is off, is flattened onto the matte here.
    let white = options.matte == [1.0; 3];
    if (options.format == "jpg" && !white) || (options.format != "jpg" && !options.transparency) {
        sized = Some(matted(sized.as_ref().unwrap_or(doc), options.matte));
    }
    let image = sized.as_ref().unwrap_or(doc);
    let encode = kition_photo_codecs::EncodeOptions {
        jpeg_quality: options.quality,
        webp_quality: options.quality,
        webp_lossless: options.lossless,
        ..Default::default()
    };
    let export = kition_photo_io::ExportOptions { encode, ..Default::default() };
    let exported = kition_photo_io::export(image, &format!("export.{}", options.format), &export).map_err(|error| error.to_string())?;
    Ok(Exported { bytes: exported.bytes, width: image.size.width, height: image.size.height })
}

fn source_sounds(layers: &[Layer], track: &mut kition_media_assembly::Soundtrack, fps: f64) -> Result<(), String> {
    for layer in layers.iter().filter(|l| l.visible) {
        if let Some(video) = &layer.video
            && let Some(sound) = &video.sound
            && !video.is_empty()
        {
            let cue = kition_media_assembly::AudioCue {
                duration: Some(video.len() as f64 / fps),
                rate: Some(fps / f64::from(video.fps)),
                ..Default::default()
            };
            track.add("clip.wav", sound.clone(), cue, false).map_err(|e| e.to_string())?;
        }
        if let Some(children) = layer.children() {
            source_sounds(children, track, fps)?;
        }
    }
    Ok(())
}

/// Render one frame at a time from a private copy, including unsaved paint on
/// the current frame. The display frame and its selection stay where they were.
fn movie(doc: &Document, options: &Options) -> Result<Exported, String> {
    use kition_media_assembly::{MovieWriter, RawFrames};
    use kition_photo_engine::{store_video_frames, sync_video_frames};
    let timeline = doc.timeline.as_ref().ok_or("Place a clip or create a video timeline before exporting MP4")?;
    let (width, height) = options.size.unwrap_or((doc.size.width, doc.size.height));
    let pixels = u64::from(width) * u64::from(height);
    let canvas = u64::from(doc.size.width) * u64::from(doc.size.height);
    if !width.is_multiple_of(2) || !height.is_multiple_of(2) || width > 8192 || height > 8192 || pixels.max(canvas) > 16_777_216 {
        return Err("MP4 needs even dimensions up to 8192 per side and at most 16 megapixels".into());
    }
    let rate = f64::from(timeline.fps);
    if !(1.0..=240.0).contains(&rate) || timeline.duration == 0 {
        return Err("MP4 needs a nonempty timeline between 1 and 240 fps".into());
    }
    let fps = rate.round() as u32;
    let count = (timeline.duration as f64 * f64::from(fps) / rate).round().max(1.0) as u32;
    if count > fps * 120 || pixels.max(canvas) * u64::from(count) > 2_500_000_000 {
        return Err("Use a shorter timeline or a smaller canvas for MP4".into());
    }
    let mut copy = doc.clone();
    store_video_frames(&mut copy);
    let raw = RawFrames { size: [width, height], fps, count, rgba: false, quality: 18 };
    let mut out = std::io::Cursor::new(Vec::new());
    let mut track = kition_media_assembly::Soundtrack::new(count, fps, &options.soundtrack).map_err(|e| e.to_string())?;
    if track.source_audio() {
        source_sounds(&doc.layers, &mut track, rate)?;
    }
    let sound = track.finish().map_err(|e| e.to_string())?;
    let mut writer = MovieWriter::new(&mut out, &raw, sound).map_err(|e| e.to_string())?;
    let mut rgb = Vec::with_capacity(pixels as usize * 3);
    for frame in 0..count {
        if let Some(t) = copy.timeline.as_mut() {
            t.current = ((f64::from(frame) * rate / f64::from(fps)).round() as usize).min(t.duration - 1);
        }
        sync_video_frames(&mut copy);
        let sized = options.size.map(|size| resized(&copy, size, LARGEST_RESIZE)).transpose()?;
        let picture = sized.as_ref().unwrap_or(&copy);
        let buffer = kition_photo_compose::render(picture, picture.bounds());
        rgb.clear();
        for [r, g, b, a] in buffer.px {
            let a = a.clamp(0., 1.);
            for (c, matte) in [r, g, b].into_iter().zip(options.matte) {
                rgb.push(((c * a + matte * (1. - a)).clamp(0., 1.) * 255.).round() as u8);
            }
        }
        writer.push(&rgb).map_err(|e| e.to_string())?;
    }
    writer.finish().map_err(|e| e.to_string())?;
    Ok(Exported { bytes: out.into_inner(), width, height })
}

/// The engine's clipboard (after Copy, Copy Merged or Cut) as a document its size, or `None` when it is empty.
pub fn clipboard_document(session: &Session) -> Option<Document> {
    let clip = session.clipboard.as_ref()?;
    let bounds = clip.bounds;
    if bounds.is_empty() {
        return None;
    }
    let format = clip.surface.format();
    let (width, height) = (bounds.width(), bounds.height());
    let samples = clip.surface.read_region(bounds);
    let mut surface = Surface::new(format);
    surface.write_region(Rect::from_xywh(0, 0, width, height), &samples);
    let (mode, depth) = session.active().map_or((ColorMode::Rgb, format.sample), |state| (state.doc.mode, state.doc.depth));
    let mut doc = Document::new("Clipboard", Size::new(width, height), mode, depth);
    if let Some(state) = session.active() {
        doc.icc_profile = state.doc.icc_profile.clone();
        doc.resolution_dpi = state.doc.resolution_dpi;
    }
    doc.layers.push(Layer::new("Layer 1", LayerContent::Raster(surface)));
    Some(doc)
}

/// The answer of `file.export` without `path`.
pub fn answer(exported: &Exported, mime: &str, base64: impl Fn(&[u8]) -> String) -> Value {
    json!({ "data": base64(&exported.bytes), "mime": mime, "bytes": exported.bytes.len(), "width": exported.width, "height": exported.height })
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]
    use super::*;
    use kition_photo_engine::doc::SampleType;

    /// 24000 x 24000 px of 8-bit RGB is over 2 GB for the resized picture, and as much again for the
    /// file's pixels: in a browser the export stopped the engine, and the editor with it.
    #[test]
    fn a_size_the_engine_has_no_room_for_is_refused() {
        let doc = Document::new("Poster", Size::new(600, 600), ColorMode::Rgb, SampleType::U8);
        let browser = i32::MAX as u64 / 2;
        let refused = resized(&doc, (24_000, 24_000), browser).unwrap_err();
        assert!(refused.contains("24000 x 24000") && refused.contains("megapixels"), "{refused}");
        assert_eq!(resized(&doc, (1200, 1200), browser).unwrap().size, Size::new(1200, 1200));
    }

    #[test]
    fn options_keep_the_aspect_ratio_of_one_side() {
        let o = options(&json!({"format": "jpg", "width": 400}), 1200, 800).unwrap();
        assert_eq!((o.format, o.mime, o.size, o.transparency, o.quality), ("jpg", "image/jpeg", Some((400, 267)), false, 90));
        let o = options(&json!({"format": "webp", "height": 80, "quality": 55}), 1200, 800).unwrap();
        assert_eq!((o.size, o.quality, o.transparency), (Some((120, 80)), 55, true));
        assert_eq!(options(&json!({"format": "png", "width": 1200, "height": 800}), 1200, 800).unwrap().size, None);
    }

    #[test]
    fn scale_sizes_both_sides_and_one_is_the_image_s_own_size() {
        assert_eq!(options(&json!({"format": "png", "scale": 0.5}), 1200, 800).unwrap().size, Some((600, 400)));
        assert_eq!(options(&json!({"format": "png", "scale": 2}), 1200, 800).unwrap().size, Some((2400, 1600)));
        assert_eq!(options(&json!({"format": "png", "scale": 1}), 1200, 800).unwrap().size, None);
        for bad in [json!({"format": "png", "scale": 0}), json!({"format": "png", "scale": 100}), json!({"format": "png", "scale": 0.5, "width": 10})]
        {
            assert!(options(&bad, 1200, 800).is_err(), "{bad}");
        }
    }

    #[test]
    fn options_refuse_what_they_cannot_do() {
        for bad in [
            json!({}),
            json!({"format": "gif"}),
            json!({"format": "jpeg"}),
            json!({"format": "jpg", "quality": 0}),
            json!({"format": "jpg", "quality": "high"}),
            json!({"format": "png", "width": 0}),
            json!({"format": "png", "width": 40_000}),
            json!({"format": "png", "height": -5}),
            json!({"format": "png", "background": "red"}),
            json!({"format": "png", "background": "#12345"}),
            json!({"format": "png", "background": 3}),
        ] {
            assert!(options(&bad, 10, 10).is_err(), "{bad}");
        }
        let o = options(&json!({"format": "png", "background": {"rgb": "#ff8000"}}), 10, 10).unwrap();
        assert_eq!((o.transparency, o.matte), (false, [1.0, 128.0 / 255.0, 0.0]));
        assert!(options(&json!({"format": "webp", "background": "transparent"}), 10, 10).unwrap().transparency);
    }

    #[test]
    fn a_parameter_that_does_not_apply_to_the_format_is_refused() {
        for bad in [
            json!({"format": "png", "quality": 80}),
            json!({"format": "tiff", "quality": 80}),
            json!({"format": "webp", "lossless": true, "quality": 80}),
            json!({"format": "png", "lossless": true}),
            json!({"format": "jpg", "lossless": false}),
            json!({"format": "jpg", "background": "transparent"}),
        ] {
            assert!(options(&bad, 10, 10).is_err(), "{bad}");
        }
        assert!(options(&json!({"format": "jpg", "quality": 80, "background": {"rgb": "#000000"}}), 10, 10).is_ok());
        assert!(options(&json!({"format": "webp", "lossless": true}), 10, 10).is_ok());
    }
}
