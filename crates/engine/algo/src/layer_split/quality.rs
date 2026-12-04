//! Split quality scores, shared with `photo_check`.
//!
//! * **Halo**: share of a matte's rim pixels whose colour is the background's (close to the
//!   colour behind, far from the subject's solid interior nearby) where subject and background
//!   differ clearly. A clean cutout scores near 0.
//! * **Uncertain**: share of the matte that is neither clearly in nor clearly out
//!   (`0.1 < α < 0.9`).
//! * **Seam**: share of 16 px tiles on the edge of a completed area where the colour just inside
//!   differs from the colour just outside by more than the outside's own variation.

use super::{Matte, luma};

/// Matte scores (shares in `0..=1`; `area` in pixels).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct MatteQuality {
    pub area: f32,
    pub uncertain: f32,
    pub halo: f32,
}

/// Fill scores: completed pixels and the seam share.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct FillQuality {
    pub area: usize,
    pub seam: f32,
}

/// The rim is "halo" above this share.
pub const HALO_LIMIT: f32 = 0.2;
/// The matte is "uncertain" above this share.
pub const UNCERTAIN_LIMIT: f32 = 0.3;
/// A completed area has a visible seam above this share of its edge tiles.
pub const SEAM_LIMIT: f32 = 0.25;

/// Scores of a split's subject: `behind` is the full plate (`w` wide).
pub fn matte(m: &Matte, colour: &[[f32; 3]], behind: &[[f32; 3]], w: usize) -> MatteQuality {
    let b = m.bbox;
    let (bw, bh) = (b.width() as usize, b.height() as usize);
    let mut back = Vec::with_capacity(bw * bh);
    for y in 0..bh {
        let o = (b.y0 as usize + y) * w + b.x0 as usize;
        back.extend_from_slice(&behind[o..o + bw]);
    }
    scores(&m.alpha, colour, &back, bw, bh)
}

/// Matte scores over one box: alpha, the layer's colour and the colour behind it.
pub fn scores(alpha: &[f32], colour: &[[f32; 3]], behind: &[[f32; 3]], w: usize, h: usize) -> MatteQuality {
    let area: f32 = alpha.iter().sum();
    let some = alpha.iter().filter(|a| **a > 0.1).count();
    let soft = alpha.iter().filter(|a| **a > 0.1 && **a < 0.9).count();
    let uncertain = if some == 0 { 0.0 } else { soft as f32 / some as f32 };
    // Interior colour near each pixel: mean of solid pixels within 4 px (summed-area tables).
    const R: usize = 4;
    let solid: Vec<bool> = alpha.iter().map(|a| *a >= 0.98).collect();
    let mut sat = vec![[0.0f64; 4]; (w + 1) * (h + 1)];
    for y in 0..h {
        let mut row = [0.0f64; 4];
        for x in 0..w {
            let i = y * w + x;
            if solid[i] {
                for c in 0..3 {
                    row[c] += colour[i][c] as f64;
                }
                row[3] += 1.0;
            }
            let above = sat[y * (w + 1) + x + 1];
            sat[(y + 1) * (w + 1) + x + 1] = [0, 1, 2, 3].map(|c| above[c] + row[c]);
        }
    }
    let window = |x: usize, y: usize| -> Option<[f32; 3]> {
        let (x0, y0, x1, y1) = (x.saturating_sub(R), y.saturating_sub(R), (x + R + 1).min(w), (y + R + 1).min(h));
        let g = |xx: usize, yy: usize| sat[yy * (w + 1) + xx];
        let (a, bb, c, d) = (g(x1, y1), g(x0, y1), g(x1, y0), g(x0, y0));
        let s = [0, 1, 2, 3].map(|k| a[k] - bb[k] - c[k] + d[k]);
        (s[3] >= 3.0).then(|| [0, 1, 2].map(|k| (s[k] / s[3]) as f32))
    };
    let dist = |p: [f32; 3], q: [f32; 3]| ((p[0] - q[0]).powi(2) + (p[1] - q[1]).powi(2) + (p[2] - q[2]).powi(2)).sqrt();
    let (mut rim, mut halo) = (0usize, 0usize);
    for y in 0..h {
        for x in 0..w {
            let i = y * w + x;
            if alpha[i] < 0.3 {
                continue;
            }
            // On the rim: a clearly-outside pixel within 2 px.
            let near_out = (y.saturating_sub(2)..(y + 3).min(h)).any(|yy| (x.saturating_sub(2)..(x + 3).min(w)).any(|xx| alpha[yy * w + xx] < 0.3));
            if !near_out {
                continue;
            }
            let Some(inner) = window(x, y) else { continue };
            let (f, bg) = (colour[i], behind[i]);
            if dist(inner, bg) < 0.15 {
                continue;
            }
            rim += 1;
            if dist(f, bg) < 0.4 * dist(f, inner) && dist(f, bg) < 0.1 {
                halo += 1;
            }
        }
    }
    let halo = if rim < 16 { 0.0 } else { halo as f32 / rim as f32 };
    MatteQuality { area, uncertain, halo }
}

/// Fill scores of a plate (`filled` marks completed pixels; `_img` the input, for symmetry).
pub fn fill(_img: &super::RgbImage, plate: &[[f32; 3]], filled: &[bool], w: usize, h: usize) -> FillQuality {
    FillQuality { area: filled.iter().filter(|v| **v).count(), seam: seam(plate, filled, w, h) }
}

/// Seam share of a completed area (see the module docs).
pub fn seam(plate: &[[f32; 3]], filled: &[bool], w: usize, h: usize) -> f32 {
    const T: usize = 16;
    const BAND: usize = 3;
    let near = |m: &[bool], want: bool| -> Vec<bool> {
        let f: Vec<f32> = m.iter().map(|v| if *v == want { 1.0 } else { 0.0 }).collect();
        crate::matting::max_square(&f, w, h, BAND, true).into_iter().map(|v| v > 0.5).collect()
    };
    let near_out = near(filled, false);
    let near_in = near(filled, true);
    let (mut tiles, mut seams) = (0usize, 0usize);
    for ty in (0..h).step_by(T) {
        for tx in (0..w).step_by(T) {
            let (mut si, mut ni, mut so, mut so2, mut no) = ([0.0f32; 3], 0.0f32, [0.0f32; 3], 0.0f32, 0.0f32);
            for y in ty..(ty + T).min(h) {
                for x in tx..(tx + T).min(w) {
                    let i = y * w + x;
                    let p = plate[i];
                    if filled[i] && near_out[i] {
                        for c in 0..3 {
                            si[c] += p[c];
                        }
                        ni += 1.0;
                    } else if !filled[i] && near_in[i] {
                        for c in 0..3 {
                            so[c] += p[c];
                        }
                        let l = luma(p);
                        so2 += l * l;
                        no += 1.0;
                    }
                }
            }
            if ni < 8.0 || no < 8.0 {
                continue;
            }
            tiles += 1;
            let (mi, mo) = (si.map(|v| v / ni), so.map(|v| v / no));
            let lo = luma(mo);
            let sd = (so2 / no - lo * lo).max(0.0).sqrt();
            let d = (0..3).map(|c| (mi[c] - mo[c]).abs()).fold(0.0f32, f32::max);
            if d > 0.08 + 1.5 * sd {
                seams += 1;
            }
        }
    }
    if tiles < 2 { 0.0 } else { seams as f32 / tiles as f32 }
}
