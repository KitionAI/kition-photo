//! Editable poster framing. Always plan against the source photograph, including after PSD import.
use std::sync::Arc;

use kition_photo_color::Color;
use kition_photo_doc::{Affine, Document, Fill, Layer, LayerContent, LayerId, ObjectLayer, Size, SmartSource};
use kition_photo_geom::Rect;
use kition_photo_raster::Surface;
use serde_json::{Value, json};

use crate::{EngineError, Result, Session, commands, inspect::xywh, object_layer_cmds};

mod measure;
mod placement;
#[cfg(test)]
mod tests;

use measure::{project, quiet_block, source_subjects, thumbnail};

pub(crate) struct Frame {
    pub layout: &'static str,
    pub subject: Rect,
    pub subjects: Vec<Rect>,
    pub free: Rect,
    pub tagline: Option<Rect>,
}

fn tag<'a>(layer: &'a Layer, key: &[u8; 4]) -> Option<&'a str> {
    let bytes = &layer.psd_blocks.iter().find(|(k, _)| k == key)?.1;
    std::str::from_utf8(bytes).ok().map(|s| s.trim_end_matches('\0'))
}

fn set_tag(layer: &mut Layer, key: [u8; 4], value: &str) {
    layer.psd_blocks.retain(|(k, _)| *k != key);
    layer.psd_blocks.push((key, Arc::new(value.as_bytes().into())));
}

pub(crate) fn photo_layer(doc: &Document) -> Result<&Layer> {
    let mut best = None;
    for (path, _, l) in doc.walk() {
        if !matches!(l.content, LayerContent::Smart(_) | LayerContent::Raster(_))
            || (1..=path.len()).any(|i| path.get(..i).and_then(|p| doc.layer_at(p)).is_some_and(|p| !p.visible))
        {
            continue;
        }
        let rank = (tag(l, b"kFrm").is_some(), matches!(l.content, LayerContent::Smart(_)));
        if best.is_none_or(|(r, _)| rank >= r) {
            best = Some((rank, l));
        }
    }
    best.map(|(_, l)| l).ok_or_else(|| EngineError::Other("Place a photo on the canvas first".into()))
}

fn field_below(doc: &Document, photo: LayerId) -> Option<&Layer> {
    let mut path = doc.path_of(photo)?;
    let index = path.last_mut()?;
    *index = index.checked_sub(1)?;
    doc.layer_at(&path).filter(|l| tag(l, b"kFld").is_some())
}

fn update_field(doc: &mut Document, photo: LayerId, kind: Option<&str>) {
    let current = field_below(doc, photo).map(|l| l.id);
    match (current, kind) {
        (Some(id), None) => {
            doc.remove(id);
        }
        (Some(id), Some(kind)) => {
            if let Some(l) = doc.layer_mut(id) {
                set_tag(l, *b"kFld", kind);
            }
        }
        (None, Some(kind)) => {
            let mut l = Layer::new("Poster background", LayerContent::Fill(Fill::Solid(Color::rgb(0.043, 0.067, 0.094))));
            set_tag(&mut l, *b"kFld", kind);
            let id = doc.insert_above(Some(photo), l);
            doc.shift(id, -1);
        }
        (None, None) => {}
    }
}

fn measured(doc: &Document, l: &Layer, placed_subjects: Option<Vec<Rect>>) -> Result<Frame> {
    let surface = l.surface().ok_or_else(|| EngineError::Other("Photo has no rendered pixels".into()))?;
    let canvas = doc.bounds();
    let field = field_below(doc, l.id).and_then(|l| tag(l, b"kFld"));
    let photo = if field.is_some() { surface.content_bounds().intersect(&canvas) } else { canvas };
    let mut subjects = placed_subjects.unwrap_or_else(|| source_subjects(surface, photo));
    for rect in &mut subjects {
        *rect = rect.intersect(&canvas);
    }
    subjects.retain(|r| !r.is_empty());
    let subject = union(&subjects);
    let (layout, free, tagline) = match field {
        Some("side") => ("band", Rect::new(photo.x1, 0, canvas.x1, canvas.y1), None),
        Some(_) => ("band", Rect::new(0, photo.y1, canvas.x1, canvas.y1), Some(Rect::new(0, 0, canvas.x1, photo.y0))),
        None => {
            let img = thumbnail(surface, photo, 96);
            let gap = canvas.width().min(canvas.height()).div_ceil(25) as i32;
            let preview = Affine { m: [img.w as f64 / f64::from(canvas.width()), 0., 0., img.h as f64 / f64::from(canvas.height()), 0., 0.] };
            let obstacles: Vec<_> = subjects.iter().map(|r| placement::mapped(r.inflate(gap), preview)).collect();
            ("full-bleed", project(quiet_block(&img, &obstacles), &img, canvas), None)
        }
    };
    let layout = if tag(l, b"kFrm") == Some("minimal") { "minimal" } else { layout };
    Ok(Frame { layout, subject, subjects, free, tagline })
}

pub(crate) fn areas(doc: &Document) -> Result<Frame> {
    let layer = photo_layer(doc)?;
    // Analyze the same original source as reframe. Analyzing a cropped cache can select a
    // different subject, especially on a busy background. For freely distorted or unavailable
    // sources, measure the actual visible rendering instead.
    let subjects = match &layer.content {
        LayerContent::Smart(sm)
            if sm.perspective.is_none()
                && sm.warp.is_none()
                && matches!(sm.transform.m, [a, 0., 0., d, _, _] if a > 0. && d > 0.)
                && tag(layer, b"kFrm").is_some() =>
        {
            object_layer_cmds::embedded_source_bytes(&doc.metadata, &sm.source)
                .and_then(|(name, bytes)| object_layer_cmds::source_image(&name, &bytes, doc.pixel_format()).ok())
                .map(|img| source_subjects(&img.surface, img.bounds).into_iter().map(|r| placement::mapped(r, sm.transform)).collect())
        }
        _ => None,
    };
    measured(doc, layer, subjects)
}

fn union(subjects: &[Rect]) -> Rect {
    subjects.iter().fold(Rect::EMPTY, |bounds, r| bounds.union(r))
}

pub(crate) fn cover(surface: &Surface, source: Rect, target: Size) -> Result<Affine> {
    placement::cover(source, target, union(&source_subjects(surface, source)))
}

// Keep raster photos at native resolution for future reflow. Only embed when their placement changes.
fn embedded_raster(doc: &Document, l: &Layer, surface: &Surface, bounds: Rect) -> Result<ObjectLayer> {
    let mut source = Document::new(&l.name, bounds.size(), doc.mode, doc.depth);
    source.icc_profile.clone_from(&doc.icc_profile);
    source.resolution_dpi = doc.resolution_dpi;
    source.color_table.clone_from(&doc.color_table);
    let local = kition_photo_algo::resample::translate_surface(surface, -bounds.x0, -bounds.y0);
    source.layers.push(Layer::new(&l.name, LayerContent::Raster(local)));
    let bytes = Arc::new(object_layer_cmds::encode_source(&source)?);
    Ok(ObjectLayer::new(SmartSource::Embedded { file_name: format!("{}.kphoto", l.name), bytes }, Affine::IDENTITY, None))
}

fn apply(doc: &mut Document, id: LayerId, requested: &str, size_changed: bool, allow_preview: bool) -> Result<(Frame, f64)> {
    let l = doc.layer(id).ok_or(EngineError::NoLayer(id))?;
    let embedded;
    let (surface, bounds) = match &l.content {
        LayerContent::Smart(sm) => {
            let Some((name, bytes)) = object_layer_cmds::embedded_source_bytes(&doc.metadata, &sm.source) else {
                // Typography can use the saved placement of an offline linked photo.
                if let Some(cache) = sm.cache.as_ref().filter(|_| allow_preview) {
                    let mut frame = measured(doc, l, None)?;
                    match requested {
                        "auto" => {}
                        "minimal" => frame.layout = "minimal",
                        "full-bleed"
                            if frame.layout == "full-bleed"
                                && (cache.content_bounds() == doc.bounds()
                                    || doc
                                        .bounds()
                                        .inflate(-(doc.size.width.min(doc.size.height).div_ceil(25) as i32))
                                        .contains_rect(&frame.subject)) => {}
                        "band" if frame.layout == "band" => {}
                        _ => return Err(EngineError::Other("Embed the linked photo to change its framing.".into())),
                    }
                    return Ok((frame, sm.transform.m[0]));
                }
                return Err(EngineError::Other("Reframing requires an embedded source".into()));
            };
            embedded = object_layer_cmds::source_image(&name, &bytes, doc.pixel_format())?;
            (embedded.surface.as_ref(), embedded.bounds)
        }
        LayerContent::Raster(s) => (s, s.content_bounds()),
        _ => return Err(EngineError::Other("Reframing requires a photo layer".into())),
    };
    if bounds.is_empty() {
        return Err(EngineError::Other("The photo contains no pixels".into()));
    }
    let subjects: Vec<_> = source_subjects(surface, bounds).into_iter().map(|r| r.translate(-bounds.x0, -bounds.y0)).collect();
    let placement = placement::choose(Rect::from_size(bounds.size()), doc.size, union(&subjects), requested)?;
    let transform = placement.transform;
    let obj = match &l.content {
        LayerContent::Smart(sm)
            if sm.transform != transform || sm.warp.is_some() || sm.perspective.is_some() || sm.cache.is_none() || size_changed =>
        {
            Some(sm.clone())
        }
        LayerContent::Raster(s) if transform != Affine::translate(f64::from(bounds.x0), f64::from(bounds.y0)) => {
            Some(embedded_raster(doc, l, s, bounds)?)
        }
        _ => None,
    };
    if let Some(mut sm) = obj {
        commands::check_pixels_unlocked(doc, id)?;
        sm.transform = transform;
        sm.warp = None;
        sm.perspective = None;
        sm.cache = object_layer_cmds::render(doc, &sm)?;
        doc.layer_mut(id).ok_or(EngineError::NoLayer(id))?.content = LayerContent::Smart(sm);
    }
    let side = placement::side_field(bounds.size(), doc.size);
    update_field(doc, id, placement.band.then_some(if side { "side" } else { "horizontal" }));
    let l = doc.layer_mut(id).ok_or(EngineError::NoLayer(id))?;
    set_tag(l, *b"kFrm", requested);
    let placed = subjects.into_iter().map(|r| placement::mapped(r, transform)).collect();
    Ok((measured(doc, doc.layer(id).ok_or(EngineError::NoLayer(id))?, Some(placed))?, transform.m[0]))
}

pub(crate) fn prepare(doc: &mut Document, layout: Option<&str>) -> Result<Frame> {
    let photo = photo_layer(doc)?;
    let id = photo.id;
    let requested = layout.or_else(|| tag(photo, b"kFrm")).unwrap_or("auto").to_string();
    apply(doc, id, &requested, false, true).map(|(frame, _)| frame)
}

pub(crate) fn reframe(s: &mut Session, p: &Value) -> Result<Value> {
    let d = s.active().ok_or(EngineError::NoDocument)?;
    let id = if p.get("layer").is_some() { commands::layer_param(s, p)? } else { photo_layer(&d.doc)?.id };
    commands::check_pixels_unlocked(&d.doc, id)?;
    let mut size = d.doc.size;
    if let Some(aspect) = p.get("aspect") {
        let (w, h) = match aspect.as_str() {
            Some("3:4") => (3, 4),
            Some("4:5") => (4, 5),
            Some("9:16") => (9, 16),
            Some("1:1") => (1, 1),
            Some("16:9") => (16, 9),
            _ => return Err(EngineError::Other("aspect must be 3:4, 4:5, 9:16, 1:1 or 16:9".into())),
        };
        size.height = (f64::from(size.width) * f64::from(h) / f64::from(w)).round().max(1.0) as u32;
    }
    let requested =
        p.get("layout").map(|v| v.as_str().ok_or_else(|| EngineError::Other("layout must be a string".into()))).transpose()?.unwrap_or("auto");
    s.edit("Reframe photo", |doc, _| {
        let size_changed = doc.size != size;
        doc.size = size;
        let (a, scale) = apply(doc, id, requested, size_changed, false)?;
        Ok(json!({"layer":id.0,"width":size.width,"height":size.height,"scale":scale*100.0,
            "layout":a.layout,"subject":xywh(a.subject),"subjects":a.subjects.into_iter().map(xywh).collect::<Vec<_>>(),"free":xywh(a.free),"tagline":a.tagline.map(xywh)}))
    })
}
