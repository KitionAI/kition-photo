//! Completing the plate behind removed subjects, one stratum at a time.
//!
//! Each connected part of a hole that lies in one stratum is completed over a window around it,
//! sampling only that stratum's own pixels. Background and foreground are first filled by copying
//! through the scene's dominant patch offsets ([`super::offsets`]), which keeps window rows, wall
//! edges and roof lines intact; the sky, and anything the offsets could not reach, is completed
//! with [`crate::smart_fill::fill_with`] (multi-scale PatchMatch with colour adaptation). The strata lines already
//! continue across the hole, so a roof edge or the foot of a wall carries on where the sky or the
//! ground resumes, and wall texture is never copied into the sky.

use kition_photo_raster::{Cancelled, Interrupt};

use super::{grow, shrink};
use crate::segment::components;
use crate::smart_fill::{FillOptions, fill_with};

/// Smallest window margin around a hole part (pixels), and the share of the part's size added.
const MARGIN: usize = 48;
const MARGIN_FRAC: f32 = 0.6;

/// Completes `hole` in `plate` (`w × h`), each part from its own stratum in `label`.
pub fn complete(plate: &mut [[f32; 3]], w: usize, h: usize, hole: &[bool], label: &[u8], ctl: &Interrupt) -> Result<(), Cancelled> {
    let mut parts: Vec<(u8, Vec<bool>)> = Vec::new();
    for band in 0..3u8 {
        let m: Vec<bool> = hole.iter().zip(label).map(|(hl, l)| *hl && *l == band).collect();
        if m.iter().any(|v| *v) {
            parts.push((band, m));
        }
    }
    let total: usize = hole.iter().filter(|v| **v).count().max(1);
    let mut done = 0usize;
    for (band, m) in parts {
        // Sources: this stratum's visible pixels, away from its edge (mixed colours there).
        let own: Vec<bool> = label.iter().zip(hole).map(|(l, hl)| *l == band && !*hl).collect();
        let source = shrink(&own, w, h, 2);
        let (labels, sizes) = components(&m, w, h);
        let mut boxes = vec![(usize::MAX, usize::MAX, 0usize, 0usize); sizes.len()];
        for (i, l) in labels.iter().enumerate().filter(|(_, l)| **l != 0) {
            let (x, y) = (i % w, i / w);
            let b = &mut boxes[*l as usize];
            *b = (b.0.min(x), b.1.min(y), b.2.max(x + 1), b.3.max(y + 1));
        }
        for (l, &(x0, y0, x1, y1)) in boxes.iter().enumerate().skip(1) {
            ctl.check()?;
            let size = (x1 - x0).max(y1 - y0);
            let mg = MARGIN.max((size as f32 * MARGIN_FRAC) as usize);
            let (wx0, wy0, wx1, wy1) = (x0.saturating_sub(mg), y0.saturating_sub(mg), (x1 + mg).min(w), (y1 + mg).min(h));
            let (ww, wh) = (wx1 - wx0, wy1 - wy0);
            let mut img = Vec::with_capacity(ww * wh);
            let mut part = Vec::with_capacity(ww * wh);
            let mut src = Vec::with_capacity(ww * wh);
            for y in wy0..wy1 {
                for x in wx0..wx1 {
                    let i = y * w + x;
                    img.push(plate[i]);
                    part.push(labels[i] as usize == l);
                    src.push(source[i]);
                }
            }
            // Too little of the stratum around: allow any visible pixel.
            let usable = src.iter().filter(|v| **v).count();
            if usable < part.iter().filter(|v| **v).count() / 2 + 64 {
                for (k, s) in src.iter_mut().enumerate() {
                    let (x, y) = (wx0 + k % ww, wy0 + k / ww);
                    *s = !hole[y * w + x];
                }
            }
            // Dominant offsets first (crisp, keeps straight structure); PatchMatch completion
            // for whatever they could not reach.
            // The sky is stochastic texture (clouds, smoke, gradients): PatchMatch's blending
            // suits it better than copied blocks.
            let tried = if band == 0 { None } else { super::offsets::fill(&mut img, ww, wh, &part, &src) };
            let rest = tried.unwrap_or_else(|| part.clone());
            if rest.iter().any(|v| *v) {
                let flat: Vec<f32> = img.iter().flatten().copied().collect();
                let base = done as f32 / total as f32;
                let share = sizes[l] as f32 / total as f32;
                let cancel = || ctl.cancelled();
                let progress = |f: f32| ctl.progress(base + share * f);
                let sub = Interrupt::new(&cancel, &progress);
                // Pixels already filled count as sources too.
                let src2: Vec<bool> = src.iter().zip(&part).zip(&rest).map(|((s, p), r)| *s || (*p && !*r)).collect();
                let out = fill_with(ww, wh, 3, &flat, &rest, &src2, &FillOptions { seed: 7 + l as u64, ..FillOptions::default() }, &sub)?;
                for (k, r) in rest.iter().enumerate() {
                    if *r {
                        img[k] = [out[k * 3], out[k * 3 + 1], out[k * 3 + 2]];
                    }
                }
            }
            for y in 0..wh {
                for x in 0..ww {
                    if part[y * ww + x] {
                        plate[(wy0 + y) * w + wx0 + x] = img[y * ww + x];
                    }
                }
            }
            done += sizes[l];
        }
    }
    let _ = grow;
    Ok(())
}
