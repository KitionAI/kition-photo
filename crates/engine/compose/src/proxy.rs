//! Downsampled proxy documents: every pixel surface scaled down by an integer factor `k`, so a
//! composite of the proxy approximates the document's composite at 1/k resolution for ~1/k² of
//! the work. Used for interactive previews and for thumbnails of large documents (navigator,
//! channel thumbnails, histograms, file previews), where a full-resolution composite of a 200 MP
//! document would cost seconds and gigabytes.

use kition_photo_doc::{Document, Layer, LayerContent, Size};
use kition_photo_geom::Rect;
use kition_photo_raster::Surface;

/// Nearest-neighbour downsample of a surface by integer factor `k` (document coordinates / k).
pub fn downsample(s: &Surface, k: u32) -> Surface {
    let mut out = Surface::with_default(s.format(), &s.default_pixel());
    let b = s.content_bounds();
    if b.is_empty() || k <= 1 {
        return if k <= 1 { s.clone() } else { out };
    }
    // Surfaces span at most ±2^30 px; larger factors reduce everything to one pixel anyway.
    let k = k.min(1 << 20) as i32;
    let bpp = s.format().bytes_per_pixel();
    let (x0, x1) = (b.x0.div_euclid(k), b.x1.div_euclid(k) + i32::from(b.x1.rem_euclid(k) != 0));
    let (y0, y1) = (b.y0.div_euclid(k), b.y1.div_euclid(k) + i32::from(b.y1.rem_euclid(k) != 0));
    let w = (x1 - x0).max(0) as usize;
    let mut row = vec![0u8; w * bpp];
    for oy in y0..y1 {
        let src = s.to_interleaved(Rect::new(x0 * k, oy * k, x1 * k, oy * k + 1));
        for (i, px) in row.chunks_exact_mut(bpp).enumerate() {
            px.copy_from_slice(&src[i * k as usize * bpp..(i * k as usize + 1) * bpp]);
        }
        out.write_interleaved(Rect::new(x0, oy, x1, oy + 1), &row);
    }
    out
}

/// `s` at 1/`k` of its size, each pixel the mean of the `k` x `k` block it stands for (weighted by
/// the pixels' alpha), as the reduced canvas shows it. A block over the edge of `canvas` is the
/// mean of its pixels inside, so what reaches the edge keeps it.
pub fn averaged(s: &Surface, k: u32, canvas: Rect) -> Surface {
    let content = s.content_bounds();
    if k <= 1 {
        return s.clone();
    }
    let format = s.format();
    let mut out = Surface::with_default(format, &s.default_pixel());
    if content.is_empty() {
        return out;
    }
    // Surfaces span at most ±2^30 px; larger factors reduce everything to one pixel anyway.
    let k = k.min(1 << 20) as i32;
    let up = |v: i32| v.div_euclid(k) + i32::from(v.rem_euclid(k) != 0);
    let area = Rect::new(content.x0.div_euclid(k), content.y0.div_euclid(k), up(content.x1), up(content.y1));
    // The source columns (or rows) of output position `v`.
    let span = |v: i32, lo: i32, hi: i32| {
        let (a, z) = (v * k, v * k + k);
        if a < hi && z > lo { (a.max(lo), z.min(hi)) } else { (a, z) }
    };
    let n = format.channels();
    let columns: Vec<(usize, usize)> = (area.x0..area.x1)
        .map(|x| {
            let (a, z) = span(x, canvas.x0, canvas.x1);
            ((a - area.x0 * k) as usize, (z - area.x0 * k) as usize)
        })
        .collect();
    let mut source = Vec::new();
    let mut sums = vec![0.0f32; columns.len() * n];
    for y in area.y0..area.y1 {
        let (y0, y1) = span(y, canvas.y0, canvas.y1);
        let rows = Rect::new(area.x0 * k, y0, area.x1 * k, y1);
        s.read_region_into(rows, &mut source);
        sums.fill(0.0);
        for row in source.chunks_exact(rows.width() as usize * n) {
            for ((a, z), sum) in columns.iter().zip(sums.chunks_exact_mut(n)) {
                if let (true, Ok(sum)) = (format.alpha, <&mut [f32; 4]>::try_from(&mut *sum)) {
                    for px in row[a * n..z * n].as_chunks::<4>().0 {
                        let weighted = [px[0] * px[3], px[1] * px[3], px[2] * px[3], px[3]];
                        for (sum, v) in sum.iter_mut().zip(weighted) {
                            *sum += v;
                        }
                    }
                } else if format.alpha {
                    for px in row[a * n..z * n].chunks_exact(n) {
                        let alpha = px[n - 1];
                        for (sum, v) in sum[..n - 1].iter_mut().zip(px) {
                            *sum += v * alpha;
                        }
                        sum[n - 1] += alpha;
                    }
                } else {
                    for px in row[a * n..z * n].chunks_exact(n) {
                        for (sum, v) in sum.iter_mut().zip(px) {
                            *sum += v;
                        }
                    }
                }
            }
        }
        for ((a, z), sum) in columns.iter().zip(sums.chunks_exact_mut(n)) {
            let count = ((z - a) as i32 * (y1 - y0)) as f32;
            if format.alpha {
                let alpha = sum[n - 1];
                let colors = &mut sum[..n - 1];
                colors.iter_mut().for_each(|v| *v = if alpha > 0.0 { *v / alpha } else { 0.0 });
                sum[n - 1] = alpha / count;
            } else {
                sum.iter_mut().for_each(|v| *v /= count);
            }
        }
        out.write_region(Rect::new(area.x0, y, area.x1, y + 1), &sums);
    }
    out
}

fn shrink_layer(l: &mut Layer, k: u32) {
    if let Some(m) = &mut l.mask {
        m.surface = downsample(&m.surface, k);
    }
    if let Some(fc) = &mut l.fill_cache {
        fc.surface = downsample(&fc.surface, k);
    }
    match &mut l.content {
        LayerContent::Raster(s) => *s = downsample(s, k),
        LayerContent::Group(g) => {
            if let Some(ab) = &mut g.artboard {
                let divisor = i64::from(k);
                // Pixel x samples source x*k: both half-open edges round up, including negatives.
                let edge = |v: i32| {
                    let v = i64::from(v);
                    (v.div_euclid(divisor) + i64::from(v.rem_euclid(divisor) != 0)) as i32
                };
                ab.rect = Rect::new(edge(ab.rect.x0), edge(ab.rect.y0), edge(ab.rect.x1), edge(ab.rect.y1));
            }
            for c in &mut g.children {
                shrink_layer(c, k);
            }
        }
        LayerContent::Text(t) => t.cache = t.cache.as_ref().map(|s| downsample(s, k)),
        LayerContent::Shape(sh) => sh.cache = sh.cache.as_ref().map(|s| downsample(s, k)),
        LayerContent::Smart(so) => so.cache = so.cache.as_ref().map(|s| downsample(s, k)),
        LayerContent::Adjustment(_) | LayerContent::Fill(_) => {}
    }
}

/// A copy of `doc` scaled down by `k` (same layer ids, so adjustments can be swapped in). The
/// selection scales with it, so a filter previewed on the proxy stays inside the (feathered)
/// selection exactly as the full-size result does.
pub fn proxy_document(doc: &Document, k: u32) -> Document {
    let mut p = doc.clone();
    if k <= 1 {
        return p;
    }
    p.size = Size::new(doc.size.width.div_ceil(k), doc.size.height.div_ceil(k));
    for l in &mut p.layers {
        shrink_layer(l, k);
    }
    // Spot channels are printed under Multichannel composites.
    for c in &mut p.channels {
        c.surface = downsample(&c.surface, k);
    }
    p.selection = p.selection.as_ref().map(|s| downsample(s, k));
    p
}

/// Whether a proxy composite is a faithful reduction of `doc`: layer effects (whose sizes are in
/// document pixels) and vector masks (paths in document coordinates) would not scale with it.
pub fn proxy_faithful(doc: &Document) -> bool {
    doc.walk().iter().all(|(_, _, l)| !crate::effects::has_effects(l) && l.vector_mask.as_ref().is_none_or(|v| !v.enabled))
}

#[cfg(test)]
mod tests {
    use super::*;
    use kition_photo_color::{Color, ColorMode, PixelFormat, SampleType};

    #[test]
    fn downsample_picks_every_kth_pixel() {
        let mut s = Surface::new(PixelFormat::RGBA8);
        s.fill_rect(Rect::new(0, 0, 8, 8), &[1.0, 0.0, 0.0, 1.0]);
        s.write_pixel(4, 4, &[0.0, 0.0, 1.0, 1.0]);
        let d = downsample(&s, 4);
        assert_eq!(d.pixel(0, 0), vec![1.0, 0.0, 0.0, 1.0]);
        assert_eq!(d.pixel(1, 1), vec![0.0, 0.0, 1.0, 1.0]);
        assert_eq!(d.pixel(2, 2)[3], 0.0);
    }

    #[test]
    fn downsample_handles_negative_coordinates() {
        let mut s = Surface::new(PixelFormat::RGBA8);
        s.fill_rect(Rect::new(-8, -8, 0, 0), &[0.0, 1.0, 0.0, 1.0]);
        let d = downsample(&s, 4);
        assert_eq!(d.pixel(-1, -1), vec![0.0, 1.0, 0.0, 1.0]);
        assert_eq!(d.pixel(0, 0)[3], 0.0);
    }

    #[test]
    fn averaged_takes_the_mean_of_each_block() {
        let canvas = Rect::new(0, 0, 7, 4);
        let mut s = Surface::new(PixelFormat::RGBA32F);
        s.fill_rect(Rect::new(0, 0, 7, 4), &[1.0, 0.0, 0.5, 1.0]);
        s.write_pixel(1, 0, &[0.0, 0.0, 0.5, 1.0]);
        s.write_pixel(4, 0, &[0.0, 1.0, 0.0, 0.0]);
        let d = averaged(&s, 2, canvas);
        assert_eq!(d.content_bounds(), Rect::new(0, 0, 4, 2));
        assert_eq!(d.pixel(0, 0), vec![0.75, 0.0, 0.5, 1.0]);
        // A transparent pixel adds no color, only less alpha.
        assert_eq!(d.pixel(2, 0), vec![1.0, 0.0, 0.5, 0.75]);
        // The last column's blocks reach past the canvas: only the pixels inside count.
        assert_eq!(d.pixel(3, 1), vec![1.0, 0.0, 0.5, 1.0]);
        let mut gray = Surface::with_default(PixelFormat::GRAY8, &[1.0]);
        gray.fill_rect(Rect::new(-4, 0, 0, 4), &[0.0]);
        let gray = averaged(&gray, 4, canvas);
        assert_eq!((gray.pixel(-1, 0), gray.pixel(0, 0)), (vec![0.0], vec![1.0]));
    }

    #[test]
    fn proxy_keeps_structure_and_ids() {
        let doc = Document::with_background("d", Size::new(4000, 3000), ColorMode::Rgb, SampleType::U8, Color::WHITE);
        let p = proxy_document(&doc, 4);
        assert_eq!((p.size.width, p.size.height), (1000, 750));
        assert_eq!(p.layers[0].id, doc.layers[0].id);
        assert_eq!(p.layers[0].surface().unwrap().pixel(999, 749), vec![1.0; 4]);
        assert!(proxy_faithful(&doc));
    }

    #[test]
    fn proxy_scales_the_selection() {
        let mut doc = Document::with_background("d", Size::new(64, 64), ColorMode::Rgb, SampleType::U8, Color::WHITE);
        let mut sel = Surface::new(PixelFormat::GRAY8);
        sel.fill_rect(Rect::new(0, 0, 32, 64), &[1.0]);
        doc.selection = Some(sel);
        let p = proxy_document(&doc, 4);
        let s = p.selection.as_ref().expect("selection kept");
        assert_eq!((s.pixel(7, 15)[0], s.pixel(8, 0)[0]), (1.0, 0.0));
        assert!(proxy_document(&Document::new("n", Size::new(8, 8), ColorMode::Rgb, SampleType::U8), 4).selection.is_none());
    }
}
