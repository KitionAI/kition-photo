//! Structure-preserving completion by dominant patch offsets.
//!
//! Implemented from K. He and J. Sun, *Statistics of Patch Offsets for Image Completion*, ECCV
//! 2012: similar patches in man-made scenes repeat at a few dominant offsets (the window pitch,
//! the storey height, the run of a roof). A nearest-neighbour field over the known part
//! (PatchMatch with a minimum offset length) gives a histogram of offsets; its highest peaks are
//! the candidate labels. Every hole pixel then takes the colour `I(x + o)` of one candidate
//! offset `o`, chosen by α-expansion graph cuts (Boykov, Veksler & Zabih, PAMI 2001) so that
//! neighbouring pixels agree on both sides of each label seam and with the known pixels around
//! the hole. Whole stretches of wall, window rows and roof edges are copied intact instead of
//! being averaged. Labels are chosen on a reduced copy, applied at full resolution, and the
//! remaining mismatch along the hole's edge is spread over the fill by harmonic interpolation.

use crate::poisson::membrane_fill;
use crate::segment::Rng;
use crate::segment::maxflow::Graph;

/// Longest side of the reduced copy the labels are chosen on.
const WORK_SIDE: usize = 300;
/// Patch radius (reduced copy) for the offset statistics.
const PR: i32 = 3;
/// Number of candidate offsets.
const LABELS: usize = 48;
/// α-expansion sweeps.
const SWEEPS: usize = 2;

/// Fills `hole` of the `w × h` image copying only from `source` pixels. Answers the hole pixels
/// it could not reach (left as they were), or `None` (nothing changed) when too few offsets were
/// found or too much of the hole stayed unlabelled; the caller fills the rest another way.
pub fn fill(img: &mut [[f32; 3]], w: usize, h: usize, hole: &[bool], source: &[bool]) -> Option<Vec<bool>> {
    let holes = hole.iter().filter(|v| **v).count();
    if holes == 0 {
        return Some(vec![false; w * h]);
    }
    let s = w.max(h).div_ceil(WORK_SIDE).max(1);
    let (lw, lh) = (w.div_ceil(s), h.div_ceil(s));
    // Reduced copy: block means of known pixels; a block is a hole if any pixel is; usable as a
    // source only if every pixel is.
    let mut low = vec![[0.0f32; 3]; lw * lh];
    let mut lhole = vec![false; lw * lh];
    let mut lsrc = vec![true; lw * lh];
    let mut cnt = vec![0.0f32; lw * lh];
    for y in 0..h {
        for x in 0..w {
            let (i, j) = (y * w + x, (y / s) * lw + x / s);
            lhole[j] |= hole[i];
            lsrc[j] &= source[i] && !hole[i];
            if !hole[i] {
                for c in 0..3 {
                    low[j][c] += img[i][c];
                }
                cnt[j] += 1.0;
            }
        }
    }
    for (p, n) in low.iter_mut().zip(&cnt) {
        if *n > 0.0 {
            *p = p.map(|v| v / n);
        }
    }
    let offsets = dominant_offsets(&low, &lsrc, lw, lh);
    if offsets.len() < 4 {
        return None;
    }
    let labels = label(&low, &lhole, &lsrc, lw, lh, &offsets)?;
    // Full resolution: copy through the chosen offsets.
    let ok = |x: i32, y: i32| {
        x >= 0 && y >= 0 && (x as usize) < w && (y as usize) < h && source[y as usize * w + x as usize] && !hole[y as usize * w + x as usize]
    };
    let mut out = img.to_vec();
    let mut off: Vec<Option<(i32, i32)>> = vec![None; w * h];
    let mut missing = 0usize;
    for y in 0..h {
        for x in 0..w {
            let i = y * w + x;
            if !hole[i] {
                continue;
            }
            let (bx, by) = ((x / s) as i32, (y / s) as i32);
            // The pixel's own block label first, then its neighbours' (a label valid on the
            // reduced copy can miss at full resolution near the source's edge).
            'n: for r in 0..=2i32 {
                for dy in -r..=r {
                    for dx in -r..=r {
                        if dx.abs().max(dy.abs()) != r {
                            continue;
                        }
                        let (nx, ny) = (bx + dx, by + dy);
                        if nx < 0 || ny < 0 || nx as usize >= lw || ny as usize >= lh {
                            continue;
                        }
                        let Some(l) = labels[ny as usize * lw + nx as usize] else { continue };
                        let o = (offsets[l].0 * s as i32, offsets[l].1 * s as i32);
                        let (sx, sy) = (x as i32 + o.0, y as i32 + o.1);
                        if ok(sx, sy) {
                            out[i] = img[sy as usize * w + sx as usize];
                            off[i] = Some(o);
                            break 'n;
                        }
                    }
                }
            }
            missing += off[i].is_none() as usize;
        }
    }
    if missing * 20 > holes {
        return None;
    }
    // Seam correction: at each known pixel next to the fill, the difference between it and what
    // the neighbouring copy's offset predicts there, spread harmonically over the hole.
    let mut diff = vec![0.0f32; w * h * 3];
    for y in 0..h {
        for x in 0..w {
            let i = y * w + x;
            if hole[i] {
                continue;
            }
            let (mut acc, mut n) = ([0.0f32; 3], 0.0f32);
            for (dx, dy) in [(1i32, 0i32), (-1, 0), (0, 1), (0, -1)] {
                let (nx, ny) = (x as i32 + dx, y as i32 + dy);
                if nx < 0 || ny < 0 || nx as usize >= w || ny as usize >= h {
                    continue;
                }
                let Some(o) = off[ny as usize * w + nx as usize] else { continue };
                let (px, py) = (x as i32 + o.0, y as i32 + o.1);
                if px >= 0 && py >= 0 && (px as usize) < w && (py as usize) < h {
                    let q = img[py as usize * w + px as usize];
                    for c in 0..3 {
                        acc[c] += img[i][c] - q[c];
                    }
                    n += 1.0;
                }
            }
            if n > 0.0 {
                for c in 0..3 {
                    diff[i * 3 + c] = acc[c] / n;
                }
            }
        }
    }
    let spread = membrane_fill(w, h, 3, &diff, hole);
    let mut left = vec![false; w * h];
    for i in 0..w * h {
        if !hole[i] {
            continue;
        }
        if off[i].is_some() {
            img[i] = [0, 1, 2].map(|c| (out[i][c] + spread[i * 3 + c]).clamp(0.0, 1.0));
        } else {
            left[i] = true;
        }
    }
    Some(left)
}

/// Patch distance (SSD over the patch) between centres `a` and `b`, all pixels usable.
fn ssd(img: &[[f32; 3]], w: usize, a: (i32, i32), b: (i32, i32), best: f32) -> f32 {
    let mut d = 0.0f32;
    for dy in -PR..=PR {
        let (ra, rb) = ((a.1 + dy) as usize * w, (b.1 + dy) as usize * w);
        for dx in -PR..=PR {
            let (p, q) = (img[ra + (a.0 + dx) as usize], img[rb + (b.0 + dx) as usize]);
            d += (p[0] - q[0]).powi(2) + (p[1] - q[1]).powi(2) + (p[2] - q[2]).powi(2);
        }
        if d >= best {
            return d;
        }
    }
    d
}

/// The `LABELS` most frequent offsets of a PatchMatch nearest-neighbour field over the usable
/// patches (offsets shorter than 1/16 of the larger side are ignored: a patch is always like its
/// neighbour), after a small Gaussian smoothing of the histogram and non-maximum suppression.
fn dominant_offsets(img: &[[f32; 3]], src: &[bool], w: usize, h: usize) -> Vec<(i32, i32)> {
    // Usable centres: the whole patch is a source.
    let f: Vec<f32> = src.iter().map(|v| if *v { 1.0 } else { 0.0 }).collect();
    let full: Vec<bool> = crate::matting::max_square(&f, w, h, PR as usize, false).into_iter().map(|v| v > 0.5).collect();
    let mut centres = Vec::new();
    for y in PR..h as i32 - PR {
        for x in PR..w as i32 - PR {
            if full[y as usize * w + x as usize] {
                centres.push((x, y));
            }
        }
    }
    if centres.len() < 64 {
        return Vec::new();
    }
    let tau = (w.max(h) as i32 / 16).max(4);
    let far = |o: (i32, i32)| o.0.abs().max(o.1.abs()) >= tau;
    let usable = |p: (i32, i32)| p.0 >= PR && p.1 >= PR && p.0 < w as i32 - PR && p.1 < h as i32 - PR && full[p.1 as usize * w + p.0 as usize];
    let mut rng = Rng::new(17);
    let n = centres.len();
    let mut nnf: Vec<(i32, i32)> = vec![(0, 0); w * h];
    let mut cost = vec![f32::INFINITY; w * h];
    for &c in &centres {
        for _ in 0..8 {
            let t = centres[(rng.next_u64() % n as u64) as usize];
            let o = (t.0 - c.0, t.1 - c.1);
            if far(o) {
                let d = ssd(img, w, c, t, cost[c.1 as usize * w + c.0 as usize]);
                let i = c.1 as usize * w + c.0 as usize;
                if d < cost[i] {
                    cost[i] = d;
                    nnf[i] = o;
                }
                break;
            }
        }
    }
    for it in 0..4 {
        let order: Box<dyn Iterator<Item = &(i32, i32)>> = if it % 2 == 0 { Box::new(centres.iter()) } else { Box::new(centres.iter().rev()) };
        let step = if it % 2 == 0 { -1 } else { 1 };
        for &c in order {
            let i = c.1 as usize * w + c.0 as usize;
            let try_o = |o: (i32, i32), cost: &mut [f32], nnf: &mut [(i32, i32)]| {
                let t = (c.0 + o.0, c.1 + o.1);
                if far(o) && usable(t) {
                    let d = ssd(img, w, c, t, cost[i]);
                    if d < cost[i] {
                        cost[i] = d;
                        nnf[i] = o;
                    }
                }
            };
            // Propagation from the already-visited neighbours.
            for (dx, dy) in [(step, 0), (0, step)] {
                let (nx, ny) = (c.0 + dx, c.1 + dy);
                if usable((nx, ny)) {
                    let o = nnf[ny as usize * w + nx as usize];
                    try_o(o, &mut cost, &mut nnf);
                }
            }
            // Random search around the current best.
            let mut r = w.max(h) as i32;
            while r >= 1 {
                let o = nnf[i];
                let cand = (o.0 + (rng.next_u64() % (2 * r as u64 + 1)) as i32 - r, o.1 + (rng.next_u64() % (2 * r as u64 + 1)) as i32 - r);
                try_o(cand, &mut cost, &mut nnf);
                r /= 2;
            }
        }
    }
    // Histogram.
    let (hw, hh) = (2 * w + 1, 2 * h + 1);
    let mut hist = vec![0.0f32; hw * hh];
    for &c in &centres {
        let o = nnf[c.1 as usize * w + c.0 as usize];
        if far(o) {
            hist[(o.1 + h as i32) as usize * hw + (o.0 + w as i32) as usize] += 1.0;
        }
    }
    let hist = crate::matting::gaussian_blur(&hist, hw, hh, 1.4);
    let mut peaks: Vec<(f32, i32, i32)> = Vec::new();
    let nms = 4i32;
    for y in 0..hh as i32 {
        for x in 0..hw as i32 {
            let v = hist[y as usize * hw + x as usize];
            if v <= 0.05 {
                continue;
            }
            let mut is_max = true;
            'm: for dy in -nms..=nms {
                for dx in -nms..=nms {
                    let (nx, ny) = (x + dx, y + dy);
                    if (dx, dy) != (0, 0) && nx >= 0 && ny >= 0 && (nx as usize) < hw && (ny as usize) < hh {
                        let u = hist[ny as usize * hw + nx as usize];
                        if u > v || (u == v && (dy, dx) < (0, 0)) {
                            is_max = false;
                            break 'm;
                        }
                    }
                }
            }
            if is_max {
                peaks.push((v, x - w as i32, y - h as i32));
            }
        }
    }
    peaks.sort_by(|a, b| b.0.total_cmp(&a.0).then((a.1, a.2).cmp(&(b.1, b.2))));
    peaks.into_iter().take(LABELS).map(|(_, x, y)| (x, y)).collect()
}

/// α-expansion labelling of the hole pixels (see the module docs). `None` when no hole pixel
/// has a valid label.
fn label(img: &[[f32; 3]], hole: &[bool], src: &[bool], w: usize, h: usize, offsets: &[(i32, i32)]) -> Option<Vec<Option<usize>>> {
    const BIG: f32 = 1e3;
    let valid = |i: usize, l: usize| -> bool {
        let (x, y) = ((i % w) as i32 + offsets[l].0, (i / w) as i32 + offsets[l].1);
        x >= 0 && y >= 0 && (x as usize) < w && (y as usize) < h && src[y as usize * w + x as usize]
    };
    let colour = |i: usize, l: Option<usize>| -> Option<[f32; 3]> {
        match l {
            None => Some(img[i]),
            Some(l) => {
                let (x, y) = ((i % w) as i32 + offsets[l].0, (i / w) as i32 + offsets[l].1);
                (x >= 0 && y >= 0 && (x as usize) < w && (y as usize) < h).then(|| img[y as usize * w + x as usize])
            }
        }
    };
    let d2 = |a: [f32; 3], b: [f32; 3]| (a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2);
    // Smoothness between neighbours p, q with labels a, b (None = the known pixel itself); a label
    // pointing outside the picture costs the maximum.
    let v = |p: usize, a: Option<usize>, q: usize, b: Option<usize>| -> f32 {
        if a == b {
            return 0.0;
        }
        match (colour(p, a), colour(p, b), colour(q, a), colour(q, b)) {
            (Some(pa), Some(pb), Some(qa), Some(qb)) => d2(pa, pb) + d2(qa, qb),
            _ => BIG,
        }
    };
    let nodes: Vec<usize> = (0..w * h).filter(|i| hole[*i]).collect();
    let mut idx = vec![usize::MAX; w * h];
    for (k, i) in nodes.iter().enumerate() {
        idx[*i] = k;
    }
    // Start: the first valid label (most frequent offsets first).
    let mut lab: Vec<Option<usize>> = vec![None; w * h];
    for &i in &nodes {
        lab[i] = (0..offsets.len()).find(|l| valid(i, *l));
    }
    if nodes.iter().all(|i| lab[*i].is_none()) {
        return None;
    }
    // A known pixel's "label" is itself; an unlabelled hole pixel costs a lot to keep.
    let current = |i: usize, lab: &[Option<usize>]| -> Option<usize> { if hole[i] { lab[i] } else { None } };
    let pairs: Vec<(usize, usize)> = {
        let mut v = Vec::new();
        for &i in &nodes {
            let (x, y) = (i % w, i / w);
            if x + 1 < w {
                v.push((i, i + 1));
            }
            if y + 1 < h {
                v.push((i, i + w));
            }
            if x > 0 && !hole[i - 1] {
                v.push((i, i - 1));
            }
            if y > 0 && !hole[i - w] {
                v.push((i, i - w));
            }
        }
        v
    };
    for _ in 0..SWEEPS {
        for alpha in 0..offsets.len() {
            let mut g = Graph::with_capacity(nodes.len(), pairs.len());
            // x = 1 (source side): switch to alpha.
            for (k, &i) in nodes.iter().enumerate() {
                let keep = if lab[i].is_some() { 0.0 } else { BIG };
                let switch = if valid(i, alpha) { 0.0 } else { f32::INFINITY };
                if switch.is_infinite() {
                    g.add_tweights(k, keep, 1e9);
                } else {
                    // E(x=1) = cap_sink, E(x=0) = cap_source.
                    g.add_tweights(k, keep, switch);
                }
            }
            for &(p, q) in &pairs {
                let (lp, lq) = (current(p, &lab), current(q, &lab));
                let a = Some(alpha);
                if !hole[q] {
                    // q fixed (known pixel, label None): unary on p.
                    let e0 = v(p, lp, q, None).min(BIG);
                    let e1 = v(p, a, q, None).min(BIG);
                    g.add_tweights(idx[p], e0, e1);
                    continue;
                }
                let (kp, kq) = (idx[p], idx[q]);
                let ea = v(p, lp, q, lq).min(BIG);
                let eb = v(p, lp, q, a).min(BIG);
                let ec = v(p, a, q, lq).min(BIG);
                let ed = 0.0f32;
                // Truncate to keep the move submodular.
                let ea = ea.min(eb + ec);
                // E = A + (C − A) xp + (D − C) xq + (B + C − A − D)(1 − xp) xq.
                unary(&mut g, kp, ec - ea);
                unary(&mut g, kq, ed - ec);
                let lam = eb + ec - ea - ed;
                if lam > 0.0 {
                    g.add_edge(kq, kp, lam, 0.0);
                }
            }
            g.maxflow();
            for (k, &i) in nodes.iter().enumerate() {
                if g.in_source(k) && valid(i, alpha) {
                    lab[i] = Some(alpha);
                }
            }
        }
    }
    Some(lab)
}

/// Adds `c · x` (x = 1 on the source side) as terminal capacities.
fn unary(g: &mut Graph, k: usize, c: f32) {
    if c > 0.0 {
        g.add_tweights(k, 0.0, c);
    } else if c < 0.0 {
        g.add_tweights(k, -c, 0.0);
    }
}
