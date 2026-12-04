//! Small bright marks (embers, sparkles) lifted to their own layer.
//!
//! A mark is a bright component of the white top-hat `I − open(I)` (grey opening with a 9 px
//! square), small, vivid (or a very bright sparkle on a darker ground), not a long stroke, not
//! rectangular (lit window panes are), and not on a subject. Its alpha
//! projects each pixel onto the line from the opened background `B` to the mark's core colour
//! `F`: `α = ((I − B)·(F − B)) / ‖F − B‖²`, so the layer holds the mark's own colour and the
//! glow fades out instead of carrying the background with it.

use kition_photo_geom::Rect;

use super::{Overlay, RgbImage, grow, luma};
use crate::matting::max_square;
use crate::poisson::membrane_fill;
use crate::segment::components;

/// Opening radius: marks narrower than `2r + 1` pixels stand out.
const OPEN_R: usize = 4;
/// Top-hat threshold (luma) and minimum brightness of a mark's pixels.
const TOPHAT: f32 = 0.11;
const BRIGHT: f32 = 0.3;
/// Fewer marks than this are not an overlay.
const MIN_MARKS: usize = 8;

/// The overlay found.
pub struct Found {
    pub layer: Overlay,
}

/// Finds the marks; `cover` is the subjects' coverage (marks on a subject stay with it).
pub fn detect(img: &RgbImage, cover: &[f32]) -> Option<Found> {
    let (w, h) = (img.w, img.h);
    let chan = |c: usize| -> Vec<f32> { img.px.iter().map(|p| p[c]).collect() };
    let open = |v: Vec<f32>| max_square(&max_square(&v, w, h, OPEN_R, false), w, h, OPEN_R, true);
    let opened: Vec<Vec<f32>> = (0..3).map(|c| open(chan(c))).collect();
    let bgc = |i: usize| [opened[0][i], opened[1][i], opened[2][i]];
    let tophat: Vec<f32> = (0..w * h).map(|i| luma(img.px[i]) - luma(bgc(i))).collect();
    let cand: Vec<bool> = (0..w * h).map(|i| tophat[i] > TOPHAT && luma(img.px[i]) > BRIGHT && cover[i] < 0.05).collect();
    let (labels, sizes) = components(&cand, w, h);
    let max_area = ((w * h) as f32 * 0.00015).max(48.0) as usize;
    let n = sizes.len();
    let mut boxes = vec![Rect::EMPTY; n];
    let mut peak = vec![(f32::MIN, 0usize); n];
    for (i, l) in labels.iter().enumerate().filter(|(_, l)| **l != 0) {
        let (x, y) = ((i % w) as i32, (i / w) as i32);
        let l = *l as usize;
        boxes[l] = boxes[l].union(&Rect::new(x, y, x + 1, y + 1));
        if tophat[i] > peak[l].0 {
            peak[l] = (tophat[i], i);
        }
    }
    let mut keep = vec![false; n];
    let mut warm = 0usize;
    let mut marks = 0usize;
    for l in 1..n {
        let (s, b) = (sizes[l], boxes[l]);
        if s < 3 || s > max_area {
            continue;
        }
        // Rectangular blocks (window panes, signs) are part of the scene.
        let fill = s as f32 / (b.width() * b.height()) as f32;
        if (b.width() >= 6 && b.height() >= 6 && fill > 0.72) || (b.width().min(b.height()) >= 3 && s >= 12 && fill > 0.85) {
            continue;
        }
        // A mark next to a subject's edge belongs to the subject.
        let near = b.inflate(3).intersect(&Rect::new(0, 0, w as i32, h as i32));
        if (near.y0..near.y1).any(|y| (near.x0..near.x1).any(|x| cover[y as usize * w + x as usize] > 0.2)) {
            continue;
        }
        // Embers and sparks are vivid, or (white sparkles) very bright on a darker ground; long
        // thin strokes are drawing, not marks.
        let f = img.px[peak[l].1];
        let under = bgc(peak[l].1);
        let (mx, mn) = (f[0].max(f[1]).max(f[2]), f[0].min(f[1]).min(f[2]));
        let sat = if mx > 1e-4 { (mx - mn) / mx } else { 0.0 };
        let vivid = sat >= 0.7 && luma(f) >= 0.45 && peak[l].0 >= 0.18;
        let sparkle = luma(f) >= 0.85 && peak[l].0 >= 0.35 && luma(under) < 0.45;
        // Marks are compact blobs; a thin run (a drawn stroke, a lit edge, a window bar) covers
        // far less than its length squared.
        let long = b.width().max(b.height()) as f32;
        if !(vivid || sparkle) || (long > 6.0 && (s as f32) < 0.3 * long * long) {
            continue;
        }
        keep[l] = true;
        marks += 1;
        if f[0] - f[2] > 0.25 && f[0] >= f[1] {
            warm += 1;
        }
    }
    if marks < MIN_MARKS {
        return None;
    }
    // Alpha over each kept mark grown by two pixels (its glow).
    let core: Vec<bool> = labels.iter().map(|l| *l != 0 && keep[*l as usize]).collect();
    let near = grow(&core, w, h, 2);
    // Each grown pixel takes the core colour of the nearest kept mark (its own label, or a
    // neighbour's within the growth).
    let mut owner = vec![0u32; w * h];
    for (i, l) in labels.iter().enumerate() {
        if core[i] {
            owner[i] = *l;
        }
    }
    for _ in 0..2 {
        let prev = owner.clone();
        for y in 0..h {
            for x in 0..w {
                let i = y * w + x;
                if prev[i] != 0 || !near[i] {
                    continue;
                }
                'n: for dy in -1i32..=1 {
                    for dx in -1i32..=1 {
                        let (nx, ny) = (x as i32 + dx, y as i32 + dy);
                        if nx >= 0 && ny >= 0 && (nx as usize) < w && (ny as usize) < h && prev[ny as usize * w + nx as usize] != 0 {
                            owner[i] = prev[ny as usize * w + nx as usize];
                            break 'n;
                        }
                    }
                }
            }
        }
    }
    let mut bbox = Rect::EMPTY;
    for (i, o) in owner.iter().enumerate() {
        if *o != 0 {
            let (x, y) = ((i % w) as i32, (i / w) as i32);
            bbox = bbox.union(&Rect::new(x, y, x + 1, y + 1));
        }
    }
    let (bw, bh) = (bbox.width() as usize, bbox.height() as usize);
    let mut rgba = vec![[0.0f32; 4]; bw * bh];
    for y in 0..bh {
        for x in 0..bw {
            let g = (bbox.y0 as usize + y) * w + bbox.x0 as usize + x;
            let j = y * bw + x;
            let o = owner[g] as usize;
            if o == 0 {
                continue;
            }
            let f = img.px[peak[o].1];
            let b = bgc(g);
            let p = img.px[g];
            let d = [f[0] - b[0], f[1] - b[1], f[2] - b[2]];
            let len2 = d[0] * d[0] + d[1] * d[1] + d[2] * d[2];
            if len2 < 1e-4 {
                continue;
            }
            let a = (((p[0] - b[0]) * d[0] + (p[1] - b[1]) * d[1] + (p[2] - b[2]) * d[2]) / len2).clamp(0.0, 1.0);
            if a >= 0.04 {
                rgba[j] = [f[0], f[1], f[2], a];
            }
        }
    }
    let name = if warm * 2 >= marks { "Embers" } else { "Sparkles" };
    Some(Found { layer: Overlay { name: name.into(), bbox, rgba, marks } })
}

/// Takes the marks out of the plate: `B = (I − α F) / (1 − α)` where the mark is translucent,
/// harmonic interpolation where it is nearly solid. Marks the pixels as filled.
pub fn remove(plate: &mut [[f32; 3]], w: usize, _h: usize, o: &Found, filled: &mut [bool]) {
    let b = o.layer.bbox;
    let bw = b.width() as usize;
    let mut solid = vec![false; o.layer.rgba.len()];
    for (j, p) in o.layer.rgba.iter().enumerate() {
        let a = p[3];
        if a <= 0.0 {
            continue;
        }
        let g = (b.y0 as usize + j / bw) * w + b.x0 as usize + j % bw;
        let i = plate[g];
        filled[g] = true;
        if a <= 0.7 {
            plate[g] = [0, 1, 2].map(|c| ((i[c] - a * p[c]) / (1.0 - a)).clamp(0.0, 1.0));
        } else {
            solid[j] = true;
        }
    }
    // Nearly solid mark pixels: harmonic interpolation from around them.
    if solid.iter().any(|v| *v) {
        let bh = b.height() as usize;
        let mut buf = Vec::with_capacity(bw * bh * 3);
        for y in 0..bh {
            let o = (b.y0 as usize + y) * w + b.x0 as usize;
            for p in &plate[o..o + bw] {
                buf.extend_from_slice(p);
            }
        }
        let out = membrane_fill(bw, bh, 3, &buf, &solid);
        for (j, s) in solid.iter().enumerate() {
            if *s {
                let g = (b.y0 as usize + j / bw) * w + b.x0 as usize + j % bw;
                plate[g] = [out[j * 3], out[j * 3 + 1], out[j * 3 + 2]];
            }
        }
    }
}
