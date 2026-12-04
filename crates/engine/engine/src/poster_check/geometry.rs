use super::{Diagnostic, Found, Layer, Rect, Severity, json, on, reflow};
use kition_photo_doc::TextLayer;

/// Rendered type may store its RGB even in fully transparent pixels. Only covered
/// samples can be clipped by the canvas. Visit allocated tiles to handle sparse type.
pub(super) fn ink_bounds(ink: &kition_photo_raster::Surface) -> Rect {
    let mut bounds = Rect::EMPTY;
    let mut row = [0.0; kition_photo_geom::TILE_SIZE as usize];
    for (tile, _) in ink.tiles() {
        let rect = tile.rect();
        if bounds.contains_rect(&rect) {
            continue;
        }
        for y in rect.y0..rect.y1 {
            ink.sample_row_strided(y, rect.x0, 1, ink.channels() - 1, &mut row);
            if let Some(left) = row.iter().position(|&a| a > 0.0) {
                let right = row.iter().rposition(|&a| a > 0.0).unwrap_or(left);
                bounds = bounds.union(&Rect::new(rect.x0 + left as i32, y, rect.x0 + right as i32 + 1, y + 1));
            }
        }
    }
    bounds
}

#[allow(clippy::too_many_arguments)]
pub(super) fn check(
    layer: &Layer,
    text: &TextLayer,
    bounds: Rect,
    safe: Rect,
    canvas: Rect,
    areas: Option<(Rect, Rect)>,
    managed: bool,
    found: &mut Found,
) {
    let subject = areas.map_or(Rect::EMPTY, |(subject, _)| subject.intersect(&canvas));
    let overlap = bounds.intersect(&subject);
    let on_subject = !overlap.is_empty()
        && text.cache.as_ref().is_some_and(|ink| {
            let alpha = ink.channels() - 1;
            let step_x = overlap.width().div_ceil(128) as usize;
            let step_y = overlap.height().div_ceil(128) as usize;
            (overlap.y0..overlap.y1).step_by(step_y).any(|y| (overlap.x0..overlap.x1).step_by(step_x).any(|x| ink.sample_channel(x, y, alpha) >= 0.5))
        });
    let dest = areas
        .map(|(_, free)| free.intersect(&safe))
        .filter(|free| on_subject && !free.is_empty() && free.intersect(&subject).is_empty())
        .unwrap_or(safe);
    let emit = |code, message: String, found: &mut Found| {
        let d = Diagnostic::new(code, Severity::Warning, message).on(on(layer.id.0));
        let d = if managed {
            reflow(d)
        } else if code == "photo.text-over-subject" && dest == safe && !safe.intersect(&subject).is_empty() {
            d
        } else {
            place(d, layer, text, bounds, dest)
        };
        found.push(d);
    };
    if !canvas.contains_rect(&bounds) {
        emit(
            "photo.text-clipped",
            format!(
                "Type layer \"{}\" has glyph pixels beyond the canvas. Move or fit the type inside the safe margin before exporting.",
                layer.name
            ),
            found,
        );
    } else if !safe.contains_rect(&bounds) {
        emit(
            "photo.text-outside-safe-area",
            format!("Type layer \"{}\" enters the {} px safe margin. Inset its lettering from the canvas edges.", layer.name, safe.x0),
            found,
        );
    }
    if on_subject {
        emit(
            "photo.text-over-subject",
            format!(
                "Glyphs in \"{}\" cover the estimated subject at [{}, {}, {}, {}]. Move the type into clear space.",
                layer.name, subject.x0, subject.y0, subject.x1, subject.y1
            ),
            found,
        );
    }
}

/// Keep the original baseline, rotation, styles and copy. Scale only when translation cannot fit the ink.
fn place(d: Diagnostic, layer: &Layer, text: &TextLayer, bounds: Rect, dest: Rect) -> Diagnostic {
    if dest.is_empty() {
        return d;
    }
    let scale = (f64::from(dest.width()) / f64::from(bounds.width())).min(f64::from(dest.height()) / f64::from(bounds.height())).min(1.0);
    let offset = |lo: i32, hi: i32, left: i32, right: i32| {
        let min = f64::from(left) - f64::from(lo) * scale;
        let max = f64::from(right) - f64::from(hi) * scale;
        0.0_f64.max(min).min(max)
    };
    let dx = offset(bounds.x0, bounds.x1, dest.x0, dest.x1);
    let dy = offset(bounds.y0, bounds.y1, dest.y0, dest.y1);
    if scale == 1.0 {
        return d.fix("text.edit", Some(json!({"layer":layer.id.0,"move":[dx,dy]})));
    }
    let [a, b, c, e, x, y] = text.transform.m;
    d.fix("text.edit", Some(json!({"layer":layer.id.0,"transform":[a*scale,b*scale,c*scale,e*scale,x*scale+dx,y*scale+dy]})))
}
