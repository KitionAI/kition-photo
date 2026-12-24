//! What the Channels panel and the mask views put on the canvas: the Quick Mask, alpha and spot
//! channels as a colour over the picture, one colour channel alone in gray, hidden colour channels,
//! and a layer mask alone in gray or as a red veil (Alt-click its thumbnail, `\`).
//!
//! The engine keeps which of them is shown ([`ChannelView`], a view: no step, no pixel of the
//! document); this draws it into the pixels the canvas is about to get. Nothing is done while the
//! plain composite shows, which is nearly always.

use kition_photo_engine::DocState;
use kition_photo_engine::channel_cmds::{ChannelView, color_count};
use kition_photo_engine::doc::{AlphaChannel, ColorMode, Document};
use kition_photo_engine::mask_view_cmds::MaskViewMode;
use kition_photo_geom::Rect;
use kition_photo_raster::{Surface, from_rgba, to_rgba};

/// The veil of a layer mask shown over the picture: half the default mask colour.
const VEIL: f32 = 0.5;

/// `area` of the document drawn as `width` × `height` pixels, and which document pixel each shows.
#[derive(Clone, Copy)]
pub(crate) struct Grid {
    pub area: Rect,
    pub width: usize,
    pub height: usize,
}

impl Grid {
    fn at(start: i32, span: u32, index: usize, count: usize) -> i32 {
        // The document pixel under the middle of the drawn one.
        let offset = (index as f64 + 0.5) * f64::from(span) / count.max(1) as f64;
        start.saturating_add(offset as i32)
    }

    /// Calls `put(index, value)` with `surface`'s first channel at every drawn pixel of the document.
    fn sample(&self, surface: &Surface, bounds: Rect, mut put: impl FnMut(usize, f32)) {
        let columns: Vec<i32> = (0..self.width).map(|x| Self::at(self.area.x0, self.area.width(), x, self.width)).collect();
        let channels = surface.channels().max(1);
        for y in 0..self.height {
            let from = Self::at(self.area.y0, self.area.height(), y, self.height);
            if from < bounds.y0 || from >= bounds.y1 {
                continue;
            }
            let row = Rect::new(self.area.x0, from, self.area.x1, from.saturating_add(1)).intersect(&bounds);
            if row.is_empty() {
                continue;
            }
            let values = surface.read_region(row);
            for (x, column) in columns.iter().enumerate() {
                if *column < row.x0 || *column >= row.x1 {
                    continue;
                }
                let value = values.get((*column - row.x0) as usize * channels).copied().unwrap_or(0.0);
                put(y * self.width + x, value.clamp(0.0, 1.0));
            }
        }
    }
}

fn byte(value: f32) -> u8 {
    (value.clamp(0.0, 1.0) * 255.0 + 0.5) as u8
}

/// Puts `color` over the straight RGBA8 `pixel` at `cover`.
fn over(pixel: &mut [u8; 4], color: [f32; 3], cover: f32) {
    let below = f32::from(pixel[3]) / 255.0 * (1.0 - cover);
    let alpha = cover + below;
    if alpha <= 0.0 {
        return;
    }
    for (shown, over) in pixel.iter_mut().zip(color) {
        *shown = byte((over * cover + f32::from(*shown) / 255.0 * below) / alpha);
    }
    pixel[3] = byte(alpha);
}

/// Draws `state`'s channel view into `pixels`, the plain picture of `grid` in straight RGBA8.
pub(crate) fn show(state: &DocState, doc: &Document, grid: Grid, pixels: &mut [u8]) {
    let view = &state.channel_view;
    if view.is_plain(doc) {
        return;
    }
    let bounds = doc.bounds();
    let (pixels, _) = pixels.as_chunks_mut::<4>();
    let mask = view.shown_layer_mask(doc);
    if let Some((mask, MaskViewMode::Gray)) = mask {
        gray(&mask.surface, grid, bounds, pixels);
        return;
    }
    let mut shown: Vec<&AlphaChannel> =
        doc.channels.iter().enumerate().filter(|(index, _)| view.alpha_shown(*index)).map(|(_, channel)| channel).collect();
    let colors = color_count(doc);
    match view.visible_colors(colors) {
        // No colour channel is shown: the first other one stands alone, in gray.
        0 if !shown.is_empty() => gray(&shown.remove(0).surface, grid, bounds, pixels),
        visible if visible < colors => hide_colors(doc, view, colors, pixels),
        _ => {}
    }
    for channel in shown.into_iter().chain(doc.quick_mask.as_ref().filter(|_| !view.quick_mask_hidden)) {
        let (color, opacity) = match channel.spot {
            // A spot ink covers more the more solid it is.
            Some((ink, solidity)) => (ink, 0.5 + 0.5 * solidity),
            None => (channel.color, channel.opacity),
        };
        let color = color.to_rgb();
        tint(&channel.surface, grid, bounds, pixels, color, |value| channel.overlay_coverage(value) * opacity);
    }
    if let Some((mask, MaskViewMode::Overlay)) = mask {
        tint(&mask.surface, grid, bounds, pixels, AlphaChannel::DEFAULT_COLOR.to_rgb(), |value| (1.0 - value) * VEIL);
    }
}

/// `surface` alone, white where it is full.
fn gray(surface: &Surface, grid: Grid, bounds: Rect, pixels: &mut [[u8; 4]]) {
    grid.sample(surface, bounds, |index, value| {
        if let Some(pixel) = pixels.get_mut(index) {
            let level = byte(value);
            *pixel = [level, level, level, 255];
        }
    });
}

/// `color` over the picture as `surface` says (`cover` of its value).
fn tint(surface: &Surface, grid: Grid, bounds: Rect, pixels: &mut [[u8; 4]], color: [f32; 3], cover: impl Fn(f32) -> f32) {
    grid.sample(surface, bounds, |index, value| {
        if let Some(pixel) = pixels.get_mut(index) {
            over(pixel, color, cover(value).clamp(0.0, 1.0));
        }
    });
}

/// The picture without the colour channels whose eye is off: one left alone is gray.
fn hide_colors(doc: &Document, view: &ChannelView, colors: usize, pixels: &mut [[u8; 4]]) {
    let format = doc.pixel_format();
    let alone = (view.visible_colors(colors) == 1).then(|| (0..colors).find(|channel| view.color_visible(*channel))).flatten();
    for pixel in pixels.iter_mut().filter(|pixel| pixel[3] > 0) {
        // The channels hold no transparency: they are the picture on white.
        let alpha = f32::from(pixel[3]) / 255.0;
        let [r, g, b, _] = pixel.map(|value| f32::from(value) / 255.0 * alpha + 1.0 - alpha);
        let mut native = from_rgba(&format, [r, g, b, 1.0]);
        if let Some(channel) = alone {
            let value = native.get(channel).copied().unwrap_or(0.0);
            // An ink is dark where it prints.
            let level = byte(if format.mode == ColorMode::Cmyk { 1.0 - value } else { value });
            *pixel = [level, level, level, 255];
            continue;
        }
        for (channel, value) in native.iter_mut().enumerate().take(colors) {
            if !view.color_visible(channel) {
                // Nothing of it: Lab's a and b have none in the middle.
                *value = if format.mode == ColorMode::Lab && channel > 0 { 0.5 } else { 0.0 };
            }
        }
        let [r, g, b, _] = to_rgba(&format, &native);
        *pixel = [byte(r), byte(g), byte(b), 255];
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use kition_kit::KitDocument;
    use serde_json::json;

    use crate::PhotoDocument;

    /// A 40 × 20 picture, all #4080c0, with a layer over it.
    fn picture() -> PhotoDocument {
        let mut doc = PhotoDocument::create("Untitled", 40, 20).unwrap();
        for (command, params) in [
            ("layer.new.layer", json!({})),
            ("edit.selectAll", json!({})),
            ("edit.fill", json!({"contents": "color", "color": {"rgb": "#4080c0"}})),
            ("edit.deselectAll", json!({})),
        ] {
            doc.execute(command, params).unwrap();
        }
        doc
    }

    fn at(doc: &PhotoDocument, x: usize, y: usize) -> [u8; 4] {
        let pixels = doc.render(0.0, 0.0, 1.0, 40, 20).unwrap();
        let start = (y * 40 + x) * 4;
        pixels[start..start + 4].try_into().unwrap()
    }

    const PLAIN: [u8; 4] = [0x40, 0x80, 0xc0, 255];

    fn near(shown: [u8; 4], wanted: [u8; 4]) -> bool {
        shown.iter().zip(wanted).all(|(a, b)| a.abs_diff(b) <= 1)
    }

    #[test]
    fn the_quick_mask_is_a_red_veil_over_what_is_not_selected() {
        let mut doc = picture();
        doc.execute("select.rect", json!({"x": 0, "y": 0, "width": 20, "height": 20})).unwrap();
        doc.execute("select.editInQuickMaskMode", json!({})).unwrap();
        assert_eq!(at(&doc, 5, 10), PLAIN, "selected: as it is");
        assert!(near(at(&doc, 30, 10), [0xa0, 0x40, 0x60, 255]), "half red: {:?}", at(&doc, 30, 10));
        // Zoomed out, zoomed in and in a corner, the veil is in the same place.
        let small = doc.render(0.0, 0.0, 0.5, 20, 10).unwrap();
        assert_eq!(&small[(5 * 20 + 2) * 4..][..4], &PLAIN);
        assert_ne!(&small[(5 * 20 + 15) * 4..][..4], &PLAIN);
        let part = doc.render_area(18, 8, 22, 10, 4, 2).unwrap();
        assert_eq!(&part[4..8], &PLAIN);
        assert_ne!(&part[8..12], &PLAIN);
        let large = doc.render(18.0, 8.0, 4.0, 16, 8).unwrap();
        assert_eq!(&large[7 * 4..][..4], &PLAIN);
        assert_ne!(&large[8 * 4..][..4], &PLAIN);
        doc.execute("select.editInQuickMaskMode", json!({})).unwrap();
        assert_eq!(at(&doc, 30, 10), PLAIN, "and goes with the mode");
    }

    #[test]
    fn a_layer_mask_shows_alone_in_gray_or_as_a_veil() {
        let mut doc = picture();
        doc.execute("select.rect", json!({"x": 0, "y": 0, "width": 20, "height": 20})).unwrap();
        doc.execute("layer.layerMask.revealSelection", json!({})).unwrap();
        let masked = at(&doc, 30, 10);
        doc.execute("view.layerMask", json!({"mode": "gray"})).unwrap();
        assert_eq!(at(&doc, 5, 10), [255; 4]);
        assert_eq!(at(&doc, 30, 10), [0, 0, 0, 255]);
        doc.execute("view.layerMask", json!({"mode": "off"})).unwrap();
        doc.execute("layer.toggleMaskOverlay", json!({})).unwrap();
        assert_eq!(at(&doc, 5, 10), PLAIN);
        assert_ne!(at(&doc, 30, 10), masked);
        doc.execute("layer.toggleMaskOverlay", json!({})).unwrap();
        assert_eq!(at(&doc, 30, 10), masked);
    }

    #[test]
    fn channels_show_alone_in_gray_and_together_in_colour() {
        let mut doc = picture();
        for channel in ["red", "green"] {
            doc.execute("channel.setVisible", json!({"channel": channel, "hidden": true})).unwrap();
        }
        assert!(near(at(&doc, 5, 5), [0xc0, 0xc0, 0xc0, 255]), "blue alone: {:?}", at(&doc, 5, 5));
        doc.execute("channel.setVisible", json!({"channel": "red", "hidden": false})).unwrap();
        assert!(near(at(&doc, 5, 5), [0x40, 0, 0xc0, 255]), "without green: {:?}", at(&doc, 5, 5));
        doc.execute("channel.setVisible", json!({"channel": "green", "hidden": false})).unwrap();
        assert_eq!(at(&doc, 5, 5), PLAIN);
    }
}
