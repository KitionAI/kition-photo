//! Local contrast against the rendered photograph and grade. Measure every pixel under
//! each proposed line block. Store the scrim as a solid fill with a soft, editable mask.
use super::{Document, Rect, typography::Row};
use kition_photo_color::{Color, convert::srgb_to_linear};
use kition_photo_doc::{LayerFill, LayerMask};

fn luminance(rgb: [f32; 3]) -> f32 {
    let [r, g, b] = rgb.map(srgb_to_linear);
    0.2126 * r + 0.7152 * g + 0.0722 * b
}

#[cfg(test)]
pub(super) fn contrast(a: [f32; 3], b: [f32; 3]) -> f32 {
    let (a, b) = (luminance(a), luminance(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

struct Sample {
    mean: [f64; 3],
    count: usize,
    darkest: [f32; 3],
    brightest: [f32; 3],
    low_y: f32,
    high_y: f32,
}

fn sample(doc: &Document, rect: Rect) -> Sample {
    let mut s = Sample { mean: [0.0; 3], count: 0, darkest: [1.0; 3], brightest: [0.0; 3], low_y: 1.0, high_y: 0.0 };
    // Read in bands to keep even a large poster from needing another full image buffer.
    let _: std::result::Result<(), std::convert::Infallible> = kition_photo_compose::render_bands(doc, rect, 256, |band| {
        for [r, g, b, a] in band.px {
            let rgb = [r, g, b].map(|v| v.clamp(0., 1.) * a.clamp(0., 1.) + 1.0 - a.clamp(0., 1.));
            for (i, v) in rgb.iter().copied().enumerate() {
                s.mean[i] += f64::from(v);
                s.brightest[i] = s.brightest[i].max(v);
                s.darkest[i] = s.darkest[i].min(v);
            }
            let y = luminance(rgb);
            s.low_y = s.low_y.min(y);
            s.high_y = s.high_y.max(y);
            s.count += 1;
        }
        Ok(())
    });
    s
}

pub(super) struct Palette {
    main: Color,
    accent: Color,
    light: bool,
    opacity: Vec<f32>,
}

impl Palette {
    pub(super) fn ink(&self, role: &str) -> Color {
        if role == "date" { self.accent } else { self.main }
    }

    pub(super) fn scrim(&self, doc: &Document, subject: Rect, rows: &[Row]) -> Option<(LayerFill, LayerMask)> {
        if self.opacity.iter().all(|&v| v == 0.0) {
            return None;
        }
        let block = rows.iter().fold(Rect::EMPTY, |bounds, row| bounds.union(&row.ink));
        let strength = self.opacity.iter().copied().fold(0.0, f32::max);
        let canvas = doc.bounds();
        // Run one smooth ramp from the canvas edge past the entire type block. A
        // separate mask around each row leaves conspicuous ledges between baselines.
        let sideways = !subject.is_empty() && subject.y0 < block.y1 && subject.y1 > block.y0 && (subject.x0 >= block.x1 || subject.x1 <= block.x0);
        let (start, end, extent) = if sideways { (block.x0, block.x1, canvas.x1) } else { (block.y0, block.y1, canvas.y1) };
        let from_start = start < extent - end;
        let fade = ((end - start) as f32 * 0.35).max(extent as f32 * 0.18).max(3.0);
        let alpha = |position| {
            let distance = if from_start { position - end } else { start - position };
            let t = 1.0 - (distance as f32 / fade).clamp(0.0, 1.0);
            strength * t * t * (3.0 - 2.0 * t)
        };
        let mut mask = LayerMask::hide_all();
        let mut line = vec![0.0; canvas.width() as usize];
        if sideways {
            for (x, value) in line.iter_mut().enumerate() {
                *value = alpha(x as i32);
            }
        }
        for y in canvas.y0..canvas.y1 {
            if !sideways {
                let value = alpha(y);
                if value == 0.0 {
                    continue;
                }
                line.fill(value);
            }
            mask.surface.write_region(Rect::new(canvas.x0, y, canvas.x1, y + 1), &line);
        }
        let c = if self.light { Color::BLACK } else { Color::WHITE };
        Some((LayerFill::Solid(c.in_mode(doc.mode)), mask))
    }
}

// Seek the minimum opacity meeting 4.5:1, allowing a little room for 8-bit PSD
// quantization. Composite channel bounds give a conservative limit on saturated pixels.
fn opacity(sample: &Sample, light: bool, ink: Color, target: f32) -> f32 {
    let y = luminance(ink.to_rgb());
    let passes = |bg| if light { (y + 0.05) / (bg + 0.05) >= target } else { (bg + 0.05) / (y + 0.05) >= target };
    if passes(if light { sample.high_y } else { sample.low_y }) {
        return 0.0;
    }
    let mut lo = 0.0;
    let mut hi = 1.0;
    for _ in 0..9 {
        let mid = (lo + hi) * 0.5;
        let rgb = if light { sample.brightest.map(|v| v * (1.0 - mid)) } else { sample.darkest.map(|v| v * (1.0 - mid) + mid) };
        if passes(luminance(rgb)) {
            hi = mid;
        } else {
            lo = mid;
        }
    }
    hi
}

// Sample the placed pixels, including when all the type sits in a letterbox field.
// Weight saturated pixels to retain the hue of a small coloured detail in a dark scene.
fn photo_tint(doc: &Document) -> [f32; 3] {
    let photo = crate::poster_frame::photo_layer(doc).ok();
    let mut sum = [0.0; 3];
    let mut total = 0.0;
    if let Some(surface) = photo.and_then(|l| l.surface()) {
        let rect = surface.content_bounds().intersect(&doc.bounds());
        for y in (rect.y0..rect.y1).step_by(rect.height().div_ceil(48).max(1) as usize) {
            for x in (rect.x0..rect.x1).step_by(rect.width().div_ceil(48).max(1) as usize) {
                let [r, g, b, a] = surface.rgba(x, y);
                let chroma = r.max(g).max(b) - r.min(g).min(b);
                let weight = a * (0.025 + chroma * chroma);
                for (channel, value) in sum.iter_mut().zip([r, g, b]) {
                    *channel += value * weight;
                }
                total += weight;
            }
        }
    }
    if total > 0.0 { sum.map(|v| (v / total).clamp(0.0, 1.0)) } else { [0.5; 3] }
}

pub(super) fn choose(doc: &Document, rows: &[Row], cover: bool) -> Palette {
    let samples: Vec<_> = rows.iter().map(|r| sample(doc, r.ink)).collect();
    let hue = photo_tint(doc);
    let low = hue.into_iter().fold(1.0, f32::min);
    let chroma = hue.into_iter().fold(0.0, f32::max) - low;
    let accent_hue = hue.map(|c| (c - low) / chroma.max(0.12));
    let tinted = |base: f32, tint: f32| {
        let [r, g, b] = hue.map(|v| base + tint * v);
        Color::rgb(r, g, b)
    };
    // Extra contrast helps preserve fine strokes when a landscape cover is reduced to a thumbnail.
    let target = if cover { 7.0 } else { 4.6 };
    let candidate = |light| {
        let (main, rgb) = if light {
            (tinted(0.944, 0.05), accent_hue.map(|v| 0.64 + 0.34 * v))
        } else {
            (tinted(0.042, 0.065), accent_hue.map(|v| 0.10 + 0.24 * v))
        };
        let accent = Color::rgb(rgb[0], rgb[1], rgb[2]);
        let mut palette = Palette { main, accent, light, opacity: Vec::new() };
        palette.opacity = rows.iter().zip(&samples).map(|(r, s)| opacity(s, light, palette.ink(r.role.key), target)).collect();
        palette
    };
    let paper = candidate(true);
    let ink = candidate(false);
    // Prefer the treatment that changes the image least. A star in a dark sky can
    // require a deep black scrim, but darkening the surrounding sky costs very little.
    let cost = |palette: &Palette| {
        palette
            .opacity
            .iter()
            .zip(&samples)
            .map(|(&alpha, s)| {
                let sum = s.mean.iter().sum::<f64>();
                let change = if palette.light { sum } else { 3.0 * s.count as f64 - sum };
                f64::from(alpha) * change
            })
            .sum::<f64>()
    };
    if cost(&paper) <= cost(&ink) { paper } else { ink }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::poster_layout::Role;
    use kition_photo_color::{ColorMode, SampleType};
    use kition_photo_doc::{Size, TextLayer};

    #[test]
    fn gradient_crosses_the_canvas_and_fades_past_the_block() {
        let doc = Document::new("Gradient", Size::new(240, 320), ColorMode::Rgb, SampleType::U8);
        let rows = [Row { role: Role { key: "title", name: "Title" }, text: TextLayer::default(), ink: Rect::new(30, 40, 200, 120) }];
        let palette = Palette { main: Color::WHITE, accent: Color::WHITE, light: true, opacity: vec![0.8] };
        let (_, mask) = palette.scrim(&doc, Rect::new(10, 220, 180, 295), &rows).unwrap();
        let mut previous = mask.value(0, 0);
        let mut feather_rows = 0;
        for y in 0..320 {
            let a = mask.value(0, y);
            assert_eq!(a, mask.value(239, y));
            assert!(a <= previous && previous - a < 0.035);
            if a > 0.01 && a < 0.79 {
                feather_rows += 1;
            }
            previous = a;
        }
        assert!(feather_rows >= 20);
        assert_eq!(mask.value(23, 305), 0.0);
    }
}
