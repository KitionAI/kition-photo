//! Saliency and luminance variance on a bounded preview.
use kition_photo_algo::segment::{ImageSampler, RgbImage, components, subject::select_subject};
use kition_photo_geom::Rect;
use kition_photo_raster::Surface;

pub(super) fn thumbnail(surface: &Surface, rect: Rect, max_side: u32) -> RgbImage {
    let step = rect.width().max(rect.height()).div_ceil(max_side).max(1);
    let w = rect.width().div_ceil(step).max(1) as usize;
    let h = rect.height().div_ceil(step).max(1) as usize;
    RgbImage::from_fn(w, h, |x, y| {
        let x = rect.x0 + ((x as f64 + 0.5) * f64::from(rect.width()) / w as f64) as i32;
        let y = rect.y0 + ((y as f64 + 0.5) * f64::from(rect.height()) / h as f64) as i32;
        let [r, g, b, a] = surface.rgba(x, y);
        [r, g, b].map(|v| v * a + 0.5 * (1.0 - a))
    })
}

fn subject_boxes(img: &RgbImage) -> Vec<Rect> {
    let bounds = Rect::new(0, 0, img.w as i32, img.h as i32);
    let Some(region) = select_subject(&ImageSampler { img, origin: (0, 0) }, bounds) else { return Vec::new() };
    let w = region.bbox.width() as usize;
    let mask = region.mask.iter().map(|v| *v > 0).collect::<Vec<_>>();
    let (labels, sizes) = components(&mask, w, region.bbox.height() as usize);
    let mut boxes = vec![Rect::EMPTY; sizes.len()];
    for (i, label) in labels.into_iter().enumerate().filter(|(_, l)| *l != 0) {
        let x = region.bbox.x0 + (i % w) as i32;
        let y = region.bbox.y0 + (i / w) as i32;
        let r = &mut boxes[label as usize];
        *r = r.union(&Rect::new(x, y, x + 1, y + 1));
    }
    boxes.into_iter().skip(1).collect()
}

pub(super) fn source_subjects(surface: &Surface, source: Rect) -> Vec<Rect> {
    let boxes_at = |size| {
        let img = thumbnail(surface, source, size);
        subject_boxes(&img).into_iter().map(|r| project(r, &img, source)).collect::<Vec<_>>()
    };
    let mut subjects = boxes_at(96);
    // A coarse mask can lose narrow extremities where they blend into the background.
    // Refine separated objects at a second scale while retaining the coarse silhouette.
    if subjects.len() > 1 && source.width().max(source.height()) > 96 {
        let fine = boxes_at(192);
        for subject in &mut subjects {
            if let Some(r) = fine.iter().max_by_key(|r| subject.intersect(r).size().area()) {
                let overlap = subject.intersect(r).size().area();
                if 2 * overlap >= subject.size().area().max(r.size().area()) {
                    *subject = subject.union(r);
                }
            }
        }
    }
    subjects
}

pub(super) fn project(r: Rect, img: &RgbImage, target: Rect) -> Rect {
    if r.is_empty() {
        return Rect::EMPTY;
    }
    let x = |v| target.x0 + (f64::from(v) * f64::from(target.width()) / img.w as f64).round() as i32;
    let y = |v| target.y0 + (f64::from(v) * f64::from(target.height()) / img.h as f64).round() as i32;
    Rect::new(x(r.x0), y(r.y0), x(r.x1), y(r.y1))
}

pub(super) fn quiet_block(img: &RgbImage, subjects: &[Rect]) -> Rect {
    let (w, h) = (img.w as i32, img.h as i32);
    let mut best = (f64::NEG_INFINITY, Rect::EMPTY);
    for wf in [1.0, 0.84, 0.64, 0.46] {
        for hf in [0.48, 0.4, 0.32, 0.24] {
            let bw = (f64::from(w) * wf).round().max(1.0) as i32;
            let bh = (f64::from(h) * hf).round().max(1.0) as i32;
            for row in 0..=6 {
                for col in 0..=4 {
                    let x = (w - bw) * col / 4;
                    let y = (h - bh) * row / 6;
                    let r = Rect::new(x, y, x + bw, y + bh);
                    if subjects.iter().any(|s| !r.intersect(s).is_empty()) {
                        continue;
                    }
                    let mut sum = 0.0;
                    let mut squares = 0.0;
                    for iy in (r.y0..r.y1).step_by(3) {
                        for ix in (r.x0..r.x1).step_by(3) {
                            let [r, g, b] = img.at(ix as usize, iy as usize);
                            let lum = f64::from(0.2126 * r + 0.7152 * g + 0.0722 * b);
                            sum += lum;
                            squares += lum * lum;
                        }
                    }
                    let n = f64::from((bw + 2) / 3 * ((bh + 2) / 3));
                    let deviation = (squares / n - (sum / n).powi(2)).max(0.0).sqrt();
                    let score = wf * hf - deviation * 0.9;
                    if score > best.0 {
                        best = (score, r)
                    }
                }
            }
        }
    }
    best.1
}
