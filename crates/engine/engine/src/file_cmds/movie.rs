//! Placing a short movie makes editable raster frames. Decode before starting
//! the edit so a corrupt or oversized clip cannot leave half a layer behind.
use kition_media_playback::{VideoDecoder, probe};
use kition_photo_doc::{Timeline, VideoData};

use super::*;

pub(crate) fn movie_file(name: &str, bytes: &[u8]) -> bool {
    let ext = name.rsplit_once('.').map_or("", |(_, ext)| ext);
    matches!(ext.to_ascii_lowercase().as_str(), "mp4" | "mov" | "webm")
        || bytes.starts_with(&[0x1a, 0x45, 0xdf, 0xa3])
        || (bytes.get(4..8) == Some(b"ftyp") && matches!(bytes.get(8..12), Some(b"isom" | b"mp41" | b"mp42" | b"qt  " | b"avc1")))
}

fn fail(message: impl std::fmt::Display) -> EngineError {
    EngineError::Other(format!("Video frames: {message}"))
}

pub(crate) fn decode(bytes: Vec<u8>, fmt: PixelFormat, placement: Option<(&Document, &Value)>) -> Result<VideoData> {
    if bytes.len() > 128 * 1024 * 1024 {
        return Err(fail("use a clip of at most 128 MiB"));
    }
    let bytes = Arc::new(bytes);
    let tracks = probe(&bytes).map_err(fail)?;
    let info = tracks.video.ok_or_else(|| fail("no video track"))?;
    let mut decoder = VideoDecoder::open(bytes.clone()).map_err(fail)?;
    let (width, height) = decoder.size();
    if width == 0 || height == 0 || u64::from(width) * u64::from(height) > 16_777_216 {
        return Err(fail("unsupported frame size"));
    }
    let (w, h) = (f64::from(width), f64::from(height));
    let source_rate = if info.fps.is_finite() && info.fps > 0.0 { info.fps } else { 30.0 };
    let mut rate = source_rate;
    let mut scale = 1.0;
    let mut shift = (0, 0);
    if let Some((doc, p)) = placement {
        let (cw, ch) = (f64::from(doc.size.width), f64::from(doc.size.height));
        if let Some(t) = &doc.timeline {
            rate = f64::from(t.fps);
        }
        let fit = (cw / w).min(ch / h).min(1.0);
        scale = f64_param(p, "scale").unwrap_or_else(|| {
            if p.get("cover").and_then(Value::as_bool) == Some(true) {
                (cw / w).max(ch / h)
            } else if p.get("fit").and_then(Value::as_bool) == Some(false) {
                1.0
            } else {
                fit
            }
        });
        let center = p.get("center").and_then(Value::as_array);
        let x = center.and_then(|v| v.first()).and_then(Value::as_f64).unwrap_or(cw / 2.);
        let y = center.and_then(|v| v.get(1)).and_then(Value::as_f64).unwrap_or(ch / 2.);
        if x.abs() > 1_000_000.0 || y.abs() > 1_000_000.0 {
            return Err(fail("place the video closer to the canvas"));
        }
        shift = ((x - w * scale / 2.).round() as i32, (y - h * scale / 2.).round() as i32);
    }
    if !(1.0..=240.0).contains(&rate) || !(scale > 0.0 && w * scale <= 30000.0 && h * scale <= 30000.0 && w * h * scale * scale <= 16_777_216.0) {
        return Err(fail("unsupported frame rate or placed size"));
    }
    // Tiles extend beyond the bounds of small frames and off-grid placements.
    let tiles = |size: f64, origin: i32| ((size * scale).ceil() as u64 + u64::from(origin.rem_euclid(256) as u32)).div_ceil(256);
    let tile_count = tiles(w, shift.0) * tiles(h, shift.1);
    let mut frames = Vec::new();
    let mut decoded = 0_u64;
    let mut previous = None;
    let mut first = None;
    while let Some(frame) = decoder.next_frame().map_err(fail)? {
        decoded += 1;
        if (frame.width, frame.height) != (width, height) || frame.rgba.len() != width as usize * height as usize * 4 {
            return Err(fail("frame size changed during playback"));
        }
        if decoded > 3600 || decoded * tile_count > 768 {
            return Err(fail("use a shorter clip or a smaller canvas"));
        }
        let seconds = frame.time - *first.get_or_insert(frame.time);
        if !seconds.is_finite() || seconds > 3600.0 {
            return Err(fail("invalid video timestamps"));
        }
        if let Some(last) = previous.take() {
            let end = (seconds * rate - 1e-5).ceil() as usize;
            if end > 3600 {
                return Err(fail("use a shorter clip"));
            }
            if end > frames.len() {
                frames.resize(end, last);
            }
        }
        let mut surface = Surface::new(fmt);
        let channels = surface.channels();
        let mut line = vec![0.0; width as usize * channels];
        for (y, row) in frame.rgba.chunks_exact(width as usize * 4).enumerate() {
            for (&rgba, pixel) in row.as_chunks::<4>().0.iter().zip(line.chunks_exact_mut(channels)) {
                from_rgba_into(&fmt, rgba.map(|v| f32::from(v) / 255.0), pixel);
            }
            surface.write_region(Rect::new(0, y as i32, width as i32, y as i32 + 1), &line);
        }
        if (scale - 1.).abs() > 1e-9 {
            surface = resize_surface(&surface, scale, scale, Resample::Bicubic);
        }
        previous = Some(translate_surface(&surface, shift.0, shift.1));
    }
    let last = previous.ok_or_else(|| fail("no frames"))?;
    let count = (decoded as f64 * rate / source_rate).round().max(1.0) as usize;
    if count > 3600 {
        return Err(fail("use a shorter clip"));
    }
    if count > frames.len() {
        frames.resize(count, last);
    }
    let mut video = VideoData::new(frames, rate as f32);
    if tracks.audio.is_some() {
        let duration = video.len() as f64 / rate;
        video.sound = Some(kition_media_assembly::clip_sound("source", bytes.as_slice().into(), duration).map_err(fail)?);
    }
    Ok(video)
}

pub(super) fn place_movie(s: &mut Session, name: &str, bytes: Vec<u8>, p: &Value) -> Result<Value> {
    let doc = &s.active().ok_or(EngineError::NoDocument)?.doc;
    let fmt = doc.pixel_format();
    let video = decode(bytes, PixelFormat::new(fmt.mode, fmt.sample, true), Some((doc, p)))?;
    let n = video.len();
    let fps = video.fps;
    let id = s.edit(PLACE_EMBEDDED, |doc, active| {
        crate::video_cmds::store(doc);
        let timeline = doc.timeline.get_or_insert_with(|| Timeline::new(n, fps));
        if n > timeline.duration {
            if timeline.work_end == timeline.duration {
                timeline.work_end = n;
            }
            timeline.duration = n;
        }
        let mut layer = Layer::raster(stem(name), fmt);
        layer.video = Some(video);
        let id = doc.insert_new(*active, layer);
        *active = Some(id);
        crate::video_cmds::sync(doc);
        Ok(id)
    })?;
    Ok(json!({"layer":id.0,"frames":n,"fps":fps}))
}
