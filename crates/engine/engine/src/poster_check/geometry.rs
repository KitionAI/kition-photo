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

fn text_region(text: &TextLayer, ink: Rect) -> Rect {
    use kition_photo_doc::text::TextShape;
    use kition_photo_geom::Point;
    let TextShape::Box { x, y, width, height } = text.shape else { return ink };
    let corners =
        [(x, y), (x + width, y), (x, y + height), (x + width, y + height)].map(|(x, y)| text.transform.apply(Point::new(f64::from(x), f64::from(y))));
    corners.iter().fold(ink, |r, p| {
        Rect::new(r.x0.min(p.x.floor() as i32), r.y0.min(p.y.floor() as i32), r.x1.max(p.x.ceil() as i32), r.y1.max(p.y.ceil() as i32))
    })
}

fn clear_area(safe: Rect, free: Rect, obstacles: &[Rect]) -> Rect {
    let free = free.intersect(&safe);
    if !free.is_empty() && obstacles.iter().all(|r| free.intersect(r).is_empty()) {
        return free;
    }
    let obstacle = obstacles.iter().fold(Rect::EMPTY, |total, r| total.union(r));
    [
        Rect::new(safe.x0, safe.y0, obstacle.x0, safe.y1),
        Rect::new(obstacle.x1, safe.y0, safe.x1, safe.y1),
        Rect::new(safe.x0, safe.y0, safe.x1, obstacle.y0),
        Rect::new(safe.x0, obstacle.y1, safe.x1, safe.y1),
    ]
    .into_iter()
    .map(|r| r.intersect(&safe))
    .max_by_key(|r| r.size().area())
    .unwrap_or_default()
}

#[allow(clippy::too_many_arguments)]
pub(super) fn check(
    layer: &Layer,
    text: &TextLayer,
    bounds: Rect,
    safe: Rect,
    canvas: Rect,
    areas: Option<(&[Rect], Rect)>,
    managed: bool,
    found: &mut Found,
) {
    let (subjects, free) = areas.unwrap_or((&[], Rect::EMPTY));
    let on_subject = subjects.iter().find(|s| {
        let overlap = bounds.intersect(s);
        !overlap.is_empty()
            && text.cache.as_ref().is_some_and(|ink| {
                let alpha = ink.channels() - 1;
                let step_x = overlap.width().div_ceil(128) as usize;
                let step_y = overlap.height().div_ceil(128) as usize;
                (overlap.y0..overlap.y1)
                    .step_by(step_y)
                    .any(|y| (overlap.x0..overlap.x1).step_by(step_x).any(|x| ink.sample_channel(x, y, alpha) >= 0.5))
            })
    });
    let gap = canvas.width().min(canvas.height()).div_ceil(25) as i32;
    let region = text_region(text, bounds);
    let obstacles: Vec<_> = subjects.iter().map(|r| r.inflate(gap)).collect();
    let too_close = obstacles.iter().any(|r| !region.intersect(r).is_empty());
    let emit = |code, message: String, found: &mut Found| {
        let d = Diagnostic::new(code, Severity::Warning, message).on(on(layer.id.0));
        let d = if managed {
            reflow(d)
        } else if too_close {
            place(d, layer, text, region, clear_area(safe, free, &obstacles))
        } else {
            place(d, layer, text, bounds, safe)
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
    if let Some(subject) = on_subject {
        emit(
            "photo.text-over-subject",
            format!(
                "Glyphs in \"{}\" cover the estimated subject at [{}, {}, {}, {}]. Move the type into clear space.",
                layer.name, subject.x0, subject.y0, subject.x1, subject.y1
            ),
            found,
        );
    } else if too_close {
        emit(
            "photo.text-subject-gap",
            format!("Type box \"{}\" is within {gap} px of the estimated subject. Move the type into clear space or reflow the poster.", layer.name),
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
