//! Checks of a layer split (`image.splitLayers` groups): subject mattes with a background-coloured
//! fringe or a large undecided area, and completed backgrounds with a visible seam. The scores
//! are `kition_photo_algo::layer_split::quality`'s, measured on the layers as they are now (a
//! subject moved elsewhere is judged against what is behind it there).

use kition_photo_algo::layer_split::quality;
use kition_photo_doc::{Document, Layer, LayerContent};
use kition_photo_geom::Rect;
use kition_photo_raster::Surface;

use super::{Diagnostic, Found, Severity, on};
use crate::split_layers::{is_split, role};

pub(super) fn check(doc: &Document, found: &mut Found) {
    let canvas = doc.bounds();
    for (path, _, group) in doc.walk() {
        if !is_split(group) || (1..=path.len()).filter_map(|end| doc.layer_at(&path[..end])).any(|l| !l.visible) {
            continue;
        }
        let Some(children) = group.children() else { continue };
        let plate = children.iter().find(|l| matches!(role(l), Some("background" | "sky" | "foreground"))).and_then(raster);
        let original = children.iter().find(|l| role(l) == Some("original")).and_then(raster);
        for layer in children.iter().filter(|l| l.visible && role(l) == Some("subject")) {
            subject(layer, plate, canvas, found);
        }
        if let (Some(plate), Some(original)) = (plate, original) {
            seam(group, plate, original, canvas, found);
        }
    }
}

fn raster(layer: &Layer) -> Option<&Surface> {
    match &layer.content {
        LayerContent::Raster(s) => Some(s),
        _ => None,
    }
}

fn rgba(s: &Surface, r: Rect) -> Vec<[f32; 4]> {
    let mut px = vec![[0.0f32; 4]; r.width() as usize * r.height() as usize];
    if !r.is_empty() {
        s.read_rgba_into(r, &mut px);
    }
    px
}

fn subject(layer: &Layer, plate: Option<&Surface>, canvas: Rect, found: &mut Found) {
    let (Some(surface), Some(mask), Some(plate)) = (raster(layer), layer.mask.as_ref(), plate) else { return };
    let r = surface.content_bounds().intersect(&mask.surface.content_bounds()).intersect(&canvas);
    if r.width() < 4 || r.height() < 4 {
        return;
    }
    let (w, h) = (r.width() as usize, r.height() as usize);
    let own = rgba(surface, r);
    let behind = rgba(plate, r);
    let mut alpha = Vec::with_capacity(w * h);
    for y in r.y0..r.y1 {
        for x in r.x0..r.x1 {
            alpha.push(mask.value(x, y) * own[alpha.len()][3]);
        }
    }
    let colour: Vec<[f32; 3]> = own.iter().map(|p| [p[0], p[1], p[2]]).collect();
    let back: Vec<[f32; 3]> = behind.iter().map(|p| [p[0], p[1], p[2]]).collect();
    let q = quality::scores(&alpha, &colour, &back, w, h);
    let name = &layer.name;
    if q.halo > quality::HALO_LIMIT {
        found.push(
            Diagnostic::new(
                "photo.split-matte-halo",
                Severity::Warning,
                format!(
                    "Subject layer \"{name}\" carries background colour along {:.0}% of its edge. Run image.splitLayers again with include/exclude points on that edge, or paint its layer mask.",
                    q.halo * 100.0
                ),
            )
            .on(on(layer.id.0)),
        );
    }
    if q.uncertain > quality::UNCERTAIN_LIMIT {
        found.push(
            Diagnostic::new(
                "photo.split-matte-uncertain",
                Severity::Warning,
                format!(
                    "Subject layer \"{name}\" is partly transparent over {:.0}% of its matte, so the cut-out looks washed out. Give image.splitLayers a tighter rect or include points, or paint its layer mask.",
                    q.uncertain * 100.0
                ),
            )
            .on(on(layer.id.0)),
        );
    }
}

fn seam(group: &Layer, plate: &Surface, original: &Surface, canvas: Rect, found: &mut Found) {
    let (w, h) = (canvas.width() as usize, canvas.height() as usize);
    let p = rgba(plate, canvas);
    let o = rgba(original, canvas);
    let filled: Vec<bool> = p.iter().zip(&o).map(|(a, b)| (0..3).any(|c| (a[c] - b[c]).abs() > 3.0 / 255.0)).collect();
    if filled.iter().filter(|v| **v).count() < 64 {
        return;
    }
    let colours: Vec<[f32; 3]> = p.iter().map(|q| [q[0], q[1], q[2]]).collect();
    let s = quality::seam(&colours, &filled, w, h);
    if s > quality::SEAM_LIMIT {
        found.push(
            Diagnostic::new(
                "photo.split-fill-seam",
                Severity::Warning,
                format!(
                    "The background completed behind the subjects of \"{}\" shows a seam along {:.0}% of its edge. Retouch it with the Healing Brush or Content-Aware Fill, or keep the subjects in place there.",
                    group.name,
                    s * 100.0
                ),
            )
            .on(on(group.id.0)),
        );
    }
}
