//! Local contrast against the rendered photograph and grade. Measure every pixel under
//! each proposed line block. Store the scrim as a solid fill with a soft, editable mask.
use super::{Document, Rect, typography::Row};
use kition_photo_color::{Color, convert::srgb_to_linear};
use kition_photo_doc::{Fill, LayerMask};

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
        if matches!(role, "date" | "credits") { self.accent } else { self.main }
    }

    pub(super) fn scrim(&self, doc: &Document, subject: Rect, rows: &[Row]) -> Option<(Fill, LayerMask)> {
        if self.opacity.iter().all(|&v| v == 0.0) {
            return None;
        }
        let fade = (doc.size.width.min(doc.size.height) as f32 * 0.085).ceil().max(3.0);
        let boxes: Vec<_> = rows.iter().zip(&self.opacity).filter(|(_, a)| **a > 0.0).map(|(r, a)| (r.ink, *a)).collect();
        let clip = boxes.iter().fold(Rect::EMPTY, |acc, (r, _)| acc.union(r)).inflate(fade as i32).intersect(&doc.bounds());
        let mut mask = LayerMask::hide_all();
        let mut line = vec![0.0; clip.width() as usize];
        for y in clip.y0..clip.y1 {
            for (i, out) in line.iter_mut().enumerate() {
                let x = clip.x0 + i as i32;
                *out = if subject.contains(x, y) {
                    0.0
                } else {
                    boxes
                        .iter()
                        .map(|(r, a)| {
                            let dx = (x - r.x1 + 1).max(r.x0 - x).max(0) as f32;
                            let dy = (y - r.y1 + 1).max(r.y0 - y).max(0) as f32;
                            let t = (1.0 - dx.hypot(dy) / fade).clamp(0., 1.);
                            a * t * t * (3.0 - 2.0 * t)
                        })
                        .fold(0.0, f32::max)
                };
            }
            mask.surface.write_region(Rect::new(clip.x0, y, clip.x1, y + 1), &line);
        }
        let c = if self.light { Color::BLACK } else { Color::WHITE };
        Some((Fill::Solid(c.in_mode(doc.mode)), mask))
    }
}

// Seek the minimum opacity meeting 4.5:1, allowing a little room for 8-bit PSD
// quantization. Composite channel bounds give a conservative limit on saturated pixels.
fn opacity(sample: &Sample, light: bool, ink: Color) -> f32 {
    let y = luminance(ink.to_rgb());
    let target = 4.6;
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

pub(super) fn choose(doc: &Document, rows: &[Row]) -> Palette {
    let samples: Vec<_> = rows.iter().map(|r| sample(doc, r.ink)).collect();
    let n = samples.iter().map(|s| s.count).sum::<usize>().max(1) as f64;
    let hue: [f32; 3] = std::array::from_fn(|i| (samples.iter().map(|s| s.mean[i]).sum::<f64>() / n) as f32);
    let tinted = |base: f32, tint: f32| {
        let [r, g, b] = hue.map(|v| base + tint * v);
        Color::rgb(r, g, b)
    };
    let candidate = |light| {
        let (main, accent) = if light { (tinted(0.944, 0.05), tinted(0.84, 0.15)) } else { (tinted(0.042, 0.065), tinted(0.055, 0.12)) };
        let mut palette = Palette { main, accent, light, opacity: Vec::new() };
        palette.opacity = rows.iter().zip(&samples).map(|(r, s)| opacity(s, light, palette.ink(r.role.key))).collect();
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
