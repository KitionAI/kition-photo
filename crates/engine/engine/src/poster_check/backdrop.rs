//! Look for localized solid rectangles under lettering, including editable shapes,
//! painted panels and masked fills. A contiguous full-width field at an edge is
//! part of a band composition. The rule is for a scrim, a patch under the type whose edge
//! was meant to disappear; a panel drawn with an edge of its own ([`drawn_panel`]) shows it on
//! purpose.
use super::{Diagnostic, Document, Layer, LayerContent, Rect, Severity, json, on, poster_layout, reflow};
use kition_photo_doc::LayerFill;
use kition_photo_doc::effects::Effect;
use kition_photo_doc::vector::LiveShape;

/// Whether the layer is a panel, a card or a button whose edge is part of the design: a
/// rectangle with rounded corners, a stroked shape, or a layer with a shadow, a glow, a stroke or
/// a bevel along its edge. Hiding or fading such a panel would take away what was designed.
fn drawn_panel(layer: &Layer) -> bool {
    if let LayerContent::Shape(shape) = &layer.content {
        let rounded = matches!(&shape.live, Some(LiveShape::Rect { radii, .. }) if radii.iter().any(|radius| *radius > 0.));
        let stroked = shape.stroke.as_ref().is_some_and(|stroke| stroke.width > 0. && stroke.opacity > 0.);
        if rounded || stroked {
            return true;
        }
    }
    layer.effects.enabled
        && layer.effects.items.iter().any(|effect| {
            effect.enabled()
                && matches!(
                    effect,
                    Effect::DropShadow(_)
                        | Effect::InnerShadow(_)
                        | Effect::OuterGlow(_)
                        | Effect::InnerGlow(_)
                        | Effect::Stroke(_)
                        | Effect::BevelEmboss(_)
                )
        })
}

pub(super) fn bounds(layer: &Layer, canvas: Rect) -> Option<Rect> {
    let mut r = match &layer.content {
        LayerContent::Fill(LayerFill::Solid(_)) => canvas,
        LayerContent::Raster(_) | LayerContent::Shape(_) => layer.surface()?.content_bounds().intersect(&canvas),
        _ => return None,
    };
    if let Some(mask) = layer.mask.as_ref().filter(|m| m.enabled && m.surface.default_pixel()[0] < 0.01) {
        r = r.intersect(&mask.surface.content_bounds());
    }
    if r.is_empty()
        || (r.width() == canvas.width() && (r.y0 == canvas.y0 || r.y1 == canvas.y1))
        || (r.height() == canvas.height() && (r.x0 == canvas.x0 || r.x1 == canvas.x1))
    {
        return None;
    }
    Some(r)
}

// Across three parallel sections of the panel, look for a flat core and two
// straight sides. The 10–90% transition of a smoothstep over a quarter of the
// core width occupies ~15% of that width. The outside canvas edge is allowed.
fn straight_edges(layer: &Layer, rect: Rect, horizontal: bool) -> bool {
    const N: usize = 65;
    let sample = |i: usize, j: usize| {
        let coord = |start, len: u32, n| start + (u64::from(len - 1) * n as u64 / (N - 1) as u64) as i32;
        let (i, j) = if horizontal { (i, j) } else { (j, i) };
        let x = coord(rect.x0, rect.width(), i);
        let y = coord(rect.y0, rect.height(), j);
        let a = layer.surface().map_or(1., |s| s.rgba(x, y)[3]);
        layer.mask.as_ref().map_or(a, |m| m.value(x, y) * a)
    };
    let mut first = None;
    for j in [N / 4, N / 2, 3 * N / 4] {
        let values: [f32; N] = std::array::from_fn(|i| sample(i, j));
        let peak = values.iter().copied().fold(0., f32::max);
        if peak * layer.opacity * layer.fill_opacity < 0.06 {
            return false;
        }
        let mut core = values.iter().enumerate().filter(|(_, v)| **v >= peak * 0.9).map(|(i, _)| i);
        let left = core.next().unwrap_or(0);
        let right = core.next_back().unwrap_or(left);
        let span = right - left;
        if span < N / 3 || values[left..=right].iter().any(|&v| v < peak * 0.85) {
            return false;
        }
        let lo = values.iter().position(|&v| v >= peak * 0.1).unwrap_or(left);
        let hi = values.iter().rposition(|&v| v >= peak * 0.1).unwrap_or(right);
        if (left - lo).max(hi - right) as f32 > 0.15 * span as f32 {
            return false;
        }
        if let Some((a, b)) = first
            && (left.abs_diff(a) > 2 || right.abs_diff(b) > 2)
        {
            return false;
        }
        first.get_or_insert((left, right));
    }
    true
}

fn solid(layer: &Layer, rect: Rect) -> bool {
    if matches!(layer.content, LayerContent::Fill(LayerFill::Solid(_))) {
        return true;
    }
    if let LayerContent::Shape(shape) = &layer.content {
        return matches!(shape.fill, Some(LayerFill::Solid(_)));
    }
    let Some(surface) = layer.surface() else { return false };
    let center = surface.rgba(rect.x0 + (rect.width() / 2) as i32, rect.y0 + (rect.height() / 2) as i32);
    (1..=3).all(|j| {
        (1..=3).all(|i| {
            let p = surface.rgba(rect.x0 + (rect.width() / 4) as i32 * i, rect.y0 + (rect.height() / 4) as i32 * j);
            (0..3).all(|k| (p[k] - center[k]).abs() < 0.025)
        })
    })
}

fn contributes(doc: &Document, candidate: &Layer, overlap: Rect) -> bool {
    let mut without = doc.clone();
    let Some(backing) = without.layer_mut(candidate.id) else { return false };
    backing.visible = false;
    [0.25, 0.5, 0.75].into_iter().any(|fraction| {
        let x = overlap.x0 + (f64::from(overlap.width() - 1) * fraction) as i32;
        let y = overlap.y0 + (overlap.height() / 2) as i32;
        let window = Rect::from_xywh(x, y, 5, 5).intersect(&overlap);
        let before = kition_photo_compose::render(doc, window);
        let after = kition_photo_compose::render(&without, window);
        before.px.iter().zip(&after.px).any(|(a, b)| (0..4).any(|k| (a[k] - b[k]).abs() > 0.025))
    })
}

pub(super) fn check(doc: &Document, layer: &Layer, rect: Rect, text: &Layer, ink: Rect) -> Option<Diagnostic> {
    let overlap = ink.intersect(&rect);
    if overlap.is_empty() || overlap.size().area() < ink.size().area() / 2 || !solid(layer, rect) || drawn_panel(layer) {
        return None;
    }
    let feather = (rect.width().min(rect.height()) as f32 * 0.25).ceil().clamp(1., 1000.);
    if layer.mask.as_ref().is_some_and(|m| m.enabled && m.feather >= feather) {
        return None;
    }
    let hard = (rect.width() < doc.size.width && straight_edges(layer, rect, true))
        || (rect.height() < doc.size.height && straight_edges(layer, rect, false));
    if !hard || !contributes(doc, layer, overlap) {
        return None;
    }
    let d = Diagnostic::new(
        "photo.hard-edged-scrim",
        Severity::Warning,
        format!(
            "Layer \"{}\" forms a visible rectangular backdrop behind \"{}\". Widen its fade or replace it with a full-width gradient.",
            layer.name, text.name
        ),
    )
    .on(on(layer.id.0));
    Some(
        if poster_layout::role(layer) == Some("scrim")
            && doc.path_of(layer.id).and_then(|p| doc.layer_at(&p[..1])).is_some_and(poster_layout::is_poster)
        {
            reflow(d)
        } else if layer.mask.as_ref().is_some_and(|m| m.enabled) {
            d.fix("layer.setProps", Some(json!({"layer":layer.id.0, "maskFeather":feather})))
        } else {
            d.fix("layer.setProps", Some(json!({"layer":layer.id.0, "hidden": true})))
        },
    )
}
