//! Subject mattes: GrabCut from a box (and points), line-art snapping, guided-filter edge and
//! colour decontamination.

use kition_photo_geom::Rect;

use super::{Hint, Matte, RgbImage, grow, luma};
use crate::matting::{RefineParams, max_square, refine_buffer};
use crate::segment::grabcut::{self, BG, FG, PR_FG};
use crate::segment::{ImageSampler, clean_mask, components, finish_region, scale_for, subject::select_subject};

/// Working-resolution budget of one subject's GrabCut.
const WORK_PX: usize = 160_000;
/// Line art: darker than its closing by this much (and darker than [`LINE_MAX`]).
const LINE_DEPTH: f32 = 0.06;
const LINE_MAX: f32 = 0.4;
/// How far (pixels) the matte may grow along line art.
const LINE_REACH: usize = 3;
/// Edge refinement: a narrow, edge-adaptive band and a sub-pixel feather (drawn edges are crisp).
const EDGE: RefineParams = RefineParams { radius: 2.0, smart_radius: true, smooth: 0.0, feather: 0.4, contrast: 15.0, shift_edge: 0.0 };

/// Boxes of the separate parts Select Subject finds (each at least 1.5% of the canvas), largest
/// first, at most four.
pub fn find(img: &RgbImage) -> Vec<Hint> {
    let canvas = Rect::new(0, 0, img.w as i32, img.h as i32);
    let Some(region) = select_subject(&ImageSampler { img, origin: (0, 0) }, canvas) else { return Vec::new() };
    let rw = region.bbox.width() as usize;
    let mask: Vec<bool> = region.mask.iter().map(|v| *v > 127).collect();
    let (labels, sizes) = components(&mask, rw, region.bbox.height() as usize);
    let mut boxes = vec![Rect::EMPTY; sizes.len()];
    for (i, l) in labels.iter().enumerate().filter(|(_, l)| **l != 0) {
        let (x, y) = (region.bbox.x0 + (i % rw) as i32, region.bbox.y0 + (i / rw) as i32);
        boxes[*l as usize] = boxes[*l as usize].union(&Rect::new(x, y, x + 1, y + 1));
    }
    let min = (img.w * img.h) as f32 * 0.015;
    let mut parts: Vec<(usize, Rect)> = sizes.iter().zip(boxes).skip(1).filter(|(s, _)| **s as f32 >= min).map(|(s, b)| (*s, b)).collect();
    parts.sort_by_key(|(s, _)| std::cmp::Reverse(*s));
    parts.truncate(4);
    parts
        .into_iter()
        .map(|(_, rect)| Hint { rect: rect.inflate((rect.width().max(rect.height()) as i32 / 40).max(2)).intersect(&canvas), ..Hint::default() })
        .collect()
}

/// The matte of the subject `hint` points at. `None` when the box is empty or nothing is cut.
pub fn matte(img: &RgbImage, hint: &Hint) -> Option<Matte> {
    let canvas = Rect::new(0, 0, img.w as i32, img.h as i32);
    let rect = hint.rect.intersect(&canvas);
    if rect.width() < 4 || rect.height() < 4 {
        return None;
    }
    let sampler = ImageSampler { img, origin: (0, 0) };
    let margin = ((rect.width().max(rect.height()) as f32 * 0.12).ceil() as i32).max(8);
    let window = rect.inflate(margin).intersect(&canvas);
    let step = scale_for(window, WORK_PX);
    let low = img_scaled(img, window, step);
    let (lw, lh) = (low.w, low.h);
    let centre = |x: usize, y: usize| (window.x0 + (x * step + step / 2) as i32, window.y0 + (y * step + step / 2) as i32);
    let mut trimap = vec![BG; lw * lh];
    let mut any_bg = false;
    for y in 0..lh {
        for x in 0..lw {
            let (cx, cy) = centre(x, y);
            if rect.contains(cx, cy) {
                trimap[y * lw + x] = PR_FG;
            } else {
                any_bg = true;
            }
        }
    }
    if !any_bg {
        let ring = (lw.min(lh) / 50).max(1);
        for y in 0..lh {
            for x in 0..lw {
                if x < ring || y < ring || x + ring >= lw || y + ring >= lh {
                    trimap[y * lw + x] = BG;
                }
            }
        }
    }
    // Points: discs of hard labels (a little under 2% of the box's diagonal).
    let radius = (libm::hypotf(rect.width() as f32, rect.height() as f32) * 0.018 / step as f32).max(1.0);
    let mut stamp = |pts: &[(i32, i32)], label: u8| {
        for &(px, py) in pts {
            let (lx, ly) = ((px - window.x0) as f32 / step as f32, (py - window.y0) as f32 / step as f32);
            for y in 0..lh {
                for x in 0..lw {
                    if libm::hypotf(x as f32 + 0.5 - lx, y as f32 + 0.5 - ly) <= radius {
                        trimap[y * lw + x] = label;
                    }
                }
            }
        }
    };
    stamp(&hint.exclude, BG);
    stamp(&hint.include, FG);
    let (fg, bg) = grabcut::grabcut(&low, &mut trimap, 10)?;
    let lowmask: Vec<bool> = trimap.iter().map(|t| *t == FG || *t == PR_FG).collect();
    // Keep the parts connected to the include points, or every sizeable part.
    let mut lowmask = clean_mask(&lowmask, lw, lh, 0.03, 0.004);
    if !hint.include.is_empty() {
        let seeds: Vec<bool> = trimap.iter().map(|t| *t == FG).collect();
        lowmask = crate::segment::keep_seeded(&lowmask, &seeds, lw, lh);
    }
    if !lowmask.iter().any(|v| *v) {
        return None;
    }
    let region = finish_region(&sampler, window, step, &lowmask, lw, lh, Some((&fg, &bg)))?;
    // Full-resolution work happens over the window.
    let (ww, wh) = (window.width() as usize, window.height() as usize);
    let mut m = vec![false; ww * wh];
    let rb = region.bbox;
    for y in rb.y0..rb.y1 {
        for x in rb.x0..rb.x1 {
            let v = region.mask[((y - rb.y0) * rb.width() as i32 + (x - rb.x0)) as usize];
            m[((y - window.y0) as usize) * ww + (x - window.x0) as usize] = v >= 128;
        }
    }
    // Exclude points stay out after the re-cut.
    let wimg = crop(img, window);
    snap_to_line_art(&wimg, &mut m);
    for &(px, py) in &hint.exclude {
        let r = (radius * step as f32) as i32;
        for y in (py - r).max(window.y0)..(py + r + 1).min(window.y1) {
            for x in (px - r).max(window.x0)..(px + r + 1).min(window.x1) {
                if libm::hypotf((x - px) as f32, (y - py) as f32) <= r as f32 {
                    m[((y - window.y0) as usize) * ww + (x - window.x0) as usize] = false;
                }
            }
        }
    }
    let m = clean_mask(&m, ww, wh, 0.03, 0.002);
    let soft: Vec<f32> = m.iter().map(|v| if *v { 1.0 } else { 0.0 }).collect();
    let alpha = refine_buffer(Some(&wimg), &soft, ww, wh, &EDGE);
    let matte = Matte { bbox: window, alpha };
    let content = matte.content(0.0);
    if content.is_empty() {
        return None;
    }
    Some(trim(&matte, content))
}

/// Box-downsampled copy of `window`.
fn img_scaled(img: &RgbImage, window: Rect, step: usize) -> RgbImage {
    crop(img, window).downsample(step)
}

pub(crate) fn crop(img: &RgbImage, r: Rect) -> RgbImage {
    let (w, h) = (r.width() as usize, r.height() as usize);
    let mut px = Vec::with_capacity(w * h);
    for y in r.y0..r.y1 {
        let row = y as usize * img.w;
        px.extend_from_slice(&img.px[row + r.x0 as usize..row + r.x1 as usize]);
    }
    RgbImage { w, h, px }
}

fn trim(m: &Matte, to: Rect) -> Matte {
    let bw = m.bbox.width() as usize;
    let mut alpha = Vec::with_capacity((to.width() * to.height()) as usize);
    for y in to.y0..to.y1 {
        let o = (y - m.bbox.y0) as usize * bw + (to.x0 - m.bbox.x0) as usize;
        alpha.extend_from_slice(&m.alpha[o..o + to.width() as usize]);
    }
    Matte { bbox: to, alpha }
}

/// Dark line art (black top-hat of the luma) next to the cut joins the subject: the drawn
/// outline belongs to the figure, so the edge follows its outside.
pub(crate) fn snap_to_line_art(img: &RgbImage, m: &mut [bool]) {
    let (w, h) = (img.w, img.h);
    let l: Vec<f32> = img.px.iter().map(|p| luma(*p)).collect();
    let closed = max_square(&max_square(&l, w, h, 2, true), w, h, 2, false);
    let line: Vec<bool> = l.iter().zip(&closed).map(|(v, c)| c - v > LINE_DEPTH && *v < LINE_MAX).collect();
    for _ in 0..LINE_REACH {
        let near = grow(m, w, h, 1);
        for i in 0..w * h {
            if !m[i] && near[i] && line[i] {
                m[i] = true;
            }
        }
    }
}

/// Where two subjects overlap, the nearer (later) one keeps its coverage.
pub fn exclusive(mattes: &mut [(String, Matte)]) {
    for j in 1..mattes.len() {
        let (lower, upper) = mattes.split_at_mut(j);
        let top = &upper[0].1;
        for (_, m) in lower.iter_mut() {
            let ov = m.bbox.intersect(&top.bbox);
            if ov.is_empty() {
                continue;
            }
            let bw = m.bbox.width() as i32;
            for y in ov.y0..ov.y1 {
                for x in ov.x0..ov.x1 {
                    let a = &mut m.alpha[((y - m.bbox.y0) * bw + (x - m.bbox.x0)) as usize];
                    *a = a.min(1.0 - top.at(x, y));
                }
            }
        }
    }
}

/// Subject colours over the matte's box: `F = (I − (1 − α) B) / α` at soft edges (B the filled
/// plate), the picture itself where the matte is solid, and the nearest edge colour where it is
/// almost transparent, so no background colour fringes the cutout.
pub fn decontaminate(img: &RgbImage, plate: &[[f32; 3]], w: usize, m: &Matte) -> Vec<[f32; 3]> {
    let b = m.bbox;
    let (bw, bh) = (b.width() as usize, b.height() as usize);
    let mut out = vec![[0.0f32; 3]; bw * bh];
    let mut known = vec![false; bw * bh];
    for y in 0..bh {
        for x in 0..bw {
            let i = y * bw + x;
            let g = (b.y0 as usize + y) * w + b.x0 as usize + x;
            let a = m.alpha[i];
            let p = img.px[g];
            if a >= 0.98 {
                out[i] = p;
                known[i] = true;
            } else if a >= 0.25 {
                let q = plate[g];
                out[i] = [0, 1, 2].map(|c| ((p[c] - (1.0 - a) * q[c]) / a).clamp(0.0, 1.0));
                known[i] = true;
            } else {
                out[i] = p;
            }
        }
    }
    // Push known colours outwards a few pixels (mean of known 8-neighbours).
    for _ in 0..4 {
        let prev = known.clone();
        let src = out.clone();
        for y in 0..bh {
            for x in 0..bw {
                let i = y * bw + x;
                if prev[i] || m.alpha[i] <= 0.0 {
                    continue;
                }
                let mut acc = [0.0f32; 3];
                let mut n = 0.0;
                for dy in -1i32..=1 {
                    for dx in -1i32..=1 {
                        let (nx, ny) = (x as i32 + dx, y as i32 + dy);
                        if nx >= 0 && ny >= 0 && (nx as usize) < bw && (ny as usize) < bh {
                            let j = ny as usize * bw + nx as usize;
                            if prev[j] {
                                for c in 0..3 {
                                    acc[c] += src[j][c];
                                }
                                n += 1.0;
                            }
                        }
                    }
                }
                if n > 0.0 {
                    out[i] = acc.map(|v| v / n);
                    known[i] = true;
                }
            }
        }
    }
    out
}
