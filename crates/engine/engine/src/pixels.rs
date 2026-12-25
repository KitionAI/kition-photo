//! Destructive pixel operations on layers (Image → Adjustments, flips, fills).

use kition_photo_compose::{Buffer, adjust};
use kition_photo_doc::{Adjustment, Document, Layer, LayerContent};
use kition_photo_geom::Rect;
use kition_photo_raster::{Surface, from_rgba, to_rgba};

/// Apply an adjustment destructively to a surface, weighted by an optional selection.
/// Applies `adj` to a surface (any colour model and depth, via straight RGBA) through the
/// selection; `mode` is the document's, for the tone transfer (e.g. Exposure in Grayscale).
/// Works tile by tile in parallel, so a large layer needs one tile's buffers per thread rather
/// than four full-layer copies, and the result is the same as one pass over the whole region.
pub fn adjust_surface(s: &mut Surface, adj: &Adjustment, selection: Option<&Surface>, mode: kition_photo_color::ColorMode) {
    adjust_surface_in(s, None, adj, selection, mode);
}

/// [`adjust_surface`] of the pixels inside `window` only (`None`: all of them).
pub fn adjust_surface_in(s: &mut Surface, window: Option<Rect>, adj: &Adjustment, selection: Option<&Surface>, mode: kition_photo_color::ColorMode) {
    let r = s.content_bounds();
    adjust_area(s, window.map_or(r, |window| r.intersect(&window)), adj, selection, mode);
}

/// [`adjust_surface`] a few tiles at a time.
pub struct AdjustSlices {
    surface: Surface,
    adj: Adjustment,
    selection: Option<Surface>,
    mode: kition_photo_color::ColorMode,
    area: Rect,
    /// The corner of the next tiles, whole tiles from the corner of the first.
    at: (i32, i32),
}

impl AdjustSlices {
    pub fn new(surface: &Surface, adj: &Adjustment, selection: Option<&Surface>, mode: kition_photo_color::ColorMode) -> Self {
        let area = surface.content_bounds();
        let corner = |v: i32| v.div_euclid(kition_photo_geom::TILE_SIZE) * kition_photo_geom::TILE_SIZE;
        Self { surface: surface.clone(), adj: adj.clone(), selection: selection.cloned(), mode, area, at: (corner(area.x0), corner(area.y0)) }
    }

    /// Adjusts about `pixels` more pixels, a tile at least; whether any are left.
    pub fn go_on(&mut self, pixels: u32) -> bool {
        use kition_photo_geom::TILE_SIZE;
        let mut tiles = (pixels / TILE_SIZE.pow(2).cast_unsigned()).max(1);
        while tiles > 0 && self.at.1 < self.area.y1 {
            // As many tiles of this row of them as there are, and as were asked for.
            let (x, y) = self.at;
            let left = (self.area.x1 - x).cast_unsigned().div_ceil(TILE_SIZE.cast_unsigned());
            let run = tiles.min(left);
            let end = x.saturating_add(run.cast_signed() * TILE_SIZE);
            let area = Rect::new(x, y, end, y.saturating_add(TILE_SIZE)).intersect(&self.area);
            adjust_area(&mut self.surface, area, &self.adj, self.selection.as_ref(), self.mode);
            tiles -= run;
            let first = self.area.x0.div_euclid(TILE_SIZE) * TILE_SIZE;
            self.at = if run == left { (first, y.saturating_add(TILE_SIZE)) } else { (end, y) };
        }
        self.at.1 < self.area.y1
    }

    /// The surface with the tiles adjusted so far.
    pub fn done(self) -> Surface {
        self.surface
    }
}

/// Adjusts the pixels of `s` in `r`.
fn adjust_area(s: &mut Surface, r: Rect, adj: &Adjustment, selection: Option<&Surface>, mode: kition_photo_color::ColorMode) {
    use rayon::prelude::*;
    if r.is_empty() {
        return;
    }
    let fmt = s.format();
    let table = byte_table(&fmt, adj, mode);
    let done: Vec<_> = s
        .take_tiles(r)
        .into_par_iter()
        .flat_map_iter(|(tc, tile)| {
            let area = tc.rect().intersect(&r);
            match coverage(selection, area) {
                // Nothing of this tile is selected: it stays the very same tile.
                Coverage::None => return vec![(tc, tile)],
                Coverage::Full => {
                    if let Some(table) = &table {
                        return vec![(tc, mapped(tile, area.translate(-tc.rect().x0, -tc.rect().y0), table, fmt.alpha))];
                    }
                }
                Coverage::Partial => {}
            }
            // A one-tile surface, so `adjusted` reads and writes this tile only.
            let mut one = Surface::new(fmt);
            one.put_tiles([(tc, tile)]);
            let tr = tc.rect().intersect(&r);
            let out = adjusted(&one, tr, adj, selection, mode);
            one.write_region(tr, &out);
            one.take_tiles(tc.rect())
        })
        .collect();
    s.put_tiles(done);
}

/// How much of an area the selection covers.
#[derive(PartialEq, Eq)]
enum Coverage {
    None,
    Partial,
    Full,
}

fn coverage(selection: Option<&Surface>, area: Rect) -> Coverage {
    let Some(sel) = selection else { return Coverage::Full };
    if area.is_empty() {
        return Coverage::None;
    }
    let mut row = vec![0.0f32; area.width() as usize];
    let (mut none, mut full) = (true, true);
    for y in area.y0..area.y1 {
        sel.sample_row_strided(y, area.x0, 1, 0, &mut row);
        for k in &row {
            none &= *k == 0.0;
            full &= *k == 1.0;
        }
        if !none && !full {
            return Coverage::Partial;
        }
    }
    if none { Coverage::None } else { Coverage::Full }
}

/// What `adj` makes of each value of each channel of an 8-bit RGB surface, when it maps them one by
/// one ([`adjust::per_channel`]): taken from [`adjusted`] itself, so the bytes are the ones it writes.
fn byte_table(fmt: &kition_photo_color::PixelFormat, adj: &Adjustment, mode: kition_photo_color::ColorMode) -> Option<[[u8; 256]; 3]> {
    use kition_photo_color::{ColorMode, SampleType};
    if fmt.mode != ColorMode::Rgb || fmt.sample != SampleType::U8 || !adjust::per_channel(adj) {
        return None;
    }
    let n = fmt.channels();
    let strip = Rect::from_xywh(0, 0, 256, 1);
    let bytes: Vec<u8> = (0..=255u8).flat_map(|v| [v, v, v, 255].into_iter().take(n)).collect();
    let values = adjusted(&Surface::from_interleaved(*fmt, strip, &bytes), strip, adj, None, mode);
    let mut out = Surface::new(*fmt);
    out.write_region(strip, &values);
    let done = out.to_interleaved(strip);
    let mut table = [[0u8; 256]; 3];
    for (value, px) in done.chunks_exact(n).enumerate() {
        for (channel, byte) in table.iter_mut().zip(px) {
            channel[value] = *byte;
        }
    }
    Some(table)
}

/// `tile`, 8-bit RGB with or without alpha, through `table` over `area` (the tile's own pixels,
/// from its corner); fully transparent pixels stay as they are.
fn mapped(
    mut tile: std::sync::Arc<kition_photo_raster::Tile>,
    area: Rect,
    table: &[[u8; 256]; 3],
    alpha: bool,
) -> std::sync::Arc<kition_photo_raster::Tile> {
    let bpp = if alpha { 4 } else { 3 };
    let row_bytes = kition_photo_geom::TILE_SIZE as usize * bpp;
    let bytes = std::sync::Arc::make_mut(&mut tile).bytes_mut();
    for row in bytes.chunks_exact_mut(row_bytes).skip(area.y0 as usize).take(area.height() as usize) {
        let row = &mut row[area.x0 as usize * bpp..area.x1 as usize * bpp];
        if alpha {
            for px in row.as_chunks_mut::<4>().0 {
                if px[3] != 0 {
                    for (byte, channel) in px.iter_mut().zip(table) {
                        *byte = channel[usize::from(*byte)];
                    }
                }
            }
        } else {
            for px in row.as_chunks_mut::<3>().0 {
                for (byte, channel) in px.iter_mut().zip(table) {
                    *byte = channel[usize::from(*byte)];
                }
            }
        }
    }
    tile
}

#[cfg(test)]
#[path = "pixels_tests.rs"]
mod tests;

/// Applies `adj` to a layer mask through the selection. Untouched mask pixels count (they read as
/// the mask's default value), and without a selection the default changes too, since a mask
/// reaches past the canvas: Invert turns a reveal-all mask into a hide-all one.
pub fn adjust_mask(s: &mut Surface, adj: &Adjustment, selection: Option<&Surface>) {
    let mode = kition_photo_color::ColorMode::Grayscale;
    if let Some(sel) = selection {
        let r = sel.content_bounds();
        if !r.is_empty() {
            let out = adjusted(s, r, adj, Some(sel), mode);
            s.write_region(r, &out);
            s.prune();
        }
        return;
    }
    let fmt = s.format();
    let unit = Rect::from_xywh(0, 0, 1, 1);
    let mut out = Surface::with_default(fmt, &adjusted(&Surface::with_default(fmt, &s.default_pixel()), unit, adj, None, mode));
    let r = s.tile_bounds();
    if !r.is_empty() {
        out.write_region(r, &adjusted(s, r, adj, None, mode));
    }
    out.prune();
    *s = out;
}

/// `s`'s pixels over `r` (untouched ones included) with `adj` applied through the selection, encoded.
fn adjusted(s: &Surface, r: Rect, adj: &Adjustment, selection: Option<&Surface>, mode: kition_photo_color::ColorMode) -> Vec<f32> {
    let fmt = s.format();
    let n = fmt.channels();
    let w = r.width() as usize;
    let mut buf = Buffer::transparent(r);
    s.read_rgba_into(r, &mut buf.px);
    let orig = buf.px.clone();
    // 32-bit documents get the float behaviour of an adjustment layer there (Levels doesn't clip);
    // integer depths keep the unrounded, clipped curves.
    let depth = (fmt.sample == kition_photo_color::SampleType::F32).then_some(fmt.sample);
    adjust::apply_depth(adj, &mut buf, adjust::Transfer::for_document(mode, fmt.sample), depth);
    let Some(sel) = selection else {
        let mut out = vec![0.0f32; buf.px.len() * n];
        for ((a, o), out) in buf.px.iter().zip(&orig).zip(out.chunks_exact_mut(n)) {
            // As the mix below with everything selected, to the last bit.
            kition_photo_raster::from_rgba_into(&fmt, std::array::from_fn(|c| o[c] + (a[c] - o[c])), out);
        }
        return out;
    };
    // Unselected pixels keep their own samples: CMYK and Lab ones would come back from RGB changed.
    let mut out = s.read_region(r);
    let mut k = vec![0.0f32; w];
    for (((y, row), orig), out) in (r.y0..r.y1).zip(buf.px.chunks_exact(w)).zip(orig.chunks_exact(w)).zip(out.chunks_exact_mut(w * n)) {
        sel.sample_row_strided(y, r.x0, 1, 0, &mut k);
        for (((a, o), k), out) in row.iter().zip(orig).zip(&k).zip(out.chunks_exact_mut(n)) {
            if *k != 0.0 {
                let mixed: [f32; 4] = std::array::from_fn(|c| o[c] + (a[c] - o[c]) * k);
                kition_photo_raster::from_rgba_into(&fmt, mixed, out);
            }
        }
    }
    out
}

/// Fill (respecting selection coverage) with a straight RGBA colour.
pub fn fill_surface(s: &mut Surface, area: Rect, color: [f32; 4], selection: Option<&Surface>, lock_transparency: bool) {
    let fmt = s.format();
    let n = fmt.channels();
    let mut region = s.read_region(area);
    let w = area.width() as usize;
    for (i, px) in region.chunks_exact_mut(n).enumerate() {
        let x = area.x0 + (i % w) as i32;
        let y = area.y0 + (i / w) as i32;
        let k = selection.map_or(1.0, |sel| sel.sample_channel(x, y, 0));
        if k <= 0.0 {
            continue;
        }
        let d = to_rgba(&fmt, px);
        let sa = color[3] * k;
        let oa = sa + d[3] * (1.0 - sa);
        let mut o = [0.0f32; 4];
        if oa > 0.0 {
            for c in 0..3 {
                o[c] = (color[c] * sa + d[c] * d[3] * (1.0 - sa)) / oa;
            }
        }
        o[3] = if lock_transparency { d[3] } else { oa };
        let mut enc = [0.0f32; 8];
        kition_photo_raster::from_rgba_into(&fmt, o, &mut enc);
        px.copy_from_slice(&enc[..n]);
    }
    s.write_region(area, &region);
}

/// Clear pixels (make transparent) within the selection.
pub fn clear_surface(s: &mut Surface, area: Rect, selection: Option<&Surface>) {
    let fmt = s.format();
    let n = fmt.channels();
    if !fmt.alpha {
        return;
    }
    let mut region = s.read_region(area);
    let w = area.width() as usize;
    for (i, px) in region.chunks_exact_mut(n).enumerate() {
        let k = selection.map_or(1.0, |sel| sel.sample_channel(area.x0 + (i % w) as i32, area.y0 + (i / w) as i32, 0));
        px[n - 1] *= 1.0 - k;
        // Fully cleared pixels become the empty pixel, so bounds and tile pruning see them as gone.
        if px[n - 1] <= 0.0 {
            px.fill(0.0);
        }
    }
    s.write_region(area, &region);
    s.prune();
}

/// Remap a surface through a pixel-coordinate mapping (used for flips/rotations).
pub fn remap_surface(s: &Surface, map: impl Fn(i32, i32) -> (i32, i32)) -> Surface {
    let r = s.content_bounds();
    let mut out = Surface::with_default(s.format(), &s.default_pixel());
    let n = s.channels();
    let raw = s.read_region(r);
    let w = r.width() as usize;
    for (i, px) in raw.chunks_exact(n).enumerate() {
        let (x, y) = (r.x0 + (i % w) as i32, r.y0 + (i / w) as i32);
        let (nx, ny) = map(x, y);
        out.write_pixel(nx, ny, px);
    }
    out
}

/// Merge `upper` onto `lower` producing a raster layer (Layer → Merge Down).
pub fn merge_down(doc: &Document, lower: &Layer, upper: &Layer) -> Layer {
    let doc_bounds = doc.bounds();
    let format = doc.pixel_format();
    let area = [lower, upper].iter().map(|l| l.surface().map(|s| s.content_bounds()).unwrap_or(doc_bounds)).fold(Rect::EMPTY, |a, b| a.union(&b));
    let stack = vec![lower.clone(), upper.clone()];
    let mut tmp = doc.clone();
    tmp.layers = stack;
    let buf = kition_photo_compose::render(&tmp, area);
    let mut s = Surface::new(format);
    let data: Vec<f32> = buf.px.iter().flat_map(|p| from_rgba(&format, *p)).collect();
    if !area.is_empty() {
        s.write_region(area, &data);
        s.prune();
    }
    let mut merged = Layer::new(lower.name.clone(), LayerContent::Raster(s));
    merged.id = lower.id;
    merged.blend = lower.blend;
    merged.opacity = 1.0;
    merged
}
