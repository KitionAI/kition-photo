//! Compare the rendered glyphs with a second composite at the same pixels with the lettering removed.
//! Keeping the rest of the stack preserves the grade, scrim, clipping, group opacity and masks.
use super::{Diagnostic, Document, Layer, Rect, Severity, json, on, reflow};
use kition_photo_color::convert::srgb_to_linear;
use kition_photo_compose::adjust::Transfer;
use kition_photo_doc::{Effect, FxPaint, StrokePosition};
use kition_photo_raster::Surface;

const TARGET: f32 = 4.5;

fn luminance([r, g, b]: [f32; 3], transfer: Transfer) -> f32 {
    let [r, g, b] = [r, g, b].map(|c| match transfer {
        Transfer::Srgb => srgb_to_linear(c.clamp(0.0, 1.0)),
        Transfer::Gamma(g) => c.clamp(0.0, 1.0).powf(g),
    });
    0.2126 * r + 0.7152 * g + 0.0722 * b
}

fn ratio(a: f32, b: f32) -> f32 {
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

// Read the entire ink rectangle for typical text. Limit full-resolution rendering of very
// large type to samples distributed over both axes, including the first and last strokes.
fn windows(r: Rect) -> Vec<Rect> {
    if r.size().area() <= 131072 {
        return vec![r];
    }
    let axis = |lo: i32, hi: i32, size: i32| {
        let size = size.min(hi - lo);
        let span = i64::from(hi - lo - size);
        let positions: Vec<i32> = if span == 0 { vec![lo] } else { (0..4).map(|n| lo + (span * n / 3) as i32).collect() };
        positions.into_iter().map(|start| (start, start + size)).collect::<Vec<_>>()
    };
    let xs = axis(r.x0, r.x1, 80);
    axis(r.y0, r.y1, 64).into_iter().flat_map(|(y0, y1)| xs.iter().map(move |&(x0, x1)| Rect::new(x0, y0, x1, y1))).collect()
}

/// The effects drawn over the lettering itself; a shadow, an outer glow and an outside stroke lie around it.
fn over_type(effect: &Effect) -> bool {
    match effect {
        Effect::DropShadow(_) | Effect::OuterGlow(_) => false,
        Effect::Stroke(stroke) => stroke.position != StrokePosition::Outside,
        _ => true,
    }
}

/// The document with the lettering of `layer` in its own colour. A bevel, an inner shadow, an inner glow
/// and satin shade its edges: the dark side of a bevel is not the colour the word is read by.
fn unshaded(doc: &Document, layer: &Layer) -> Option<Document> {
    let mut lettering = doc.clone();
    lettering
        .layer_mut(layer.id)?
        .effects
        .items
        .retain(|effect| !matches!(effect, Effect::BevelEmboss(_) | Effect::InnerShadow(_) | Effect::InnerGlow(_) | Effect::Satin(_)));
    Some(lettering)
}

/// The luminance of an outline drawn around the lettering, which stands between it and the backdrop.
fn outline(doc: &Document, layer: &Layer) -> Option<f32> {
    let effects = layer.effects.enabled.then_some(&layer.effects.items)?;
    effects.iter().find_map(|effect| match effect {
        Effect::Stroke(stroke)
            if stroke.position != StrokePosition::Inside && !stroke.common.hidden && stroke.common.opacity >= 0.9 && stroke.size >= 1.0 =>
        {
            let FxPaint::Color(color) = &stroke.paint else { return None };
            Some(luminance(color.to_rgb(), Transfer::for_document(doc.mode, doc.depth)))
        }
        _ => None,
    })
}

/// The document without the lettering of `layer`, and whether something other than its own colour paints
/// that lettering. Fill opacity hides only that colour: the effects over the type and the layers clipped
/// to it would stay, and lettering coloured by a gradient overlay would be compared with itself.
fn without_type(doc: &Document, layer: &Layer) -> Option<(Document, bool)> {
    let path = doc.path_of(layer.id)?;
    let mut backdrop = doc.clone();
    let bare = backdrop.layer_at_mut(&path)?;
    bare.fill_opacity = 0.0;
    let mut painted = false;
    bare.effects.items.retain(|effect| {
        painted |= matches!(effect, Effect::ColorOverlay { common, .. } | Effect::GradientOverlay { common, .. } | Effect::PatternOverlay { common, .. } if !common.hidden);
        !over_type(effect)
    });
    painted &= layer.effects.enabled;
    if !layer.clipped {
        let mut above = path;
        loop {
            *above.last_mut()? += 1;
            match backdrop.layer_at_mut(&above) {
                Some(next) if next.clipped => {
                    painted |= next.visible;
                    next.visible = false;
                }
                _ => break,
            }
        }
    }
    Some((backdrop, painted))
}

struct Contrast {
    low: f32,
    black: f32,
    white: f32,
}

fn measure(doc: &Document, backdrop: &Document, outline: Option<f32>, ink: &Surface, visible: Rect) -> Option<Contrast> {
    let transfer = Transfer::for_document(doc.mode, doc.depth);
    let mut ratios = Vec::new();
    let mut backgrounds = Vec::new();
    for rect in windows(visible) {
        let drawn = kition_photo_compose::render(doc, rect);
        let behind = kition_photo_compose::render(backdrop, rect);
        let stepx = rect.width().div_ceil(128) as usize;
        let stepy = rect.height().div_ceil(64) as usize;
        for y in (rect.y0..rect.y1).step_by(stepy) {
            for x in (rect.x0..rect.x1).step_by(stepx) {
                let coverage = ink.sample_channel(x, y, ink.channels() - 1);
                // Thin antialiased edges describe stroke coverage, not the lettering colour.
                if coverage < 0.45 {
                    continue;
                }
                let bg = behind.get(x, y);
                // Export matte is unspecified on transparent backdrops.
                if bg[3] < 0.98 {
                    continue;
                }
                let fg = drawn.get(x, y);
                let color = std::array::from_fn(|i| bg[i] + (fg[i] - bg[i]) / coverage);
                let bg_luma = luminance([bg[0], bg[1], bg[2]], transfer);
                backgrounds.push(bg_luma);
                let luma = luminance(color, transfer);
                // Lettering that stands out from its outline is read by it, whatever lies behind.
                ratios.push(ratio(luma, bg_luma).max(outline.map_or(0.0, |edge| ratio(luma, edge))));
            }
        }
    }
    // A tenth of sampled stroke interiors below target is significant even when most of the
    // line spans a calm background. Disregard isolated pinpricks and antialiasing outliers.
    ratios.sort_unstable_by(f32::total_cmp);
    let low = *ratios.get(ratios.len() / 10)?;
    backgrounds.sort_unstable_by(f32::total_cmp);
    let tail = backgrounds.len() / 10;
    Some(Contrast { low, black: ratio(0.0, backgrounds[tail]), white: ratio(1.0, backgrounds[backgrounds.len() - 1 - tail]) })
}

pub(super) fn check(doc: &Document, layer: &Layer, ink: &Surface, visible: Rect, managed: bool) -> Option<Diagnostic> {
    if visible.is_empty() {
        return None;
    }
    let (backdrop, painted) = without_type(doc, layer)?;
    let (lettering, edge) = (unshaded(doc, layer)?, outline(doc, layer));
    let Contrast { low, black, white } = measure(&lettering, &backdrop, edge, ink, visible)?;
    if low >= TARGET {
        return None;
    }
    let mut d = Diagnostic::new(
        "photo.text-low-contrast",
        Severity::Warning,
        format!("Type layer \"{}\" has local contrast of {low:.1}:1 against its backdrop (target {TARGET}:1). Increase type opacity, change the text color or add a local scrim.", layer.name),
    ).on(on(layer.id.0));
    if managed {
        return Some(reflow(d));
    }
    if layer.opacity * layer.fill_opacity < 1.0 {
        let mut opaque = lettering;
        let type_layer = opaque.layer_mut(layer.id)?;
        type_layer.opacity = 1.0;
        type_layer.fill_opacity = 1.0;
        if measure(&opaque, &backdrop, edge, ink, visible).is_some_and(|sample| sample.low >= TARGET) {
            d = d.fix("layer.setProps", Some(json!({"layer":layer.id.0,"fillOpacity":1,"opacity":1})));
        }
    } else if !painted && white.max(black) >= TARGET {
        let color = if black >= white { json!({"rgb": "#000000"}) } else { json!({"rgb": "#FFFFFF"}) };
        let requested = if black >= white { [0.0; 3] } else { [1.0; 3] };
        if let super::LayerContent::Text(text) = &layer.content
            && text.char_runs().iter().any(|run| run.style.color.to_rgb() != requested)
        {
            d = d.fix("text.setStyle", Some(json!({"layer":layer.id.0,"color":color})));
        }
    }
    Some(d)
}
