//! Pixel formats, colour models and blend-mode math.
//!
//! Bit depth and colour model are *runtime data* (see `docs/architecture.md` §1.1):
//! nothing in the engine assumes 8-bit or RGB.
#![forbid(unsafe_code)]
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::unimplemented, clippy::todo, clippy::unreachable)]

pub mod blend;
pub mod convert;

pub use blend::BlendMode;

/// Per-pixel gradient dither noise in `[0, 1)` from a position hash (decorrelated, no visible
/// pattern). Shared by the Gradient tool and Gradient Fill layers (and mirrored in the GPU
/// compositor), so a live gradient dithers exactly like the painted one.
pub fn dither_noise(x: i32, y: i32) -> f32 {
    let mut h = (x as u32).wrapping_mul(0x9E37_79B1) ^ (y as u32).wrapping_mul(0x85EB_CA77);
    h ^= h >> 15;
    h = h.wrapping_mul(0x2C1B_3C6D);
    h ^= h >> 12;
    f32::from((h & 0xFFFF) as u16) / 65535.0
}

use serde::{Deserialize, Serialize};

/// Storage type of one channel sample. Stored, read and written as its bit depth, the integer
/// 8, 16 or 32 (32 is floating point).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SampleType {
    U8,
    U16,
    F32,
}

impl SampleType {
    pub const ALL: [SampleType; 3] = [SampleType::U8, SampleType::U16, SampleType::F32];

    pub const fn bytes(self) -> usize {
        match self {
            SampleType::U8 => 1,
            SampleType::U16 => 2,
            SampleType::F32 => 4,
        }
    }
    pub const fn bits(self) -> u32 {
        self.bytes() as u32 * 8
    }
    /// The sample type of a bit depth: 8, 16 or 32; `None` for any other number.
    pub const fn from_bits(bits: u64) -> Option<Self> {
        match bits {
            8 => Some(SampleType::U8),
            16 => Some(SampleType::U16),
            32 => Some(SampleType::F32),
            _ => None,
        }
    }
}

impl Serialize for SampleType {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_u32(self.bits())
    }
}

impl<'de> Deserialize<'de> for SampleType {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let bits = u64::deserialize(deserializer)?;
        SampleType::from_bits(bits).ok_or_else(|| serde::de::Error::custom(format!("bit depth {bits}: write 8, 16 or 32")))
    }
}

/// Document colour model ("Image → Mode").
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ColorMode {
    Bitmap,
    Grayscale,
    Indexed,
    Rgb,
    Cmyk,
    Lab,
    Multichannel,
    Duotone,
}

impl ColorMode {
    /// Number of colour (non-alpha) channels used for pixel storage.
    /// Indexed and Bitmap documents are stored expanded (RGB / Gray) for editing.
    pub const fn color_channels(self) -> usize {
        match self {
            ColorMode::Bitmap | ColorMode::Grayscale | ColorMode::Duotone => 1,
            ColorMode::Indexed | ColorMode::Rgb | ColorMode::Lab => 3,
            ColorMode::Cmyk => 4,
            // Multichannel documents carry their channel count separately; default to 3.
            ColorMode::Multichannel => 3,
        }
    }
}

/// Layout of a pixel: colour model, sample type, and whether an alpha channel follows the colour channels.
/// Stored and read as `{mode, bitDepth, alphaChannel}`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct PixelFormat {
    pub mode: ColorMode,
    #[serde(rename = "bitDepth")]
    pub sample: SampleType,
    #[serde(rename = "alphaChannel")]
    pub alpha: bool,
}

impl PixelFormat {
    pub const RGBA8: PixelFormat = PixelFormat { mode: ColorMode::Rgb, sample: SampleType::U8, alpha: true };
    pub const RGBA16: PixelFormat = PixelFormat { mode: ColorMode::Rgb, sample: SampleType::U16, alpha: true };
    pub const RGBA32F: PixelFormat = PixelFormat { mode: ColorMode::Rgb, sample: SampleType::F32, alpha: true };
    pub const GRAY8: PixelFormat = PixelFormat { mode: ColorMode::Grayscale, sample: SampleType::U8, alpha: false };
    pub const GRAYA8: PixelFormat = PixelFormat { mode: ColorMode::Grayscale, sample: SampleType::U8, alpha: true };
    pub const CMYKA8: PixelFormat = PixelFormat { mode: ColorMode::Cmyk, sample: SampleType::U8, alpha: true };

    pub const fn new(mode: ColorMode, sample: SampleType, alpha: bool) -> Self {
        Self { mode, sample, alpha }
    }
    pub const fn channels(&self) -> usize {
        self.mode.color_channels() + self.alpha as usize
    }
    pub const fn bytes_per_pixel(&self) -> usize {
        self.channels() * self.sample.bytes()
    }
    pub const fn with_sample(self, sample: SampleType) -> Self {
        Self { sample, ..self }
    }
}

/// Read one sample at `index` (sample index, not byte index) as normalised f32.
/// U8/U16 map to [0, 1]; F32 is returned as stored.
#[inline]
pub fn read_sample(bytes: &[u8], sample: SampleType, index: usize) -> f32 {
    match sample {
        SampleType::U8 => bytes[index] as f32 / 255.0,
        SampleType::U16 => {
            let o = index * 2;
            u16::from_ne_bytes([bytes[o], bytes[o + 1]]) as f32 / 65535.0
        }
        SampleType::F32 => {
            let o = index * 4;
            f32::from_ne_bytes([bytes[o], bytes[o + 1], bytes[o + 2], bytes[o + 3]])
        }
    }
}

/// Write a normalised f32 sample; integer types are clamped and rounded.
#[inline]
pub fn write_sample(bytes: &mut [u8], sample: SampleType, index: usize, v: f32) {
    match sample {
        SampleType::U8 => bytes[index] = (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u8,
        SampleType::U16 => {
            let o = index * 2;
            let q = (v.clamp(0.0, 1.0) * 65535.0 + 0.5) as u16;
            bytes[o..o + 2].copy_from_slice(&q.to_ne_bytes());
        }
        SampleType::F32 => {
            let o = index * 4;
            bytes[o..o + 4].copy_from_slice(&v.to_ne_bytes());
        }
    }
}

/// [`read_sample`] of `out.len()` samples from index `from` on: the same values, with the sample
/// type looked at once for the whole run.
pub fn read_samples(bytes: &[u8], sample: SampleType, from: usize, out: &mut [f32]) {
    match sample {
        SampleType::U8 => {
            for (o, b) in out.iter_mut().zip(&bytes[from..]) {
                *o = f32::from(*b) / 255.0;
            }
        }
        SampleType::U16 => {
            for (o, b) in out.iter_mut().zip(bytes[from * 2..].as_chunks::<2>().0) {
                *o = f32::from(u16::from_ne_bytes(*b)) / 65535.0;
            }
        }
        SampleType::F32 => {
            for (o, b) in out.iter_mut().zip(bytes[from * 4..].as_chunks::<4>().0) {
                *o = f32::from_ne_bytes(*b);
            }
        }
    }
}

/// [`write_sample`] of every value of `values` from index `from` on: the same bytes, with the
/// sample type looked at once for the whole run.
pub fn write_samples(bytes: &mut [u8], sample: SampleType, from: usize, values: &[f32]) {
    match sample {
        SampleType::U8 => {
            for (b, v) in bytes[from..].iter_mut().zip(values) {
                *b = (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
            }
        }
        SampleType::U16 => {
            for (b, v) in bytes[from * 2..].as_chunks_mut::<2>().0.iter_mut().zip(values) {
                *b = ((v.clamp(0.0, 1.0) * 65535.0 + 0.5) as u16).to_ne_bytes();
            }
        }
        SampleType::F32 => {
            for (b, v) in bytes[from * 4..].as_chunks_mut::<4>().0.iter_mut().zip(values) {
                *b = v.to_ne_bytes();
            }
        }
    }
}

/// A colour value in the document's model with alpha, as normalised floats.
///
/// It is stored, taken and read as the shared `kdm.Color` ([`Color::to_kdm`]): an RGB colour on
/// the 8-bit grid as `{"rgb":"#RRGGBB"}`, any other RGB colour (16 and 32 bits per channel, out of
/// 0–1) as `{"rgbFloat":[r, g, b]}`, a grey as `{"gray":level}`, CMYK as `{"cmyk":[c, m, y, k]}`, Lab
/// as `{"lab":[l, a, b]}`, with `alpha` when it is below 1. A colour's model is one of RGB, grey,
/// CMYK and Lab: an Indexed or Multichannel colour is an RGB one, a Bitmap or Duotone colour a grey
/// one ([`Color::model`]), and two colours are equal when their models, components and alphas are.
#[derive(Clone, Copy, Debug)]
pub struct Color {
    pub mode: ColorMode,
    /// Up to 4 colour components (unused ones are 0) followed by nothing; alpha kept separately.
    pub c: [f32; 4],
    pub alpha: f32,
}

impl PartialEq for Color {
    fn eq(&self, other: &Color) -> bool {
        self.model() == other.model() && self.c == other.c && self.alpha == other.alpha
    }
}

/// `v` as the `f64` of its shortest decimal (`0.3f32` is `0.3`, not `0.30000001192092896`), so a
/// value written reads back as the same `f32`; not finite: 0.
pub fn short(v: f32) -> f64 {
    let v = if v.is_finite() { v } else { 0.0 };
    v.to_string().parse().unwrap_or(f64::from(v))
}

impl Color {
    /// The colour model this colour's components are in: [`ColorMode::Rgb`],
    /// [`ColorMode::Grayscale`], [`ColorMode::Cmyk`] or [`ColorMode::Lab`].
    pub const fn model(&self) -> ColorMode {
        match self.mode {
            ColorMode::Rgb | ColorMode::Indexed | ColorMode::Multichannel => ColorMode::Rgb,
            ColorMode::Grayscale | ColorMode::Bitmap | ColorMode::Duotone => ColorMode::Grayscale,
            ColorMode::Cmyk => ColorMode::Cmyk,
            ColorMode::Lab => ColorMode::Lab,
        }
    }

    /// This colour as the shared `kdm.Color`. An RGB colour whose components are whole 1/255 is
    /// `rgb`, any other `rgbFloat`; a grey level outside 0–1 is an `rgbFloat` grey; CMYK amounts
    /// are clamped to 0–1, Lab to its ranges, alpha to 0–1.
    pub fn to_kdm(&self) -> kition_kdm::color::Color {
        use kition_kdm::color::{Color as Kdm, Rgb};
        let unit = |v: f32| short(v).clamp(0.0, 1.0);
        let byte = |v: f32| -> Option<u8> {
            let k = (v * 255.0).round();
            ((0.0..=255.0).contains(&k) && k / 255.0 == v).then_some(k as u8)
        };
        let float = |[r, g, b]: [f32; 3]| Kdm::rgb_float(short(r), short(g), short(b));
        let base = match self.model() {
            ColorMode::Grayscale if (0.0..=1.0).contains(&self.c[0]) => Kdm::gray(short(self.c[0])),
            ColorMode::Grayscale => float([self.c[0]; 3]),
            ColorMode::Cmyk => Kdm::cmyk(unit(self.c[0]), unit(self.c[1]), unit(self.c[2]), unit(self.c[3])),
            ColorMode::Lab => Kdm::lab(
                (short(self.c[0]) * 100.0).clamp(0.0, 100.0),
                (short(self.c[1]) * 255.0 - 128.0).clamp(-128.0, 127.0),
                (short(self.c[2]) * 255.0 - 128.0).clamp(-128.0, 127.0),
            ),
            _ => match (byte(self.c[0]), byte(self.c[1]), byte(self.c[2])) {
                (Some(r), Some(g), Some(b)) => Kdm::rgb(Rgb(r, g, b)),
                _ => float([self.c[0], self.c[1], self.c[2]]),
            },
        };
        let mut out = base;
        let alpha = unit(self.alpha);
        out.alpha = (alpha < 1.0).then_some(alpha);
        out
    }

    /// The colour a `kdm.Color` names, or why an image cannot hold it: an image's colours are
    /// `rgb`, `rgbFloat`, `gray`, `cmyk` or `lab`, without `mods`.
    pub fn from_kdm(c: &kition_kdm::color::Color) -> Result<Color, String> {
        use kition_kdm::color::ColorBase;
        if !c.mods.is_empty() {
            return Err("an image's colour has no `mods`: give the colour itself (`rgb`, `rgbFloat`, `gray`, `cmyk` or `lab`)".into());
        }
        #[allow(clippy::cast_possible_truncation)]
        let narrow = |v: f64| v as f32;
        let alpha = narrow(c.alpha.unwrap_or(1.0));
        let (mode, comps) = match &c.base {
            ColorBase::Rgb(rgb) => (ColorMode::Rgb, [f32::from(rgb.0) / 255.0, f32::from(rgb.1) / 255.0, f32::from(rgb.2) / 255.0, 0.0]),
            ColorBase::RgbFloat([r, g, b]) => (ColorMode::Rgb, [narrow(*r), narrow(*g), narrow(*b), 0.0]),
            ColorBase::Gray(level) => (ColorMode::Grayscale, [narrow(*level), 0.0, 0.0, 0.0]),
            ColorBase::Cmyk([cy, m, y, k]) => (ColorMode::Cmyk, [narrow(*cy), narrow(*m), narrow(*y), narrow(*k)]),
            ColorBase::Lab([l, a, b]) => (ColorMode::Lab, [narrow(l / 100.0), narrow((a + 128.0) / 255.0), narrow((b + 128.0) / 255.0), 0.0]),
            _ => return Err("an image's colour is an `rgb`, `rgbFloat`, `gray`, `cmyk` or `lab` colour".into()),
        };
        Ok(Color { mode, c: comps, alpha })
    }
}

impl Serialize for Color {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        self.to_kdm().serialize(s)
    }
}

impl<'de> Deserialize<'de> for Color {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let c = kition_kdm::color::Color::deserialize(d)?;
        Color::from_kdm(&c).map_err(serde::de::Error::custom)
    }
}

/// An opaque RGB colour kept as `[r, g, b]` (an adjustment's tint, a gradient map's stop, a duotone
/// ink's display colour), stored, taken and read as a `kdm.Color` like every colour. A colour in
/// another model is read as its RGB.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rgb3(pub [f32; 3]);

impl Serialize for Rgb3 {
    fn serialize<S: serde::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        Color::rgb(self.0[0], self.0[1], self.0[2]).serialize(s)
    }
}

impl<'de> Deserialize<'de> for Rgb3 {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let c = Color::deserialize(d)?;
        Ok(Rgb3(if c.model() == ColorMode::Rgb { [c.c[0], c.c[1], c.c[2]] } else { c.to_rgb() }))
    }
}

/// `#[serde(with = "kition_photo_color::rgb3")]` on an `[f32; 3]` colour: a `kdm.Color`.
pub mod rgb3 {
    use super::Rgb3;
    use serde::{Deserialize, Serialize};
    pub fn serialize<S: serde::Serializer>(v: &[f32; 3], s: S) -> Result<S::Ok, S::Error> {
        Rgb3(*v).serialize(s)
    }
    pub fn deserialize<'de, D: serde::Deserializer<'de>>(d: D) -> Result<[f32; 3], D::Error> {
        Rgb3::deserialize(d).map(|c| c.0)
    }
}

/// `#[serde(with = "kition_photo_color::rgba")]` on a straight `[r, g, b, a]` colour (display RGB,
/// 0 to 1): a `kdm.Color`, its alpha the colour's `alpha`.
pub mod rgba {
    use super::Color;
    use serde::{Deserialize, Serialize};
    pub fn serialize<S: serde::Serializer>(v: &[f32; 4], s: S) -> Result<S::Ok, S::Error> {
        Color::rgba(v[0], v[1], v[2], v[3]).serialize(s)
    }
    pub fn deserialize<'de, D: serde::Deserializer<'de>>(d: D) -> Result<[f32; 4], D::Error> {
        let c = Color::deserialize(d)?;
        let [r, g, b] = c.to_rgb();
        Ok([r, g, b, c.alpha])
    }
}

/// `#[serde(default, with = "kition_photo_color::rgb3_option")]` on an `Option<[f32; 3]>` colour.
pub mod rgb3_option {
    use super::Rgb3;
    use serde::{Deserialize, Serialize};
    pub fn serialize<S: serde::Serializer>(v: &Option<[f32; 3]>, s: S) -> Result<S::Ok, S::Error> {
        v.map(Rgb3).serialize(s)
    }
    pub fn deserialize<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<[f32; 3]>, D::Error> {
        Option::<Rgb3>::deserialize(d).map(|c| c.map(|c| c.0))
    }
}

/// `#[serde(with = "kition_photo_color::rgb3_stops")]` on a list of `(offset, [r, g, b])` stops.
pub mod rgb3_stops {
    use super::Rgb3;
    use serde::{Deserialize, Serialize};
    #[allow(clippy::ptr_arg)]
    pub fn serialize<S: serde::Serializer>(v: &Vec<(f32, [f32; 3])>, s: S) -> Result<S::Ok, S::Error> {
        v.iter().map(|(t, c)| (*t, Rgb3(*c))).collect::<Vec<_>>().serialize(s)
    }
    pub fn deserialize<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Vec<(f32, [f32; 3])>, D::Error> {
        Vec::<(f32, Rgb3)>::deserialize(d).map(|v| v.into_iter().map(|(t, c)| (t, c.0)).collect())
    }
}

impl Color {
    pub const fn rgb(r: f32, g: f32, b: f32) -> Self {
        Self { mode: ColorMode::Rgb, c: [r, g, b, 0.0], alpha: 1.0 }
    }
    pub const fn rgba(r: f32, g: f32, b: f32, a: f32) -> Self {
        Self { mode: ColorMode::Rgb, c: [r, g, b, 0.0], alpha: a }
    }
    pub const fn gray(v: f32) -> Self {
        Self { mode: ColorMode::Grayscale, c: [v, 0.0, 0.0, 0.0], alpha: 1.0 }
    }
    pub const BLACK: Color = Color::rgb(0.0, 0.0, 0.0);
    pub const WHITE: Color = Color::rgb(1.0, 1.0, 1.0);
    pub const TRANSPARENT: Color = Color::rgba(0.0, 0.0, 0.0, 0.0);

    /// Convert to sRGB (CMYK through the built-in CMYK profile, Lab via D50 formulas).
    pub fn to_rgb(&self) -> [f32; 3] {
        match self.mode {
            ColorMode::Rgb | ColorMode::Indexed | ColorMode::Multichannel => [self.c[0], self.c[1], self.c[2]],
            ColorMode::Grayscale | ColorMode::Bitmap | ColorMode::Duotone => [self.c[0]; 3],
            ColorMode::Cmyk => convert::cmyk_to_rgb([self.c[0], self.c[1], self.c[2], self.c[3]]),
            ColorMode::Lab => convert::lab_to_srgb([self.c[0] * 100.0, self.c[1] * 255.0 - 128.0, self.c[2] * 255.0 - 128.0]),
        }
    }

    /// This colour in `mode`'s model, converted as pixels written to a surface of that mode
    /// are (through sRGB); unchanged when it is already in `mode`. Indexed and Multichannel
    /// documents keep RGB colours, as [`Color::to_rgb`] reads them.
    pub fn in_mode(self, mode: ColorMode) -> Color {
        let rgb_like = |m: ColorMode| matches!(m, ColorMode::Rgb | ColorMode::Indexed | ColorMode::Multichannel);
        if self.mode == mode || (rgb_like(self.mode) && rgb_like(mode)) {
            return self;
        }
        let rgb = self.to_rgb();
        let (mode, c) = match mode {
            ColorMode::Rgb | ColorMode::Indexed | ColorMode::Multichannel => (ColorMode::Rgb, [rgb[0], rgb[1], rgb[2], 0.0]),
            ColorMode::Grayscale | ColorMode::Bitmap | ColorMode::Duotone => (mode, [convert::rgb_to_gray(rgb), 0.0, 0.0, 0.0]),
            ColorMode::Cmyk => (mode, convert::rgb_to_cmyk(rgb)),
            ColorMode::Lab => {
                let l = convert::srgb_to_lab(rgb);
                (mode, [l[0] / 100.0, (l[1] + 128.0) / 255.0, (l[2] + 128.0) / 255.0, 0.0])
            }
        };
        Color { mode, c, alpha: self.alpha }
    }

    pub fn to_rgba8(&self) -> [u8; 4] {
        let [r, g, b] = self.to_rgb();
        let q = |v: f32| (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u8;
        [q(r), q(g), q(b), q(self.alpha)]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colors_convert_into_a_document_mode() {
        let blue = Color::rgba(0.0, 0.0, 1.0, 0.5);
        let g = blue.in_mode(ColorMode::Grayscale);
        assert_eq!((g.mode, g.alpha), (ColorMode::Grayscale, 0.5));
        assert!((g.c[0] - 0.114).abs() < 1e-6, "{g:?}");
        // RGB-based modes keep RGB colours; a colour already in the mode is unchanged.
        assert_eq!(blue.in_mode(ColorMode::Indexed), blue);
        assert_eq!(g.in_mode(ColorMode::Grayscale), g);
        for mode in [ColorMode::Cmyk, ColorMode::Lab] {
            let c = blue.in_mode(mode);
            assert_eq!(c.mode, mode);
            let back = c.in_mode(ColorMode::Rgb);
            assert_eq!(back.mode, ColorMode::Rgb);
            assert_eq!(back.to_rgb(), c.to_rgb(), "{mode:?}: back to RGB shows the same colour");
        }
    }

    #[test]
    fn pixel_format_sizes() {
        assert_eq!(PixelFormat::RGBA8.bytes_per_pixel(), 4);
        assert_eq!(PixelFormat::RGBA16.bytes_per_pixel(), 8);
        assert_eq!(PixelFormat::RGBA32F.bytes_per_pixel(), 16);
        assert_eq!(PixelFormat::GRAY8.bytes_per_pixel(), 1);
        assert_eq!(PixelFormat::CMYKA8.channels(), 5);
    }

    #[test]
    fn sample_roundtrip_all_depths() {
        for s in SampleType::ALL {
            let mut buf = vec![0u8; 16];
            for (i, v) in [0.0f32, 0.25, 0.5, 1.0].iter().enumerate() {
                write_sample(&mut buf, s, i, *v);
                let r = read_sample(&buf, s, i);
                let tol = match s {
                    SampleType::U8 => 1.0 / 255.0,
                    SampleType::U16 => 1.0 / 65535.0,
                    SampleType::F32 => 0.0,
                };
                assert!((r - v).abs() <= tol, "{s:?} {v} -> {r}");
            }
        }
    }

    #[test]
    fn integer_samples_clamp() {
        let mut b = [0u8; 2];
        write_sample(&mut b, SampleType::U8, 0, 1.7);
        write_sample(&mut b, SampleType::U8, 1, -0.3);
        assert_eq!(b, [255, 0]);
    }

    #[test]
    fn float_samples_keep_hdr() {
        let mut b = [0u8; 4];
        write_sample(&mut b, SampleType::F32, 0, 4.5);
        assert_eq!(read_sample(&b, SampleType::F32, 0), 4.5);
    }

    #[test]
    fn color_to_rgba8() {
        assert_eq!(Color::WHITE.to_rgba8(), [255, 255, 255, 255]);
        assert_eq!(Color::gray(0.5).to_rgba8(), [128, 128, 128, 255]);
        let w = Color { mode: ColorMode::Cmyk, c: [0.0; 4], alpha: 1.0 };
        assert_eq!(w.to_rgba8(), [255, 255, 255, 255]);
        let k = Color { mode: ColorMode::Cmyk, c: [0.75, 0.68, 0.67, 0.9], alpha: 1.0 };
        assert!(k.to_rgba8()[..3].iter().all(|v| *v < 20), "{:?}", k.to_rgba8());
    }
}
