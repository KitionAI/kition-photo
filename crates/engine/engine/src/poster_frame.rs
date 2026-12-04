//! Cover framing and negative space, measured on a bounded preview of the photograph.
use kition_photo_algo::segment::{ImageSampler, RgbImage, subject::select_subject};
use kition_photo_doc::{Affine, Document, Layer, LayerContent, ObjectLayer, Size};
use kition_photo_geom::Rect;
use kition_photo_raster::Surface;
use serde_json::{Value, json};

use crate::{EngineError, Result, Session, commands, inspect::xywh, object_layer_cmds};

pub(crate) struct Areas {
    pub subject: Rect,
    pub free: Rect,
}

fn thumbnail(surface: &Surface, rect: Rect) -> RgbImage {
    let step = rect.width().max(rect.height()).div_ceil(96).max(1);
    let w = rect.width().div_ceil(step).max(1) as usize;
    let h = rect.height().div_ceil(step).max(1) as usize;
    RgbImage::from_fn(w, h, |x, y| {
        let x = rect.x0 + ((x as f64 + 0.5) * f64::from(rect.width()) / w as f64) as i32;
        let y = rect.y0 + ((y as f64 + 0.5) * f64::from(rect.height()) / h as f64) as i32;
        let [r, g, b, a] = surface.rgba(x, y);
        [r, g, b].map(|v| v * a + 0.5 * (1.0 - a))
    })
}

fn subject_box(img: &RgbImage) -> Rect {
    let bounds = Rect::new(0, 0, img.w as i32, img.h as i32);
    select_subject(&ImageSampler { img, origin: (0, 0) }, bounds).map_or(Rect::EMPTY, |region| region.bbox)
}

fn project(r: Rect, img: &RgbImage, target: Rect) -> Rect {
    if r.is_empty() {
        return Rect::EMPTY;
    }
    let x = |v| target.x0 + (f64::from(v) * f64::from(target.width()) / img.w as f64).round() as i32;
    let y = |v| target.y0 + (f64::from(v) * f64::from(target.height()) / img.h as f64).round() as i32;
    Rect::new(x(r.x0), y(r.y0), x(r.x1), y(r.y1))
}

fn quiet_block(img: &RgbImage, subject: Rect) -> Rect {
    let (w, h) = (img.w as i32, img.h as i32);
    let mut best = (f64::NEG_INFINITY, Rect::EMPTY);
    for wf in [1.0, 0.84, 0.64, 0.46] {
        for hf in [0.48, 0.4, 0.32, 0.24] {
            let bw = (f64::from(w) * wf).round().max(1.0) as i32;
            let bh = (f64::from(h) * hf).round().max(1.0) as i32;
            for row in 0..=6 {
                for col in 0..=4 {
                    let x = (w - bw) * col / 4;
                    let y = (h - bh) * row / 6;
                    let r = Rect::new(x, y, x + bw, y + bh);
                    if !r.intersect(&subject).is_empty() {
                        continue;
                    }
                    let mut sum = 0.0;
                    let mut squares = 0.0;
                    for iy in (r.y0..r.y1).step_by(3) {
                        for ix in (r.x0..r.x1).step_by(3) {
                            let [r, g, b] = img.at(ix as usize, iy as usize);
                            let lum = f64::from(0.2126 * r + 0.7152 * g + 0.0722 * b);
                            sum += lum;
                            squares += lum * lum;
                        }
                    }
                    let n = f64::from((bw + 2) / 3 * ((bh + 2) / 3));
                    let deviation = (squares / n - (sum / n).powi(2)).max(0.0).sqrt();
                    let score = wf * hf - deviation * 0.9;
                    if score > best.0 {
                        best = (score, r)
                    }
                }
            }
        }
    }
    best.1
}

fn photo_layer(doc: &Document) -> Option<&Layer> {
    let candidates = doc.layers.iter().rev().filter(|l| l.visible && l.surface().is_some());
    candidates
        .clone()
        .find(|l| matches!(l.content, LayerContent::Smart(_)))
        .or_else(|| candidates.into_iter().find(|l| matches!(l.content, LayerContent::Raster(_))))
}

pub(crate) fn areas(doc: &Document) -> Result<Areas> {
    let surface = photo_layer(doc).and_then(Layer::surface).ok_or_else(|| EngineError::Other("Place a photo on the canvas first".into()))?;
    let canvas = doc.bounds();
    let img = thumbnail(surface, canvas);
    let subject = subject_box(&img);
    Ok(Areas { subject: project(subject, &img, canvas), free: project(quiet_block(&img, subject), &img, canvas) })
}

pub(crate) fn cover(surface: &Surface, source: Rect, target: Size) -> Result<Affine> {
    let img = thumbnail(surface, source);
    let subject = project(subject_box(&img), &img, source);
    let sw = f64::from(source.width());
    let sh = f64::from(source.height());
    let tw = f64::from(target.width);
    let th = f64::from(target.height);
    let k = (tw / sw).max(th / sh);
    // Object-layer caches include off-canvas pixels. Reject pathological panoramas before resampling.
    if !k.is_finite() || (sw * k).ceil() * (sh * k).ceil() > 64.0 * 1024.0 * 1024.0 {
        return Err(EngineError::Other("Cover placement exceeds the 64 megapixel resampling budget".into()));
    }
    let focus = if subject.is_empty() { source } else { subject };
    let offset = |lo, hi, source: f64, target: f64| {
        (target / 2.0 - (f64::from(lo) + f64::from(hi)) * 0.5 * k).round().clamp((target - source * k).min(0.0), 0.0)
    };
    Ok(Affine { m: [k, 0.0, 0.0, k, offset(focus.x0, focus.x1, sw, tw), offset(focus.y0, focus.y1, sh, th)] })
}

pub(crate) fn reframe(s: &mut Session, p: &Value) -> Result<Value> {
    let d = s.active().ok_or(EngineError::NoDocument)?;
    let id = if p.get("layer").is_some() {
        commands::layer_param(s, p)?
    } else {
        photo_layer(&d.doc).ok_or_else(|| EngineError::Other("Place a photo first".into()))?.id
    };
    commands::check_pixels_unlocked(&d.doc, id)?;
    let l = d.doc.layer(id).ok_or(EngineError::NoLayer(id))?;
    let LayerContent::Smart(sm) = &l.content else { return Err(EngineError::Other("Reframing requires an embedded photo".into())) };
    let (name, bytes) = object_layer_cmds::embedded_source_bytes(&d.doc.metadata, &sm.source)
        .ok_or_else(|| EngineError::Other("Reframing requires an embedded source".into()))?;
    let mut size = d.doc.size;
    if let Some(aspect) = p.get("aspect") {
        let (w, h) = match aspect.as_str() {
            Some("3:4") => (3, 4),
            Some("4:5") => (4, 5),
            Some("9:16") => (9, 16),
            Some("1:1") => (1, 1),
            Some("16:9") => (16, 9),
            _ => return Err(EngineError::Other("aspect must be 3:4, 4:5, 9:16, 1:1 or 16:9".into())),
        };
        size.height = (f64::from(size.width) * f64::from(h) / f64::from(w)).round().max(1.0) as u32;
    }
    let img = object_layer_cmds::source_image(&name, &bytes, d.doc.pixel_format())?;
    let mut framed: ObjectLayer = sm.clone();
    framed.transform = cover(&img.surface, img.bounds, size)?;
    framed.perspective = None;
    framed.warp = None;
    framed.cache = object_layer_cmds::render(&d.doc, &framed)?;
    let scale = framed.transform.m[0];
    s.edit("Reframe photo", |doc, _| {
        doc.size = size;
        doc.layer_mut(id).ok_or(EngineError::NoLayer(id))?.content = LayerContent::Smart(framed);
        Ok(())
    })?;
    let a = areas(&s.active().ok_or(EngineError::NoDocument)?.doc)?;
    Ok(json!({"layer":id.0,"width":size.width,"height":size.height,"scale":scale*100.0,"subject":xywh(a.subject),"free":xywh(a.free)}))
}
