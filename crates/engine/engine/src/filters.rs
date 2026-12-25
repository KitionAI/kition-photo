//! `filter.*` commands (the Filter menu) backed by `kition-photo-algo`.
//!
//! Every command acts on the active pixel layer (or the cached pixels of a
//! object layer, recording an editable filter), respects the selection, and is
//! undoable. `filter.lastFilter` re-runs the most recent filter command.

use kition_photo_algo::{
    self as algo, Distribution, FilterParams, PolarMode, Preserve, RadialMethod, RadialQuality, RippleSize, SpherizeMode, UndefinedAreas, WaveType,
};
use kition_photo_doc::{EditableFilter, LayerContent};
use serde_json::{Value, json};

use crate::commands::CommandSpec;
use crate::{EngineError, Result, Session};

fn f(p: &Value, k: &str, d: f32) -> f32 {
    p.get(k).and_then(Value::as_f64).map_or(d, |v| v as f32)
}
fn i(p: &Value, k: &str, d: i32) -> i32 {
    // Clamped like the neighbouring filter params: an out-of-range value saturates instead of
    // wrapping through `as i32` (`3e9` used to come back as a negative offset).
    p.get(k)
        .and_then(|v| v.as_i64().or_else(|| v.as_f64().map(|f| f.round() as i64)))
        .map_or(d, |v| v.clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32)
}
fn b(p: &Value, k: &str, d: bool) -> bool {
    p.get(k).and_then(Value::as_bool).unwrap_or(d)
}
fn s<'a>(p: &'a Value, k: &str, d: &'a str) -> &'a str {
    p.get(k).and_then(Value::as_str).unwrap_or(d)
}
fn undefined(p: &Value) -> UndefinedAreas {
    match s(p, "undefinedAreas", "wrap") {
        "repeat" => UndefinedAreas::Repeat,
        "transparent" => UndefinedAreas::Transparent,
        _ => UndefinedAreas::Wrap,
    }
}

/// Minimum / Maximum › Preserve (the default is Squareness).
fn preserve(p: &Value) -> Preserve {
    if s(p, "preserve", "squareness") == "roundness" { Preserve::Roundness } else { Preserve::Squareness }
}

/// One-step presets (no dialog): the history step they record (their own name, not the generic
/// algorithm's) and the fixed parameters, tuned to match the reference app's fixed-strength filters.
fn preset(id: &str) -> Option<(&'static str, FilterParams)> {
    Some(match id {
        "filter.blur.blur" => ("Blur", FilterParams::GaussianBlur { radius: 0.6 }),
        "filter.blur.blurMore" => ("Blur More", FilterParams::GaussianBlur { radius: 1.4 }),
        "filter.sharpen.sharpen" => ("Sharpen", FilterParams::UnsharpMask { amount: 60.0, radius: 0.5, threshold: 0.0 }),
        "filter.sharpen.sharpenMore" => ("Sharpen More", FilterParams::UnsharpMask { amount: 150.0, radius: 0.6, threshold: 0.0 }),
        "filter.sharpen.sharpenEdges" => ("Sharpen Edges", FilterParams::UnsharpMask { amount: 100.0, radius: 0.8, threshold: 6.0 }),
        "filter.noise.despeckle" => ("Despeckle", FilterParams::SurfaceBlur { radius: 2.0, threshold: 12.0 }),
        _ => return None,
    })
}

/// A command's angle (degrees, x+ toward y+ positive: clockwise on screen) as the algorithms
/// that count counter-clockwise (y up) take it: Motion Blur, Emboss, Oil Paint's light, Relight,
/// Lighting Effects' infinite light and Tilt-Shift.
pub(crate) fn ccw(angle: f32) -> f32 {
    if angle == 0.0 { 0.0 } else { -angle }
}

/// Builds the algorithm parameters for a filter command id from JSON params
/// (dialog units).
pub fn params_for(id: &str, p: &Value) -> Option<FilterParams> {
    if let Some((_, fp)) = preset(id) {
        return Some(fp);
    }
    Some(match id {
        "filter.blur.gaussianBlur" => FilterParams::GaussianBlur { radius: f(p, "radius", 1.0).clamp(0.1, 1000.0) },
        "filter.blur.boxBlur" => FilterParams::BoxBlur { radius: f(p, "radius", 1.0).clamp(1.0, 2000.0) },
        "filter.blur.motionBlur" => FilterParams::MotionBlur { angle: ccw(f(p, "angle", 0.0)), distance: f(p, "distance", 10.0).clamp(1.0, 2000.0) },
        "filter.blur.radialBlur" => FilterParams::RadialBlur {
            amount: f(p, "amount", 10.0).clamp(1.0, 100.0),
            method: if s(p, "method", "spin") == "zoom" { RadialMethod::Zoom } else { RadialMethod::Spin },
            quality: match s(p, "quality", "good") {
                "draft" => RadialQuality::Draft,
                "best" => RadialQuality::Best,
                "good" => RadialQuality::Good,
                _ => RadialQuality::Good,
            },
            center_x: f(p, "centerX", 0.5),
            center_y: f(p, "centerY", 0.5),
        },
        "filter.blur.surfaceBlur" => {
            FilterParams::SurfaceBlur { radius: f(p, "radius", 5.0).clamp(1.0, 100.0), threshold: f(p, "threshold", 15.0).clamp(2.0, 255.0) }
        }
        "filter.sharpen.unsharpMask" => FilterParams::UnsharpMask {
            amount: f(p, "amount", 0.5).clamp(0.01, 5.0) * 100.0,
            radius: f(p, "radius", 1.0).clamp(0.1, 1000.0),
            threshold: f(p, "threshold", 0.0).clamp(0.0, 255.0),
        },
        "filter.sharpen.smartSharpen" => FilterParams::SmartSharpen {
            amount: f(p, "amount", 1.0).clamp(0.01, 5.0) * 100.0,
            radius: f(p, "radius", 1.0).clamp(0.1, 64.0),
            reduce_noise: f(p, "reduceNoise", 0.1).clamp(0.0, 1.0) * 100.0,
        },
        "filter.other.highPass" => FilterParams::HighPass { radius: f(p, "radius", 10.0).clamp(0.1, 1000.0) },
        "filter.noise.addNoise" => FilterParams::AddNoise {
            amount: f(p, "amount", 0.125).clamp(0.001, 4.0) * 100.0,
            distribution: if s(p, "distribution", "uniform") == "gaussian" { Distribution::Gaussian } else { Distribution::Uniform },
            monochromatic: b(p, "monochromatic", false),
            seed: i(p, "seed", 0) as u32,
        },
        "filter.noise.median" => FilterParams::Median { radius: f(p, "radius", 1.0).clamp(1.0, 500.0) },
        "filter.noise.dustAndScratches" => {
            FilterParams::DustAndScratches { radius: f(p, "radius", 1.0).clamp(1.0, 500.0), threshold: f(p, "threshold", 0.0).clamp(0.0, 255.0) }
        }
        "filter.other.minimum" => FilterParams::Minimum { radius: f(p, "radius", 1.0).clamp(0.2, 500.0), preserve: preserve(p) },
        "filter.other.maximum" => FilterParams::Maximum { radius: f(p, "radius", 1.0).clamp(0.2, 500.0), preserve: preserve(p) },
        "filter.other.offset" => FilterParams::Offset { horizontal: i(p, "horizontal", 0), vertical: i(p, "vertical", 0), undefined: undefined(p) },
        "filter.pixelate.mosaic" => FilterParams::Mosaic { cell_size: f(p, "cellSize", 10.0).clamp(2.0, 200.0) },
        "filter.stylize.emboss" => FilterParams::Emboss {
            angle: ccw(f(p, "angle", -135.0)),
            height: f(p, "height", 3.0).clamp(1.0, 100.0),
            amount: f(p, "amount", 1.0).clamp(0.01, 5.0) * 100.0,
        },
        "filter.stylize.findEdges" => FilterParams::FindEdges,
        "filter.stylize.solarize" => FilterParams::Solarize,
        "filter.distort.twirl" => FilterParams::Twirl { angle: f(p, "angle", 50.0).clamp(-999.0, 999.0) },
        "filter.distort.pinch" => FilterParams::Pinch { amount: f(p, "amount", 0.5).clamp(-1.0, 1.0) * 100.0 },
        "filter.distort.spherize" => FilterParams::Spherize {
            amount: f(p, "amount", 1.0).clamp(-1.0, 1.0) * 100.0,
            mode: match s(p, "mode", "normal") {
                "horizontalOnly" => SpherizeMode::HorizontalOnly,
                "verticalOnly" => SpherizeMode::VerticalOnly,
                _ => SpherizeMode::Normal,
            },
        },
        "filter.distort.wave" => FilterParams::Wave {
            generators: i(p, "generators", 5).clamp(1, 999) as u32,
            wavelength_min: f(p, "wavelengthMin", 10.0).clamp(1.0, 998.0),
            wavelength_max: f(p, "wavelengthMax", 120.0).clamp(2.0, 999.0),
            amplitude_min: f(p, "amplitudeMin", 5.0).clamp(1.0, 998.0),
            amplitude_max: f(p, "amplitudeMax", 35.0).clamp(1.0, 999.0),
            wave_type: match s(p, "kind", "sine") {
                "triangle" => WaveType::Triangle,
                "square" => WaveType::Square,
                _ => WaveType::Sine,
            },
            undefined: undefined(p),
            seed: i(p, "seed", 0) as u32,
        },
        "filter.distort.ripple" => FilterParams::Ripple {
            amount: f(p, "amount", 100.0).clamp(-999.0, 999.0),
            size: match s(p, "size", "medium") {
                "small" => RippleSize::Small,
                "large" => RippleSize::Large,
                _ => RippleSize::Medium,
            },
        },
        "filter.distort.polarCoordinates" => FilterParams::PolarCoordinates {
            mode: if s(p, "mode", "rectangularToPolar") == "polarToRectangular" {
                PolarMode::PolarToRectangular
            } else {
                PolarMode::RectangularToPolar
            },
        },
        _ => return crate::filters_ext::params_for(id, p),
    })
}

/// Runs filter command `id` with JSON `params` on `surf` (the pixel function behind every
/// `filter.*` command; editable filters re-run it on re-render). `bounds` frames distortions;
/// `selection` limits the result. Like layer filters, neighbourhood filters repeat the edge pixels
/// of `canvas` ∪ the surface's content instead of fading in transparency, and the output is
/// clipped to it. `None` for ids that aren't pixel filters.
pub fn apply_filter_to_surface(
    id: &str,
    params: &Value,
    surf: &kition_photo_raster::Surface,
    bounds: kition_photo_geom::Rect,
    selection: Option<&kition_photo_raster::Surface>,
    canvas: kition_photo_geom::Rect,
) -> Option<kition_photo_raster::Surface> {
    // Liquify / Pin Warp / Perspective Warp editable filters (distort_cmds).
    if let Some(out) = crate::distort_cmds::apply_to_surface(id, params, surf, canvas) {
        return Some(out);
    }
    // Lens Correction / Adaptive Wide Angle / Raw Develop editable filters (lens_cmds).
    if let Some(out) = crate::lens_cmds::apply_to_surface(id, params, surf, canvas) {
        return Some(out);
    }
    // Image › Adjustments recorded as editable filters (Levels, Curves, Shadows/Highlights… from PSD).
    if let Some(kind) = id.strip_prefix("image.adjustments.") {
        return crate::adjust_cmds::adjust_as_filter(kind, params, surf);
    }
    // WebAssembly plug-in editable filters (plugin_cmds).
    if id == crate::plugin_cmds::RUN {
        return crate::plugin_cmds::apply_to_surface(id, params, surf, selection, canvas);
    }
    let fp = params_for(id, params)?;
    let sel_bounds = selection.map(kition_photo_raster::Surface::content_bounds);
    let content = surf.content_bounds();
    let area = algo::output_area(&fp, content, bounds, sel_bounds);
    Some(algo::apply_in(surf, &fp, area, bounds, selection, canvas.union(&content)))
}

pub(crate) fn has_filterable_layer(s: &Session) -> std::result::Result<(), String> {
    has_filterable_target(s, None)
}

pub(crate) fn has_filterable_target(s: &Session, target: Option<kition_photo_doc::LayerId>) -> std::result::Result<(), String> {
    // A targeted alpha channel or Quick Mask is filtered instead of the layer (channel_cmds).
    if crate::channel_cmds::edits_channel(s) {
        return Ok(());
    }
    let d = s.active().ok_or("no document open")?;
    let id = target.or(d.active_layer).ok_or("no active layer")?;
    let l = d.doc.layer(id).ok_or("no active layer")?;
    match &l.content {
        LayerContent::Raster(_) => Ok(()),
        LayerContent::Smart(sm) if sm.cache.is_some() => Ok(()),
        other => Err(format!("filters need a pixel layer (active layer is {} {} layer)", other.article(), other.kind_name())),
    }
}

/// The words each filter's word parameters take. [`run_filter`] refuses another word here,
/// naming the parameter, what it got and the words, before [`params_for`] reads them.
const WORDS: &[(&str, &str, &[&str])] = &[
    ("filter.blur.radialBlur", "method", &["spin", "zoom"]),
    ("filter.blur.radialBlur", "quality", &["draft", "good", "best"]),
    ("filter.noise.addNoise", "distribution", &["uniform", "gaussian"]),
    ("filter.other.minimum", "preserve", &["squareness", "roundness"]),
    ("filter.other.maximum", "preserve", &["squareness", "roundness"]),
    ("filter.other.offset", "undefinedAreas", &["wrap", "repeat", "transparent"]),
    ("filter.distort.spherize", "mode", &["normal", "horizontalOnly", "verticalOnly"]),
    ("filter.distort.wave", "kind", &["sine", "triangle", "square"]),
    ("filter.distort.wave", "undefinedAreas", &["wrap", "repeat", "transparent"]),
    ("filter.distort.ripple", "size", &["small", "medium", "large"]),
    ("filter.distort.polarCoordinates", "mode", &["rectangularToPolar", "polarToRectangular"]),
    (
        "filter.pixelate.mezzotint",
        "kind",
        &[
            "fineDots",
            "mediumDots",
            "grainyDots",
            "coarseDots",
            "shortLines",
            "mediumLines",
            "longLines",
            "shortStrokes",
            "mediumStrokes",
            "longStrokes",
        ],
    ),
    ("filter.stylize.diffuse", "mode", &["normal", "darkenOnly", "lightenOnly", "anisotropic"]),
    ("filter.stylize.extrude", "kind", &["blocks", "pyramids"]),
    ("filter.stylize.extrude", "depthMode", &["random", "levelBased"]),
    ("filter.stylize.tiles", "fill", &["background", "foreground", "inverse", "unaltered"]),
    ("filter.stylize.traceContour", "edge", &["lower", "upper"]),
    ("filter.stylize.wind", "method", &["wind", "blast", "stagger"]),
    ("filter.distort.displace", "undefinedAreas", &["wrap", "repeat", "transparent"]),
    ("filter.distort.shear", "undefinedAreas", &["wrap", "repeat", "transparent"]),
    ("filter.distort.zigZag", "style", &["aroundCenter", "outFromCenter", "pondRipples"]),
    ("filter.render.lensFlare", "lens", &["zoom", "prime35", "prime105", "moviePrime"]),
    ("filter.render.lightingEffects", "lightType", &["spot", "point", "infinite"]),
    ("filter.render.lightingEffects", "texture", &["none", "red", "green", "blue", "alpha", "luminance"]),
    ("filter.blur.smartBlur", "quality", &["low", "medium", "high"]),
    ("filter.blur.smartBlur", "mode", &["normal", "edgeOnly", "overlayEdge"]),
    ("filter.blur.lensBlur", "shape", &["triangle", "square", "pentagon", "hexagon", "heptagon", "octagon"]),
    ("filter.blur.lensBlur", "depthMap", &["none", "transparency", "layerMask"]),
    ("filter.blur.lensBlur", "distribution", &["uniform", "gaussian"]),
    ("filter.blur.shapeBlur", "shape", &["circle", "ring", "square", "diamond", "triangle", "hexagon", "star", "heart", "cross"]),
    ("filter.video.deInterlace", "eliminate", &["oddFields", "evenFields"]),
    ("filter.other.hsbHsl", "inputMode", &["rgb", "hsb", "hsl"]),
    ("filter.other.hsbHsl", "rowOrder", &["rgb", "hsb", "hsl"]),
];

/// Refuses a word parameter of filter `id` outside the words [`WORDS`] lists for it.
pub(crate) fn check_words(id: &str, p: &Value) -> Result<()> {
    for (_, key, words) in WORDS.iter().filter(|(cmd, _, _)| *cmd == id) {
        if let Some(v) = p.get(*key)
            && !v.as_str().is_some_and(|w| words.contains(&w))
        {
            return Err(EngineError::BadParams { cmd: id.into(), msg: format!("`{key}`: got {v}; write one of {}", words.join(", ")) });
        }
    }
    Ok(())
}

pub(crate) fn run_filter(s: &mut Session, id: &str, p: &Value) -> Result<Value> {
    // Session state some filters read (colours) becomes explicit params; external inputs resolve here.
    let prepared = crate::filters_ext::prepare(s, id, p);
    let p = &prepared;
    check_words(id, p)?;
    crate::filters_ext::check_lists(id, p)?;
    let mut fp = params_for(id, p).ok_or_else(|| EngineError::Other(format!("unknown filter {id}")))?;
    crate::filters_ext::resolve(s, &mut fp, p)?;
    let trial = s.heeded_trial();
    let (reduction, window) = trial.map_or((1, None), |trial| (trial.reduction, trial.window));
    fp = fp.reduced(reduction).ok_or_else(|| crate::trial::not_reduced(id))?;
    let layer = match p.get("layer").and_then(Value::as_u64) {
        Some(l) => kition_photo_doc::LayerId(l),
        None => s.active().and_then(|d| d.active_layer).ok_or(EngineError::Other("no active layer".into()))?,
    };
    let label = preset(id).map_or(fp.label(), |(name, _)| name).to_string();
    let msg = label.clone();
    let mut params = p.clone();
    if let Value::Object(m) = &mut params {
        m.remove("__kind");
    }
    let id = id.to_string();
    let p = p.clone();
    let layer_id = layer.0;
    // A background job when started with `Session::start`: the filter runs on a worker,
    // checking for cancellation before every tile.
    crate::jobs::edit_job(
        s,
        &label,
        move |doc, _, ctx| {
            let filter =
                |surf: &kition_photo_raster::Surface, fp: &FilterParams, area, bounds, sel: Option<&kition_photo_raster::Surface>, extent| {
                    ctx.stage(0.0, 1.0, &msg, |ctl| algo::apply_in_with(surf, fp, area, bounds, sel, extent, ctl)).ok_or(EngineError::Cancelled)
                };
            let selection = doc.selection.clone();
            let sel_bounds = selection.as_ref().map(kition_photo_raster::Surface::content_bounds);
            // Distortions centre on the selection when there is one, else the canvas.
            let doc_bounds = doc.bounds();
            let bounds = sel_bounds.filter(|b| !b.is_empty()).unwrap_or(doc_bounds);
            // Neighbourhood filters repeat edge pixels at the canvas edge (or past it, where the
            // layer has off-canvas pixels) instead of fading in transparency.
            if let Some(surf) = crate::channel_cmds::channel_surface_for_filter(doc, Some(layer), &p)? {
                let content = surf.content_bounds();
                let area = algo::output_area(&fp, content, bounds, sel_bounds);
                *surf = filter(surf, &fp, area, bounds, selection.as_ref(), doc_bounds.union(&content))?;
                return Ok(fp.clone());
            }
            // Filters that make pixels transparent (Color to Alpha) turn the Background into a
            // normal layer first, as the erasers do: it can't hold transparency.
            if fp.makes_transparency() {
                crate::extra_cmds::background_to_layer_for_mask(doc, layer);
            }
            let locks = doc.effective_locks(layer);
            let l = doc.layer_mut(layer).ok_or(EngineError::NoLayer(layer))?;
            if locks.pixels || locks.all {
                return Err(EngineError::Other(format!("Could not complete your request because the layer \"{}\" is locked", l.name)));
            }
            // Putting the old alpha back (below) would leave unmixed colours fully opaque.
            if locks.transparency && fp.makes_transparency() && matches!(l.content, LayerContent::Raster(_)) {
                return Err(EngineError::Other(format!(
                    "Could not complete your request because the transparency of layer \"{}\" is locked",
                    l.name
                )));
            }
            let mut fp = fp.clone();
            crate::filters_ext::resolve_in_layer(&mut fp, l, bounds);
            let surf = match &mut l.content {
                LayerContent::Raster(surf) => surf,
                LayerContent::Smart(_) => {
                    if reduction > 1 {
                        return Err(crate::trial::not_reduced(&id));
                    }
                    // Non-destructive: record the filter and re-render the object layer from its source.
                    let sf = EditableFilter {
                        command: id.clone(),
                        params: params.clone(),
                        blend: kition_photo_color::BlendMode::Normal,
                        opacity: 1.0,
                        visible: true,
                    };
                    return crate::object_layer_cmds::add_editable_filter(doc, layer, sf, selection.as_ref()).map(|()| fp);
                }
                _ => return Err(EngineError::Other("not a pixel layer".into())),
            };
            let tried_as = format!("{id}{}", if locks.transparency { ", alpha kept" } else { "" });
            let slices = |surf: &kition_photo_raster::Surface| {
                let content = surf.content_bounds();
                let area = algo::output_area(&fp, content, bounds, sel_bounds);
                let slices = algo::Slices::new(surf, &fp, area, bounds, selection.as_ref(), doc_bounds.union(&content))?;
                Some(Box::new(FilterSlices { slices, alpha_of: locks.transparency.then(|| surf.clone()) }) as Box<dyn crate::trial::Slices>)
            };
            crate::trial::once(trial, &tried_as, &p, selection.as_ref(), surf, slices, |surf| {
                let before = locks.transparency.then(|| surf.clone());
                let content = surf.content_bounds();
                let area = algo::output_area(&fp, content, bounds, sel_bounds);
                let area = window.map_or(area, |window| area.intersect(&window));
                *surf = filter(surf, &fp, area, bounds, selection.as_ref(), doc_bounds.union(&content))?;
                if let Some(before) = &before {
                    keep_alpha(before, surf);
                }
                Ok(())
            })?;
            Ok(fp)
        },
        move |fp| json!({ "layer": layer_id, "filter": serde_json::to_value(&fp).unwrap_or(Value::Null) }),
    )
}

/// A filter on a layer, a slice at a time.
struct FilterSlices {
    slices: algo::Slices,
    /// Lock transparency: the layer as it was, whose alpha stays.
    alpha_of: Option<kition_photo_raster::Surface>,
}

impl crate::trial::Slices for FilterSlices {
    fn go_on(&mut self, pixels: u32) -> Result<bool> {
        self.slices.go_on(pixels).ok_or(EngineError::Cancelled)
    }
    fn done(self: Box<Self>) -> kition_photo_raster::Surface {
        let mut surf = self.slices.done();
        if let Some(before) = &self.alpha_of {
            keep_alpha(before, &mut surf);
        }
        surf
    }
}

/// Lock transparency: put the layer's alpha back after a filter, in the tiles it changed.
fn keep_alpha(old: &kition_photo_raster::Surface, new: &mut kition_photo_raster::Surface) {
    if old.format() != new.format() || !new.format().alpha {
        return;
    }
    let mut coords: Vec<_> = new.tiles().filter(|(c, t)| old.tile(**c).is_none_or(|o| !std::sync::Arc::ptr_eq(o, t))).map(|(c, _)| *c).collect();
    coords.extend(old.tiles().filter(|(c, _)| new.tile(**c).is_none()).map(|(c, _)| *c));
    // Alpha is a pixel's last sample: its bytes are put back as they were.
    let bpp = new.format().bytes_per_pixel();
    let alpha = bpp - new.format().sample.bytes()..bpp;
    let blank = old.default_bytes().get(alpha.clone()).unwrap_or_default().to_vec();
    for c in coords {
        let was = old.tile(c).cloned();
        let bytes = new.tile_mut(c).bytes_mut();
        match &was {
            Some(was) => {
                for (px, was) in bytes.chunks_exact_mut(bpp).zip(was.bytes().chunks_exact(bpp)) {
                    px[alpha.clone()].copy_from_slice(&was[alpha.clone()]);
                }
            }
            None => {
                for px in bytes.chunks_exact_mut(bpp) {
                    px[alpha.clone()].copy_from_slice(&blank);
                }
            }
        }
    }
    new.prune();
}

macro_rules! filter_cmd {
    ($id:literal, $label:literal, [$($m:literal),*], $params:literal) => {
        CommandSpec {
            id: $id,
            label: $label,
            menu: &[$($m),*],
            shortcut: None,
            params: $params,
            enabled: has_filterable_layer,
            run: |s, p| run_filter(s, $id, p),
            journal: true,
        }
    };
}

/// The filter command specs.
pub fn specs() -> Vec<CommandSpec> {
    vec![
        filter_cmd!("filter.blur.gaussianBlur", "Gaussian Blur…", ["Filter", "Blur"], r##"{"radius":0.1..1000=1}"##),
        filter_cmd!("filter.blur.blur", "Blur", ["Filter", "Blur"], "{}"),
        filter_cmd!("filter.blur.blurMore", "Blur More", ["Filter", "Blur"], "{}"),
        filter_cmd!("filter.sharpen.sharpen", "Sharpen", ["Filter", "Sharpen"], "{}"),
        filter_cmd!("filter.sharpen.sharpenMore", "Sharpen More", ["Filter", "Sharpen"], "{}"),
        filter_cmd!("filter.sharpen.sharpenEdges", "Sharpen Edges", ["Filter", "Sharpen"], "{}"),
        filter_cmd!("filter.noise.despeckle", "Despeckle", ["Filter", "Noise"], "{}"),
        filter_cmd!("filter.blur.boxBlur", "Box Blur…", ["Filter", "Blur"], r##"{"radius":1..2000=1}"##),
        filter_cmd!("filter.blur.motionBlur", "Motion Blur…", ["Filter", "Blur"], r##"{"angle":-360..360=0,"distance":1..2000=10}"##),
        filter_cmd!(
            "filter.blur.radialBlur",
            "Radial Blur…",
            ["Filter", "Blur"],
            r##"{"amount":1..100=10 (strength, not a share),"method":"spin|zoom","quality":"draft|good|best"="good","centerX":0..1=0.5,"centerY":0..1=0.5}"##
        ),
        filter_cmd!("filter.blur.surfaceBlur", "Surface Blur…", ["Filter", "Blur"], r##"{"radius":1..100=5,"threshold":2..255=15}"##),
        filter_cmd!(
            "filter.sharpen.unsharpMask",
            "Unsharp Mask…",
            ["Filter", "Sharpen"],
            r##"{"amount":0.01..5=0.5,"radius":0.1..1000=1,"threshold":0..255=0}"##
        ),
        filter_cmd!(
            "filter.sharpen.smartSharpen",
            "Smart Sharpen…",
            ["Filter", "Sharpen"],
            r##"{"amount":0.01..5=1,"radius":0.1..64=1,"reduceNoise":0..1=0.1}"##
        ),
        filter_cmd!(
            "filter.noise.addNoise",
            "Add Noise…",
            ["Filter", "Noise"],
            r##"{"amount":0.001..4=0.125,"distribution":"uniform|gaussian","monochromatic":bool,"seed":u32=0}"##
        ),
        filter_cmd!("filter.noise.median", "Median…", ["Filter", "Noise"], r##"{"radius":1..500=1}"##),
        filter_cmd!("filter.noise.dustAndScratches", "Dust & Scratches…", ["Filter", "Noise"], r##"{"radius":1..500=1,"threshold":0..255=0}"##),
        filter_cmd!("filter.pixelate.mosaic", "Mosaic…", ["Filter", "Pixelate"], r##"{"cellSize":2..200=10}"##),
        filter_cmd!("filter.stylize.emboss", "Emboss…", ["Filter", "Stylize"], r##"{"angle":-180..180=-135,"height":1..100=3,"amount":0.01..5=1}"##),
        filter_cmd!("filter.stylize.findEdges", "Find Edges", ["Filter", "Stylize"], "{}"),
        filter_cmd!("filter.stylize.solarize", "Solarize", ["Filter", "Stylize"], "{}"),
        filter_cmd!("filter.distort.twirl", "Twirl…", ["Filter", "Distort"], r##"{"angle":-999..999=50}"##),
        filter_cmd!("filter.distort.pinch", "Pinch…", ["Filter", "Distort"], r##"{"amount":-1..1=0.5}"##),
        filter_cmd!(
            "filter.distort.spherize",
            "Spherize…",
            ["Filter", "Distort"],
            r##"{"amount":-1..1=1,"mode":"normal|horizontalOnly|verticalOnly"}"##
        ),
        filter_cmd!(
            "filter.distort.wave",
            "Wave…",
            ["Filter", "Distort"],
            r##"{"generators":1..999=5,"wavelengthMin":1..998=10,"wavelengthMax":2..999=120,"amplitudeMin":1..998=5,"amplitudeMax":1..999=35,"kind":"sine|triangle|square","undefinedAreas":"wrap|repeat","seed":u32=0}"##
        ),
        filter_cmd!(
            "filter.distort.ripple",
            "Ripple…",
            ["Filter", "Distort"],
            r##"{"amount":-999..999=100 (strength, not a share),"size":"small|medium|large"="medium"}"##
        ),
        filter_cmd!(
            "filter.distort.polarCoordinates",
            "Polar Coordinates…",
            ["Filter", "Distort"],
            r##"{"mode":"rectangularToPolar|polarToRectangular"}"##
        ),
        filter_cmd!("filter.other.highPass", "High Pass…", ["Filter", "Other"], r##"{"radius":0.1..1000=10}"##),
        filter_cmd!("filter.other.minimum", "Minimum…", ["Filter", "Other"], r##"{"radius":0.2..500=1,"preserve":"squareness|roundness"}"##),
        filter_cmd!("filter.other.maximum", "Maximum…", ["Filter", "Other"], r##"{"radius":0.2..500=1,"preserve":"squareness|roundness"}"##),
        filter_cmd!(
            "filter.other.offset",
            "Offset…",
            ["Filter", "Other"],
            r##"{"horizontal":px=0,"vertical":px=0,"undefinedAreas":"wrap|repeat|transparent"}"##
        ),
        CommandSpec {
            id: "filter.lastFilter",
            label: "Last Filter",
            menu: &["Filter"],
            shortcut: Some("Cmd+Alt+F"),
            params: "{}",
            enabled: |s| {
                has_filterable_layer(s)?;
                last_filter(s).map(|_| ()).ok_or_else(|| "no filter applied yet".into())
            },
            run: |s, _| {
                let (id, params) = last_filter(s).ok_or_else(|| EngineError::Other("no filter applied yet".into()))?;
                run_filter(s, &id, &params)
            },
            journal: true,
        },
    ]
}

/// The most recent filter command in the session journal, retargeted at the active layer: dialogs
/// such as the Filter Gallery record the layer they ran on, and Last Filter applies to the
/// current layer.
fn last_filter(s: &Session) -> Option<(String, Value)> {
    let (id, mut params) = s.journal.iter().rev().find(|(id, _)| params_for(id, &Value::Null).is_some() && id.starts_with("filter.")).cloned()?;
    if let Value::Object(m) = &mut params {
        m.remove("layer");
    }
    Some((id, params))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn session() -> Session {
        let mut s = Session::new();
        s.execute("file.new", json!({"width": 48, "height": 32})).unwrap();
        s.execute("layer.new.layer", json!({})).unwrap();
        s.execute("edit.fill", json!({"color": {"rgb": "#3366cc"}})).ok();
        s
    }

    fn active_pixels(s: &Session) -> Vec<f32> {
        let d = s.active().unwrap();
        let l = d.doc.layer(d.active_layer.unwrap()).unwrap();
        l.surface().unwrap().read_region(kition_photo_geom::Rect::new(0, 0, 48, 32))
    }

    fn paint_pattern(s: &mut Session) {
        s.edit("pattern", |doc, active| {
            let l = doc.layer_mut(active.unwrap()).unwrap();
            let surf = l.surface_mut().unwrap();
            for y in 0..32 {
                for x in 0..48 {
                    let v = ((x * 5 + y * 3) % 17) as f32 / 16.0;
                    surf.write_pixel(x, y, &[v, 1.0 - v, (x % 3) as f32 / 2.0, 1.0]);
                }
            }
            Ok(())
        })
        .unwrap();
    }

    const ALL: [&str; 24] = [
        "filter.blur.gaussianBlur",
        "filter.blur.boxBlur",
        "filter.blur.motionBlur",
        "filter.blur.radialBlur",
        "filter.blur.surfaceBlur",
        "filter.sharpen.unsharpMask",
        "filter.sharpen.smartSharpen",
        "filter.noise.addNoise",
        "filter.noise.median",
        "filter.noise.dustAndScratches",
        "filter.pixelate.mosaic",
        "filter.stylize.emboss",
        "filter.stylize.findEdges",
        "filter.stylize.solarize",
        "filter.distort.twirl",
        "filter.distort.pinch",
        "filter.distort.spherize",
        "filter.distort.wave",
        "filter.distort.ripple",
        "filter.distort.polarCoordinates",
        "filter.other.highPass",
        "filter.other.minimum",
        "filter.other.maximum",
        "filter.other.offset",
    ];

    #[test]
    fn every_filter_command_runs_changes_pixels_and_undoes() {
        for id in ALL {
            let mut s = session();
            paint_pattern(&mut s);
            let before = active_pixels(&s);
            let params = match id {
                "filter.other.offset" => json!({"horizontal": 5, "vertical": 2}),
                "filter.noise.dustAndScratches" => json!({"radius": 2, "threshold": 0}),
                "filter.noise.median" => json!({"radius": 2}),
                _ => json!({}),
            };
            let r = s.execute(id, params).unwrap_or_else(|e| panic!("{id}: {e}"));
            assert!(r.get("filter").is_some(), "{id}");
            assert_ne!(active_pixels(&s), before, "{id} changed nothing");
            s.execute("edit.undo", json!({})).unwrap();
            assert_eq!(active_pixels(&s), before, "{id} undo");
        }
    }

    #[test]
    fn preset_filters_record_their_own_name() {
        // One-step presets run a generic algorithm but name the step after themselves;
        // the generic commands keep the algorithm's name.
        let specs = specs();
        for (id, name) in [
            ("filter.blur.blur", "Blur"),
            ("filter.blur.blurMore", "Blur More"),
            ("filter.sharpen.sharpen", "Sharpen"),
            ("filter.sharpen.sharpenMore", "Sharpen More"),
            ("filter.sharpen.sharpenEdges", "Sharpen Edges"),
            ("filter.noise.despeckle", "Despeckle"),
            ("filter.blur.gaussianBlur", "Gaussian Blur"),
            ("filter.sharpen.unsharpMask", "Unsharp Mask"),
            ("filter.blur.surfaceBlur", "Surface Blur"),
        ] {
            let mut s = session();
            let steps = s.active().unwrap().history.past_len();
            s.execute(id, json!({})).unwrap();
            let h = &s.active().unwrap().history;
            assert_eq!((h.past_len(), h.undo_label()), (steps + 1, Some(name)), "{id}");
            let label = specs.iter().find(|c| c.id == id).unwrap().label;
            assert_eq!(label.trim_end_matches('…'), name, "{id}: the step is named like the command");
        }
    }

    #[test]
    fn specs_are_complete_and_documented() {
        let specs = specs();
        for id in ALL {
            let spec = specs.iter().find(|c| c.id == id).unwrap_or_else(|| panic!("missing {id}"));
            assert!(spec.params.starts_with('{'), "{id}");
            assert!(!spec.menu.is_empty(), "{id}");
        }
    }

    #[test]
    fn disabled_without_pixel_layer() {
        let mut s = Session::new();
        assert!(!s.is_enabled("filter.blur.gaussianBlur"));
        s.execute("file.new", json!({"width": 8, "height": 8})).unwrap();
        s.execute("layer.newAdjustmentLayer.invert", json!({})).unwrap();
        assert!(matches!(s.execute("filter.blur.gaussianBlur", json!({})), Err(EngineError::Disabled(..))));
    }

    /// A setting in another form than the command's notation gives it is refused by name, before
    /// anything changes, for every caller: not replaced by the setting's default.
    #[test]
    fn a_setting_in_another_form_is_refused_not_defaulted() {
        let mut s = session();
        paint_pattern(&mut s);
        let revision = s.active().unwrap().revision;
        for (id, params, named) in [
            ("filter.blur.gaussianBlur", json!({"radius": "40"}), "`radius`"),
            ("filter.blur.gaussianBlur", json!({"radius": [40]}), "`radius`"),
            ("filter.distort.wave", json!({"undefinedAreas": "mirror"}), "`undefinedAreas`"),
            ("filter.blurGallery.fieldBlur", json!({"pins": [[0.5, 0.5, 60]]}), "`pins.0`"),
            ("filter.blurGallery.fieldBlur", json!({"pins": [{"cx": 0.5}]}), "`pins.0.cx`"),
            ("filter.render.lightingEffects", json!({"lights": [["spot", 0.2, 0.2]]}), "`lights.0`"),
            ("layer.newFillLayer.solidColor", json!({"color": {"red": 1, "green": 0, "blue": 0}}), "`color`"),
            ("tool.setColors", json!({"foreground": {"r": 1, "g": 0, "b": 0}}), "`foreground`"),
        ] {
            let error = s.execute(id, params.clone()).expect_err(&format!("{id} {params}")).to_string();
            assert!(error.contains(named), "{id} {params}: {error}");
            assert_eq!(s.active().unwrap().revision, revision, "{id} {params} changed nothing");
        }
        s.execute("filter.blur.gaussianBlur", json!({"radius": 2.5})).unwrap();
    }

    #[test]
    fn selection_limits_the_filter() {
        let mut s = session();
        paint_pattern(&mut s);
        s.execute("select.rect", json!({"x": 0, "y": 0, "width": 10, "height": 10})).unwrap();
        let has_sel = s.active().unwrap().doc.selection.is_some();
        assert!(has_sel);
        let before = active_pixels(&s);
        s.execute("filter.blur.gaussianBlur", json!({"radius": 3})).unwrap();
        let after = active_pixels(&s);
        if has_sel {
            // A pixel far from the selection is unchanged.
            let i = (30 * 48 + 40) * 4;
            assert_eq!(after[i..i + 4], before[i..i + 4]);
            let j = (5 * 48 + 5) * 4;
            assert_ne!(after[j..j + 4], before[j..j + 4]);
        }
    }

    #[test]
    fn huge_offsets_clamp_instead_of_wrapping() {
        // 3e9 wrapped to a negative offset through `as i32`; it saturates now, so it
        // equals the maximal in-range offset instead of shifting the other way.
        let mut a = session();
        a.execute("filter.other.offset", json!({"horizontal": 3_000_000_000_i64, "vertical": 0})).unwrap();
        let mut b = session();
        b.execute("filter.other.offset", json!({"horizontal": 2_147_483_647_i64, "vertical": 0})).unwrap();
        assert_eq!(active_pixels(&a), active_pixels(&b));
    }

    #[test]
    fn last_filter_repeats_with_same_params() {
        let mut s = session();
        paint_pattern(&mut s);
        assert!(!s.is_enabled("filter.lastFilter"));
        s.execute("filter.other.offset", json!({"horizontal": 3})).unwrap();
        let once = active_pixels(&s);
        s.execute("filter.lastFilter", json!({})).unwrap();
        let twice = active_pixels(&s);
        assert_ne!(once, twice);
        // Offsetting 3 twice equals offsetting 6 once.
        let mut s2 = session();
        paint_pattern(&mut s2);
        s2.execute("filter.other.offset", json!({"horizontal": 6})).unwrap();
        assert_eq!(active_pixels(&s2), twice);
    }

    #[test]
    fn last_filter_applies_to_the_active_layer() {
        let mut s = session();
        paint_pattern(&mut s);
        let first = s.active().unwrap().active_layer.unwrap();
        // Dialogs (Filter Gallery, Raw Develop…) record the layer they ran on.
        s.execute("filter.other.offset", json!({"horizontal": 3, "layer": first.0})).unwrap();
        let first_once = active_pixels(&s);
        s.execute("layer.new.layer", json!({})).unwrap();
        paint_pattern(&mut s);
        let before = active_pixels(&s);
        s.execute("filter.lastFilter", json!({})).unwrap();
        assert_ne!(active_pixels(&s), before, "the active layer is filtered");
        let d = s.active().unwrap();
        let l = d.doc.layer(first).unwrap();
        assert_eq!(l.surface().unwrap().read_region(kition_photo_geom::Rect::new(0, 0, 48, 32)), first_once, "the first layer is left alone");
    }

    #[test]
    fn params_map_to_algorithm_units() {
        assert_eq!(params_for("filter.blur.gaussianBlur", &json!({"radius": 4.5})), Some(FilterParams::GaussianBlur { radius: 4.5 }));
        assert_eq!(
            params_for("filter.blur.radialBlur", &json!({"quality": "best"})),
            Some(FilterParams::RadialBlur { amount: 10.0, method: RadialMethod::Spin, quality: RadialQuality::Best, center_x: 0.5, center_y: 0.5 })
        );
        assert_eq!(
            params_for("filter.noise.addNoise", &json!({"amount": 0.1, "distribution": "gaussian", "monochromatic": true})),
            Some(FilterParams::AddNoise { amount: 10.0, distribution: Distribution::Gaussian, monochromatic: true, seed: 0 })
        );
        assert_eq!(params_for("filter.blur.gaussianBlur", &json!({"radius": -3})), Some(FilterParams::GaussianBlur { radius: 0.1 }));
        assert!(params_for("filter.nope", &json!({})).is_none());
    }

    #[test]
    fn minimum_maximum_preserve_roundness() {
        for depth in [8, 16, 32] {
            let mut s = Session::new();
            s.execute("file.new", json!({"width": 48, "height": 32, "bitDepth": depth})).unwrap();
            s.execute("layer.new.layer", json!({})).unwrap();
            // A white dot on black.
            s.edit("dot", |doc, active| {
                let surf = doc.layer_mut(active.unwrap()).unwrap().surface_mut().unwrap();
                surf.fill_rect(kition_photo_geom::Rect::new(0, 0, 48, 32), &[0.0, 0.0, 0.0, 1.0]);
                surf.write_pixel(24, 16, &[1.0, 1.0, 1.0, 1.0]);
                Ok(())
            })
            .unwrap();
            let before = active_pixels(&s);
            let lit = |s: &Session, x: usize, y: usize| active_pixels(s)[(y * 48 + x) * 4] > 0.5;
            s.execute("filter.other.maximum", json!({"radius": 4, "preserve": "roundness"})).unwrap();
            // Grown into a disc of radius 4: (4, 0) and (2, 3) are in, the square's corner isn't.
            assert!(lit(&s, 28, 16) && lit(&s, 26, 19), "depth {depth}");
            assert!(!lit(&s, 28, 20) && !lit(&s, 27, 19), "depth {depth}");
            s.execute("edit.undo", json!({})).unwrap();
            assert_eq!(active_pixels(&s), before);
            // The default is Squareness: the corner is taken.
            s.execute("filter.other.maximum", json!({"radius": 4})).unwrap();
            assert!(lit(&s, 28, 20), "depth {depth}");
            // Minimum with roundness: only the centre of that 9×9 square holds a whole disc.
            s.execute("filter.other.minimum", json!({"radius": 4, "preserve": "roundness"})).unwrap();
            assert!(!lit(&s, 20, 12) && lit(&s, 24, 16), "depth {depth}");
        }
        assert_eq!(
            params_for("filter.other.minimum", &json!({"radius": 2, "preserve": "roundness"})),
            Some(FilterParams::Minimum { radius: 2.0, preserve: Preserve::Roundness })
        );
        assert_eq!(params_for("filter.other.maximum", &json!({})), Some(FilterParams::Maximum { radius: 1.0, preserve: Preserve::Squareness }));
    }

    #[test]
    fn object_layer_records_editable_filter() {
        use kition_photo_doc::{Layer, ObjectLayer, SmartSource};
        let mut s = session();
        s.edit("smart", |doc, active| {
            let mut cache = kition_photo_raster::Surface::new(doc.pixel_format());
            cache.fill_rect(kition_photo_geom::Rect::new(0, 0, 10, 10), &[1.0, 0.0, 0.0, 1.0]);
            let l = Layer::new(
                "so",
                LayerContent::Smart(ObjectLayer {
                    source: SmartSource::Linked { path: String::new() },
                    transform: kition_photo_geom::Affine::IDENTITY,
                    editable_filters: vec![],
                    cache: Some(cache),
                    psd_raw: None,
                    filters_enabled: true,
                    filter_mask: None,
                    warp: None,
                    stack_mode: None,
                    perspective: None,
                }),
            );
            *active = Some(doc.insert_above(*active, l));
            Ok(())
        })
        .unwrap();
        s.execute("filter.blur.gaussianBlur", json!({"radius": 2})).unwrap();
        let d = s.active().unwrap();
        let LayerContent::Smart(sm) = &d.doc.layer(d.active_layer.unwrap()).unwrap().content else { panic!() };
        assert_eq!(sm.editable_filters.len(), 1);
        assert_eq!(sm.editable_filters[0].command, "filter.blur.gaussianBlur");
        assert_eq!(sm.editable_filters[0].params["radius"], json!(2));
        assert!(sm.cache.as_ref().unwrap().pixel(10, 5)[3] > 0.0, "cache was blurred");
    }
}
