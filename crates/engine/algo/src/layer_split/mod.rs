//! Split a flat picture into an editable layer stack (Image › Split into Layers).
//!
//! Everything here is classical (no learned model); each step is a known technique chosen for
//! illustrations and cel-shaded art as much as for photographs:
//!
//! * **Subjects** ([`subject`]): GrabCut (Rother, Kolmogorov & Blake, SIGGRAPH 2004) from a box
//!   and optional include/exclude points, or from the boxes of the separate parts that Select
//!   Subject finds. Dark line art next to the cut is pulled into the subject (a black top-hat
//!   finds the outline), so the edge follows the drawn contour. The matte is refined with the
//!   guided filter (He, Sun & Tang, ECCV 2010) and the edge colours are decontaminated against
//!   the filled background: `F = (I − (1 − α) B) / α`.
//! * **Overlay** ([`overlay`]): small bright marks (embers, sparkles) as the white top-hat of a
//!   grey opening; each mark's alpha comes from projecting the pixel onto the line between the
//!   local background and the mark's core colour (a colour-line matting model).
//! * **Strata** ([`strata`]): sky, background and foreground as two per-column boundaries found
//!   by dynamic programming over colour-model likelihoods (GMMs seeded from the top and bottom
//!   bands) with an edge bonus, re-cut at full resolution with a narrow-band graph cut. Under a
//!   removed subject the boundaries continue in straight lines between the visible ends.
//! * **Fill** ([`fill`], [`offsets`]): each stratum's part of a hole is completed only from that
//!   stratum's own pixels, by copying through the scene's dominant patch offsets (He & Sun,
//!   ECCV 2012; α-expansion graph cuts) so window rows, wall edges and roof lines continue, with
//!   the multi-scale PatchMatch completion of [`crate::inpaint`] for the remainder; sky texture
//!   is never copied into walls.
//! * **Quality** ([`quality`]): matte halo, uncertain matte area and fill seam scores, shared with
//!   `photo_check`.
//!
//! The split is heuristic. It works best on clean shapes against contrasting surroundings and
//! when the caller boxes each subject; dark hair against a dark sky, translucent smoke and
//! overhanging structures are the usual weak spots.

pub mod fill;
#[doc(hidden)]
pub mod fixture;
pub mod offsets;
pub mod overlay;
pub mod quality;
pub mod strata;
pub mod subject;

#[cfg(test)]
mod tests;

use kition_photo_geom::Rect;
use kition_photo_raster::{Cancelled, Interrupt};

pub use crate::segment::RgbImage;

/// A subject the caller points at: a box and optional points on (include) or off (exclude) it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Hint {
    pub name: Option<String>,
    pub rect: Rect,
    pub include: Vec<(i32, i32)>,
    pub exclude: Vec<(i32, i32)>,
}

/// What to split out.
#[derive(Clone, Debug, PartialEq)]
pub struct Options {
    /// Subjects named by the caller; empty = find them (Select Subject's separate parts).
    pub hints: Vec<Hint>,
    /// Find subjects when there are no hints.
    pub auto_subjects: bool,
    /// Lift small bright marks (embers, sparkles) to their own layer.
    pub overlays: bool,
    /// Separate sky / background / foreground.
    pub strata: bool,
    /// Complete the background behind removed subjects and marks.
    pub fill: bool,
}

impl Default for Options {
    fn default() -> Self {
        Self { hints: Vec::new(), auto_subjects: true, overlays: true, strata: true, fill: true }
    }
}

/// A soft matte over `bbox` (row-major, `0..=1`).
#[derive(Clone, Debug, PartialEq)]
pub struct Matte {
    pub bbox: Rect,
    pub alpha: Vec<f32>,
}

impl Matte {
    /// Alpha at document pixel (x, y) (0 outside the box).
    pub fn at(&self, x: i32, y: i32) -> f32 {
        if !self.bbox.contains(x, y) {
            return 0.0;
        }
        self.alpha[((y - self.bbox.y0) * self.bbox.width() as i32 + (x - self.bbox.x0)) as usize]
    }
    /// The tight box of pixels with alpha above `t`.
    pub fn content(&self, t: f32) -> Rect {
        let w = self.bbox.width() as i32;
        let mut r = Rect::EMPTY;
        for (i, a) in self.alpha.iter().enumerate() {
            if *a > t {
                let (x, y) = (self.bbox.x0 + i as i32 % w, self.bbox.y0 + i as i32 / w);
                r = r.union(&Rect::new(x, y, x + 1, y + 1));
            }
        }
        r
    }
}

/// One subject layer: its matte and the decontaminated colours over the matte's box.
#[derive(Clone, Debug, PartialEq)]
pub struct Subject {
    pub name: String,
    pub matte: Matte,
    pub colour: Vec<[f32; 3]>,
    pub quality: quality::MatteQuality,
}

/// The overlay layer: straight colour and alpha over `bbox`.
#[derive(Clone, Debug, PartialEq)]
pub struct Overlay {
    pub name: String,
    pub bbox: Rect,
    pub rgba: Vec<[f32; 4]>,
    pub marks: usize,
}

/// Which band of the picture a stratum is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Band {
    Sky,
    Background,
    Foreground,
}

impl Band {
    pub fn key(self) -> &'static str {
        match self {
            Band::Sky => "sky",
            Band::Background => "background",
            Band::Foreground => "foreground",
        }
    }
}

/// A stratum layer: its band, a default name and its soft coverage over the whole canvas.
#[derive(Clone, Debug, PartialEq)]
pub struct Stratum {
    pub band: Band,
    pub name: String,
    pub mask: Vec<f32>,
}

/// The split: the filled plate the strata show, the strata masks (bottom first), the subjects
/// (back to front) and the overlay.
#[derive(Clone, Debug, PartialEq)]
pub struct Split {
    pub w: usize,
    pub h: usize,
    pub plate: Vec<[f32; 3]>,
    /// Pixels the plate completed (behind subjects and marks).
    pub filled: Vec<bool>,
    pub strata: Vec<Stratum>,
    pub subjects: Vec<Subject>,
    pub overlay: Option<Overlay>,
    pub fill: quality::FillQuality,
    /// Mean absolute difference between the stack's composite and the input (0–1).
    pub composite_error: f32,
}

/// Rec. 601 luma.
#[inline]
pub(crate) fn luma(p: [f32; 3]) -> f32 {
    0.299 * p[0] + 0.587 * p[1] + 0.114 * p[2]
}

/// Splits `img` (the whole canvas, origin 0, 0). `progress` and cancellation come from `ctl`.
pub fn split(img: &RgbImage, opts: &Options, ctl: &Interrupt) -> Result<Split, Cancelled> {
    let (w, h) = (img.w, img.h);
    let canvas = Rect::new(0, 0, w as i32, h as i32);
    ctl.check()?;
    ctl.progress(0.02);
    // 1. Subjects.
    let hints = if opts.hints.is_empty() && opts.auto_subjects { subject::find(img) } else { opts.hints.clone() };
    let mut mattes: Vec<(String, Matte)> = Vec::new();
    for (i, hint) in hints.iter().enumerate() {
        ctl.check()?;
        if let Some(m) = subject::matte(img, hint) {
            let name = hint.name.clone().filter(|n| !n.trim().is_empty()).unwrap_or_else(|| format!("Subject {}", i + 1));
            mattes.push((name, m));
        }
        ctl.progress(0.05 + 0.25 * (i + 1) as f32 / hints.len().max(1) as f32);
    }
    // Back to front: the subject reaching lower in the picture is nearer.
    mattes.sort_by_key(|(_, m)| m.content(0.5).y1);
    subject::exclusive(&mut mattes);
    let mut cover = vec![0.0f32; w * h];
    for (_, m) in &mattes {
        let bw = m.bbox.width() as usize;
        for (i, a) in m.alpha.iter().enumerate() {
            let (x, y) = (m.bbox.x0 as usize + i % bw, m.bbox.y0 as usize + i / bw);
            let c = &mut cover[y * w + x];
            *c = c.max(*a);
        }
    }
    ctl.progress(0.32);
    // 2. Overlay marks (not on a subject).
    let found = if opts.overlays { overlay::detect(img, &cover) } else { None };
    ctl.check()?;
    ctl.progress(0.38);
    // 3. Holes: everything a subject touches, grown by two pixels (their edge colours are mixed).
    let mut hole: Vec<bool> = cover.iter().map(|c| *c > 0.02).collect();
    hole = grow(&hole, w, h, 2);
    // 4. Strata.
    let labels = if opts.strata { strata::split(img, &hole) } else { strata::Strata::single(w, h) };
    ctl.check()?;
    ctl.progress(0.5);
    // 5. Plate: marks removed, subjects' holes completed per stratum.
    let mut plate = img.px.clone();
    let mut filled = vec![false; w * h];
    if let Some(o) = &found {
        overlay::remove(&mut plate, w, h, o, &mut filled);
    }
    if opts.fill {
        let cancel = || ctl.cancelled();
        let progress = |f: f32| ctl.progress(0.5 + 0.4 * f);
        let sub = Interrupt::new(&cancel, &progress);
        fill::complete(&mut plate, w, h, &hole, &labels.label, &sub)?;
        for (f, hl) in filled.iter_mut().zip(&hole) {
            *f |= *hl;
        }
    }
    ctl.progress(0.92);
    // 6. Subjects' colours decontaminated against the plate.
    let subjects: Vec<Subject> = mattes
        .into_iter()
        .map(|(name, matte)| {
            let colour = subject::decontaminate(img, &plate, w, &matte);
            let quality = quality::matte(&matte, &colour, &plate, w);
            Subject { name, matte, colour, quality }
        })
        .collect();
    let strata = labels.layers(w, h);
    let fill = quality::fill(img, &plate, &filled, w, h);
    let mut split = Split { w, h, plate, filled, strata, subjects, overlay: found.map(|o| o.layer), fill, composite_error: 0.0 };
    split.composite_error = composite_error(img, &split);
    let _ = canvas;
    ctl.progress(1.0);
    Ok(split)
}

/// Mean absolute difference (all channels) between the stack's composite and `img`.
pub fn composite_error(img: &RgbImage, s: &Split) -> f32 {
    let mut out = s.plate.clone();
    let blend = |dst: &mut [f32; 3], src: [f32; 3], a: f32| {
        for c in 0..3 {
            dst[c] = src[c] * a + dst[c] * (1.0 - a);
        }
    };
    for sub in &s.subjects {
        let bw = sub.matte.bbox.width() as usize;
        for (i, a) in sub.matte.alpha.iter().enumerate() {
            if *a > 0.0 {
                let (x, y) = (sub.matte.bbox.x0 as usize + i % bw, sub.matte.bbox.y0 as usize + i / bw);
                blend(&mut out[y * s.w + x], sub.colour[i], *a);
            }
        }
    }
    if let Some(o) = &s.overlay {
        let bw = o.bbox.width() as usize;
        for (i, p) in o.rgba.iter().enumerate() {
            if p[3] > 0.0 {
                let (x, y) = (o.bbox.x0 as usize + i % bw, o.bbox.y0 as usize + i / bw);
                blend(&mut out[y * s.w + x], [p[0], p[1], p[2]], p[3]);
            }
        }
    }
    let sum: f64 = out.iter().zip(&img.px).map(|(a, b)| ((a[0] - b[0]).abs() + (a[1] - b[1]).abs() + (a[2] - b[2]).abs()) as f64).sum();
    (sum / (3.0 * out.len().max(1) as f64)) as f32
}

/// Binary dilation by `r` pixels (square).
pub(crate) fn grow(m: &[bool], w: usize, h: usize, r: usize) -> Vec<bool> {
    if r == 0 {
        return m.to_vec();
    }
    let f: Vec<f32> = m.iter().map(|v| if *v { 1.0 } else { 0.0 }).collect();
    crate::matting::max_square(&f, w, h, r, true).into_iter().map(|v| v > 0.5).collect()
}

/// Binary erosion by `r` pixels (square).
pub(crate) fn shrink(m: &[bool], w: usize, h: usize, r: usize) -> Vec<bool> {
    if r == 0 {
        return m.to_vec();
    }
    let f: Vec<f32> = m.iter().map(|v| if *v { 1.0 } else { 0.0 }).collect();
    crate::matting::max_square(&f, w, h, r, false).into_iter().map(|v| v > 0.5).collect()
}
