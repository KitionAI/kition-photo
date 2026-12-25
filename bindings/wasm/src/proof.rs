//! What View › Proof Colors, Proof Setup, Gamut Warning and 32-bit Preview Options do to the
//! canvas: its pixels go through the engine's display table (`ColorState::canvas_lut`). Only the
//! picture on the screen changes: a save, an export, the panels' thumbnails and `file.render` stay
//! as the image is.

use std::sync::{Arc, Mutex};

use kition_photo_compose::Buffer;
use kition_photo_engine::doc::Document;

use crate::{PhotoDocument, engine_error};

/// Entries along each side of the display table.
const SIDE: usize = 33;

/// The display table last used, with the view it is for (`ColorState::display_signature`): one is
/// kept while the canvas pans, zooms and is painted on.
#[derive(Default)]
pub(crate) struct DisplayTable(Mutex<Option<(u64, Arc<Vec<u8>>)>>);

impl PhotoDocument {
    /// `picture`, a composite of `doc`, as the canvas shows it: straight RGBA8.
    pub(crate) fn on_canvas(&self, doc: &Document, picture: &Buffer) -> Result<Vec<u8>, String> {
        if !self.recolored(doc) {
            return Ok(picture.to_rgba8().pixels);
        }
        let color = &self.session.color;
        let mut pixels = color.canvas_display(doc).map_err(engine_error)?.texture_buffer(picture).to_rgba8().pixels;
        let Some(table) = self.display_table(doc)? else { return Ok(pixels) };
        let (warning, cover) = self.session.prefs().transparency_and_gamut.warning();
        for pixel in pixels.as_chunks_mut::<4>().0 {
            let [r, g, b, alpha] = *pixel;
            if alpha == 0 {
                continue;
            }
            let ([r, g, b], outside) = through(&table, [r, g, b]);
            let shown = if outside {
                let [wr, wg, wb] = warning;
                let mixed = |shown: f32, warned: u8| shown + (f32::from(warned) - shown) * cover;
                [mixed(r, wr), mixed(g, wg), mixed(b, wb)]
            } else {
                [r, g, b]
            };
            let [r, g, b] = shown.map(|v| (v + 0.5) as u8);
            *pixel = [r, g, b, alpha];
        }
        Ok(pixels)
    }

    /// Whether the canvas shows other colours than the image's.
    pub(crate) fn recolored(&self, doc: &Document) -> bool {
        let color = &self.session.color;
        color.proof_ref(doc.id).is_some_and(|view| view.enabled || view.gamut_warning) || color.hdr_preview(doc).is_some()
    }

    /// The display table of `doc` as it is viewed now; `None` when its values go to the screen as they are.
    fn display_table(&self, doc: &Document) -> Result<Option<Arc<Vec<u8>>>, String> {
        let color = &self.session.color;
        let view = color.display_signature(doc);
        let mut kept = self.display_table.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some((of, table)) = kept.as_ref()
            && *of == view
        {
            return Ok(Some(table.clone()));
        }
        let table = color.canvas_lut(doc, SIDE).map_err(engine_error)?.map(Arc::new);
        *kept = table.clone().map(|table| (view, table));
        Ok(table)
    }
}

/// One pixel through the table (red fastest), between its eight nearest entries: its colour on the
/// screen (0..255), and whether the table marks it as outside the proof's gamut (alpha 255 there).
fn through(table: &[u8], pixel: [u8; 3]) -> ([f32; 3], bool) {
    let place = |v: u8| {
        let along = usize::from(v) * (SIDE - 1);
        let low = (along / 255).min(SIDE - 2);
        (low, (along - low * 255) as f32 / 255.0)
    };
    let [(r, in_r), (g, in_g), (b, in_b)] = pixel.map(place);
    let mut sum = [0.0f32; 4];
    for corner in 0..8usize {
        let (up_r, up_g, up_b) = (corner & 1, (corner >> 1) & 1, corner >> 2);
        let share = |up: usize, within: f32| if up == 1 { within } else { 1.0 - within };
        let weight = share(up_r, in_r) * share(up_g, in_g) * share(up_b, in_b);
        let at = ((r + up_r) + (g + up_g) * SIDE + (b + up_b) * SIDE * SIDE) * 4;
        if weight > 0.0
            && let Some(entry) = table.get(at..at + 4)
        {
            for (total, value) in sum.iter_mut().zip(entry) {
                *total += weight * f32::from(*value);
            }
        }
    }
    let [r, g, b, outside] = sum;
    ([r, g, b], outside > 127.5)
}
