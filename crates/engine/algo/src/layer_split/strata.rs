//! Sky, background and foreground as two per-column boundaries.
//!
//! Colour models (GMMs) are seeded from the top band (sky) and the bottom of the picture
//! (ground; seeded from as high up as still separates from the sky). The sky line maximises, per column, the sky likelihood above it and the ground
//! likelihood below it plus a bonus for crossing a strong horizontal edge, with an L1 smoothness
//! cost between columns; dynamic programming finds the optimum (the L1 term in linear time
//! per column by a two-pass distance transform). The foreground line is found the same way below
//! the sky line, between the background just under the sky and the bottom band. Where a subject
//! hides the boundary, its data term is a weak prior from the labels around the hole (harmonic
//! interpolation), so the line passes behind the subject the way the surrounding scene suggests.
//! The lines are then re-cut at full resolution with a narrow-band graph cut.
//!
//! The top stratum is called "Sky" whenever such a band exists (it may be a ceiling or a wall in
//! an interior; callers rename it), and the middle one "Buildings" when long horizontal and
//! vertical edges dominate it, else "Background". Dark roofs against a dark sky can land in the
//! sky band: colour alone does not separate them.

use kition_photo_geom::Rect;

use super::{Band, RgbImage, Stratum, grow, luma};
use crate::poisson::membrane_fill;
use crate::segment::gmm::{DEFAULT_REG, Gmm};
use crate::segment::{ImageSampler, finish_region, scale_for, subsample};

/// Working-resolution budget.
const WORK_PX: usize = 90_000;
/// Likelihood ratio clamp (nats) and the per-row smoothness and edge weights.
const CLAMP: f32 = 6.0;
const SMOOTH: f32 = 0.35;
const EDGE: f32 = 6.0;
/// Weight of the label prior inside holes.
const HOLE_PRIOR: f32 = 0.25;
/// Minimum share of seed samples each model must classify correctly.
const SEPARABLE: f32 = 0.78;

/// Full-resolution labels (0 sky, 1 background, 2 foreground) and soft coverage of the outer
/// strata.
#[derive(Clone, Debug, PartialEq)]
pub struct Strata {
    pub label: Vec<u8>,
    pub sky: Option<Vec<f32>>,
    pub foreground: Option<Vec<f32>>,
    /// The background has many long straight horizontal and vertical edges (buildings).
    pub built: bool,
}

impl Strata {
    /// One stratum: everything is background.
    pub fn single(w: usize, h: usize) -> Self {
        Self { label: vec![1; w * h], sky: None, foreground: None, built: false }
    }

    /// Layer masks, bottom first. Each lower stratum is solid a few pixels under the soft edge of
    /// the one above it, so the stack composites back to the plate exactly.
    pub fn layers(&self, w: usize, h: usize) -> Vec<Stratum> {
        let mut out = Vec::new();
        let bg_name = if self.built { "Buildings" } else { "Background" };
        if let Some(sky) = &self.sky {
            let core: Vec<bool> = sky.iter().map(|v| *v > 0.01).collect();
            let mask = grow(&core, w, h, 3).into_iter().map(|v| if v { 1.0 } else { 0.0 }).collect();
            out.push(Stratum { band: Band::Sky, name: "Sky".into(), mask });
        }
        let under_fg: Vec<bool> = match &self.foreground {
            Some(fg) => grow(&fg.iter().map(|v| *v < 0.99).collect::<Vec<_>>(), w, h, 3),
            None => vec![true; w * h],
        };
        let mask: Vec<f32> = (0..w * h).map(|i| if under_fg[i] { 1.0 - self.sky.as_ref().map_or(0.0, |s| s[i]) } else { 0.0 }).collect();
        out.push(Stratum { band: Band::Background, name: bg_name.into(), mask });
        if let Some(fg) = &self.foreground {
            out.push(Stratum { band: Band::Foreground, name: "Foreground".into(), mask: fg.clone() });
        }
        out
    }
}

/// Splits `img` into strata; `hole` marks pixels hidden by subjects.
pub fn split(img: &RgbImage, hole: &[bool]) -> Strata {
    let (w, h) = (img.w, img.h);
    let canvas = Rect::new(0, 0, w as i32, h as i32);
    let step = scale_for(canvas, WORK_PX);
    let low = img.downsample(step);
    let (lw, lh) = (low.w, low.h);
    if lw < 8 || lh < 8 {
        return Strata::single(w, h);
    }
    let lhole = downsample_any(hole, w, h, step, lw, lh);
    let rows = |a: f32, b: f32| ((lh as f32 * a) as usize, ((lh as f32 * b) as usize).clamp(1, lh));
    let samples = |r0: usize, r1: usize, extra: &dyn Fn(usize, usize) -> bool| -> Vec<[f32; 3]> {
        let mut v = Vec::new();
        for y in r0..r1 {
            for x in 0..lw {
                if !lhole[y * lw + x] && extra(x, y) {
                    v.push(low.px[y * lw + x]);
                }
            }
        }
        subsample(&v, 6000)
    };
    let edges = horizontal_edges(&low);
    // Sky line.
    let (t0, t1) = rows(0.0, 0.06);
    let sky_s = samples(t0, t1.max(2), &|_, _| true);
    let mut sky_line: Option<Vec<usize>> = None;
    let mut sky_models = None;
    // Ground seeds from as high up as still separates from the sky's: a larger sample knows
    // more of the scene's dark and distant colours (roofs, upper walls).
    let fitted = [0.28, 0.35, 0.45, 0.55].into_iter().find_map(|from| {
        let (b0, b1) = rows(from, 1.0);
        let ground_s = samples(b0, b1, &|_, _| true);
        let (gs, gg) = (Gmm::fit(&sky_s, 4, DEFAULT_REG)?, Gmm::fit(&ground_s, 6, DEFAULT_REG)?);
        separable(&gs, &gg, &sky_s, &ground_s).then_some((gs, gg))
    });
    if let Some((gs, gg)) = fitted {
        let like: Vec<f32> = low.px.iter().map(|p| (gg.neg_log(*p) - gs.neg_log(*p)).clamp(-CLAMP, CLAMP) / CLAMP).collect();
        let line = boundary(&like, &lhole, &edges, lw, lh, &vec![0; lw]);
        let mean = line.iter().sum::<usize>() as f32 / lw as f32;
        // Only a real band: the sky reaches at least 4 % down on average and leaves at least a
        // quarter of the picture below it.
        if mean >= lh as f32 * 0.04 && mean <= lh as f32 * 0.75 {
            sky_line = Some(line);
            sky_models = Some((gs, gg));
        }
    }
    let top = sky_line.clone().unwrap_or_else(|| vec![0; lw]);
    // Foreground line: background samples just under the sky line, foreground at the bottom.
    let (f0, f1) = rows(0.88, 1.0);
    let fg_s = samples(f0, f1, &|_, _| true);
    let mid_end = (lh as f32 * 0.62) as usize;
    let mid_s = samples(0, mid_end, &|x, y| y >= top[x] + (lh / 30).max(1));
    let mut fg_line: Option<Vec<usize>> = None;
    let mut fg_models = None;
    if let (Some(gm), Some(gf)) = (Gmm::fit(&mid_s, 5, DEFAULT_REG), Gmm::fit(&fg_s, 4, DEFAULT_REG))
        && separable(&gm, &gf, &mid_s, &fg_s)
    {
        let like: Vec<f32> = low.px.iter().map(|p| (gf.neg_log(*p) - gm.neg_log(*p)).clamp(-CLAMP, CLAMP) / CLAMP).collect();
        let floor: Vec<usize> = top.iter().map(|t| (t + (lh / 20).max(1)).min(lh)).collect();
        let line = boundary(&like, &lhole, &edges, lw, lh, &floor);
        // A real band: at least 5 % of the height on average, and not the whole background.
        let depth = line.iter().map(|s| (lh - *s) as f32).sum::<f32>() / lw as f32;
        let span = line.iter().zip(&top).map(|(s, t)| s.saturating_sub(*t) as f32).sum::<f32>() / lw as f32;
        if depth >= lh as f32 * 0.05 && span >= lh as f32 * 0.08 {
            fg_line = Some(line);
            fg_models = Some((gm, gf));
        }
    }
    let sampler = ImageSampler { img, origin: (0, 0) };
    // Full-resolution soft masks: band re-cut where visible, the line itself under subjects.
    let full = |line: &[usize], models: &(Gmm, Gmm), above: bool| -> Vec<f32> {
        let lowmask: Vec<bool> = (0..lw * lh).map(|i| (i / lw < line[i % lw]) == above).collect();
        let region = finish_region(&sampler, canvas, step, &lowmask, lw, lh, Some((&models.0, &models.1)));
        let curve = upsample_line(line, step, w);
        let mut m = vec![0.0f32; w * h];
        if let Some(r) = &region {
            let rb = r.bbox;
            for y in rb.y0..rb.y1 {
                for x in rb.x0..rb.x1 {
                    m[y as usize * w + x as usize] = r.mask[((y - rb.y0) * rb.width() as i32 + (x - rb.x0)) as usize] as f32 / 255.0;
                }
            }
        }
        for y in 0..h {
            for x in 0..w {
                if hole[y * w + x] {
                    m[y * w + x] = if ((y as f32) < curve[x]) == above { 1.0 } else { 0.0 };
                }
            }
        }
        m
    };
    let sky = sky_line.as_ref().zip(sky_models.as_ref()).map(|(l, m)| full(l, m, true));
    let foreground = fg_line.as_ref().zip(fg_models.as_ref()).map(|(l, m)| {
        let (gm, gf) = m;
        full(l, &(gf.clone(), gm.clone()), false)
    });
    let mut label = vec![1u8; w * h];
    for i in 0..w * h {
        if sky.as_ref().is_some_and(|s| s[i] >= 0.5) {
            label[i] = 0;
        } else if foreground.as_ref().is_some_and(|f| f[i] >= 0.5) {
            label[i] = 2;
        }
    }
    let built = straight_edges(&low, &top, fg_line.as_deref(), &lhole);
    Strata { label, sky, foreground, built }
}

/// Both models classify their own seeds correctly often enough.
fn separable(a: &Gmm, b: &Gmm, sa: &[[f32; 3]], sb: &[[f32; 3]]) -> bool {
    if sa.len() < 24 || sb.len() < 24 {
        return false;
    }
    let ok_a = sa.iter().filter(|p| a.neg_log(**p) < b.neg_log(**p)).count() as f32 / sa.len() as f32;
    let ok_b = sb.iter().filter(|p| b.neg_log(**p) < a.neg_log(**p)).count() as f32 / sb.len() as f32;
    ok_a >= SEPARABLE && ok_b >= SEPARABLE
}

/// Per-pixel strength (0–1) of a horizontal edge between row `y − 1` and row `y`.
fn horizontal_edges(img: &RgbImage) -> Vec<f32> {
    let (w, h) = (img.w, img.h);
    let mut e = vec![0.0f32; w * h];
    for y in 1..h {
        for x in 0..w {
            let (a, b) = (img.px[(y - 1) * w + x], img.px[y * w + x]);
            e[y * w + x] = ((a[0] - b[0]).abs() + (a[1] - b[1]).abs() + (a[2] - b[2]).abs()) / 3.0;
        }
    }
    let mut sorted: Vec<f32> = subsample(&e, 20_000);
    sorted.sort_by(f32::total_cmp);
    let p95 = sorted.get(sorted.len() * 95 / 100).copied().unwrap_or(1.0).max(1e-3);
    e.iter().map(|v| (v / p95).min(1.0)).collect()
}

/// The per-column boundary (row index `s`: rows `< s` are "above") maximising the likelihood
/// `like` (positive = above-like) plus the edge bonus, with an L1 smoothness term. Holes first get
/// zero data; a second pass gives them a weak prior from the first labelling's harmonic
/// interpolation. `floor[x]` is the smallest allowed row.
fn boundary(like: &[f32], hole: &[bool], edges: &[f32], w: usize, h: usize, floor: &[usize]) -> Vec<usize> {
    let mut data: Vec<f32> = like.iter().zip(hole).map(|(l, hl)| if *hl { 0.0 } else { *l }).collect();
    let first = dp(&data, edges, hole, w, h, floor);
    if !hole.iter().any(|v| *v) {
        return first;
    }
    // Harmonic interpolation of the "above" indicator into the holes.
    let ind: Vec<f32> = (0..w * h).map(|i| if i / w < first[i % w] { 1.0 } else { 0.0 }).collect();
    let harm = membrane_fill(w, h, 1, &ind, hole);
    for (i, d) in data.iter_mut().enumerate() {
        if hole[i] {
            *d = HOLE_PRIOR * (2.0 * harm[i] - 1.0);
        }
    }
    dp(&data, edges, hole, w, h, floor)
}

fn dp(data: &[f32], edges: &[f32], hole: &[bool], w: usize, h: usize, floor: &[usize]) -> Vec<usize> {
    let n = h + 1;
    // cost[x][s] for s = 0..=h.
    let mut prev = vec![0.0f32; n];
    let mut back: Vec<Vec<u32>> = Vec::with_capacity(w);
    let column = |x: usize| -> Vec<f32> {
        // E(s) = Σ_{y<s} −d + Σ_{y≥s} d − EDGE · edge(s).
        let total: f32 = (0..h).map(|y| data[y * w + x]).sum();
        let mut c = vec![0.0f32; n];
        let mut prefix = 0.0f32;
        for s in 0..n {
            let e = if s > 0 && s < h && !hole[s * w + x] && !hole[(s - 1) * w + x] { edges[s * w + x] } else { 0.0 };
            c[s] = total - 2.0 * prefix - EDGE * e;
            if s < h {
                prefix += data[s * w + x];
            }
            if s < floor[x] {
                c[s] = f32::INFINITY;
            }
        }
        c
    };
    for x in 0..w {
        let c = column(x);
        if x == 0 {
            prev = c;
            back.push((0..n as u32).collect());
            continue;
        }
        // Distance transform with L1 cost: best predecessor for every s.
        let mut best = prev.clone();
        let mut arg: Vec<u32> = (0..n as u32).collect();
        for s in 1..n {
            if best[s - 1] + SMOOTH < best[s] {
                best[s] = best[s - 1] + SMOOTH;
                arg[s] = arg[s - 1];
            }
        }
        for s in (0..n - 1).rev() {
            if best[s + 1] + SMOOTH < best[s] {
                best[s] = best[s + 1] + SMOOTH;
                arg[s] = arg[s + 1];
            }
        }
        prev = (0..n).map(|s| c[s] + best[s]).collect();
        back.push(arg);
    }
    let mut s = (0..n).min_by(|a, b| prev[*a].total_cmp(&prev[*b])).unwrap_or(0);
    let mut line = vec![0usize; w];
    for x in (0..w).rev() {
        line[x] = s;
        s = back[x][s] as usize;
    }
    line
}

/// `true` where any pixel of the `step × step` block is set.
fn downsample_any(m: &[bool], w: usize, h: usize, step: usize, lw: usize, lh: usize) -> Vec<bool> {
    let mut out = vec![false; lw * lh];
    for y in 0..h {
        for x in 0..w {
            if m[y * w + x] {
                out[(y / step).min(lh - 1) * lw + (x / step).min(lw - 1)] = true;
            }
        }
    }
    out
}

/// The working-resolution line at full resolution (linear between column centres).
fn upsample_line(line: &[usize], step: usize, w: usize) -> Vec<f32> {
    let lw = line.len();
    (0..w)
        .map(|x| {
            let fx = (x as f32 + 0.5) / step as f32 - 0.5;
            let i0 = fx.floor().clamp(0.0, (lw - 1) as f32) as usize;
            let i1 = (i0 + 1).min(lw - 1);
            let t = (fx - i0 as f32).clamp(0.0, 1.0);
            (line[i0] as f32 * (1.0 - t) + line[i1] as f32 * t) * step as f32
        })
        .collect()
}

/// Whether the background band is "built": long runs of strong horizontal or vertical
/// gradients (walls, windows, roofs) make up a large share of its edges.
fn straight_edges(img: &RgbImage, top: &[usize], bottom: Option<&[usize]>, hole: &[bool]) -> bool {
    let (w, h) = (img.w, img.h);
    let inside = |x: usize, y: usize| y >= top[x] && bottom.is_none_or(|b| y < b[x]) && !hole[y * w + x];
    let l: Vec<f32> = img.px.iter().map(|p| luma(*p)).collect();
    let (mut strong, mut straight) = (0usize, 0usize);
    for y in 1..h - 1 {
        for x in 1..w - 1 {
            if !inside(x, y) {
                continue;
            }
            let gx = l[y * w + x + 1] - l[y * w + x - 1];
            let gy = l[(y + 1) * w + x] - l[(y - 1) * w + x];
            let m = libm::hypotf(gx, gy);
            if m < 0.08 {
                continue;
            }
            strong += 1;
            // Axis-aligned within ~15°.
            if gx.abs() < 0.27 * gy.abs() || gy.abs() < 0.27 * gx.abs() {
                straight += 1;
            }
        }
    }
    strong > 200 && straight as f32 / strong as f32 > 0.55
}
