//! Image menu: Image Size, Canvas Size, Crop, Trim, Mode (colour model and
//! bit depth) conversions, Duplicate.

use kition_photo_algo::resample::{Resample, crop_surface, resize_surface_in_canvas, resized_bytes, scaled_rect, translate_surface};
use kition_photo_color::{ColorMode, SampleType};
use kition_photo_doc::{Document, Effect, Effects, FxPaint, Layer, LayerContent, Size};
use kition_photo_geom::Rect;
use kition_photo_io::room::{Canvas, LARGEST_RESAMPLE};
use kition_photo_raster::Surface;
use serde_json::{Value, json};

use crate::commands::CommandSpec;
use crate::{EngineError, Result, Session};

fn has_doc(s: &Session) -> std::result::Result<(), String> {
    s.active().map(|_| ()).ok_or_else(|| "no document open".into())
}

/// Applies `f` to every pixel surface of a layer tree: content (raster or
/// cached text/shape/smart pixels), fill caches, and (if `masks`) masks, those of editable filters
/// too.
pub(crate) fn for_each_surface(layers: &mut [Layer], masks: bool, f: &mut dyn FnMut(&mut Surface, bool)) {
    for l in layers {
        if masks && let Some(m) = &mut l.mask {
            f(&mut m.surface, true);
        }
        if let Some(fc) = &mut l.fill_cache {
            f(&mut fc.surface, false);
        }
        match &mut l.content {
            LayerContent::Raster(s) => f(s, false),
            LayerContent::Text(t) => {
                if let Some(c) = &mut t.cache {
                    f(c, false)
                }
            }
            LayerContent::Shape(sh) => {
                if let Some(c) = &mut sh.cache {
                    f(c, false)
                }
            }
            LayerContent::Smart(sm) => {
                if let Some(c) = &mut sm.cache {
                    f(c, false)
                }
                if masks && let Some(m) = &mut sm.filter_mask {
                    f(&mut m.surface, true);
                }
            }
            LayerContent::Group(g) => for_each_surface(&mut g.children, masks, f),
            _ => {}
        }
    }
}

/// Converts every pixel surface of a layer tree (masks included) to `depth`.
pub(crate) fn convert_layers_depth(layers: &mut [Layer], depth: SampleType) {
    for_each_surface(layers, true, &mut |surf, _| {
        let f = surf.format().with_sample(depth);
        *surf = surf.convert(f);
    });
}

pub(crate) fn for_each_layer(layers: &mut [Layer], f: &mut dyn FnMut(&mut Layer)) {
    for l in layers {
        f(l);
        if let Some(ch) = l.children_mut() {
            for_each_layer(ch, f);
        }
    }
}

pub(crate) fn scale_effects(fx: &mut Effects, k: f32) {
    for e in &mut fx.items {
        match e {
            Effect::DropShadow(s) | Effect::InnerShadow(s) => {
                s.distance *= k;
                s.size *= k;
            }
            Effect::OuterGlow(g) | Effect::InnerGlow(g) => g.size *= k,
            Effect::Stroke(s) => s.size *= k,
            Effect::Satin(s) => {
                s.distance *= k;
                s.size *= k;
            }
            Effect::BevelEmboss(b) => {
                b.size *= k;
                b.soften *= k;
            }
            Effect::PatternOverlay { scale, .. } => *scale *= k,
            Effect::GradientOverlay { .. } | Effect::ColorOverlay { .. } => {}
        }
        if let Effect::Stroke(s) = e
            && let FxPaint::Pattern { scale, .. } = &mut s.paint
        {
            *scale *= k;
        }
    }
    // Effects changed: the preserved PSD block no longer applies.
    if k != 1.0 {
        fx.psd_raw = None;
    }
}

fn parse_resample(s: &str) -> Option<Resample> {
    Some(match s {
        "none" => return None,
        "nearest" | "nearestNeighbor" => Resample::Nearest,
        "bilinear" => Resample::Bilinear,
        "lanczos" => Resample::Lanczos,
        "preserveDetails" => Resample::PreserveDetails,
        _ => Resample::Bicubic,
    })
}

/// Image → Image Size.
fn image_size(s: &mut Session, p: &Value) -> Result<Value> {
    let d = s.active().ok_or(EngineError::NoDocument)?;
    let (ow, oh) = (d.doc.size.width, d.doc.size.height);
    let resample = parse_resample(p.get("resample").and_then(Value::as_str).unwrap_or("bicubic"));
    let pw = p.get("width").and_then(Value::as_f64);
    let ph = p.get("height").and_then(Value::as_f64);
    // Missing dimension keeps the aspect ratio.
    let (nw, nh) = match (pw, ph) {
        (Some(w), Some(h)) => (w, h),
        (Some(w), None) => (w, w * oh as f64 / ow.max(1) as f64),
        (None, Some(h)) => (h * ow as f64 / oh.max(1) as f64, h),
        (None, None) => (ow as f64, oh as f64),
    };
    let (nw, nh) = (nw.round().clamp(1.0, 300_000.0) as u32, nh.round().clamp(1.0, 300_000.0) as u32);
    // Each side may reach 300000 px, but the whole canvas has to be one that saves: refused before
    // any of it is allocated.
    if resample.is_some() && (nw, nh) != (ow, oh) {
        let canvas = Canvas::of(&d.doc).sized(Size::new(nw, nh));
        canvas
            .check(LARGEST_RESAMPLE.min(s.largest_block()))
            .map_err(|e| bad("image.imageSize", format!("{e}, or turn Resample off to change only the resolution")))?;
    }
    let dpi = p.get("resolution").and_then(Value::as_f64).map(|v| v as f32);
    let largest_block = s.largest_block();
    s.edit("Image Size", |doc, _| {
        if let Some(r) = dpi {
            doc.resolution_dpi = r.clamp(1.0, 10_000.0);
        }
        let Some(filter) = resample else { return Ok(()) };
        let (sx, sy) = (nw as f64 / ow.max(1) as f64, nh as f64 / oh.max(1) as f64);
        if (sx - 1.0).abs() < 1e-12 && (sy - 1.0).abs() < 1e-12 {
            return Ok(());
        }
        room_for_all(doc, sx, sy, largest_block)?;
        // Content that reaches the canvas edge keeps it: a Background stays opaque to the border.
        let canvas = Rect::new(0, 0, ow as i32, oh as i32);
        for_each_surface(&mut doc.layers, true, &mut |surf, is_mask| {
            *surf = resize_surface_in_canvas(surf, sx, sy, if is_mask { Resample::Bilinear } else { filter }, canvas);
        });
        let k = ((sx + sy) / 2.0) as f32;
        for_each_layer(&mut doc.layers, &mut |l| scale_effects(&mut l.effects, k));
        for ch in doc.channels.iter_mut().chain(doc.quick_mask.as_mut()) {
            ch.surface = resize_surface_in_canvas(&ch.surface, sx, sy, Resample::Bilinear, canvas);
        }
        if let Some(sel) = &doc.selection {
            doc.selection = Some(resize_surface_in_canvas(sel, sx, sy, Resample::Bilinear, canvas));
        }
        // Vector geometry, guides and marks scale with the pixels; vectors re-render sharp.
        crate::canvas_geom::transform_geometry(doc, &kition_photo_geom::Affine { m: [sx, 0.0, 0.0, sy, 0.0, 0.0] });
        doc.size = Size::new(nw, nh);
        crate::canvas_geom::refresh(doc, crate::canvas_geom::Refresh::All);
        Ok(())
    })?;
    // The size the document has now: without resampling `width`/`height` are ignored.
    let size = s.active().ok_or(EngineError::NoDocument)?.doc.size;
    Ok(json!({ "width": size.width, "height": size.height }))
}

/// Refuses to scale `doc` when something that reaches past its canvas would take more than `largest`
/// bytes scaled: the size of the canvas, which was asked for before, says nothing of it.
fn room_for_all(doc: &mut Document, sx: f64, sy: f64, largest: u64) -> Result<()> {
    let canvas = doc.bounds();
    let mut past = None;
    let mut check = |surface: &Surface| {
        let content = surface.content_bounds();
        if past.is_none() && !canvas.contains_rect(&content) && resized_bytes(surface, sx, sy) > largest {
            past = Some(scaled_rect(content, sx, sy));
        }
    };
    doc.channels.iter().chain(doc.quick_mask.as_ref()).for_each(|channel| check(&channel.surface));
    if let Some(selection) = &doc.selection {
        check(selection);
    }
    for_each_surface(&mut doc.layers, true, &mut |surface, _| check(surface));
    let Some(past) = past else { return Ok(()) };
    let (w, h) = (past.width(), past.height());
    Err(bad(
        "image.imageSize",
        format!(
            "a layer or a mask reaches past the canvas and would become {w} x {h} px, {} megapixels, more than there is room for here. Crop the image with its cropped pixels deleted (a type, shape, fill or object layer stays whole: rasterize it first), choose a smaller size, or turn Resample off to change only the resolution",
            u64::from(w) * u64::from(h) / 1_000_000
        ),
    ))
}

fn bad(cmd: &str, msg: impl Into<String>) -> EngineError {
    EngineError::BadParams { cmd: cmd.into(), msg: msg.into() }
}

/// Refuses a call of Image Size, Canvas Size or Fit Image with a side that rounds to no pixel, by
/// the value it got: clamped to 1 px, a size of 0 or less reduced the picture to one pixel and
/// answered success. `Session::dispatch` asks before the call does anything, so that a refused one
/// leaves a floating selection afloat. Without resampling Image Size takes no size, and refuses none.
pub(crate) fn refuse_no_pixel(s: &Session, cmd: &str, p: &Value) -> Result<()> {
    let relative = match cmd {
        "image.imageSize" if p.get("resample").and_then(Value::as_str) == Some("none") => return Ok(()),
        "image.imageSize" | "file.automate.fitImage" => false,
        "image.canvasSize" => p.get("relative").and_then(Value::as_bool).unwrap_or(false),
        _ => return Ok(()),
    };
    let Some(size) = s.active().map(|d| d.doc.size) else { return Ok(()) };
    for (key, now) in [("width", size.width), ("height", size.height)] {
        let Some(given) = p.get(key).and_then(Value::as_f64) else { continue };
        let side = if relative { f64::from(now) + given } else { given };
        if side.round() < 1.0 {
            let of = if relative { format!(" on a side of {now} px") } else { String::new() };
            return Err(bad(cmd, format!("{key}: got {}{of}; the side has to be at least 1 px", p[key])));
        }
    }
    Ok(())
}

/// Moves every surface, channel, selection and guide by `(dx, dy)`.
///
/// Fails, before moving anything, when some pixels would land outside the i32 coordinate
/// range: the surface copy saturates its target rectangle there, which no longer matches
/// the pixel data and panics.
fn translate_doc(doc: &mut Document, cmd: &str, dx: i32, dy: i32) -> Result<()> {
    if dx == 0 && dy == 0 {
        return Ok(());
    }
    let fits = |r: Rect| {
        r.is_empty()
            || (r.x0.checked_add(dx).is_some() && r.x1.checked_add(dx).is_some() && r.y0.checked_add(dy).is_some() && r.y1.checked_add(dy).is_some())
    };
    let mut ok = true;
    for_each_surface(&mut doc.layers, true, &mut |surf, _| ok = ok && fits(surf.content_bounds()));
    ok = ok
        && doc.channels.iter().chain(doc.quick_mask.as_ref()).all(|ch| fits(ch.surface.content_bounds()))
        && doc.selection.as_ref().is_none_or(|sel| fits(sel.content_bounds()));
    if !ok {
        return Err(bad(cmd, format!("moving the document by ({dx}, {dy}) would push its pixels outside the 32-bit coordinate range")));
    }
    for_each_surface(&mut doc.layers, true, &mut |surf, _| *surf = translate_surface(surf, dx, dy));
    for ch in doc.channels.iter_mut().chain(doc.quick_mask.as_mut()) {
        ch.surface = translate_surface(&ch.surface, dx, dy);
    }
    if let Some(sel) = &doc.selection {
        doc.selection = Some(translate_surface(sel, dx, dy));
    }
    // Type, shapes, object layers, vector masks, paths, guides, slices, notes… (caches above
    // are already translated exactly, so nothing needs re-rendering for the move itself).
    crate::canvas_geom::transform_geometry(doc, &kition_photo_geom::Affine::translate(f64::from(dx), f64::from(dy)));
    Ok(())
}

/// Deletes what `layers` hold as pixels past `keep`: a raster layer's own, with the mask over them, and
/// the mask of an object's filters. Type, shapes, fills, object layers and adjustments are whole past
/// the canvas after a crop too, so their masks and those of the groups they are in stay whole with
/// them, and so does the picture of an object layer, which a move shifts and does not draw again: what
/// is moved in later shows as it did. Answers whether one of `layers` is left whole.
fn crop_layers(layers: &mut [Layer], keep: Rect) -> bool {
    let cut = |surface: &mut Surface| *surface = crop_surface(surface, keep);
    let mut any = false;
    for l in layers {
        if let Some(fc) = &mut l.fill_cache {
            cut(&mut fc.surface);
        }
        let whole = match &mut l.content {
            LayerContent::Raster(pixels) => {
                cut(pixels);
                false
            }
            LayerContent::Group(g) => crop_layers(&mut g.children, keep),
            LayerContent::Smart(object) => {
                if let Some(m) = &mut object.filter_mask {
                    cut(&mut m.surface);
                }
                true
            }
            LayerContent::Text(_) | LayerContent::Shape(_) | LayerContent::Fill(_) | LayerContent::Adjustment(_) => true,
        };
        if !whole && let Some(m) = &mut l.mask {
            cut(&mut m.surface);
        }
        any |= whole;
    }
    any
}

/// Crops the document to `r` (in current document coordinates).
fn crop_doc(doc: &mut Document, cmd: &str, r: Rect, delete_pixels: bool) -> Result<()> {
    // The origin moves to (0, 0); `-i32::MIN` has no i32 value.
    let (Some(dx), Some(dy)) = (r.x0.checked_neg(), r.y0.checked_neg()) else {
        return Err(bad(cmd, format!("the crop origin ({}, {}) can't be moved to (0, 0) within the 32-bit coordinate range", r.x0, r.y0)));
    };
    if delete_pixels {
        crop_layers(&mut doc.layers, r);
        for ch in doc.channels.iter_mut().chain(doc.quick_mask.as_mut()) {
            ch.surface = crop_surface(&ch.surface, r);
        }
    }
    translate_doc(doc, cmd, dx, dy)?;
    doc.size = Size::new(r.width(), r.height());
    crate::canvas_geom::refresh(doc, crate::canvas_geom::Refresh::Shapes);
    Ok(())
}

/// Where a nine-grid `origin` word sits on each axis: 0 left/top, 0.5 centre, 1 right/bottom.
fn origin_factors(a: &str) -> Option<(f64, f64)> {
    Some(match a {
        "topLeft" => (0.0, 0.0),
        "top" => (0.5, 0.0),
        "topRight" => (1.0, 0.0),
        "left" => (0.0, 0.5),
        "center" => (0.5, 0.5),
        "right" => (1.0, 0.5),
        "bottomLeft" => (0.0, 1.0),
        "bottom" => (0.5, 1.0),
        "bottomRight" => (1.0, 1.0),
        _ => return None,
    })
}

fn extension_color(s: &Session, p: &Value) -> [f32; 4] {
    match p.get("extensionColor") {
        Some(v @ Value::Object(_)) => crate::commands::color_param(&serde_json::json!({ "c": v }), "c", s.tools.background),
        Some(Value::String(word)) => match word.as_str() {
            "foreground" => s.tools.foreground,
            "white" => [1.0; 4],
            "black" => [0.0, 0.0, 0.0, 1.0],
            "transparent" => [0.0; 4],
            _ => s.tools.background,
        },
        _ => s.tools.background,
    }
}

/// Image → Canvas Size.
fn canvas_size(s: &mut Session, p: &Value) -> Result<Value> {
    let d = s.active().ok_or(EngineError::NoDocument)?;
    let (ow, oh) = (d.doc.size.width as f64, d.doc.size.height as f64);
    let relative = p.get("relative").and_then(Value::as_bool).unwrap_or(false);
    let w = p.get("width").and_then(Value::as_f64).unwrap_or(if relative { 0.0 } else { ow });
    let h = p.get("height").and_then(Value::as_f64).unwrap_or(if relative { 0.0 } else { oh });
    let (nw, nh) = if relative { (ow + w, oh + h) } else { (w, h) };
    let (nw, nh) = (nw.round().clamp(1.0, 300_000.0) as u32, nh.round().clamp(1.0, 300_000.0) as u32);
    let origin = p.get("origin").map_or(Some("center"), Value::as_str);
    let (ax, ay) = origin.and_then(origin_factors).ok_or_else(|| {
        EngineError::Other(format!(
            "image.canvasSize: origin: got {}; write topLeft, top, topRight, left, center, right, bottomLeft, bottom or bottomRight",
            p["origin"]
        ))
    })?;
    let dx = ((nw as f64 - ow) * ax).round() as i32;
    let dy = ((nh as f64 - oh) * ay).round() as i32;
    s.room_for(Size::new(nw, nh)).map_err(|e| bad("image.canvasSize", e.to_string()))?;
    let ext = extension_color(s, p);
    s.edit("Canvas Size", |doc, _| {
        translate_doc(doc, "image.canvasSize", dx, dy)?;
        doc.size = Size::new(nw, nh);
        crate::canvas_geom::refresh(doc, crate::canvas_geom::Refresh::Shapes);
        let canvas = doc.bounds();
        let old = Rect::from_xywh(dx, dy, ow as u32, oh as u32);
        // The locked Background layer is extended with the extension colour.
        if ext[3] > 0.0
            && let Some(bg) = doc.layers.first_mut()
            && bg.name == "Background"
            && bg.locks.transparency
            && let LayerContent::Raster(surf) = &mut bg.content
        {
            let fmt = surf.format();
            let px = kition_photo_raster::from_rgba(&fmt, ext);
            let keep = surf.content_bounds().intersect(&old);
            let saved = surf.to_interleaved(keep);
            surf.fill_rect(canvas, &px);
            if !keep.is_empty() {
                surf.write_interleaved(keep, &saved);
            }
        }
        Ok(())
    })?;
    Ok(json!({ "width": nw, "height": nh, "offset": [dx, dy] }))
}

/// The largest side an explicit crop may give the canvas (the `file.new` and Canvas Size limit).
const MAX_CROP_SIDE: i32 = 300_000;

/// Image → Crop (to the selection bounds).
fn crop(s: &mut Session, p: &Value) -> Result<Value> {
    let delete = p.get("deleteCroppedPixels").and_then(Value::as_bool).unwrap_or(true);
    // Values beyond i32 would wrap through the narrowing casts into a rectangle unrelated to
    // the numbers passed; reject them (see `commands::int_i32`).
    let explicit = match (
        crate::commands::int_i32("image.crop", p, "x")?,
        crate::commands::int_i32("image.crop", p, "y")?,
        crate::commands::int_i32("image.crop", p, "width")?,
        crate::commands::int_i32("image.crop", p, "height")?,
    ) {
        (Some(x), Some(y), Some(w), Some(h)) if w > 0 && h > 0 => {
            // The new canvas size: refuse what File › New, Image Size and Canvas Size won't make,
            // before anything changes. Unbounded, a following full-canvas flatten (Trim, Duplicate
            // Merged) aborted on allocation.
            if w > MAX_CROP_SIDE || h > MAX_CROP_SIDE {
                return Err(bad("image.crop", format!("{w} x {h} exceeds the {MAX_CROP_SIDE} px limit per side")));
            }
            // A far edge past i32::MAX used to saturate, silently cropping less than asked.
            let end = |o: i32, len: i32, ko: &str, kl: &str| {
                o.checked_add(len).ok_or_else(|| {
                    bad("image.crop", format!("`{ko}` + `{kl}` = {} is outside the 32-bit coordinate range", i64::from(o) + i64::from(len)))
                })
            };
            Some(Rect::new(x, y, end(x, w, "x", "width")?, end(y, h, "y", "height")?))
        }
        _ => None,
    };
    if let Some(a) = crop_angle(p)? {
        let rect = explicit.ok_or_else(|| bad("image.crop", "an `angle` needs an explicit `x`, `y`, `width` and `height`"))?;
        return rotated_crop(s, rect, a, delete);
    }
    // An explicit rectangle (the Crop tool) may extend past the canvas; a selection crop is clamped.
    let r = explicit
        .or_else(|| s.active().and_then(|d| d.doc.selection.as_ref().map(|sel| sel.content_bounds().intersect(&d.doc.bounds()))))
        .unwrap_or(Rect::EMPTY);
    if r.is_empty() {
        return Err(EngineError::Other("nothing to crop: pass x/y/width/height or make a selection".into()));
    }
    s.room_for(Size::new(r.width(), r.height())).map_err(|e| bad("image.crop", e.to_string()))?;
    s.edit("Crop", |doc, _| {
        crop_doc(doc, "image.crop", r, delete)?;
        doc.selection = None;
        Ok(())
    })?;
    Ok(json!({ "x": r.x0, "y": r.y0, "width": r.width(), "height": r.height() }))
}

/// The largest crop angle accepted (degrees), as for Image Rotation › Arbitrary.
const MAX_CROP_ANGLE: f64 = 3600.0;

/// `image.crop`'s optional `angle` in degrees, normalised to (-180, 180]; `None` when it is absent,
/// null or (after normalising) zero, so an unrotated crop takes the plain, resampling-free path.
fn crop_angle(p: &Value) -> Result<Option<f64>> {
    let a = match p.get("angle") {
        None | Some(Value::Null) => return Ok(None),
        Some(v) => v.as_f64().ok_or_else(|| bad("image.crop", "`angle` must be a number of degrees"))?,
    };
    if !a.is_finite() || a.abs() > MAX_CROP_ANGLE {
        return Err(bad("image.crop", format!("`angle` must be a finite number of degrees within ±{MAX_CROP_ANGLE}")));
    }
    let a = a.rem_euclid(360.0);
    let a = if a > 180.0 { a - 360.0 } else { a };
    Ok((a.abs() >= 1e-9).then_some(a))
}

/// The Crop tool's rotated frame: `r` (document px) turned clockwise on screen by `angle` degrees
/// about its centre. The document is rotated counter-clockwise by `angle` (Image Rotation ›
/// Arbitrary: the canvas grows to fit, the Background fills what the rotation uncovers with the
/// background colour, other layers keep transparency there and every pixel of theirs), which makes
/// the frame upright, then cropped to it (`deleteCroppedPixels` as for an unrotated crop), all in
/// one undo step.
fn rotated_crop(s: &mut Session, r: Rect, angle: f64, delete: bool) -> Result<Value> {
    const CMD: &str = "image.crop";
    let size = s.active().ok_or(EngineError::NoDocument)?.doc.size;
    let (w, h) = (f64::from(r.width()), f64::from(r.height()));
    let (cx, cy) = (f64::from(r.x0) + w / 2.0, f64::from(r.y0) + h / 2.0);
    // Where the frame's centre lands: the rotation `image.rotation.arbitrary` applies, clockwise
    // by `-angle` (x' = c·x − s·y, y' = s·x + c·y) about the old and new canvas centres.
    let new = crate::mode_cmds::rotated_size(size, -angle);
    let (sn, cs) = (-angle).to_radians().sin_cos();
    let (dx, dy) = (cx - f64::from(size.width) / 2.0, cy - f64::from(size.height) / 2.0);
    let (ncx, ncy) = (f64::from(new.width) / 2.0 + cs * dx - sn * dy, f64::from(new.height) / 2.0 + sn * dx + cs * dy);
    let (x, y) = ((ncx - w / 2.0).round(), (ncy - h / 2.0).round());
    let far = || bad(CMD, "the rotated frame is outside the 32-bit coordinate range");
    let limit = f64::from(i32::MAX / 2);
    if !(x.is_finite() && y.is_finite()) || x.abs() > limit || y.abs() > limit {
        return Err(far());
    }
    for size in [new, Size::new(r.width(), r.height())] {
        s.room_for(size).map_err(|e| bad(CMD, e.to_string()))?;
    }
    let (x, y) = (x as i32, y as i32);
    let end = |o: i32, len: u32| i32::try_from(len).ok().and_then(|l| o.checked_add(l));
    let (Some(x1), Some(y1)) = (end(x, r.width()), end(y, r.height())) else { return Err(far()) };
    let target = Rect::new(x, y, x1, y1);
    crate::analysis_cmds::compound(s, "Crop", |s| {
        crate::mode_cmds::rotate_arbitrary(s, &json!({"angle": angle, "direction": "counterclockwise"}))?;
        s.edit("Crop", |doc, _| {
            crop_doc(doc, CMD, target, delete)?;
            doc.selection = None;
            Ok(())
        })
    })?;
    Ok(json!({ "x": r.x0, "y": r.y0, "width": r.width(), "height": r.height(), "angle": angle }))
}

/// Image → Trim.
fn trim(s: &mut Session, p: &Value) -> Result<Value> {
    let d = s.active().ok_or(EngineError::NoDocument)?;
    let canvas = d.doc.bounds();
    let buf = kition_photo_compose::flatten(&d.doc);
    let based = p.get("basedOn").and_then(Value::as_str).unwrap_or("transparent");
    let w = canvas.width() as usize;
    let reference = match based {
        "topLeft" => Some(buf.px[0]),
        "bottomRight" => buf.px.last().copied(),
        _ => None,
    };
    let differs = |q: [f32; 4]| match reference {
        None => q[3] > 0.0,
        Some(r) => (0..4).any(|c| (q[c] * q[3] - r[c] * r[3]).abs() > 0.5 / 255.0 || (c == 3 && (q[3] - r[3]).abs() > 0.5 / 255.0)),
    };
    let mut b = Rect::EMPTY;
    for (i, q) in buf.px.iter().enumerate() {
        if differs(*q) {
            let (x, y) = ((i % w) as i32, (i / w) as i32);
            b = if b.is_empty() { Rect::new(x, y, x + 1, y + 1) } else { b.union(&Rect::new(x, y, x + 1, y + 1)) };
        }
    }
    if b.is_empty() {
        return Err(EngineError::Other("nothing to trim to".into()));
    }
    let side = |k: &str| p.get(k).and_then(Value::as_bool).unwrap_or(true);
    let r = Rect::new(
        if side("left") { b.x0 } else { canvas.x0 },
        if side("top") { b.y0 } else { canvas.y0 },
        if side("right") { b.x1 } else { canvas.x1 },
        if side("bottom") { b.y1 } else { canvas.y1 },
    );
    s.edit("Trim", |doc, _| crop_doc(doc, "image.trim", r, true))?;
    Ok(json!({ "x": r.x0, "y": r.y0, "width": r.width(), "height": r.height() }))
}

/// Image → Mode → colour model, through the CMS (see [`crate::color_cmds::convert_mode`]).
fn convert_mode(s: &mut Session, mode: ColorMode, p: &Value) -> Result<Value> {
    crate::color_cmds::convert_mode(s, mode, p)
}

/// Image → Mode → 8/16/32 Bits/Channel.
fn convert_depth(s: &mut Session, depth: SampleType) -> Result<Value> {
    let current = s.active().ok_or(EngineError::NoDocument)?.doc.depth;
    if current == depth {
        // History::record clears redo even when an edit closure leaves the document unchanged.
        return Ok(Value::Null);
    }
    s.edit("Bit Depth", |doc, _| {
        convert_layers_depth(&mut doc.layers, depth);
        for ch in doc.channels.iter_mut().chain(doc.quick_mask.as_mut()) {
            let f = ch.surface.format().with_sample(depth);
            ch.surface = ch.surface.convert(f);
        }
        doc.depth = depth;
        Ok(())
    })?;
    Ok(Value::Null)
}

/// Image → Duplicate.
fn duplicate(s: &mut Session, p: &Value) -> Result<Value> {
    let d = s.active().ok_or(EngineError::NoDocument)?;
    let mut doc = (*d.doc).clone();
    doc.id = kition_photo_doc::DocId::fresh();
    doc.name = p.get("name").and_then(Value::as_str).map(str::to_string).unwrap_or_else(|| format!("{} copy", d.doc.name));
    if p.get("mergedOnly").and_then(Value::as_bool).unwrap_or(false) {
        let buf = kition_photo_compose::flatten(&doc);
        let fmt = doc.pixel_format();
        let mut surf = Surface::new(fmt);
        let vals: Vec<f32> = buf.px.iter().flat_map(|q| kition_photo_raster::from_rgba(&fmt, *q)).collect();
        surf.write_region(doc.bounds(), &vals);
        surf.prune();
        doc.layers = vec![Layer::new("Background", LayerContent::Raster(surf))];
    }
    // Layer ids are numbered per document: the copy keeps the source's, so its layer comps,
    // slices and variables still name their layers.
    let name = doc.name.clone();
    let index = s.add_document(doc, None);
    Ok(json!({ "document": index, "name": name }))
}

macro_rules! spec {
    ($id:literal, $label:literal, [$($m:literal),*], $params:literal, $en:expr, $run:expr) => {
        CommandSpec { id: $id, label: $label, menu: &[$($m),*], shortcut: None, params: $params, enabled: $en, run: $run, journal: true }
    };
}

/// Image menu command specs.
pub fn specs() -> Vec<CommandSpec> {
    vec![
        spec!(
            "image.imageSize",
            "Image Size…",
            ["Image"],
            r##"{"width":px,"height":px,"resolution":ppi,"resample":"bicubic|bilinear|nearest|lanczos|preserveDetails|none"="bicubic"} → {width,height} (the document's size after the command; "none" changes the resolution only)"##,
            has_doc,
            image_size
        ),
        spec!(
            "image.canvasSize",
            "Canvas Size…",
            ["Image"],
            r##"{"width":px,"height":px,"relative":bool=false,"origin":"topLeft|top|topRight|left|center|right|bottomLeft|bottom|bottomRight"="center","extensionColor":"background|foreground|white|black|transparent"|object="background"}"##,
            has_doc,
            canvas_size
        ),
        spec!(
            "image.crop",
            "Crop",
            ["Image"],
            r##"{"x":px,"y":px,"width":px,"height":px,"angle":-3600..3600=0,"deleteCroppedPixels":bool=true}"##,
            has_doc,
            crop
        ),
        spec!(
            "image.trim",
            "Trim…",
            ["Image"],
            r##"{"basedOn":"transparent|topLeft|bottomRight"="transparent","top":bool=true,"bottom":bool=true,"left":bool=true,"right":bool=true}"##,
            has_doc,
            trim
        ),
        spec!(
            "image.mode.rgb",
            "RGB Color",
            ["Image", "Mode"],
            r##"{"profile":"<builtin id>|working|/path/to/profile.icc"=working,"intent":"perceptual|relative|saturation|absolute"="relative","bpc":bool=true}"##,
            has_doc,
            |s, p| convert_mode(s, ColorMode::Rgb, p)
        ),
        spec!(
            "image.mode.grayscale",
            "Grayscale",
            ["Image", "Mode"],
            r##"{"profile":"<builtin id>|working|/path/to/profile.icc"=working,"intent":"perceptual|relative|saturation|absolute"="relative","bpc":bool=true}"##,
            has_doc,
            |s, p| convert_mode(s, ColorMode::Grayscale, p)
        ),
        spec!(
            "image.mode.cmyk",
            "CMYK Color",
            ["Image", "Mode"],
            r##"{"profile":"<builtin id>|working|/path/to/profile.icc"=working,"intent":"perceptual|relative|saturation|absolute"="relative","bpc":bool=true}"##,
            has_doc,
            |s, p| convert_mode(s, ColorMode::Cmyk, p)
        ),
        spec!(
            "image.mode.lab",
            "Lab Color",
            ["Image", "Mode"],
            r##"{"profile":"<builtin id>|working|/path/to/profile.icc"=working,"intent":"perceptual|relative|saturation|absolute"="relative","bpc":bool=true}"##,
            has_doc,
            |s, p| convert_mode(s, ColorMode::Lab, p)
        ),
        spec!("image.mode.bits8", "8 Bits/Channel", ["Image", "Mode"], "{}", has_doc, |s, _| convert_depth(s, SampleType::U8)),
        spec!("image.mode.bits16", "16 Bits/Channel", ["Image", "Mode"], "{}", has_doc, |s, _| convert_depth(s, SampleType::U16)),
        spec!("image.mode.bits32", "32 Bits/Channel", ["Image", "Mode"], "{}", has_doc, |s, _| convert_depth(s, SampleType::F32)),
        spec!("image.duplicate", "Duplicate…", ["Image"], r##"{"name":str,"mergedOnly":bool=false}"##, has_doc, duplicate),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crop_rejects_rectangles_that_would_wrap() {
        let mut s = session();
        // 2^32 + 100 wrapped to `x = 100` through the narrowing casts: a crop rectangle
        // somewhere unrelated to the numbers passed.
        let err = s.execute("image.crop", json!({"x": 4_294_967_396_i64, "y": 0, "width": 10, "height": 10})).unwrap_err();
        assert!(err.to_string().contains("32-bit"), "{err}");
        // In-range rectangles past the canvas still work (clamped by the crop itself).
        s.execute("image.crop", json!({"x": -10, "y": -10, "width": 1000, "height": 1000})).unwrap();
    }

    /// A crop whose translation to the origin can't be represented in i32 is rejected before
    /// anything changes: `-i32::MIN` overflowed the negation in `crop_doc`, `x + width`
    /// past i32::MAX silently shortened the crop, and an origin one past i32::MIN moved the
    /// layer pixels beyond i32::MAX (a length-mismatch panic while translating surfaces).
    #[test]
    fn crop_rejects_origins_that_cannot_move_to_zero() {
        const MIN: i64 = i32::MIN as i64;
        const MAX: i64 = i32::MAX as i64;
        let cases = [
            json!({"x": MIN, "y": 0, "width": 1, "height": 1}),
            json!({"x": 0, "y": MIN, "width": 1, "height": 1}),
            json!({"x": MIN, "y": MIN, "width": 1, "height": 1}),
            json!({"x": MIN, "y": 0, "width": 1, "height": 1, "deleteCroppedPixels": false}),
            json!({"x": MAX - 5, "y": 0, "width": 10, "height": 1}),
            json!({"x": 0, "y": MAX - 5, "width": 1, "height": 10}),
            json!({"x": MIN + 1, "y": 0, "width": 1, "height": 1, "deleteCroppedPixels": false}),
            json!({"x": 0, "y": MIN + 1, "width": 1, "height": 1, "deleteCroppedPixels": false}),
        ];
        for p in cases {
            let mut s = session();
            let before = s.active().unwrap().doc.clone();
            let (rev, steps) = (s.active().unwrap().revision, s.active().unwrap().history.entries().len());
            let err = s.execute("image.crop", p.clone()).unwrap_err();
            assert!(matches!(err, EngineError::BadParams { .. }), "{p}: {err}");
            assert!(err.to_string().contains("32-bit"), "{p}: {err}");
            let st = s.active().unwrap();
            assert!(std::sync::Arc::ptr_eq(&st.doc, &before), "{p}: document changed");
            assert_eq!(st.doc.size, Size::new(40, 20), "{p}");
            assert_eq!(st.doc.layers[1].surface().unwrap().content_bounds(), Rect::new(10, 5, 20, 15), "{p}");
            assert_eq!((st.revision, st.history.entries().len()), (rev, steps), "{p}: history step recorded");
        }
        // Control: a legal negative origin past the canvas still crops (and extends) the canvas.
        let mut s = session();
        s.execute("image.crop", json!({"x": -10, "y": -5, "width": 60, "height": 30})).unwrap();
        assert_eq!(doc(&s).size, Size::new(60, 30));
        assert_eq!(doc(&s).layers[1].surface().unwrap().pixel(20, 10), vec![1.0, 0.0, 0.0, 1.0]);
        // A far-off crop that deletes the (non-overlapping) pixels has nothing left to move.
        let mut s = session();
        s.execute("image.crop", json!({"x": MIN + 1, "y": 0, "width": 1, "height": 1})).unwrap();
        assert_eq!(doc(&s).size, Size::new(1, 1));
    }

    fn session() -> Session {
        let mut s = Session::new();
        s.execute("file.new", json!({"width": 40, "height": 20})).unwrap();
        s.execute("layer.new.layer", json!({})).unwrap();
        s.edit("paint", |doc, active| {
            let l = doc.layer_mut(active.unwrap()).unwrap();
            l.surface_mut().unwrap().fill_rect(Rect::new(10, 5, 20, 15), &[1.0, 0.0, 0.0, 1.0]);
            l.mask = Some(kition_photo_doc::LayerMask::reveal_all());
            l.effects.items.push(Effect::default_drop_shadow());
            Ok(())
        })
        .unwrap();
        s
    }

    fn doc(s: &Session) -> &Document {
        &s.active().unwrap().doc
    }

    #[test]
    fn image_size_scales_everything() {
        for resample in ["bicubic", "bilinear", "nearest", "lanczos", "preserveDetails"] {
            let mut s = session();
            s.execute("image.imageSize", json!({"width": 80, "resample": resample})).unwrap();
            let d = doc(&s);
            assert_eq!(d.size, Size::new(80, 40), "{resample}");
            let l = &d.layers[1];
            let b = l.surface().unwrap().content_bounds();
            assert!((b.x0 - 20).abs() <= 1 && (b.x1 - 40).abs() <= 1, "{resample} {b:?}");
            let Effect::DropShadow(sh) = &l.effects.items[0] else { panic!() };
            assert_eq!(sh.distance, 10.0);
            assert_eq!(l.mask.as_ref().unwrap().surface.default_pixel(), vec![1.0]);
        }
    }

    /// The canvas border stays opaque after Image Size (it used to fade into transparency, so a
    /// Background or a 200 % export got a translucent frame), and a full selection stays full.
    /// 64 x 48 to 300000 x 300000 (90 billion pixels) started allocating resampled bands
    /// without a budget. It is refused before any allocation and the document is untouched; a
    /// change of resolution only, and an ordinary resize, still work.
    #[test]
    fn image_size_refuses_a_raster_past_the_budget() {
        let mut s = Session::new();
        s.execute("file.new", json!({"width": 64, "height": 48})).unwrap();
        let before = (doc(&s).size, s.active().unwrap().history.past_len());
        let err = s.execute("image.imageSize", json!({"width": 300_000, "height": 300_000})).unwrap_err().to_string();
        assert!(err.contains("megapixels"), "{err}");
        assert_eq!((doc(&s).size, s.active().unwrap().history.past_len()), before);
        s.execute("image.imageSize", json!({"width": 300_000, "height": 300_000, "resample": "none", "resolution": 300})).unwrap();
        s.execute("image.imageSize", json!({"width": 128, "height": 96})).unwrap();
        assert_eq!(doc(&s).size, Size::new(128, 96));
    }

    /// In a browser one allocation has less than 2^31 bytes, and a PSD of 24000 x 24000 px needs
    /// 2,304,000,000 for its canvas: the size was taken, and the next save stopped the engine.
    #[test]
    fn a_canvas_that_could_not_be_saved_is_refused_before_the_change() {
        let mut s = Session::new();
        s.largest_block = Some(i32::MAX as u64);
        s.execute("file.new", json!({"width": 64, "height": 48, "background": "transparent"})).unwrap();
        let before = (doc(&s).clone(), s.active().unwrap().history.past_len(), s.active().unwrap().revision);
        let refused = |s: &mut Session, cmd: &str, p: Value| {
            let err = s.execute(cmd, p).unwrap_err().to_string();
            assert!(err.contains("megapixels"), "{cmd}: {err}");
            let st = s.active().unwrap();
            assert!(*st.doc == before.0 && (st.history.past_len(), st.revision) == (before.1, before.2), "{cmd} changed the image");
        };
        for cmd in ["image.canvasSize", "image.imageSize", "file.new"] {
            refused(&mut s, cmd, json!({"width": 24_000, "height": 24_000}));
        }
        refused(&mut s, "image.crop", json!({"x": 0, "y": 0, "width": 24_000, "height": 24_000}));
        refused(&mut s, "image.crop", json!({"x": 0, "y": 0, "width": 24_000, "height": 24_000, "angle": 10}));
        // A board out there would have taken the canvas along.
        refused(&mut s, "layer.new.artboard", json!({"frame": {"x": 23_900, "y": 23_900, "width": 100, "height": 100}}));
        // What fits is made, and then neither turned past the limit nor given more bits.
        s.execute("image.canvasSize", json!({"width": 20_000, "height": 20_000, "origin": "topLeft"})).unwrap();
        for (cmd, p) in [("image.rotation.arbitrary", json!({"angle": 45})), ("image.mode.bits16", json!({}))] {
            let err = s.execute(cmd, p).unwrap_err().to_string();
            assert!(err.contains("megapixels"), "{cmd}: {err}");
        }
        assert_eq!((doc(&s).size, doc(&s).depth), (Size::new(20_000, 20_000), SampleType::U8));
        // The resolution alone changes no pixel.
        s.execute("image.imageSize", json!({"width": 300_000, "height": 300_000, "resample": "none", "resolution": 300})).unwrap();
    }

    #[test]
    fn image_size_keeps_canvas_edges_opaque() {
        for depth in [8, 16, 32] {
            for (w, resample) in [(60, "bicubic"), (41, "lanczos"), (15, "bilinear"), (77, "preserveDetails")] {
                let mut s = Session::new();
                s.execute(
                    "file.new",
                    json!({"width": 30, "height": 20, "bitDepth": depth, "background": "backgroundColor", "backgroundColor": {"rgb": "#336699"}}),
                )
                .unwrap();
                s.execute("edit.selectAll", json!({})).unwrap();
                s.execute("image.imageSize", json!({"width": w, "resample": resample})).unwrap();
                let d = doc(&s);
                let flat = kition_photo_compose::flatten(d);
                let (w, h) = (flat.rect.width() as usize, flat.rect.height() as usize);
                let mid = flat.px[(h / 2) * w + w / 2];
                assert!((mid[3] - 1.0).abs() < 1e-3, "{depth} {resample}: {mid:?}");
                for p in &flat.px {
                    let off = p.iter().zip(mid).map(|(a, b)| (a - b).abs()).fold(0.0f32, f32::max);
                    assert!(off < 0.01, "{depth} {resample} {w}: {p:?} vs {mid:?}");
                }
                let sel = d.selection.as_ref().unwrap();
                let (x1, y1) = (d.size.width as i32 - 1, d.size.height as i32 - 1);
                for (x, y) in [(0, 0), (x1, 0), (0, y1), (x1, y1)] {
                    assert!(sel.pixel(x, y)[0] > 0.99, "{depth} {resample}: selection at ({x},{y})");
                }
            }
        }
    }

    /// A refused size says what it got and changes nothing: a floating selection was dropped, one
    /// history step, before Image Size, Canvas Size and Fit Image looked at their size.
    #[test]
    fn a_refused_size_leaves_a_floating_selection_afloat() {
        for (command, params, got) in [
            ("image.imageSize", json!({"width": 0}), "width: got 0;"),
            ("image.imageSize", json!({"width": 20, "height": 0.4}), "height: got 0.4;"),
            ("image.canvasSize", json!({"height": -3}), "height: got -3;"),
            ("image.canvasSize", json!({"width": -45, "relative": true}), "width: got -45 on a side of 40 px;"),
            ("file.automate.fitImage", json!({"width": 0, "height": 10}), "width: got 0;"),
            ("file.automate.fitImage", json!({"height": -8}), "height: got -8;"),
        ] {
            let mut s = session();
            s.execute("select.rect", json!({"x": 10, "y": 5, "width": 6, "height": 6})).unwrap();
            s.execute("select.float", json!({"dx": 12})).unwrap();
            let st = s.active().unwrap();
            let before = (st.doc.clone(), st.history.entries(), st.revision);
            let err = s.execute(command, params.clone()).expect_err(&format!("{command} {params}")).to_string();
            assert!(err.contains(command) && err.contains(got), "{command} {params}: {err}");
            let st = s.active().unwrap();
            assert!(crate::float_cmds::floating(st).is_some(), "{command} {params} dropped the floating selection");
            assert!(std::sync::Arc::ptr_eq(&st.doc, &before.0) && (st.history.entries(), st.revision) == (before.1, before.2), "{command} {params}");
        }
    }

    /// Without resampling the size is not used, whatever it is: only the resolution changes.
    #[test]
    fn a_resolution_only_change_takes_any_size() {
        let mut s = session();
        for (resolution, params) in [(300.0, json!({"width": 0})), (150.0, json!({"width": -5, "height": 0}))] {
            let pixels = kition_photo_compose::flatten(doc(&s)).px;
            let mut params = params;
            params["resample"] = json!("none");
            params["resolution"] = json!(resolution);
            assert_eq!(s.execute("image.imageSize", params).unwrap(), json!({"width": 40, "height": 20}));
            assert_eq!((doc(&s).size, f64::from(doc(&s).resolution_dpi)), (Size::new(40, 20), resolution));
            assert_eq!(kition_photo_compose::flatten(doc(&s)).px, pixels);
        }
    }

    /// `{"width": 0}` and negative sizes were clamped to 1 px: the picture became one pixel and
    /// the call answered success.
    #[test]
    fn a_side_below_one_pixel_is_refused() {
        let mut s = session();
        let before = (doc(&s).size, s.active().unwrap().history.past_len());
        for (command, params) in [
            ("image.imageSize", json!({"width": 0})),
            ("image.imageSize", json!({"height": -5})),
            ("image.imageSize", json!({"width": 80, "height": 0.4})),
            ("image.canvasSize", json!({"width": 0, "height": -3})),
            ("image.canvasSize", json!({"height": 0})),
            ("image.canvasSize", json!({"width": -40, "relative": true})),
        ] {
            let err = s.execute(command, params.clone()).expect_err(&format!("{command} {params}")).to_string();
            assert!(err.contains(command) && err.contains("1 px"), "{command} {params}: {err}");
            assert_eq!((doc(&s).size, s.active().unwrap().history.past_len()), before, "{command} {params}");
        }
        // What rounds to a pixel is one, and a side kept in proportion is never less.
        s.execute("image.canvasSize", json!({"width": -39, "height": 0.5, "relative": false})).expect_err("a negative width");
        s.execute("image.canvasSize", json!({"width": -39, "relative": true})).unwrap();
        assert_eq!(doc(&s).size, Size::new(1, 20));
        s.execute("image.imageSize", json!({"height": 0.5})).unwrap();
        assert_eq!(doc(&s).size, Size::new(1, 1));
    }

    #[test]
    fn resolution_only_change() {
        let mut s = session();
        let r = s.execute("image.imageSize", json!({"resolution": 300, "resample": "none", "width": 999})).unwrap();
        assert_eq!(doc(&s).size, Size::new(40, 20));
        assert_eq!(doc(&s).resolution_dpi, 300.0);
        // The result is the size the document has, not the ignored request.
        assert_eq!(r, json!({"width": 40, "height": 20}));
    }

    #[test]
    fn image_size_reports_the_size_it_applied() {
        // Every path reports the document's size afterwards, at every depth.
        for depth in [8, 16, 32] {
            let mut s = Session::new();
            s.execute("file.new", json!({"width": 64, "height": 48, "bitDepth": depth})).unwrap();
            let size = |s: &Session| json!({"width": doc(s).size.width, "height": doc(s).size.height});
            for p in [
                json!({"width": 999, "height": 777, "resample": "none", "resolution": 150}),
                json!({"width": 32}),
                json!({"height": 96, "resample": "nearest"}),
                json!({"width": 96, "height": 72, "resample": "none"}),
                json!({}),
            ] {
                let r = s.execute("image.imageSize", p.clone()).unwrap();
                assert_eq!(r, size(&s), "{depth}-bit {p}");
            }
            // 64×48 → (none) → 32×24 → 128×96 (aspect kept) → (none) → unchanged.
            assert_eq!(doc(&s).size, Size::new(128, 96), "{depth}-bit");
        }
    }

    /// Nearest neighbor reduction keeps source values without averaging.
    #[test]
    fn nearest_neighbor_reduction_keeps_source_values() {
        let mut s = Session::new();
        s.execute("file.new", json!({"width": 8, "height": 8})).unwrap();
        s.execute("tool.setColors", json!({"foreground": {"rgb": "#000000"}, "background": {"rgb": "#ffffff"}})).unwrap();
        for y in 0..8 {
            for x in 0..8 {
                if (x + y) % 2 == 0 {
                    s.execute("select.rect", json!({"x": x, "y": y, "width": 1, "height": 1})).unwrap();
                    s.execute("edit.fill", json!({"contents": "foreground"})).unwrap();
                }
            }
        }
        s.execute("edit.deselectAll", json!({})).unwrap();
        let st = s.active().unwrap();
        let before = st.doc.layers[0].surface().unwrap().rgba(0, 0);
        assert!(before[0] < 0.01, "setup: (0,0) should be black, got {before:?}");
        s.execute("image.imageSize", json!({"width": 4, "height": 4, "resample": "nearest"})).unwrap();
        let st = s.active().unwrap();
        let surf = st.doc.layers[0].surface().unwrap();
        for (x, y) in [(0, 0), (1, 1), (2, 3)] {
            let v = surf.rgba(x, y)[0];
            assert!(!(0.01..=0.99).contains(&v), "nearest produced an averaged value {v} at ({x},{y})");
        }
    }

    #[test]
    fn canvas_size_anchors_and_extends_background() {
        let mut s = session();
        s.execute("image.canvasSize", json!({"width": 60, "height": 30, "origin": "topLeft", "extensionColor": {"rgb": "#00ff00"}})).unwrap();
        let d = doc(&s);
        assert_eq!(d.size, Size::new(60, 30));
        assert_eq!(d.layers[1].surface().unwrap().content_bounds(), Rect::new(10, 5, 20, 15));
        let bg = d.layers[0].surface().unwrap();
        assert_eq!(bg.pixel(50, 25), vec![0.0, 1.0, 0.0, 1.0]);
        assert_eq!(bg.pixel(5, 5), vec![1.0, 1.0, 1.0, 1.0]);
        let mut s = session();
        s.execute("image.canvasSize", json!({"width": 20, "height": 10, "relative": true, "origin": "center"})).unwrap();
        assert_eq!(doc(&s).layers[1].surface().unwrap().content_bounds(), Rect::new(20, 10, 30, 20));
    }

    #[test]
    fn crop_to_selection_and_trim() {
        let mut s = session();
        assert!(s.execute("image.crop", json!({})).is_err(), "no selection, no rect");
        s.execute("select.rect", json!({"x": 5, "y": 2, "width": 20, "height": 10})).unwrap();
        s.execute("image.crop", json!({})).unwrap();
        let d = doc(&s);
        assert_eq!(d.size, Size::new(20, 10));
        assert!(d.selection.is_none());
        assert_eq!(d.layers[1].surface().unwrap().content_bounds(), Rect::new(5, 3, 15, 10));
        // Trim transparent: hide the background, trim to the red square.
        let mut s = session();
        s.execute("layer.setProps", json!({"layer": doc(&s).layers[0].id.0, "hidden": true})).unwrap();
        s.execute("image.trim", json!({"basedOn": "transparent"})).unwrap();
        // The red square (10×10) plus its drop shadow (distance 5, size 5).
        let size = doc(&s).size;
        assert!(size.width > 10 && size.width < 30 && size.height > 10 && size.height < 25, "{size:?}");
    }

    #[test]
    fn crop_to_explicit_rect_can_extend_canvas() {
        let mut s = session();
        s.execute("image.crop", json!({"x": 10, "y": 5, "width": 10, "height": 10})).unwrap();
        assert_eq!(doc(&s).size, Size::new(10, 10));
        assert_eq!(doc(&s).layers[1].surface().unwrap().pixel(0, 0), vec![1.0, 0.0, 0.0, 1.0]);
        let mut s = session();
        s.execute("image.crop", json!({"x": -10, "y": 0, "width": 60, "height": 20})).unwrap();
        assert_eq!(doc(&s).size, Size::new(60, 20));
        assert_eq!(doc(&s).layers[1].surface().unwrap().pixel(20, 5), vec![1.0, 0.0, 0.0, 1.0]);
    }

    /// Crop left what a layer's mask and a channel have past the new canvas: a canvas made larger
    /// again showed through it, and Image Size found no room for it, which this very crop is the
    /// way out of.
    #[test]
    fn a_crop_that_deletes_pixels_crops_masks_and_channels() {
        let image = || {
            let mut s = Session::new();
            s.execute("file.new", json!({"width": 100, "height": 40, "background": "white"})).unwrap();
            s.execute("layer.new.layer", json!({})).unwrap();
            s.execute("edit.fill", json!({"color": {"rgb": "#336699"}})).unwrap();
            s.execute("select.rect", json!({"x": 10, "y": 0, "width": 80, "height": 40})).unwrap();
            s.execute("select.saveSelection", json!({"name": "Middle"})).unwrap();
            s.execute("layer.layerMask.revealSelection", json!({})).unwrap();
            s.execute("edit.deselectAll", json!({})).unwrap();
            s
        };
        // The mask and the channel, halfway down.
        let at = |s: &Session, x: i32| {
            let d = doc(s);
            (d.layers[1].mask.as_ref().unwrap().value(x, 20), d.channels[0].surface.sample_channel(x, 20, 0))
        };
        let row = |s: &Session| kition_photo_compose::flatten(doc(s)).px[..50].to_vec();
        let mut s = image();
        assert_eq!([at(&s, 5), at(&s, 45), at(&s, 60), at(&s, 95)], [(0.0, 0.0), (1.0, 1.0), (1.0, 1.0), (0.0, 0.0)]);
        let shown = row(&s);
        s.execute("image.crop", json!({"x": 0, "y": 0, "width": 50, "height": 40})).unwrap();
        assert_eq!([at(&s, 5), at(&s, 45), at(&s, 60)], [(0.0, 0.0), (1.0, 1.0), (0.0, 0.0)], "nothing is left past the canvas");
        assert_eq!(row(&s), shown, "what is on the canvas looks as it did");
        assert!(s.undo());
        assert_eq!(at(&s, 60), (1.0, 1.0), "Undo brings it back");

        let mut kept = image();
        kept.execute("image.crop", json!({"x": 0, "y": 0, "width": 50, "height": 40, "deleteCroppedPixels": false})).unwrap();
        assert_eq!(at(&kept, 60), (1.0, 1.0), "kept with the pixels when they are kept");
    }

    /// A crop cut the mask of a layer that stays whole past the canvas, and moved in, the layer was hidden
    /// where it had shown; an object layer's picture was cut with it.
    #[test]
    fn a_crop_leaves_the_masks_of_layers_it_leaves_whole() {
        let mut s = Session::new();
        s.execute("file.new", json!({"width": 100, "height": 40, "background": "white"})).unwrap();
        for name in ["Pixels", "Logo"] {
            s.execute("layer.new.layer", json!({"name": name})).unwrap();
            s.execute("edit.fill", json!({"color": {"rgb": "#336699"}})).unwrap();
        }
        s.execute("layer.objectLayers.convertToObjectLayer", json!({})).unwrap();
        s.edit("Masks", |doc, _| {
            let shown = || {
                let mut mask = kition_photo_doc::LayerMask::hide_all();
                mask.surface.fill_rect(Rect::new(10, 0, 90, 40), &[1.0]);
                Some(mask)
            };
            let (mut logo, mut pixels) = (doc.layers.remove(2), doc.layers.remove(1));
            (logo.mask, pixels.mask) = (shown(), shown());
            let mut folder = Layer::group("Folder", vec![logo]);
            folder.mask = shown();
            let mut flat = Layer::group("Flat", vec![pixels]);
            flat.mask = shown();
            flat.visible = false;
            doc.layers.extend([flat, folder]);
            Ok(())
        })
        .unwrap();
        s.execute("image.crop", json!({"x": 0, "y": 0, "width": 50, "height": 40})).unwrap();
        let mut past: Vec<(String, f32)> =
            doc(&s).walk().into_iter().filter_map(|(_, _, l)| Some((l.name.clone(), l.mask.as_ref()?.value(60, 20)))).collect();
        past.sort_by(|a, b| a.0.cmp(&b.0));
        let past: Vec<(&str, f32)> = past.iter().map(|(name, value)| (name.as_str(), *value)).collect();
        assert_eq!(past, [("Flat", 0.0), ("Folder", 1.0), ("Logo", 1.0), ("Pixels", 0.0)]);

        let folder = doc(&s).layers.last().unwrap().id;
        s.execute("layer.translate", json!({"layer": folder.0, "dx": -20})).unwrap();
        // What was at 65, past the canvas, is at 45.
        let shown = kition_photo_compose::flatten(doc(&s)).px[20 * 50 + 45];
        assert!(shown.iter().zip([0.2, 0.4, 0.6, 1.0]).all(|(have, want)| (have - want).abs() < 0.01), "{shown:?}");
    }

    /// A turned crop turned the image and left the masks not linked to their layers as they lay, and then
    /// cut away what should have turned into the frame.
    #[test]
    fn a_turned_crop_turns_masks_that_are_not_linked() {
        let mut s = Session::new();
        s.execute("file.new", json!({"width": 100, "height": 100, "background": "white"})).unwrap();
        for name in ["Pixels", "Inside", "Logo"] {
            s.execute("layer.new.layer", json!({"name": name})).unwrap();
            s.execute("edit.fill", json!({"color": {"rgb": "#336699"}})).unwrap();
        }
        s.execute("layer.objectLayers.convertToObjectLayer", json!({})).unwrap();
        s.edit("Masks", |doc, _| {
            let mut mask = kition_photo_doc::LayerMask::hide_all();
            mask.surface.fill_rect(Rect::new(66, 46, 74, 54), &[1.0]);
            mask.linked = false;
            let inside = doc.layers.remove(2);
            doc.layers.push(Layer::group("Folder", vec![inside]));
            for l in &mut doc.layers[1..] {
                l.mask = Some(mask.clone());
                if let LayerContent::Group(g) = &mut l.content {
                    g.children[0].mask = Some(mask.clone());
                }
            }
            Ok(())
        })
        .unwrap();
        let at = |s: &Session, x: i32, y: i32| -> Vec<f32> {
            doc(s).walk().into_iter().filter_map(|(_, _, l)| Some(l.mask.as_ref()?.value(x, y).round())).collect()
        };
        assert_eq!([at(&s, 70, 50), at(&s, 50, 30)], [[1.0; 4], [0.0; 4]], "the control: right of the middle");
        // The frame stands on its side about the middle: what is right of it comes to lie above it.
        s.execute("image.crop", json!({"x": 40, "y": 20, "width": 20, "height": 60, "angle": 90})).unwrap();
        assert_eq!(doc(&s).size, Size::new(20, 60));
        assert_eq!([at(&s, 10, 10), at(&s, 10, 30), at(&s, 10, 50)], [[1.0; 4], [0.0; 4], [0.0; 4]]);
        assert!(s.undo());
        assert_eq!([at(&s, 70, 50), at(&s, 50, 30)], [[1.0; 4], [0.0; 4]], "Undo turns them back");
    }

    /// A document (`mode`, `depth`) with a white Background and a layer holding a red pixel at
    /// (12, 8) and a blue one at (30, 3).
    fn marked(mode: &str, depth: u32) -> Session {
        let mut s = Session::new();
        s.execute("file.new", json!({"width": 40, "height": 20, "mode": mode, "bitDepth": depth, "background": "white"})).unwrap();
        s.execute("layer.new.layer", json!({})).unwrap();
        for (x, y, c) in [(12, 8, "#ff0000"), (30, 3, "#0000ff")] {
            s.execute("select.rect", json!({"x": x, "y": y, "width": 1, "height": 1})).unwrap();
            s.execute("edit.fill", json!({"color": {"rgb": c}})).unwrap();
        }
        s.execute("edit.deselectAll", json!({})).unwrap();
        s
    }

    fn layer_rgba(s: &Session, layer: usize, x: i32, y: i32) -> [f32; 4] {
        doc(s).layers[layer].surface().unwrap().rgba(x, y)
    }

    /// A frame turned 90° clockwise crops what Image Rotation › Arbitrary 90° CCW and a
    /// plain crop give, in one undo step that restores the document, at 8, 16 and 32 bits.
    #[test]
    fn crop_at_90_degrees_is_rotate_then_crop_in_one_step() {
        for depth in [8, 16, 32] {
            let mut s = marked("rgb", depth);
            let before = doc(&s).clone();
            let past = s.active().unwrap().history.past_len();
            // The 10 × 20 frame at (10, 0), turned 90° about (15, 10), covers x 5..25, y 5..15.
            let r = s.execute("image.crop", json!({"x": 10, "y": 0, "width": 10, "height": 20, "angle": 90})).unwrap();
            assert_eq!(r["angle"], json!(90.0), "{depth}");
            assert_eq!(doc(&s).size, Size::new(10, 20), "{depth}");
            assert_eq!(s.active().unwrap().history.past_len(), past + 1, "{depth}: one undo step");
            // (12, 8) is 2.5 left of and 1.5 above the centre: in the upright frame, 1.5 left of
            // and 2.5 below its centre (5, 10).
            let red = layer_rgba(&s, 1, 3, 12);
            assert!(red[0] > 0.9 && red[1] < 0.1 && red[3] > 0.9, "{depth}: {red:?}");
            let mut reference = marked("rgb", depth);
            reference.execute("image.rotation.arbitrary", json!({"angle": 90, "direction": "counterclockwise"})).unwrap();
            reference.execute("image.crop", json!({"x": 5, "y": 15, "width": 10, "height": 20})).unwrap();
            for l in 0..2 {
                for y in 0..20 {
                    for x in 0..10 {
                        let (a, b) = (layer_rgba(&s, l, x, y), layer_rgba(&reference, l, x, y));
                        assert!(a.iter().zip(b).all(|(p, q)| (p - q).abs() < 1e-3), "{depth} layer {l} ({x}, {y}): {a:?} vs {b:?}");
                    }
                }
            }
            s.execute("edit.undo", json!({})).unwrap();
            let d = doc(&s);
            assert_eq!(d.size, before.size, "{depth}");
            assert_eq!(d.depth, before.depth);
            for y in 0..20 {
                for x in 0..40 {
                    assert_eq!(layer_rgba(&s, 1, x, y), before.layers[1].surface().unwrap().rgba(x, y), "{depth} undo at ({x}, {y})");
                }
            }
        }
    }

    /// A slightly turned frame keeps its own size, the pixel under its centre and the Background's
    /// colour; the turn's sign matters (a counter-clockwise frame is a negative angle).
    #[test]
    fn crop_at_a_small_angle_keeps_the_frame_size_in_every_mode() {
        for (mode, depth) in [("rgb", 8), ("rgb", 16), ("rgb", 32), ("grayscale", 16), ("cmyk", 8), ("lab", 16)] {
            for angle in [5.0, -7.5, 365.0] {
                let mut s = marked(mode, depth);
                s.execute("image.crop", json!({"x": 2, "y": 1, "width": 21, "height": 15, "angle": angle})).unwrap();
                let d = doc(&s);
                assert_eq!(d.size, Size::new(21, 15), "{mode} {depth} {angle}");
                assert_eq!(d.depth.bytes() * 8, depth as usize, "{mode} {depth}");
                assert_eq!(format!("{:?}", d.mode).to_lowercase(), mode, "{mode} {depth}");
                assert_eq!(d.layers.len(), 2);
                // The frame's centre (12.5, 8.5) is the red pixel (the layer's only paint nearby);
                // it stays at the centre, its colour kept.
                let want = layer_rgba(&marked(mode, depth), 1, 12, 8);
                let red = layer_rgba(&s, 1, 10, 7);
                assert!(red[3] > 0.5 && (0..3).all(|c| (red[c] - want[c]).abs() < 0.2), "{mode} {depth} {angle}: {red:?} vs {want:?}");
                // The Background stays opaque white inside the canvas it came from.
                let bg = layer_rgba(&s, 0, 10, 7);
                assert!(bg.iter().all(|v| (v - 1.0).abs() < 0.02), "{mode} {depth} {angle}: {bg:?}");
            }
        }
    }

    /// Angle 0 (or a whole turn) is the plain crop: no resampling, the same document.
    #[test]
    fn crop_at_angle_zero_is_the_plain_crop() {
        let mut plain = marked("rgb", 16);
        plain.execute("image.crop", json!({"x": 3, "y": 2, "width": 30, "height": 10})).unwrap();
        for angle in [json!(0), json!(0.0), json!(360), json!(-720), json!(null)] {
            let mut s = marked("rgb", 16);
            let r = s.execute("image.crop", json!({"x": 3, "y": 2, "width": 30, "height": 10, "angle": angle})).unwrap();
            assert!(r.get("angle").is_none(), "{angle}: {r}");
            assert_eq!(doc(&s).size, Size::new(30, 10));
            for l in 0..2 {
                for y in 0..10 {
                    for x in 0..30 {
                        assert_eq!(layer_rgba(&s, l, x, y), layer_rgba(&plain, l, x, y), "{angle} layer {l} ({x}, {y})");
                    }
                }
            }
        }
    }

    /// Bad angles fail cleanly, before anything changes.
    #[test]
    fn crop_angle_rejects_bad_values_without_changing_the_document() {
        let bad = [
            json!({"x": 0, "y": 0, "width": 10, "height": 10, "angle": "NaN"}),
            json!({"x": 0, "y": 0, "width": 10, "height": 10, "angle": "12"}),
            json!({"x": 0, "y": 0, "width": 10, "height": 10, "angle": [1]}),
            json!({"x": 0, "y": 0, "width": 10, "height": 10, "angle": true}),
            json!({"x": 0, "y": 0, "width": 10, "height": 10, "angle": 1e308}),
            json!({"x": 0, "y": 0, "width": 10, "height": 10, "angle": -3601}),
            json!({"x": 0, "y": 0, "width": 10, "height": 10, "angle": f64::MAX}),
            // An angle needs the frame: a selection crop has none.
            json!({"angle": 10}),
            json!({"x": 0, "y": 0, "width": 0, "height": 10, "angle": 10}),
            json!({"x": 0, "y": 0, "width": 300_001, "height": 10, "angle": 10}),
            json!({"x": i32::MAX - 5, "y": 0, "width": 10, "height": 10, "angle": 10}),
        ];
        for p in bad {
            let mut s = marked("rgb", 8);
            s.execute("edit.selectAll", json!({})).unwrap();
            let before = doc(&s).clone();
            let past = s.active().unwrap().history.past_len();
            assert!(s.execute("image.crop", p.clone()).is_err(), "{p}");
            assert_eq!(doc(&s).size, before.size, "{p}");
            assert_eq!(s.active().unwrap().history.past_len(), past, "{p}");
        }
        // Far-off but representable frames turn and crop without panicking.
        for (x, y) in [(-1_000_000, 0), (0, 1_000_000), (i32::MIN / 4, i32::MAX / 4)] {
            let mut s = marked("rgb", 8);
            s.execute("image.crop", json!({"x": x, "y": y, "width": 4, "height": 3, "angle": 33.3})).unwrap();
            assert_eq!(doc(&s).size, Size::new(4, 3));
        }
    }

    #[test]
    fn crop_refuses_a_canvas_side_past_the_new_document_limit() {
        // An unbounded explicit crop left a canvas that a later Trim or Duplicate Merged
        // could only abort on allocating.
        for (w, h) in [(100_000_000, 100_000_000), (300_001, 10), (10, 300_001)] {
            let mut s = session();
            let (size, past) = (doc(&s).size, s.active().unwrap().history.past_len());
            let err = s.execute("image.crop", json!({"x": 0, "y": 0, "width": w, "height": h})).unwrap_err();
            assert!(err.to_string().contains("300000 px limit"), "{w} x {h}: {err}");
            assert_eq!((doc(&s).size, s.active().unwrap().history.past_len()), (size, past), "{w} x {h}: nothing changed");
        }
        // At the limit it still extends the canvas (the tiles stay lazy).
        let mut s = session();
        s.execute("image.crop", json!({"x": 0, "y": 0, "width": 300_000, "height": 2})).unwrap();
        assert_eq!(doc(&s).size, Size::new(300_000, 2));
    }

    #[test]
    fn trim_based_on_top_left_colour() {
        let mut s = session();
        s.edit("no fx", |doc, _| {
            doc.layers[1].effects.items.clear();
            Ok(())
        })
        .unwrap();
        s.execute("image.trim", json!({"basedOn": "topLeft"})).unwrap();
        assert_eq!(doc(&s).size, Size::new(10, 10));
    }

    #[test]
    fn mode_and_depth_conversions() {
        let mut s = session();
        s.execute("image.mode.grayscale", json!({})).unwrap();
        assert_eq!(doc(&s).mode, ColorMode::Grayscale);
        assert_eq!(doc(&s).layers[1].surface().unwrap().format().mode, ColorMode::Grayscale);
        s.execute("image.mode.bits16", json!({})).unwrap();
        assert_eq!(doc(&s).depth, SampleType::U16);
        assert_eq!(doc(&s).layers[1].surface().unwrap().format().sample, SampleType::U16);
        assert_eq!(doc(&s).layers[1].mask.as_ref().unwrap().surface.format().sample, SampleType::U16);
        s.execute("image.mode.cmyk", json!({})).unwrap();
        s.execute("image.mode.bits32", json!({})).unwrap();
        s.execute("image.mode.lab", json!({})).unwrap();
        s.execute("image.mode.rgb", json!({})).unwrap();
        s.execute("image.mode.bits8", json!({})).unwrap();
        let d = doc(&s);
        assert_eq!((d.mode, d.depth), (ColorMode::Rgb, SampleType::U8));
        s.execute("edit.undo", json!({})).unwrap();
        assert_eq!(doc(&s).depth, SampleType::F32);
        let revision = s.active().unwrap().revision;
        s.execute("image.mode.bits32", json!({})).unwrap();
        assert_eq!(s.active().unwrap().revision, revision, "an unchanged bit depth must preserve the history branch");
        assert!(s.redo(), "selecting the current depth must not discard the undone conversion");
        assert_eq!(doc(&s).depth, SampleType::U8);
    }

    #[test]
    fn duplicate_document() {
        let mut s = session();
        let r = s.execute("image.duplicate", json!({"mergedOnly": true})).unwrap();
        assert_eq!(r["document"], json!(1));
        assert_eq!(s.documents().len(), 2);
        assert_eq!(doc(&s).layers.len(), 1);
        assert!(doc(&s).name.ends_with("copy"));
    }
}
