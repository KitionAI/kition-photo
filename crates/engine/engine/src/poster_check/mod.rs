//! Design checks operate on the saved appearance of editable layers in document pixels.
use super::{Diagnostic, Found, Rect, Severity, json, on};
use kition_photo_doc::{Document, Layer, LayerContent, ObjectLayer, SmartSource};
use std::cell::LazyCell;

mod contrast;
use crate::{poster_frame, poster_layout};
mod backdrop;
mod geometry;
mod glyphs;
mod titles;
pub(super) use glyphs::missing_glyphs;

pub(super) fn check(doc: &Document, found: &mut Found) {
    inspect(doc, || poster_frame::areas(doc).ok().map(|a| (a.subjects, a.free)), found);
}

fn inspect(doc: &Document, areas: impl FnOnce() -> Option<(Vec<Rect>, Rect)>, found: &mut Found) {
    let areas = LazyCell::new(areas);
    let canvas = doc.bounds();
    if canvas.is_empty() {
        return;
    }
    let safe = poster_layout::safe_area(doc);
    let poster = doc.layers.iter().any(|l| poster_layout::is_poster(l) && l.visible && l.opacity > 0.);
    let mut backdrops = Vec::new();
    for (path, _, layer) in doc.walk() {
        if (1..=path.len()).filter_map(|end| doc.layer_at(&path[..end])).any(|l| !l.visible || l.opacity <= 0.0) {
            continue;
        }
        match &layer.content {
            LayerContent::Smart(obj) => {
                upscale(doc, layer, obj, found);
                if poster {
                    crop(layer, obj, canvas, found);
                }
            }
            LayerContent::Fill(_) | LayerContent::Shape(_) | LayerContent::Raster(_) if layer.fill_opacity > 0.0 => {
                if let Some(rect) = backdrop::bounds(layer, canvas) {
                    backdrops.push((layer, rect));
                }
            }
            LayerContent::Text(text) if !text.text.trim().is_empty() && layer.fill_opacity > 0.0 => {
                let Some(ink) = &text.cache else { continue };
                let bounds = geometry::ink_bounds(ink);
                if bounds.is_empty() {
                    continue;
                }
                let managed = managed_type(doc, &path, layer);
                if managed && poster_layout::role(layer) == Some("title") {
                    titles::check(doc, &path, layer, text, found);
                }
                backdrops.retain(|&(candidate, rect)| {
                    if let Some(d) = backdrop::check(doc, candidate, rect, layer, bounds) {
                        found.push(d);
                        return false;
                    }
                    true
                });
                let subject_areas = if poster || managed { areas.as_ref().map(|(subjects, free)| (subjects.as_slice(), *free)) } else { None };
                geometry::check(layer, text, bounds, safe, canvas, subject_areas, managed, found);
                if let Some(d) = contrast::check(doc, layer, ink, bounds.intersect(&canvas), managed) {
                    found.push(d);
                }
            }
            _ => {}
        }
    }
}

fn managed_type(doc: &Document, path: &[usize], layer: &Layer) -> bool {
    matches!(poster_layout::role(layer), Some("title" | "subtitle" | "tagline" | "date" | "credits"))
        && path.len() == 2
        && doc.layer_at(&path[..1]).is_some_and(poster_layout::is_poster)
}

fn reflow(d: Diagnostic) -> Diagnostic {
    d.fix("text.posterLayout", Some(json!({})))
}

// Intentional full-bleed/minimal framing is recorded on the photo. Older posters
// have no preference. A severe cover crop is independent of absolute pixel enlargement.
fn crop(layer: &Layer, obj: &ObjectLayer, canvas: Rect, found: &mut Found) {
    if layer.psd_blocks.iter().any(|(k, data)| k == b"kFrm" && matches!(data.strip_suffix(&[0]).unwrap_or(data), b"full-bleed" | b"minimal")) {
        return;
    }
    let Some(ink) = &obj.cache else { return };
    let bounds = ink.content_bounds();
    if !bounds.contains_rect(&canvas) {
        return;
    }
    let fraction = canvas.size().area() as f64 / bounds.size().area() as f64;
    if fraction < 1.0 / 1.3 {
        found.push(
            Diagnostic::new(
                "photo.severe-poster-crop",
                Severity::Warning,
                format!(
                    "Only {:.0}% of the bounds of \"{}\" appears on the poster. Reflow the poster with a photo band to show the complete frame.",
                    fraction * 100.,
                    layer.name
                ),
            )
            .on(on(layer.id.0))
            .fix("text.posterLayout", Some(json!({"layout":"band"}))),
        );
    }
}

fn photo_source(doc: &Document, layer: &Layer, obj: &ObjectLayer) -> bool {
    // Reframed raster layers keep their native pixels in an embedded kphoto bundle.
    if layer.psd_blocks.iter().any(|(key, _)| key == b"kFrm") {
        return true;
    }
    // A reopened PSD addresses its embedded source by the liFD UUID. Resolve its
    // filename in document metadata. No external file is needed to check placement.
    let embedded;
    let name = match &obj.source {
        SmartSource::Embedded { file_name, .. } => file_name,
        SmartSource::Linked { path } => {
            embedded = crate::object_layer_cmds::embedded_source_bytes(&doc.metadata, &obj.source);
            embedded.as_ref().map_or(path, |(name, _)| name)
        }
    };
    let Some((_, ext)) = name.rsplit_once('.') else { return false };
    matches!(ext.to_ascii_lowercase().as_str(), "png" | "jpg" | "jpeg" | "tif" | "tiff" | "webp" | "avif" | "heif" | "heic" | "bmp")
}

fn upscale(doc: &Document, layer: &Layer, obj: &ObjectLayer, found: &mut Found) {
    // Largest singular value of the source-to-document map, including rotation and shear.
    let [a, b, c, d, _, _] = obj.transform.m;
    let scale = ((a + d).hypot(b - c) + (a - d).hypot(b + c)) / 2.0;
    if !scale.is_finite() || scale <= 1.5001 {
        return;
    }
    if !photo_source(doc, layer, obj) {
        return;
    }
    let Some(ink) = &obj.cache else { return };
    let bounds = ink.content_bounds();
    if bounds.intersect(&doc.bounds()).is_empty() {
        return;
    }
    let factor = 1.5 / scale;
    let dx = (1.0 - factor) * (f64::from(bounds.x0) + f64::from(bounds.x1)) * 0.5;
    let dy = (1.0 - factor) * (f64::from(bounds.y0) + f64::from(bounds.y1)) * 0.5;
    let mut d = Diagnostic::new("photo.upscaled-photo", Severity::Warning,
        format!("Photo layer \"{}\" enlarges source pixels by up to {scale:.2}×. Use a higher-resolution source to retain the crop, or reduce its placement to 1.5× around the current center.",layer.name)).on(on(layer.id.0));
    if obj.perspective.is_none() && obj.warp.is_none() {
        d = d.fix("edit.transform", Some(json!({"layer":layer.id.0,"matrix":[factor,0,0,factor,dx,dy],"target":"pixels"})));
    }
    found.push(d);
}

#[cfg(test)]
mod tests;
