//! Source-pixel to canvas-pixel placement. Only cover can crop, at its minimum uniform scale.
use kition_photo_geom::{Affine, Rect, Size};

use crate::{EngineError, Result};

pub(super) struct Placement {
    pub transform: Affine,
    pub band: bool,
}

pub(super) fn mapped(r: Rect, transform: Affine) -> Rect {
    if r.is_empty() {
        return Rect::EMPTY;
    }
    let [k, _, _, s, dx, dy] = transform.m;
    Rect::new(
        (f64::from(r.x0) * k + dx).floor() as i32,
        (f64::from(r.y0) * s + dy).floor() as i32,
        (f64::from(r.x1) * k + dx).ceil() as i32,
        (f64::from(r.y1) * s + dy).ceil() as i32,
    )
}

fn checked_transform(k: f64, dx: f64, dy: f64, source: Rect) -> Result<Affine> {
    // Object layer caches also store pixels outside the canvas.
    if !(k > 0.0 && k.is_finite()) || (f64::from(source.width()) * k).ceil() * (f64::from(source.height()) * k).ceil() > 64.0 * 1024.0 * 1024.0 {
        return Err(EngineError::Other("Photo placement exceeds the 64 megapixel resampling budget".into()));
    }
    Ok(Affine { m: [k, 0., 0., k, dx, dy] })
}

fn cover_transform(source: Rect, target: Size, subject: Rect) -> Affine {
    let (tw, th) = (f64::from(target.width), f64::from(target.height));
    let (sw, sh) = (f64::from(source.width()), f64::from(source.height()));
    let k = (tw / sw).max(th / sh);
    let focus = if subject.is_empty() { source } else { subject };
    let offset = |lo, hi, source: f64, target: f64| {
        (target / 2.0 - (f64::from(lo) + f64::from(hi)) * 0.5 * k).round().clamp((target - source * k).min(0.0), 0.0)
    };
    Affine { m: [k, 0., 0., k, offset(focus.x0, focus.x1, sw, tw), offset(focus.y0, focus.y1, sh, th)] }
}

pub(super) fn cover(source: Rect, target: Size, subject: Rect) -> Result<Affine> {
    let [k, _, _, _, x, y] = cover_transform(source, target, subject).m;
    checked_transform(k, x, y, source)
}

pub(super) fn side_field(source: Size, target: Size) -> bool {
    target.width > target.height && f64::from(source.width) / f64::from(source.height) <= f64::from(target.width) / f64::from(target.height)
}

pub(super) fn choose(source: Rect, target: Size, subject: Rect, layout: &str) -> Result<Placement> {
    let (tw, th) = (f64::from(target.width), f64::from(target.height));
    let (sw, sh) = (f64::from(source.width()), f64::from(source.height()));
    let transform = cover_transform(source, target, subject);
    let cover_scale = transform.m[0];
    let contain_scale = (tw / sw).min(th / sh);
    let canvas = Rect::from_size(target);
    let margin = (tw.min(th) * 0.04).ceil() as i32;
    let covered_subject = mapped(subject, transform);
    // At matching aspect ratios cover retains the original framing, including subjects
    // already touching a source edge. Apply the crop margin only when pixels are lost.
    let safe = canvas.contains_rect(&mapped(source, transform)) || canvas.inflate(-margin).contains_rect(&covered_subject);
    let band = match layout {
        "band" => true,
        "auto" | "minimal" => cover_scale > 1.3 * contain_scale || !safe,
        "full-bleed" if !safe => {
            return Err(EngineError::Other("Full-bleed needs more room around the subject. Choose band or auto.".into()));
        }
        "full-bleed" => false,
        _ => return Err(EngineError::Other("layout must be auto, band, full-bleed or minimal".into())),
    };
    if !band {
        return cover(source, target, subject).map(|transform| Placement { transform, band });
    }

    let side = side_field(source.size(), target);
    let fit = |inset: f64| {
        let (w, h) = if side { (tw * 0.49, th) } else { (tw, th * 0.52) };
        let k = ((w - 2. * inset).max(1.) / sw).min((h - 2. * inset).max(1.) / sh);
        let (x, y) =
            if side { (inset + (w - 2. * inset - sw * k).max(0.) / 2., (th - sh * k) / 2.) } else { ((tw - sw * k) / 2., (th - sh * k) * 0.24) };
        Affine { m: [k, 0., 0., k, x.round(), y.round()] }
    };
    let mut transform = fit(0.);
    if !canvas.inflate(-margin).contains_rect(&mapped(subject, transform)) {
        transform = fit(f64::from(margin));
    }
    let [k, _, _, _, x, y] = transform.m;
    checked_transform(k, x, y, source).map(|transform| Placement { transform, band })
}
