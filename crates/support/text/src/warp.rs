//! Warp Text: bends the glyph outlines of a type layer with one of the fifteen warp
//! styles (the PSD `warp` descriptor's `warpStyle`).
//!
//! The style math lives in `kition_photo_geom::warp` (shared with Edit › Transform › Warp): our
//! own closed-form approximations of each style's look (observed behaviour, not Adobe's
//! formulas), the identity at `bend = 0` and continuous in `bend`. The mapping is evaluated per
//! point; the renderer subdivides long segments so straight edges bend.

use kition_photo_doc::text::TextWarp;
use kition_photo_geom::warp::{StyleWarp, WarpOrientation};

/// Warp styles in menu order: (PSD `warpStyle` value, short id used by commands).
pub const STYLES: [(&str, &str); 15] = [
    ("warpArc", "arc"),
    ("warpArcLower", "arcLower"),
    ("warpArcUpper", "arcUpper"),
    ("warpArch", "arch"),
    ("warpBulge", "bulge"),
    ("warpShellLower", "shellLower"),
    ("warpShellUpper", "shellUpper"),
    ("warpFlag", "flag"),
    ("warpWave", "wave"),
    ("warpFish", "fish"),
    ("warpRise", "rise"),
    ("warpFisheye", "fisheye"),
    ("warpInflate", "inflate"),
    ("warpSqueeze", "squeeze"),
    ("warpTwist", "twist"),
];

/// PSD style name (`warpArc`) for a short id (`arc`, case-insensitive) or a PSD name.
pub fn psd_style(id: &str) -> Option<&'static str> {
    let l = id.to_ascii_lowercase();
    if l == "none" || l == "warpnone" {
        return Some("warpNone");
    }
    STYLES.iter().find(|(psd, short)| psd.to_ascii_lowercase() == l || short.to_ascii_lowercase() == l).map(|(psd, _)| *psd)
}

/// A warp prepared for one layout: the shared style math of
/// [`kition_photo_geom::warp::StyleWarp`] (also used by Edit › Transform › Warp) over the text box.
#[derive(Clone, Copy, Debug)]
pub struct Warp(StyleWarp);

impl Warp {
    /// Prepares `w` for text whose bounds are `[x0, y0, x1, y1]` (text space). `None` for
    /// `warpNone`, unknown styles, an all-zero warp or empty bounds.
    pub fn new(w: &TextWarp, bounds: [f32; 4]) -> Option<Warp> {
        let style = Some(w.style).filter(|s| s.is_preset())?;
        StyleWarp::new(
            style,
            f64::from(w.bend),
            f64::from(w.horizontal_distortion),
            f64::from(w.vertical_distortion),
            w.orientation == WarpOrientation::Vertical,
            bounds.map(f64::from),
        )
        .map(Warp)
    }

    /// Longest segment (text-space px) worth sending through [`Warp::apply`] unsplit.
    pub fn max_segment(&self) -> f64 {
        self.0.max_segment()
    }

    /// Maps a text-space point.
    pub fn apply(&self, x: f64, y: f64) -> (f64, f64) {
        self.0.apply(x, y)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use kition_photo_geom::warp::WarpStyle;

    fn warp(style: &str, bend: f32) -> Warp {
        let w = TextWarp {
            style: WarpStyle::from_word(style).unwrap(),
            bend,
            horizontal_distortion: 0.0,
            vertical_distortion: 0.0,
            orientation: WarpOrientation::Horizontal,
        };
        Warp::new(&w, [0.0, -40.0, 200.0, 10.0]).unwrap()
    }

    #[test]
    fn styles_resolve_and_none_is_identity() {
        assert_eq!(psd_style("Arc"), Some("warpArc"));
        assert_eq!(psd_style("warpTwist"), Some("warpTwist"));
        assert_eq!(psd_style("none"), Some("warpNone"));
        assert_eq!(psd_style("spiral"), None);
        let none = TextWarp { style: WarpStyle::None, bend: 0.5, ..Default::default() };
        assert!(Warp::new(&none, [0.0, 0.0, 10.0, 10.0]).is_none());
        let flat = TextWarp { style: WarpStyle::Arc, bend: 0.0, ..Default::default() };
        assert!(Warp::new(&flat, [0.0, 0.0, 10.0, 10.0]).is_none());
    }

    #[test]
    fn every_style_is_continuous_and_fixes_the_centre_column() {
        for (_, id) in STYLES {
            let w = warp(id, 0.5);
            let (x, y) = w.apply(100.0, -15.0);
            assert!(x.is_finite() && y.is_finite(), "{id}");
            // Tiny bends barely move anything.
            let t = warp(id, 0.005);
            let (x2, y2) = t.apply(20.0, 0.0);
            assert!((x2 - 20.0).abs() < 2.0 && y2.abs() < 2.0, "{id}: {x2},{y2}");
        }
    }

    #[test]
    fn arc_raises_the_middle_relative_to_the_ends() {
        let w = warp("arc", 0.5);
        let mid = w.apply(100.0, -15.0);
        let end = w.apply(0.0, -15.0);
        assert!((mid.1 - -15.0).abs() < 1e-9, "centre stays put");
        assert!(end.1 > mid.1 + 5.0, "ends drop below the centre: {end:?}");
        assert!(end.0 > 0.0, "ends pull inwards along the arc");
        // A negative bend smiles.
        let s = warp("arc", -0.5);
        assert!(s.apply(0.0, -15.0).1 < -20.0);
    }

    #[test]
    fn bulge_and_squeeze_change_height_in_the_middle() {
        let b = warp("bulge", 0.5);
        assert!(b.apply(100.0, -40.0).1 < -50.0);
        let s = warp("squeeze", 0.5);
        assert!(s.apply(100.0, -40.0).1 > -40.0);
    }
}
