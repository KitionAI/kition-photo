//! The field sits over the photograph. A window in its editable mask lets the source
//! show through, so a photograph that already has its own layer mask can keep it.
use super::{Document, EngineError, Layer, LayerContent, LayerId, Rect, Result, Surface, set_tag, tag};
use kition_photo_color::Color;
use kition_photo_doc::{GradientStyle, LayerFill, LayerMask};

pub(super) fn field(doc: &Document, photo: LayerId) -> Option<&Layer> {
    let path = doc.path_of(photo)?;
    let (index, parent) = path.split_last()?;
    let siblings = if parent.is_empty() { &doc.layers } else { doc.layer_at(parent)?.children()? };
    siblings.get(*index + 1).filter(|l| tag(l, b"kBnd").is_some()).or_else(|| {
        // Earlier documents put an unmasked solid field directly below the photograph.
        index.checked_sub(1).and_then(|i| siblings.get(i)).filter(|l| tag(l, b"kFld").is_some() && tag(l, b"kBnd").is_none())
    })
}

// Average a shallow strip at either end of the photograph, weighting transparent pixels by coverage.
fn edge(surface: &Surface, photo: Rect, side: bool, end: bool) -> [f32; 3] {
    let (along, across) = if side { (photo.height(), photo.width()) } else { (photo.width(), photo.height()) };
    let count = along.clamp(1, 64);
    let mut sum = [0.0; 3];
    let mut total = 0.0;
    for i in 0..count {
        let at = ((f64::from(i) + 0.5) * f64::from(along) / f64::from(count)) as i32;
        for j in 0..4 {
            let depth = ((j as f32 + 0.5) * across as f32 * 0.01) as i32;
            let from_edge = if end { across as i32 - 1 - depth } else { depth };
            let (x, y) = if side { (from_edge, at) } else { (at, from_edge) };
            let [r, g, b, a] = surface.rgba(photo.x0 + x, photo.y0 + y);
            for (channel, v) in sum.iter_mut().zip([r, g, b]) {
                *channel += v * a;
            }
            total += a;
        }
    }
    sum.map(|v| (v / total.max(0.001_f32)).clamp(0., 1.))
}

fn tint(rgb: [f32; 3], exposure: f32) -> Color {
    let [r, g, b] = rgb.map(|v| (v * exposure + 0.012).min(1.0));
    Color::rgb(r, g, b)
}

fn gradient(canvas: Rect, photo: Rect, side: bool, start: [f32; 3], end: [f32; 3]) -> LayerFill {
    let (lo, hi, length) = if side { (photo.x0, photo.x1, canvas.x1) } else { (photo.y0, photo.y1, canvas.y1) };
    let mut stops = Vec::new();
    if lo > 0 {
        stops.push((0., tint(start, 0.32)));
    }
    stops.push((lo as f32 / length as f32, tint(start, 0.90)));
    stops.push((hi as f32 / length as f32, tint(end, 0.90)));
    if hi < length {
        stops.push((1., tint(end, 0.28)));
    }
    LayerFill::gradient(stops, if side { 0. } else { 90. }, 1., GradientStyle::Linear, false)
}

fn window(canvas: Rect, photo: Rect) -> LayerMask {
    let mut mask = LayerMask::reveal_all();
    let fade = (photo.width().min(photo.height()) as f32 * 0.095).max(1.);
    let distance = |at: i32, lo: i32, hi: i32, limit: i32| {
        let a = if lo > 0 { (at - lo) as f32 } else { fade };
        let b = if hi < limit { (hi - 1 - at) as f32 } else { fade };
        (a.min(b) / fade).clamp(0., 1.)
    };
    let columns: Vec<_> = (photo.x0..photo.x1).map(|x| distance(x, photo.x0, photo.x1, canvas.x1)).collect();
    let mut line = vec![0.; columns.len()];
    for y in photo.y0..photo.y1 {
        let vertical = distance(y, photo.y0, photo.y1, canvas.y1);
        for (value, &horizontal) in line.iter_mut().zip(&columns) {
            let t = vertical * horizontal;
            *value = 1. - t * t * (3. - 2. * t);
        }
        mask.surface.write_region(Rect::new(photo.x0, y, photo.x1, y + 1), &line);
    }
    mask
}

pub(super) fn update(doc: &mut Document, photo_id: LayerId, kind: Option<&str>) -> Result<()> {
    let current = field(doc, photo_id);
    let Some(kind) = kind else {
        if let Some(id) = current.map(|l| l.id) {
            doc.remove(id);
        }
        return Ok(());
    };
    let surface = doc.layer(photo_id).and_then(Layer::surface).ok_or(EngineError::NoLayer(photo_id))?;
    let canvas = doc.bounds();
    let photo = surface.content_bounds().intersect(&canvas);
    if photo.is_empty() {
        return Err(EngineError::Other("The photo has no visible band on the canvas".into()));
    }
    let side = kind == "side";
    let start = edge(surface, photo, side, false);
    let end = edge(surface, photo, side, true);
    let rgb8 = |rgb: [f32; 3]| rgb.map(|v| (v * 255.).round() as u8);
    let geometry =
        format!("{kind} {} {} {} {} {} {} {:?} {:?}", canvas.x1, canvas.y1, photo.x0, photo.y0, photo.x1, photo.y1, rgb8(start), rgb8(end));
    // A typography revision should preserve hand-edited colours and mask strokes.
    if current.is_some_and(|l| tag(l, b"kBnd") == Some(&geometry)) {
        return Ok(());
    }
    let current_id = current.map(|l| l.id);
    let content = LayerContent::Fill(gradient(canvas, photo, side, start, end).in_mode(doc.mode));
    let mut field = match current_id.and_then(|id| doc.remove(id)) {
        Some(mut layer) => {
            layer.content = content;
            layer
        }
        None => Layer::new("Poster atmosphere", content),
    };
    field.mask = Some(window(canvas, photo));
    field.fill_cache = None;
    set_tag(&mut field, *b"kFld", kind);
    set_tag(&mut field, *b"kBnd", &geometry);
    doc.insert_above(Some(photo_id), field);
    Ok(())
}
