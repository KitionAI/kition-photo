//! A synthetic cel-shaded scene for tests, expected results and conformance fixtures: a sky with soft
//! clouds over a facade with a roof step, ledges and a grid of lit windows, dark ground with an
//! orange glow, a two-tone figure with a dark drawn outline standing in front of the facade and
//! the ground, and small glowing embers. It also answers the ground truth: the scene without the
//! figure and the embers, the figure's mask and the roof line.

use kition_photo_geom::Rect;

use super::RgbImage;

pub struct Scene {
    pub img: RgbImage,
    /// The scene without the figure and the embers.
    pub background: RgbImage,
    /// The figure including its outline.
    pub figure: Vec<bool>,
    /// A box around the figure (a few pixels of margin), as a caller would draw it.
    pub figure_rect: Rect,
    /// Ember centres.
    pub embers: Vec<(i32, i32)>,
    /// Roof line: the first facade row per column.
    pub roof: Vec<usize>,
    /// The first ground row.
    pub ground: usize,
}

const OUTLINE: [f32; 3] = [0.07, 0.05, 0.06];
const EMBER: [f32; 3] = [1.0, 0.52, 0.12];

/// The scene at `w × h` (at least 120 × 150).
pub fn scene(w: usize, h: usize) -> Scene {
    let (wf, hf) = (w as f32, h as f32);
    let roof: Vec<usize> = (0..w).map(|x| if (x as f32) < 0.45 * wf { (0.30 * hf) as usize } else { (0.36 * hf) as usize }).collect();
    let ground = (0.78 * hf) as usize;
    let pitch_x = (wf / 10.0).round().max(12.0) as usize;
    let pitch_y = (hf / 9.0).round().max(16.0) as usize;
    let background_at = |x: usize, y: usize| -> [f32; 3] {
        let (fx, fy) = (x as f32 / wf, y as f32 / hf);
        if y < roof[x] {
            let t = fy / 0.36;
            let cloud = (libm::sinf(fx * 9.0 + fy * 4.0) * libm::cosf(fx * 5.0 - fy * 11.0)).max(0.0).powi(2) * 0.18;
            return [0.15 + 0.08 * t + cloud, 0.19 + 0.08 * t + cloud, 0.27 + 0.07 * t + cloud];
        }
        if y < ground {
            // One window grid for both blocks (the right block's roof is lower).
            let (lx, ly) = (x % pitch_x, (y - roof[0]) % pitch_y);
            let (ww, wh) = (pitch_x * 2 / 5, pitch_y * 2 / 5);
            let (x0, y0) = ((pitch_x - ww) / 2, pitch_y / 3);
            let glow = ((y as f32 - roof[x] as f32) / (ground - roof[x]) as f32).powi(2) * 0.25;
            if (y - roof[x]) < 3 {
                return [0.12, 0.11, 0.13];
            }
            if ly == 0 || ly == 1 {
                return [0.22 + glow, 0.17 + glow * 0.6, 0.15];
            }
            if lx >= x0 && lx < x0 + ww && ly >= y0 && ly < y0 + wh {
                let frame = lx == x0 || lx + 1 == x0 + ww || ly == y0 || ly + 1 == y0 + wh || lx == x0 + ww / 2;
                return if frame { [0.16, 0.11, 0.09] } else { [0.93, 0.76, 0.36] };
            }
            return [0.36 + glow, 0.26 + glow * 0.6, 0.21 + glow * 0.2];
        }
        let t = (y - ground) as f32 / (h - ground) as f32;
        let wave = (libm::sinf(fx * 23.0) * 0.5 + 0.5) * 0.05;
        [0.30 * (1.0 - t) + 0.06 + wave, 0.13 * (1.0 - t) + 0.04 + wave * 0.5, 0.05 + 0.02 * (1.0 - t)]
    };
    let background = RgbImage::from_fn(w, h, background_at);
    // The figure: a head and a coat, light with a shadow tone, outlined.
    let (cx, head_y, head_r) = (0.5 * wf, 0.44 * hf, 0.055 * wf.min(hf));
    let (coat_top, coat_bot, coat_w) = (0.5 * hf, 0.88 * hf, 0.15 * wf);
    let inside = |x: f32, y: f32, grow: f32| -> bool {
        let head = libm::hypotf(x - cx, y - head_y) <= head_r + grow;
        let t = ((y - coat_top) / (coat_bot - coat_top)).clamp(0.0, 1.0);
        let half = coat_w * (0.6 + 0.4 * t) + grow;
        let coat = y >= coat_top - grow && y <= coat_bot + grow && (x - cx).abs() <= half;
        head || coat
    };
    let line = (wf.min(hf) / 110.0).max(1.5);
    let mut img = background.clone();
    let mut figure = vec![false; w * h];
    let mut rect = Rect::EMPTY;
    for y in 0..h {
        for x in 0..w {
            let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
            if !inside(px, py, line) {
                continue;
            }
            let i = y * w + x;
            figure[i] = true;
            rect = rect.union(&Rect::new(x as i32, y as i32, x as i32 + 1, y as i32 + 1));
            img.px[i] = if !inside(px, py, 0.0) {
                OUTLINE
            } else if libm::hypotf(px - cx, py - head_y) <= head_r {
                if px > cx + head_r * 0.2 { [0.70, 0.55, 0.42] } else { [0.92, 0.78, 0.62] }
            } else if px > cx + coat_w * 0.25 {
                [0.62, 0.55, 0.56]
            } else {
                [0.88, 0.83, 0.79]
            };
        }
    }
    // Embers: small orange dots with a one-pixel glow over the ground, away from the figure.
    let mut embers = Vec::new();
    let mut k = 0u32;
    while embers.len() < 18 && k < 400 {
        k += 1;
        let ex = ((k * 7919) % (w as u32 - 8)) as i32 + 4;
        let ey = ground as i32 + 4 + ((k * 104_729) % ((h - ground) as u32 - 10)) as i32;
        if ey + 4 >= h as i32
            || (ex as f32 - cx).abs() < coat_w * 1.6
            || embers.iter().any(|(a, b): &(i32, i32)| (a - ex).abs() + (b - ey).abs() < 12)
        {
            continue;
        }
        embers.push((ex, ey));
        for dy in -2i32..=2 {
            for dx in -2i32..=2 {
                let d = (dx * dx + dy * dy) as f32;
                let a = if d <= 1.0 {
                    1.0
                } else if d <= 2.0 {
                    0.8
                } else if d <= 4.0 {
                    0.35
                } else {
                    0.0
                };
                if a > 0.0 {
                    let i = (ey + dy) as usize * w + (ex + dx) as usize;
                    let b = img.px[i];
                    img.px[i] = [0, 1, 2].map(|c| EMBER[c] * a + b[c] * (1.0 - a));
                }
            }
        }
    }
    let figure_rect = rect.inflate(3).intersect(&Rect::new(0, 0, w as i32, h as i32));
    Scene { img, background, figure, figure_rect, embers, roof, ground }
}
