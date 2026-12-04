//! Design checks operate on the saved appearance of editable layers in document pixels.
use super::{Diagnostic, Found, Rect, Severity, json, on};
use kition_photo_doc::{Document, Layer, LayerContent, ObjectLayer, SmartSource};
use std::cell::LazyCell;

mod contrast;
use crate::{poster_frame, poster_layout};
mod geometry;
mod glyphs;
pub(super) use glyphs::missing_glyphs;

pub(super) fn check(doc: &Document, found: &mut Found) {
    inspect(doc, || poster_frame::areas(doc).ok().map(|a| (a.subject, a.free)), found);
}

fn inspect(doc: &Document, areas: impl FnOnce() -> Option<(Rect, Rect)>, found: &mut Found) {
    let areas = LazyCell::new(areas);
    let canvas = doc.bounds();
    if canvas.is_empty() {
        return;
    }
    let safe = poster_layout::safe_area(doc);
    for (path, _, layer) in doc.walk() {
        if (1..=path.len()).filter_map(|end| doc.layer_at(&path[..end])).any(|l| !l.visible || l.opacity <= 0.0) {
            continue;
        }
        match &layer.content {
            LayerContent::Smart(obj) => upscale(layer, obj, canvas, found),
            LayerContent::Text(text) if !text.text.trim().is_empty() && layer.fill_opacity > 0.0 => {
                let Some(ink) = &text.cache else { continue };
                let bounds = geometry::ink_bounds(ink);
                if bounds.is_empty() {
                    continue;
                }
                let managed = managed_type(doc, &path, layer);
                geometry::check(layer, text, bounds, safe, canvas, *areas, managed, found);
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

fn upscale(layer: &Layer, obj: &ObjectLayer, canvas: Rect, found: &mut Found) {
    let name = match &obj.source {
        SmartSource::Linked { path } => path,
        SmartSource::Embedded { file_name, .. } => file_name,
    };
    let Some((_, ext)) = name.rsplit_once('.') else { return };
    if !matches!(ext.to_ascii_lowercase().as_str(), "png" | "jpg" | "jpeg" | "tif" | "tiff" | "webp" | "avif" | "heif" | "heic" | "bmp") {
        return;
    }
    // Largest singular value of the source-to-document map, including rotation and shear.
    let [a, b, c, d, _, _] = obj.transform.m;
    let scale = ((a + d).hypot(b - c) + (a - d).hypot(b + c)) / 2.0;
    if !scale.is_finite() || scale <= 1.5001 {
        return;
    }
    let Some(ink) = &obj.cache else { return };
    let bounds = ink.content_bounds();
    if bounds.intersect(&canvas).is_empty() {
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
