//! The picture the canvas was given last, kept so that the next one only works out what has changed.
//! The canvas asks for all it shows after every command, and most commands change little of it or
//! none (a selection, a name, a stroke's end): the engine knows which area lies between two
//! documents ([`step_damage_within`], as an undo uses it), and the rest of the picture is the same bytes.

use std::sync::{Mutex, PoisonError};

use kition_photo_compose::{psblend::text_gamma, render_reduced_rect, render_reduced_rect_damage};
use kition_photo_engine::doc::Document;
use kition_photo_engine::layer_multi_cmds::step_damage_within;
use kition_photo_geom::Rect;

struct Picture {
    doc: Document,
    /// Color Settings' text gamma, the one thing outside the document its picture depends on.
    gamma: f32,
    area: Rect,
    width: u32,
    height: u32,
    pixels: Vec<u8>,
}

#[derive(Default)]
pub(crate) struct KeptPicture(Mutex<Option<Picture>>);

impl KeptPicture {
    /// `area` of `doc` at `width` x `height`, straight RGBA8: what [`render_reduced_rect`] draws.
    pub(crate) fn picture(&self, doc: &Document, area: Rect, width: u32, height: u32) -> Vec<u8> {
        let gamma = text_gamma();
        let mut kept = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let same =
            kept.as_mut().filter(|kept| (kept.area, kept.width, kept.height) == (area, width, height) && kept.gamma.to_bits() == gamma.to_bits());
        if let Some(kept) = same
            && let Some(changed) = step_damage_within(&kept.doc, doc, area)
            && (changed.is_empty() || size(changed) * 2 < size(area))
        {
            if !changed.is_empty() {
                let part = render_reduced_rect_damage(doc, area, width, height, changed);
                put(&mut kept.pixels, width, part.rect, &part.to_rgba8().pixels);
            }
            kept.doc = doc.clone();
            return kept.pixels.clone();
        }
        let pixels = render_reduced_rect(doc, area, width, height).to_rgba8().pixels;
        // A part drawn on its own (a dab, the edge a pan uncovers) is not what comes next.
        if kept.as_ref().is_none_or(|kept| kept.doc.id != doc.id || pixels.len() * 2 >= kept.pixels.len()) {
            *kept = Some(Picture { doc: doc.clone(), gamma, area, width, height, pixels: pixels.clone() });
        }
        pixels
    }
}

fn size(area: Rect) -> u64 {
    u64::from(area.width()) * u64::from(area.height())
}

/// Puts `part` (the pixels of `at`) into a picture `width` pixels wide.
fn put(picture: &mut [u8], width: u32, at: Rect, part: &[u8]) {
    let (Ok(x), Ok(y)) = (usize::try_from(at.x0), usize::try_from(at.y0)) else { return };
    let (row, own) = (width as usize * 4, at.width() as usize * 4);
    if own == 0 {
        return;
    }
    for (to, from) in picture.chunks_exact_mut(row).skip(y).zip(part.chunks_exact(own)) {
        if let Some(to) = to.get_mut(x * 4..x * 4 + own) {
            to.copy_from_slice(from);
        }
    }
}
