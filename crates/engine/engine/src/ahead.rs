//! Encoding tiles before they are recorded. An image's first edit writes every tile it was opened
//! with into its KDM state, and every edit the tiles it changed; encoding them is nearly all the
//! time that takes. An editor does it while nobody waits for the engine ([`Session::to_record`]),
//! a few tiles at a time: the write then only stores the bytes, the same ones it would have made.

use std::collections::HashSet;
use std::sync::{Arc, Weak};

use kition_photo_color::PixelFormat;
use kition_photo_doc::Document;
use kition_photo_raster::Tile;

use crate::Session;
use crate::image_cmds::for_each_surface;

/// The most tiles encoded ahead (33 megapixels of one layer): their bytes wait in memory.
const MOST: usize = 512;

/// Tiles still to encode.
#[derive(Default)]
pub struct Ahead {
    waiting: Vec<(PixelFormat, Weak<Tile>)>,
}

impl Session {
    /// The tiles the next edit records: the document's own when it has no KDM state yet, and those
    /// only `next` has, the document that edit leaves (what a dialog shows).
    pub fn to_record(&self, next: Option<&Document>) -> Ahead {
        let mut ahead = Ahead::default();
        let Some(state) = self.active().filter(|state| !state.kdm_blocked) else { return ahead };
        let mut seen = HashSet::new();
        let mut add = |doc: &Document, wanted: bool| {
            for_each_surface(&mut doc.layers.clone(), true, &mut |surface, _| {
                let format = surface.format();
                for (_, tile) in surface.tiles() {
                    if seen.insert(Arc::as_ptr(tile)) && wanted {
                        ahead.waiting.push((format, Arc::downgrade(tile)));
                    }
                }
            });
        };
        add(&state.doc, state.kdm.is_none());
        if let Some(next) = next {
            add(next, true);
        }
        ahead.waiting.truncate(MOST);
        ahead
    }
}

impl Ahead {
    /// Encodes up to `tiles` more; whether any are left.
    pub fn encode(&mut self, tiles: usize) -> bool {
        for (format, tile) in self.waiting.drain(self.waiting.len().saturating_sub(tiles)..) {
            // Gone meanwhile: the document has moved on.
            if let Some(tile) = tile.upgrade() {
                kdm_model::encode_ahead(format, &tile);
            }
        }
        !self.waiting.is_empty()
    }
}

#[cfg(test)]
#[path = "ahead_tests.rs"]
mod tests;
