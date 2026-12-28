//! Image › Split into Layers (`image.splitLayers`): one flat picture layer becomes an editable
//! stack in a group: the sky, the background and the foreground (each a mask over one completed
//! plate), every subject on its own layer with an editable mask, small bright marks (embers,
//! sparkles) on an overlay layer, and the untouched picture as a hidden "Original" at the
//! bottom. The algorithms are in `kition_photo_algo::layer_split`.

use std::sync::Arc;

use kition_photo_algo::layer_split::{self, Band, Hint, Options, RgbImage, Split};
use kition_photo_algo::segment::{Sampler, SurfaceSampler};
use kition_photo_color::PixelFormat;
use kition_photo_doc::{Document, Layer, LayerContent, LayerId, LayerMask};
use kition_photo_geom::Rect;
use kition_photo_raster::Surface;
use serde_json::{Value, json};

use crate::commands::{CommandSpec, layer_param};
use crate::{EngineError, Result, Session};

pub(crate) const CMD: &str = "image.splitLayers";
/// The group's tag (settings JSON) and the children's role tag.
pub(crate) const GROUP_KEY: [u8; 4] = *b"kSpl";
pub(crate) const ROLE_KEY: [u8; 4] = *b"kRol";

fn bad(msg: impl Into<String>) -> EngineError {
    EngineError::BadParams { cmd: CMD.into(), msg: msg.into() }
}

/// The role a split layer was given (`subject`, `overlay`, `sky`, `background`, `foreground`,
/// `original`), when it is inside a split group.
pub(crate) fn role(layer: &Layer) -> Option<&str> {
    let data = layer.psd_blocks.iter().find(|(k, _)| *k == ROLE_KEY)?.1.as_slice();
    std::str::from_utf8(data.strip_suffix(&[0]).unwrap_or(data)).ok()
}

pub(crate) fn is_split(layer: &Layer) -> bool {
    layer.is_group() && layer.psd_blocks.iter().any(|(k, _)| *k == GROUP_KEY)
}

fn check(doc: &Document, l: &Layer) -> std::result::Result<(), String> {
    if l.surface().is_none() || l.is_group() {
        return Err(format!("the layer \"{}\" has no pixels to split", l.name));
    }
    if doc.bounds().is_empty() {
        return Err("the canvas is empty".into());
    }
    Ok(())
}

fn enabled(s: &Session) -> std::result::Result<(), String> {
    let d = s.active().ok_or("no document open")?;
    check(&d.doc, crate::active_layer_of(s)?)
}

fn int(v: &Value) -> Option<i32> {
    v.as_f64().filter(|f| f.is_finite()).map(|f| f.round() as i32)
}

/// A subject's `area` {x, y, width, height}.
fn rect(v: &Value) -> Result<Rect> {
    let form =
        || bad(format!("a subject's `area`: got {v}; write {{\"x\": n, \"y\": n, \"width\": n, \"height\": n}} in pixels with a positive size"));
    if v.as_object().is_none_or(|o| o.len() != 4) {
        return Err(form());
    }
    match (int(&v["x"]), int(&v["y"]), int(&v["width"]), int(&v["height"])) {
        (Some(x), Some(y), Some(w), Some(h)) if w > 0 && h > 0 => Ok(Rect::new(x, y, x.saturating_add(w), y.saturating_add(h))),
        _ => Err(form()),
    }
}

fn points(v: Option<&Value>) -> Result<Vec<(i32, i32)>> {
    let Some(v) = v else { return Ok(Vec::new()) };
    let list = v.as_array().ok_or_else(|| bad("points must be a list of [x, y]"))?;
    list.iter()
        .map(|p| match (p.get(0).and_then(int), p.get(1).and_then(int)) {
            (Some(x), Some(y)) => Ok((x, y)),
            _ => Err(bad("points must be a list of [x, y]")),
        })
        .collect()
}

fn flag(p: &Value, key: &str, default: bool) -> Result<bool> {
    match p.get(key) {
        None | Some(Value::Null) => Ok(default),
        Some(v) => v.as_bool().ok_or_else(|| bad(format!("{key} must be true or false"))),
    }
}

struct Params {
    opts: Options,
    names: Vec<(String, String)>,
    keep_original: bool,
}

fn params(p: &Value) -> Result<Params> {
    if !p.is_object() && !p.is_null() {
        return Err(bad("expected an object"));
    }
    let mut hints = Vec::new();
    if let Some(list) = p.get("subjects") {
        let list = list.as_array().ok_or_else(|| bad("subjects must be a list"))?;
        if list.len() > 8 {
            return Err(bad("at most 8 subjects"));
        }
        for s in list {
            let name = match s.get("name") {
                None | Some(Value::Null) => None,
                Some(v) => Some(v.as_str().ok_or_else(|| bad("a subject's name must be a string"))?.chars().take(64).collect()),
            };
            let r = s.get("area").ok_or_else(|| bad("each subject needs an `area` {x, y, width, height}"))?;
            hints.push(Hint { name, rect: rect(r)?, include: points(s.get("include"))?, exclude: points(s.get("exclude"))? });
        }
    }
    let mut names = Vec::new();
    if let Some(n) = p.get("names") {
        let n = n.as_object().ok_or_else(|| bad("names must map sky, background, foreground or overlay to a name"))?;
        for (k, v) in n {
            if !matches!(k.as_str(), "sky" | "background" | "foreground" | "overlay" | "original") {
                return Err(bad(format!("names has no layer \"{k}\" (sky, background, foreground, overlay, original)")));
            }
            let v = v.as_str().filter(|s| !s.trim().is_empty()).ok_or_else(|| bad("names must be non-empty strings"))?;
            names.push((k.clone(), v.chars().take(64).collect()));
        }
    }
    let opts = Options {
        hints,
        auto_subjects: flag(p, "autoSubjects", true)?,
        overlays: flag(p, "overlays", true)?,
        strata: flag(p, "strata", true)?,
        fill: flag(p, "fill", true)?,
    };
    Ok(Params { opts, names, keep_original: flag(p, "keepOriginal", true)? })
}

fn run(s: &mut Session, p: &Value) -> Result<Value> {
    let id = layer_param(s, p)?;
    let Params { opts, names, keep_original } = params(p)?;
    {
        let doc = &s.active().ok_or(EngineError::NoDocument)?.doc;
        check(doc, doc.layer(id).ok_or(EngineError::NoLayer(id))?).map_err(EngineError::Other)?;
    }
    crate::jobs::edit_job(
        s,
        "Split into Layers",
        move |doc, active, ctx| {
            ctx.progress(0.01, "Reading the picture");
            let canvas = doc.bounds();
            let src = doc.layer(id).ok_or(EngineError::NoLayer(id))?;
            let surf = src.surface().ok_or_else(|| EngineError::Other("the layer has no pixels".into()))?;
            let img: RgbImage = SurfaceSampler(surf).rgb(canvas);
            let cancel = || ctx.cancelled();
            let progress = |f: f32| ctx.progress(0.02 + 0.9 * f, "Splitting into layers");
            let split =
                layer_split::split(&img, &opts, &kition_photo_raster::Interrupt::new(&cancel, &progress)).map_err(|_| EngineError::Cancelled)?;
            ctx.progress(0.95, "Building the layers");
            let answer = build(doc, id, &split, &names, keep_original)?;
            *active = answer["group"].as_u64().map(LayerId);
            Ok(answer)
        },
        |answer| answer,
    )
}

fn tag(layer: &mut Layer, role: &str) {
    layer.psd_blocks.retain(|(k, _)| *k != ROLE_KEY);
    layer.psd_blocks.push((ROLE_KEY, Arc::new(role.as_bytes().to_vec())));
}

/// A pixel layer from straight RGBA over `r` (row-major), in the document's colour model.
fn raster(name: &str, fmt: PixelFormat, r: Rect, rgba: impl Fn(usize) -> [f32; 4]) -> Layer {
    let n = fmt.channels();
    let mut data = vec![0.0f32; r.width() as usize * r.height() as usize * n];
    for (i, px) in data.chunks_exact_mut(n).enumerate() {
        kition_photo_raster::from_rgba_into(&fmt, rgba(i), px);
    }
    let mut s = Surface::new(fmt);
    s.write_region(r, &data);
    s.prune();
    Layer::new(name, LayerContent::Raster(s))
}

/// A layer mask from coverage over `r` (hidden outside it).
fn mask(r: Rect, cover: impl Fn(usize) -> f32) -> LayerMask {
    let bytes: Vec<u8> = (0..r.width() as usize * r.height() as usize).map(|i| (cover(i).clamp(0.0, 1.0) * 255.0).round() as u8).collect();
    let mut s = Surface::from_interleaved(PixelFormat::GRAY8, r, &bytes);
    s.prune();
    LayerMask { surface: s, ..LayerMask::hide_all() }
}

fn bounds_json(r: Rect) -> Value {
    kition_photo_doc::slices::rect_frame::json(&r)
}

fn r3(v: f32) -> f64 {
    (f64::from(v) * 1000.0).round() / 1000.0
}

/// Replaces layer `id` by the split's group and answers what was made.
fn build(doc: &mut Document, id: LayerId, split: &Split, names: &[(String, String)], keep_original: bool) -> Result<Value> {
    let canvas = doc.bounds();
    let base = doc.pixel_format();
    let fmt = PixelFormat::new(base.mode, base.sample, true);
    let named = |key: &str, default: &str| names.iter().find(|(k, _)| k == key).map_or_else(|| default.to_owned(), |(_, v)| v.clone());
    let source = doc.layer(id).ok_or(EngineError::NoLayer(id))?;
    let source_name = source.name.clone();
    let mut children: Vec<Layer> = Vec::new();
    let mut listed: Vec<Value> = Vec::new();
    let mut warnings: Vec<&str> = Vec::new();
    let mut original_id = None;
    if keep_original {
        let mut original = source.duplicate();
        original.name = named("original", "Original");
        original.visible = false;
        original.locks = Default::default();
        original.mask = None;
        tag(&mut original, "original");
        original_id = Some(original.id);
        children.push(original);
    }
    let w = split.w;
    for stratum in &split.strata {
        let (key, default) = match stratum.band {
            Band::Sky => ("sky", stratum.name.as_str()),
            Band::Background => ("background", stratum.name.as_str()),
            Band::Foreground => ("foreground", stratum.name.as_str()),
        };
        let mut l = raster(&named(key, default), fmt, canvas, |i| {
            let p = split.plate[i];
            [p[0], p[1], p[2], 1.0]
        });
        l.mask = Some(mask(canvas, |i| stratum.mask[i]));
        tag(&mut l, stratum.band.key());
        let cover = coverage_bounds(&stratum.mask, w, 0.5);
        listed.push(json!({"layer": l.id.0, "name": l.name, "role": stratum.band.key(), "area": bounds_json(cover)}));
        children.push(l);
    }
    if split.strata.is_empty() {
        let mut l = raster(&named("background", "Background"), fmt, canvas, |i| {
            let p = split.plate[i];
            [p[0], p[1], p[2], 1.0]
        });
        tag(&mut l, "background");
        listed.push(json!({"layer": l.id.0, "name": l.name, "role": "background", "area": bounds_json(canvas)}));
        children.push(l);
    }
    for sub in &split.subjects {
        let b = sub.matte.bbox;
        let mut l = raster(&sub.name, fmt, b, |i| {
            let c = sub.colour[i];
            [c[0], c[1], c[2], 1.0]
        });
        l.mask = Some(mask(b, |i| sub.matte.alpha[i]));
        tag(&mut l, "subject");
        let q = sub.quality;
        let mut flags = Vec::new();
        if q.halo > layer_split::quality::HALO_LIMIT {
            flags.push("photo.split-matte-halo");
        }
        if q.uncertain > layer_split::quality::UNCERTAIN_LIMIT {
            flags.push("photo.split-matte-uncertain");
        }
        warnings.extend(&flags);
        listed.push(json!({
            "layer": l.id.0, "name": l.name, "role": "subject", "area": bounds_json(sub.matte.content(0.02)),
            "edge": {"uncertain": r3(q.uncertain), "halo": r3(q.halo)},
        }));
        children.push(l);
    }
    if let Some(o) = &split.overlay {
        let mut l = raster(&named("overlay", &o.name), fmt, o.bbox, |i| o.rgba[i]);
        tag(&mut l, "overlay");
        listed.push(json!({"layer": l.id.0, "name": l.name, "role": "overlay", "area": bounds_json(o.bbox), "marks": o.marks}));
        children.push(l);
    }
    if split.fill.seam > layer_split::quality::SEAM_LIMIT {
        warnings.push("photo.split-fill-seam");
    }
    // "Background layers" would read as the background stratum: a flat Background becomes "Split layers".
    let title = if source_name == "Background" { "Split layers".to_owned() } else { format!("{source_name} layers") };
    let mut group = Layer::group(title, children);
    let settings = json!({"version": 1, "source": source_name});
    group.psd_blocks.push((GROUP_KEY, Arc::new(serde_json::to_vec(&settings).map_err(|e| EngineError::Other(e.to_string()))?)));
    let gid = doc.insert_above(Some(id), group);
    doc.remove(id);
    doc.selection = None;
    // Top first, as the Layers panel lists them.
    listed.reverse();
    warnings.dedup();
    Ok(json!({
        "group": gid.0,
        "layers": listed,
        "original": original_id.map(|i| i.0),
        "filled": {"pixels": split.fill.area, "seam": r3(split.fill.seam)},
        "compositeError": r3(split.composite_error),
        "warnings": warnings,
    }))
}

fn coverage_bounds(m: &[f32], w: usize, t: f32) -> Rect {
    let mut r = Rect::EMPTY;
    let h = m.len() / w.max(1);
    for y in 0..h {
        let row = &m[y * w..(y + 1) * w];
        if let (Some(x0), Some(x1)) = (row.iter().position(|v| *v > t), row.iter().rposition(|v| *v > t)) {
            r = r.union(&Rect::new(x0 as i32, y as i32, x1 as i32 + 1, y as i32 + 1));
        }
    }
    r
}

/// Split into Layers command spec (no menu item yet: run from the command API or by agents).
pub fn specs() -> Vec<CommandSpec> {
    vec![CommandSpec {
        id: CMD,
        label: "Split into Layers",
        menu: &[],
        shortcut: None,
        params: r##"{"layer":id?,"subjects":[{"name":str?,"area":{"x":px,"y":px,"width":px,"height":px},"include":[[x,y]]?,"exclude":[[x,y]]?}]?,"autoSubjects":bool=true,"overlays":bool=true,"strata":bool=true,"fill":bool=true,"keepOriginal":bool=true,"names":{"sky":str?,"background":str?,"foreground":str?,"overlay":str?,"original":str?}?} → {group,layers:[{layer,name,role,area,edge?,marks?}],original,filled:{pixels,seam},compositeError,warnings} (replaces the layer by a group: hidden Original, Sky/Background/Foreground masks over one completed plate, one masked layer per subject, an overlay of small bright marks)"##,
        enabled,
        run,
        journal: true,
    }]
}

#[cfg(test)]
mod tests;
