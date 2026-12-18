//! `layer.layerStyle.*` commands: add/replace layer effects on a layer.

use kition_photo_color::{BlendMode, Color};
use kition_photo_doc::adjust::CurvePoint;
use kition_photo_doc::{
    Bevel, BevelLight, BevelStyle, BevelTechnique, Contour, Effect, FxCommon, FxPaint, GlowSource, GlowTechnique, GradientStyle, LayerGradient,
    LayerStyleGlow, LayerStyleShadow, Satin, StrokeFx, StrokePosition,
};
use serde_json::{Value, json};

use crate::commands::{CommandSpec, blend_from_str};
use crate::presets::{always, bad};
use crate::{EngineError, Result, Session};

/// The gradient styles by their stored words.
pub(crate) const GRADIENT_STYLES: &[(&str, GradientStyle)] = &[
    ("linear", GradientStyle::Linear),
    ("radial", GradientStyle::Radial),
    ("angle", GradientStyle::Angle),
    ("reflected", GradientStyle::Reflected),
    ("diamond", GradientStyle::Diamond),
];

/// A gradient style by its word (`linear`, `radial`, `angle`, `reflected`, `diamond`).
pub fn gradient_style(s: &str) -> Option<GradientStyle> {
    GRADIENT_STYLES.iter().find(|(w, _)| *w == s).map(|(_, g)| *g)
}

/// Parameter `k` of `p` as one of `words`: `Ok(None)` when it is left out; another value is
/// refused, naming `k`, what it got and the words it takes.
pub(crate) fn word<T: Copy>(p: &Value, k: &str, words: &[(&str, T)]) -> std::result::Result<Option<T>, String> {
    let Some(v) = p.get(k) else { return Ok(None) };
    v.as_str().and_then(|s| words.iter().find(|(w, _)| *w == s)).map(|(_, t)| Some(*t)).ok_or_else(|| {
        let list: Vec<&str> = words.iter().map(|(w, _)| *w).collect();
        format!("`{k}`: got {v}; write one of {}", list.join(", "))
    })
}

/// The gradient style parameter `k` of `p` (`linear` when left out) for command `cmd`.
pub(crate) fn gradient_style_param(cmd: &str, p: &Value, k: &str) -> Result<GradientStyle> {
    word(p, k, GRADIENT_STYLES).map(|g| g.unwrap_or(GradientStyle::Linear)).map_err(|e| bad(cmd, e))
}

fn f(p: &Value, k: &str, d: f32) -> f32 {
    p.get(k).and_then(Value::as_f64).map_or(d, |v| v as f32)
}
fn b(p: &Value, k: &str, d: bool) -> bool {
    p.get(k).and_then(Value::as_bool).unwrap_or(d)
}
fn f_of(p: &Value, k: &str) -> Option<f32> {
    p.get(k).and_then(Value::as_f64).map(|v| v as f32)
}
fn b_of(p: &Value, k: &str) -> Option<bool> {
    p.get(k).and_then(Value::as_bool)
}
fn color_of(p: &Value, k: &str) -> Option<Color> {
    p.get(k).and_then(crate::vector_cmds::color)
}
fn color(p: &Value, k: &str, d: [f32; 3]) -> Color {
    let c = color_of(p, k).map_or(d, |c| c.to_rgb());
    Color::rgb(c[0], c[1], c[2])
}
fn gradient(p: &Value) -> std::result::Result<LayerGradient, String> {
    Ok(LayerGradient {
        stops: vec![(0.0, color(p, "from", [0.0; 3])), (1.0, color(p, "to", [1.0; 3]))],
        style: word(p, "style", GRADIENT_STYLES)?.unwrap_or(GradientStyle::Linear),
        angle: f(p, "angle", -90.0),
        scale: f(p, "scale", 1.0),
        reverse: b(p, "reverse", false),
        ..LayerGradient::default()
    })
}

/// Factory defaults for each effect kind, in the command's parameter units
/// (what the Layer Style dialog starts a new effect from).
pub fn effect_defaults(kind: &str) -> Value {
    match kind {
        "dropShadow" => {
            json!({"blend": "multiply", "color": {"rgb": "#000000"}, "opacity": 0.75, "angle": -120, "useGlobalLight": true, "distance": 5, "spread": 0, "size": 5, "contour": "linear", "noise": 0, "knocksOut": true})
        }
        "innerShadow" => {
            json!({"blend": "multiply", "color": {"rgb": "#000000"}, "opacity": 0.75, "angle": -120, "useGlobalLight": true, "distance": 5, "choke": 0, "size": 5, "contour": "linear", "noise": 0})
        }
        "outerGlow" => {
            json!({"blend": "screen", "opacity": 0.75, "color": {"rgb": "#FFFFBE"}, "spread": 0, "size": 5, "range": 0.5, "contour": "linear", "noise": 0})
        }
        "innerGlow" => {
            json!({"blend": "screen", "opacity": 0.75, "color": {"rgb": "#FFFFBE"}, "source": "edge", "choke": 0, "size": 5, "contour": "linear", "noise": 0})
        }
        "stroke" => json!({"width": 3, "position": "outside", "blend": "normal", "opacity": 1, "color": {"rgb": "#000000"}}),
        "colorOverlay" => json!({"blend": "normal", "color": {"rgb": "#FF0000"}, "opacity": 1}),
        "gradientOverlay" => {
            json!({"blend": "normal", "opacity": 1, "from": {"rgb": "#000000"}, "to": {"rgb": "#FFFFFF"}, "reverse": false, "style": "linear", "angle": -90, "scale": 1})
        }
        "patternOverlay" => json!({"blend": "normal", "opacity": 1, "pattern": "", "angle": 0, "scale": 1, "link": true}),
        "bevelEmboss" => {
            json!({"style": "innerBevel", "depth": 1, "direction": "up", "size": 5, "soften": 0, "angle": -120, "useGlobalLight": true, "altitude": 30})
        }
        "satin" => {
            json!({"blend": "multiply", "color": {"rgb": "#000000"}, "opacity": 0.5, "angle": -19, "distance": 11, "size": 14, "invert": true})
        }
        _ => json!({}),
    }
}

/// Built-in contour presets (our own transfer curves; imported PSD contours keep
/// their own points). Points are (input, output) in 0..=1, sorted by input.
pub const CONTOURS: &[(&str, &[(f32, f32)])] = &[
    ("linear", &[(0.0, 0.0), (1.0, 1.0)]),
    ("cone", &[(0.0, 0.0), (0.5, 1.0), (1.0, 1.0)]),
    ("coneInverted", &[(0.0, 1.0), (0.5, 0.0), (1.0, 0.0)]),
    ("domed", &[(0.0, 0.0), (0.25, 1.0), (0.75, 1.0), (1.0, 0.0)]),
    ("domedInverted", &[(0.0, 1.0), (0.25, 0.0), (0.75, 0.0), (1.0, 1.0)]),
    ("diagonalDescending", &[(0.0, 1.0), (1.0, 0.0)]),
];

/// The built-in contour named by the word `name` (`linear` is the identity); `None` for
/// names we don't ship, so imported contours are carried rather than clobbered.
pub fn builtin_contour(name: &str) -> Option<Contour> {
    if name == "linear" {
        return Some(Contour::Linear);
    }
    CONTOURS.iter().skip(1).find(|(n, _)| *n == name).map(|(n, pts)| Contour::Custom {
        name: (*n).to_string(),
        points: pts.iter().map(|(input, output)| CurvePoint { input: *input, output: *output }).collect(),
    })
}

/// The param naming a contour (`"linear"`, a built-in's word, or an imported contour's name).
pub fn contour_param(c: &Contour) -> Value {
    match c {
        Contour::Linear => json!("linear"),
        Contour::Custom { name, .. } => json!(name),
    }
}

/// An effect of `kind` with its factory settings (before params are applied).
fn fresh_effect(kind: &str) -> Option<Effect> {
    let shadow = |inner: bool| LayerStyleShadow {
        common: FxCommon::new(BlendMode::Multiply, 0.75),
        color: Color::BLACK,
        angle: -120.0,
        use_global_light: true,
        distance: 5.0,
        spread: 0.0,
        size: 5.0,
        contour: Contour::Linear,
        anti_alias: false,
        noise: 0.0,
        knocks_out: !inner,
    };
    let glow = || LayerStyleGlow {
        common: FxCommon::new(BlendMode::Screen, 0.75),
        paint: FxPaint::Color(Color::rgb(1.0, 1.0, 190.0 / 255.0)),
        technique: GlowTechnique::Softer,
        spread: 0.0,
        size: 5.0,
        contour: Contour::Linear,
        anti_alias: false,
        range: 0.5,
        jitter: 0.0,
        noise: 0.0,
        source: GlowSource::Edge,
    };
    Some(match kind {
        "dropShadow" => Effect::DropShadow(shadow(false)),
        "innerShadow" => Effect::InnerShadow(shadow(true)),
        "outerGlow" => Effect::OuterGlow(glow()),
        "innerGlow" => Effect::InnerGlow(glow()),
        "stroke" => Effect::Stroke(StrokeFx {
            common: FxCommon::new(BlendMode::Normal, 1.0),
            size: 3.0,
            position: StrokePosition::Outside,
            paint: FxPaint::Color(Color::rgb(1.0, 0.0, 0.0)),
        }),
        "colorOverlay" => Effect::ColorOverlay { common: FxCommon::new(BlendMode::Normal, 1.0), color: Color::rgb(1.0, 0.0, 0.0) },
        "gradientOverlay" => {
            Effect::GradientOverlay { common: FxCommon::new(BlendMode::Normal, 1.0), gradient: LayerGradient::default(), dither: false }
        }
        "patternOverlay" => Effect::PatternOverlay {
            common: FxCommon::new(BlendMode::Normal, 1.0),
            name: String::new(),
            id: String::new(),
            scale: 1.0,
            angle: 0.0,
            link: true,
            phase: (0.0, 0.0),
        },
        "satin" => Effect::Satin(Satin {
            common: FxCommon::new(BlendMode::Multiply, 0.5),
            color: Color::BLACK,
            angle: -19.0,
            distance: 11.0,
            size: 14.0,
            contour: Contour::Linear,
            anti_alias: true,
            invert: true,
        }),
        "bevelEmboss" => Effect::BevelEmboss(Bevel {
            hidden: false,
            style: BevelStyle::InnerBevel,
            technique: BevelTechnique::Smooth,
            depth: 1.0,
            up: true,
            size: 5.0,
            soften: 0.0,
            angle: -120.0,
            altitude: 30.0,
            use_global_light: true,
            gloss_contour: Contour::Linear,
            highlight: BevelLight::new(BlendMode::Screen, 0.75),
            highlight_color: Color::WHITE,
            shadow: BevelLight::new(BlendMode::Multiply, 0.75),
            shadow_color: Color::BLACK,
            contour: None,
            texture: None,
        }),
        _ => return None,
    })
}

/// Edits an existing gradient in place: only the end colours and geometry.
/// Intermediate stops, opacity stops, alignment and offset survive a round trip.
fn overlay_gradient(g: &mut LayerGradient, p: &Value) -> std::result::Result<(), String> {
    if let Some(c) = color_of(p, "from")
        && let Some(first) = g.stops.first_mut()
    {
        first.1 = c;
    }
    if let Some(c) = color_of(p, "to")
        && let Some(last) = g.stops.last_mut()
    {
        last.1 = c;
    }
    if let Some(s) = word(p, "style", GRADIENT_STYLES)? {
        g.style = s;
    }
    if let Some(x) = f_of(p, "angle") {
        g.angle = x;
    }
    if let Some(x) = f_of(p, "scale") {
        g.scale = x.clamp(0.01, 10.0);
    }
    if let Some(x) = b_of(p, "reverse") {
        g.reverse = x;
    }
    Ok(())
}

/// Applies the params present in `p` onto an existing effect, in the command's
/// parameter units. Absent (or unparseable) keys leave the effect unchanged, so
/// a dialog round trip never touches what it doesn't model: an imported
/// gradient stroke keeps its gradient while its opacity is edited.
pub fn overlay_effect(fx: &mut Effect, p: &Value) -> std::result::Result<(), String> {
    fn set_color(p: &Value, k: &str, c: &mut Color) {
        if let Some(x) = color_of(p, k) {
            *c = x;
        }
    }
    fn set_contour(p: &Value, c: &mut Contour) {
        if let Some(name) = p.get("contour").and_then(Value::as_str)
            && let Some(x) = builtin_contour(name)
        {
            *c = x;
        }
    }
    fn common(c: &mut FxCommon, p: &Value) -> std::result::Result<(), String> {
        if let Some(x) = b_of(p, "hidden") {
            c.hidden = x;
        }
        if let Some(v) = p.get("blend") {
            c.blend = v
                .as_str()
                .and_then(blend_from_str)
                .ok_or_else(|| format!("`blend`: got {v}; write a blend mode (normal, multiply, screen, overlay, …)"))?;
        }
        if let Some(x) = f_of(p, "opacity") {
            c.opacity = x.clamp(0.0, 1.0);
        }
        Ok(())
    }
    /// A glow's or a stroke's paint as `effect_params` reads it: `fill` (`color`, `gradient` or
    /// `pattern`) with `color`, the gradient's `from`/`to`/`style`/`angle`, or `pattern`.
    fn set_paint(p: &Value, paint: &mut FxPaint) -> std::result::Result<(), String> {
        let kind = word(p, "fill", &[("color", 0u8), ("gradient", 1), ("pattern", 2)])?;
        if kind == Some(1) || (kind.is_none() && p.get("from").is_some()) {
            let mut g = match paint {
                FxPaint::Gradient(g) => g.clone(),
                _ => gradient(p)?,
            };
            overlay_gradient(&mut g, p)?;
            *paint = FxPaint::Gradient(g);
        } else if kind == Some(2) || (kind.is_none() && p.get("pattern").is_some()) {
            if let Some(name) = p.get("pattern").and_then(Value::as_str) {
                *paint = FxPaint::Pattern { name: name.to_string(), id: String::new(), scale: 1.0 };
            }
        } else if let Some(c) = color_of(p, "color") {
            *paint = FxPaint::Color(c);
        }
        Ok(())
    }
    let inner_shadow = matches!(fx, Effect::InnerShadow(_));
    let inner_glow = matches!(fx, Effect::InnerGlow(_));
    match fx {
        Effect::DropShadow(s) | Effect::InnerShadow(s) => {
            let inner = inner_shadow;
            common(&mut s.common, p)?;
            set_color(p, "color", &mut s.color);
            if let Some(x) = f_of(p, "angle") {
                s.angle = x;
            }
            if let Some(x) = b_of(p, "useGlobalLight") {
                s.use_global_light = x;
            }
            if let Some(x) = f_of(p, "distance") {
                s.distance = x;
            }
            if let Some(x) = f_of(p, if inner { "choke" } else { "spread" }) {
                s.spread = x.clamp(0.0, 1.0);
            }
            if let Some(x) = f_of(p, "size") {
                s.size = x;
            }
            set_contour(p, &mut s.contour);
            if let Some(x) = f_of(p, "noise") {
                s.noise = x.clamp(0.0, 1.0);
            }
            if !inner && let Some(x) = b_of(p, "knocksOut") {
                s.knocks_out = x;
            }
        }
        Effect::OuterGlow(g) | Effect::InnerGlow(g) => {
            let inner = inner_glow;
            common(&mut g.common, p)?;
            set_paint(p, &mut g.paint)?;
            if let Some(t) = word(p, "technique", &[("softer", GlowTechnique::Softer), ("precise", GlowTechnique::Precise)])? {
                g.technique = t;
            }
            if let Some(x) = f_of(p, if inner { "choke" } else { "spread" }) {
                g.spread = x.clamp(0.0, 1.0);
            }
            if let Some(x) = f_of(p, "size") {
                g.size = x;
            }
            set_contour(p, &mut g.contour);
            if let Some(x) = f_of(p, "range") {
                g.range = x.clamp(0.01, 1.0);
            }
            if let Some(x) = f_of(p, "noise") {
                g.noise = x.clamp(0.0, 1.0);
            }
            if inner && let Some(s) = word(p, "source", &[("edge", GlowSource::Edge), ("center", GlowSource::Center)])? {
                g.source = s;
            }
        }
        Effect::Stroke(s) => {
            common(&mut s.common, p)?;
            if let Some(x) = f_of(p, "width") {
                s.size = x;
            }
            let positions = [("inside", StrokePosition::Inside), ("center", StrokePosition::Center), ("outside", StrokePosition::Outside)];
            if let Some(pos) = word(p, "position", &positions)? {
                s.position = pos;
            }
            set_paint(p, &mut s.paint)?;
        }
        Effect::ColorOverlay { common: c, color } => {
            common(c, p)?;
            set_color(p, "color", color);
        }
        Effect::GradientOverlay { common: c, gradient: g, dither } => {
            common(c, p)?;
            overlay_gradient(g, p)?;
            if let Some(x) = b_of(p, "dither") {
                *dither = x;
            }
        }
        Effect::PatternOverlay { common: c, name, id, scale, angle, link, phase } => {
            common(c, p)?;
            if let Some(x) = p.get("pattern").and_then(Value::as_str) {
                *name = x.to_string();
                *id = String::new();
            }
            if let Some(x) = f_of(p, "scale") {
                *scale = x.clamp(0.01, 10.0);
            }
            if let Some(x) = f_of(p, "angle") {
                *angle = x;
            }
            if let Some(x) = b_of(p, "link") {
                *link = x;
            }
            if let Some(x) = f_of(p, "phaseX") {
                phase.0 = x;
            }
            if let Some(x) = f_of(p, "phaseY") {
                phase.1 = x;
            }
        }
        Effect::Satin(s) => {
            common(&mut s.common, p)?;
            set_color(p, "color", &mut s.color);
            set_contour(p, &mut s.contour);
            if let Some(x) = f_of(p, "angle") {
                s.angle = x;
            }
            if let Some(x) = f_of(p, "distance") {
                s.distance = x;
            }
            if let Some(x) = f_of(p, "size") {
                s.size = x;
            }
            if let Some(x) = b_of(p, "invert") {
                s.invert = x;
            }
        }
        Effect::BevelEmboss(bv) => {
            if let Some(x) = b_of(p, "hidden") {
                bv.hidden = x;
            }
            let styles = [
                ("outerBevel", BevelStyle::OuterBevel),
                ("innerBevel", BevelStyle::InnerBevel),
                ("emboss", BevelStyle::Emboss),
                ("pillowEmboss", BevelStyle::PillowEmboss),
                ("strokeEmboss", BevelStyle::StrokeEmboss),
            ];
            if let Some(s) = word(p, "style", &styles)? {
                bv.style = s;
            }
            let techniques =
                [("smooth", BevelTechnique::Smooth), ("chiselHard", BevelTechnique::ChiselHard), ("chiselSoft", BevelTechnique::ChiselSoft)];
            if let Some(t) = word(p, "technique", &techniques)? {
                bv.technique = t;
            }
            if let Some(x) = f_of(p, "depth") {
                bv.depth = x;
            }
            if let Some(up) = word(p, "direction", &[("up", true), ("down", false)])? {
                bv.up = up;
            }
            if let Some(x) = f_of(p, "size") {
                bv.size = x;
            }
            if let Some(x) = f_of(p, "soften") {
                bv.soften = x;
            }
            if let Some(x) = f_of(p, "angle") {
                bv.angle = x;
            }
            if let Some(x) = f_of(p, "altitude") {
                bv.altitude = x;
            }
            if let Some(x) = b_of(p, "useGlobalLight") {
                bv.use_global_light = x;
            }
            if let Some(x) = p.get("glossContour").and_then(Value::as_str)
                && let Some(c) = builtin_contour(x)
            {
                bv.gloss_contour = c;
            }
            if let Some(x) = b_of(p, "contour") {
                bv.contour = x.then(|| kition_photo_doc::BevelContour {
                    contour: builtin_contour(p.get("contourName").and_then(Value::as_str).unwrap_or("linear")).unwrap_or(Contour::Linear),
                    range: f(p, "contourRange", 0.5).clamp(0.01, 1.0),
                    anti_alias: false,
                });
            } else if let Some(c) = &mut bv.contour
                && let Some(x) = builtin_contour(p.get("contourName").and_then(Value::as_str).unwrap_or(""))
            {
                c.contour = x;
            }
            if let Some(t) = p.get("texture").and_then(Value::as_str).filter(|t| !t.is_empty()) {
                bv.texture = Some(kition_photo_doc::BevelTexture {
                    name: t.to_string(),
                    id: t.to_string(),
                    scale: f(p, "textureScale", 1.0).clamp(0.01, 10.0),
                    depth: f(p, "textureDepth", 1.0).clamp(-10.0, 10.0),
                    invert: b(p, "textureInvert", false),
                    link: b(p, "textureLink", true),
                    phase: (0.0, 0.0),
                });
            }
        }
    }
    Ok(())
}

/// Builds an effect of `kind` from JSON params (dialog units: opacity,
/// spread, range, scale and depth as ratios, 1 is 100%; sizes in px; angles in degrees).
/// An unknown `kind`, or a parameter word the effect does not take, is refused.
pub fn effect_from_params(kind: &str, p: &Value) -> std::result::Result<Effect, String> {
    let mut fx = fresh_effect(kind).ok_or_else(|| format!("unknown effect `{kind}`"))?;
    overlay_effect(&mut fx, p)?;
    Ok(fx)
}

/// The effect's kind as the commands and dialog name it.
pub fn kind_of(e: &Effect) -> &'static str {
    match e {
        Effect::DropShadow(_) => "dropShadow",
        Effect::InnerShadow(_) => "innerShadow",
        Effect::OuterGlow(_) => "outerGlow",
        Effect::InnerGlow(_) => "innerGlow",
        Effect::Stroke(_) => "stroke",
        Effect::ColorOverlay { .. } => "colorOverlay",
        Effect::GradientOverlay { .. } => "gradientOverlay",
        Effect::PatternOverlay { .. } => "patternOverlay",
        Effect::Satin(_) => "satin",
        Effect::BevelEmboss(_) => "bevelEmboss",
    }
}

fn same_kind(a: &Effect, b: &Effect) -> bool {
    std::mem::discriminant(a) == std::mem::discriminant(b)
}
/// A colour as the readout gives it: the `kdm.Color` the parameter takes back.
fn hex_of(c: &Color) -> Value {
    crate::color_arg::json(c)
}

/// A blend mode as the commands name it (`multiply`, `colorBurn`, `linearDodge`).
fn blend_name(m: BlendMode) -> String {
    let debug = format!("{m:?}");
    let mut chars = debug.chars();
    chars.next().map(|first| first.to_ascii_lowercase().to_string() + chars.as_str()).unwrap_or_default()
}

fn style_name(g: GradientStyle) -> &'static str {
    match g {
        GradientStyle::Linear => "linear",
        GradientStyle::Radial => "radial",
        GradientStyle::Angle => "angle",
        GradientStyle::Reflected => "reflected",
        GradientStyle::Diamond => "diamond",
    }
}

/// A ratio (0 to 1; 1 is 100%) as the shortest decimal of its `f32`, so the value written reads back.
fn ratio(x: f32) -> f64 {
    kition_photo_color::short(x)
}

/// Rounds to two decimals, so a size or an angle read back is what a person typed.
fn r2(x: f32) -> f64 {
    (f64::from(x) * 100.0).round() / 100.0
}

/// An effect's settings in the command's parameter units (what `layer.layerStyle.<kind>` and
/// `layer.layerStyle.replace` take): the Layer Style dialog's fields, read back. The inverse of
/// [`overlay_effect`] for everything the dialog models; `hidden` says whether it is switched off.
pub fn effect_params(e: &Effect) -> Value {
    fn common(c: &FxCommon, v: &mut Value) {
        v["hidden"] = json!(c.hidden);
        v["blend"] = json!(blend_name(c.blend));
        v["opacity"] = json!(ratio(c.opacity));
    }
    fn paint(p: &FxPaint, v: &mut Value) {
        match p {
            FxPaint::Color(c) => {
                v["fill"] = json!("color");
                v["color"] = json!(hex_of(c));
            }
            FxPaint::Gradient(g) => {
                v["fill"] = json!("gradient");
                if let (Some(first), Some(last)) = (g.stops.first(), g.stops.last()) {
                    v["from"] = json!(hex_of(&first.1));
                    v["to"] = json!(hex_of(&last.1));
                }
                v["style"] = json!(style_name(g.style));
                v["angle"] = json!(r2(g.angle));
            }
            FxPaint::Pattern { name, .. } => {
                v["fill"] = json!("pattern");
                v["pattern"] = json!(name);
            }
        }
    }
    let mut v = json!({});
    match e {
        Effect::DropShadow(sh) | Effect::InnerShadow(sh) => {
            let inner = matches!(e, Effect::InnerShadow(_));
            common(&sh.common, &mut v);
            v["color"] = json!(hex_of(&sh.color));
            v["angle"] = json!(r2(sh.angle));
            v["useGlobalLight"] = json!(sh.use_global_light);
            v["distance"] = json!(r2(sh.distance));
            v[if inner { "choke" } else { "spread" }] = json!(ratio(sh.spread));
            v["size"] = json!(r2(sh.size));
            v["contour"] = contour_param(&sh.contour);
            v["noise"] = json!(ratio(sh.noise));
            if !inner {
                v["knocksOut"] = json!(sh.knocks_out);
            }
        }
        Effect::OuterGlow(g) | Effect::InnerGlow(g) => {
            let inner = matches!(e, Effect::InnerGlow(_));
            common(&g.common, &mut v);
            paint(&g.paint, &mut v);
            v["technique"] = json!(if g.technique == GlowTechnique::Precise { "precise" } else { "softer" });
            v[if inner { "choke" } else { "spread" }] = json!(ratio(g.spread));
            v["size"] = json!(r2(g.size));
            v["range"] = json!(ratio(g.range));
            v["contour"] = contour_param(&g.contour);
            v["noise"] = json!(ratio(g.noise));
            if inner {
                v["source"] = json!(if g.source == GlowSource::Center { "center" } else { "edge" });
            }
        }
        Effect::Stroke(st) => {
            common(&st.common, &mut v);
            v["width"] = json!(r2(st.size));
            v["position"] = json!(match st.position {
                StrokePosition::Inside => "inside",
                StrokePosition::Center => "center",
                StrokePosition::Outside => "outside",
            });
            paint(&st.paint, &mut v);
        }
        Effect::ColorOverlay { common: c, color } => {
            common(c, &mut v);
            v["color"] = json!(hex_of(color));
        }
        Effect::GradientOverlay { common: c, gradient: g, dither } => {
            common(c, &mut v);
            if let (Some(first), Some(last)) = (g.stops.first(), g.stops.last()) {
                v["from"] = json!(hex_of(&first.1));
                v["to"] = json!(hex_of(&last.1));
            }
            v["style"] = json!(style_name(g.style));
            v["angle"] = json!(r2(g.angle));
            v["scale"] = json!(ratio(g.scale));
            v["reverse"] = json!(g.reverse);
            v["dither"] = json!(dither);
        }
        Effect::PatternOverlay { common: c, name, scale, angle, link, phase, .. } => {
            common(c, &mut v);
            v["pattern"] = json!(name);
            v["scale"] = json!(ratio(*scale));
            v["angle"] = json!(r2(*angle));
            v["link"] = json!(link);
            v["phaseX"] = json!(r2(phase.0));
            v["phaseY"] = json!(r2(phase.1));
        }
        Effect::Satin(sa) => {
            common(&sa.common, &mut v);
            v["color"] = json!(hex_of(&sa.color));
            v["angle"] = json!(r2(sa.angle));
            v["distance"] = json!(r2(sa.distance));
            v["size"] = json!(r2(sa.size));
            v["invert"] = json!(sa.invert);
            v["contour"] = contour_param(&sa.contour);
        }
        Effect::BevelEmboss(bv) => {
            v["hidden"] = json!(bv.hidden);
            v["style"] = json!(match bv.style {
                BevelStyle::OuterBevel => "outerBevel",
                BevelStyle::InnerBevel => "innerBevel",
                BevelStyle::Emboss => "emboss",
                BevelStyle::PillowEmboss => "pillowEmboss",
                BevelStyle::StrokeEmboss => "strokeEmboss",
            });
            v["technique"] = json!(match bv.technique {
                BevelTechnique::Smooth => "smooth",
                BevelTechnique::ChiselHard => "chiselHard",
                BevelTechnique::ChiselSoft => "chiselSoft",
            });
            v["depth"] = json!(ratio(bv.depth));
            v["direction"] = json!(if bv.up { "up" } else { "down" });
            v["size"] = json!(r2(bv.size));
            v["soften"] = json!(r2(bv.soften));
            v["angle"] = json!(r2(bv.angle));
            v["altitude"] = json!(r2(bv.altitude));
            v["useGlobalLight"] = json!(bv.use_global_light);
            v["contour"] = json!(bv.contour.is_some());
            if let Some(c) = &bv.contour {
                v["contourRange"] = json!(ratio(c.range));
            }
            if let Some(t) = &bv.texture {
                v["texture"] = json!(t.name);
                v["textureScale"] = json!(ratio(t.scale));
                v["textureDepth"] = json!(ratio(t.depth));
                v["textureInvert"] = json!(t.invert);
                v["textureLink"] = json!(t.link);
            }
        }
    }
    v
}

/// `layer.layerStyle.get`: a layer's whole layer style as the Layer Style dialog opens it, each
/// effect's settings in the command's units (`params`) and its snapshot (`fx`, to send back
/// through `layer.layerStyle.replace` so what the dialog does not model survives). Changes nothing.
fn get_effects(s: &mut Session, p: &Value) -> Result<Value> {
    let id = match p.get("layer").and_then(Value::as_u64) {
        Some(id) => kition_photo_doc::LayerId(id),
        None => s.active().and_then(|d| d.active_layer).ok_or(EngineError::Other("no active layer".into()))?,
    };
    let d = s.active().ok_or(EngineError::Other("no document open".into()))?;
    let l = d.doc.layer(id).ok_or(EngineError::NoLayer(id))?;
    let items = l
        .effects
        .items
        .iter()
        .map(|e| json!({ "kind": kind_of(e), "label": e.label(), "hidden": e.hidden(), "params": effect_params(e), "fx": kition_photo_doc::stored::to_value(e).unwrap_or(Value::Null) }))
        .collect::<Vec<_>>();
    Ok(json!({ "layer": id.0, "hidden": !l.effects.enabled, "items": items }))
}

/// Upper bound on the effects one `layer.layerStyle.replace` call accepts, so an
/// automation mistake can't ask for an unbounded document change.
const MAX_EFFECTS: usize = 256;

/// Replaces a layer's whole effect list in one history step: the Layer Style dialog's
/// apply. Each entry builds an effect from `params`, or edits the snapshot it carried
/// (`fx`: the effect JSON as the dialog loaded it, kept verbatim for everything the
/// dialog doesn't model) with the params present. Unknown kinds, kind/snapshot
/// mismatches and malformed snapshots are errors, never panics.
fn replace_effects(s: &mut Session, p: &Value) -> Result<Value> {
    const CMD: &str = "layer.layerStyle.replace";
    let id = match p.get("layer").and_then(Value::as_u64) {
        Some(id) => kition_photo_doc::LayerId(id),
        None => s.active().and_then(|d| d.active_layer).ok_or(EngineError::Other("no active layer".into()))?,
    };
    let entries = p.get("effects").and_then(Value::as_array).ok_or_else(|| bad(CMD, "need `effects`: [{kind, params, fx?}]"))?;
    if entries.len() > MAX_EFFECTS {
        return Err(bad(CMD, format!("at most {MAX_EFFECTS} effects")));
    }
    let mut list = Vec::with_capacity(entries.len());
    let mut pats = Vec::new();
    for e in entries {
        let kind = e.get("kind").and_then(Value::as_str).ok_or_else(|| bad(CMD, "each effect needs a `kind` string"))?;
        let params = match e.get("params") {
            None | Some(Value::Null) => json!({}),
            Some(Value::Object(_)) => e.get("params").cloned().unwrap_or_default(),
            Some(_) => return Err(bad(CMD, "`params` must be an object")),
        };
        let fx = match e.get("fx") {
            Some(fx_json) => {
                let mut fx: Effect =
                    kition_photo_doc::stored::from_value(fx_json.clone()).map_err(|err| bad(CMD, format!("bad effect snapshot: {err}")))?;
                if kind_of(&fx) != kind {
                    return Err(bad(CMD, format!("effect snapshot is a {}, not `{kind}`", kind_of(&fx))));
                }
                overlay_effect(&mut fx, &params).map_err(|e| bad(CMD, format!("effect `{kind}`: {e}")))?;
                fx
            }
            None => effect_from_params(kind, &params).map_err(|e| bad(CMD, format!("effect `{kind}`: {e}")))?,
        };
        let (fx, pat) = crate::pattern_cmds::resolve_effect(s, fx)?;
        if let Some(pat) = pat {
            pats.push(pat);
        }
        list.push(fx);
    }
    let count = list.len();
    let label = if list.is_empty() { "Clear Layer Style" } else { "Edit Layer Style" };
    s.edit(label, |doc, _| {
        for pat in &pats {
            crate::pattern_cmds::ensure_in_doc(doc, pat);
        }
        let mode = doc.mode;
        let l = doc.layer_mut(id).ok_or(EngineError::NoLayer(id))?;
        l.effects.items = list.into_iter().map(|e| e.in_mode(mode)).collect();
        l.effects.enabled = true;
        Ok(())
    })?;
    Ok(json!({ "layer": id.0, "effects": count }))
}

fn set_effect(s: &mut Session, p: &Value, kind: &str) -> Result<Value> {
    let fx = effect_from_params(kind, p).map_err(|e| bad(&format!("layer.layerStyle.{kind}"), e))?;
    let (fx, pattern) = crate::pattern_cmds::resolve_effect(s, fx)?;
    let label = format!("Layer Style: {}", fx.label());
    let add = b(p, "add", false);
    let id = match p.get("layer").and_then(Value::as_u64) {
        Some(id) => kition_photo_doc::LayerId(id),
        None => s.active().and_then(|d| d.active_layer).ok_or(EngineError::Other("no active layer".into()))?,
    };
    s.edit(&label, |doc, _| {
        if let Some(pat) = &pattern {
            crate::pattern_cmds::ensure_in_doc(doc, pat);
        }
        // Colours in the document's mode, as Image › Mode keeps them.
        let fx = fx.in_mode(doc.mode);
        let l = doc.layer_mut(id).ok_or(EngineError::NoLayer(id))?;
        l.effects.enabled = true;
        match l.effects.items.iter_mut().find(|e| same_kind(e, &fx)) {
            Some(slot) if !add => *slot = fx,
            _ => l.effects.items.push(fx),
        }
        Ok(())
    })?;
    Ok(json!({ "layer": id.0 }))
}

/// Stores the user default for one effect kind ("Make Default" in the Layer Style dialog).
fn make_default(s: &mut Session, p: &Value) -> Result<Value> {
    const CMD: &str = "layer.layerStyle.makeDefault";
    let kind = req_str_kind(p, CMD)?;
    let params = match p.get("params") {
        Some(v) if v.is_object() => v.clone(),
        _ => return Err(bad(CMD, "`params` must be an object")),
    };
    s.presets.layer_defaults.insert(kind.to_string(), params);
    s.presets_changed();
    Ok(json!({"kind": kind}))
}

/// The user default for one effect kind, else its factory defaults.
fn default_for(s: &mut Session, p: &Value) -> Result<Value> {
    const CMD: &str = "layer.layerStyle.defaultFor";
    let kind = req_str_kind(p, CMD)?;
    match s.presets.layer_defaults.get(kind) {
        Some(v) if v.is_object() => Ok(json!({"params": v, "user": true})),
        _ => Ok(json!({"params": effect_defaults(kind), "user": false})),
    }
}

fn req_str_kind<'a>(p: &'a Value, cmd: &str) -> Result<&'a str> {
    let kind = p.get("kind").and_then(Value::as_str).ok_or_else(|| bad(cmd, "need `kind`"))?;
    if effect_from_params(kind, &Value::Null).is_err() {
        return Err(bad(cmd, format!("unknown effect {kind}")));
    }
    Ok(kind)
}

fn has_layer(s: &Session) -> std::result::Result<(), String> {
    let d = s.active().ok_or("no document open")?;
    d.active_layer.filter(|id| d.doc.layer(*id).is_some()).map(|_| ()).ok_or_else(|| "no active layer".into())
}

macro_rules! style_cmd {
    ($kind:literal, $label:literal, $params:literal) => {
        CommandSpec {
            id: concat!("layer.layerStyle.", $kind),
            label: $label,
            menu: &["Layer", "Layer Style"],
            shortcut: None,
            params: $params,
            enabled: has_layer,
            run: |s, p| set_effect(s, p, $kind),
            journal: true,
        }
    };
}

/// The `layer.layerStyle.*` command specs.
pub fn specs() -> Vec<CommandSpec> {
    vec![
        style_cmd!(
            "dropShadow",
            "Drop Shadow…",
            r##"{"hidden":bool,"color":object,"opacity":0..1=0.75,"blend":str="multiply","angle":deg=-120,"useGlobalLight":bool,"distance":px=5,"spread":0..1,"size":px=5,"contour":"linear|cone|coneInverted|domed|domedInverted|diagonalDescending"="linear","noise":0..1,"knocksOut":bool,"add":bool,"layer":id}"##
        ),
        style_cmd!(
            "innerShadow",
            "Inner Shadow…",
            r##"{"hidden":bool,"color":object,"opacity":0..1=0.75,"blend":str,"angle":deg,"useGlobalLight":bool,"distance":px,"choke":0..1,"size":px,"contour":name,"noise":0..1,"add":bool}"##
        ),
        style_cmd!(
            "outerGlow",
            "Outer Glow…",
            r##"{"hidden":bool,"fill":"color|gradient|pattern"?,"color":object,"from":object?,"to":object?,"style":"linear|radial|angle|reflected|diamond"?,"angle":deg?,"pattern":name?,"opacity":0..1=0.75,"blend":str="screen","technique":"softer|precise","spread":0..1,"size":px,"range":0.01..1=0.5,"contour":name,"noise":0..1,"add":bool}"##
        ),
        style_cmd!(
            "innerGlow",
            "Inner Glow…",
            r##"{"hidden":bool,"fill":"color|gradient|pattern"?,"color":object,"from":object?,"to":object?,"style":"linear|radial|angle|reflected|diamond"?,"angle":deg?,"pattern":name?,"opacity":0..1=0.75,"blend":str="screen","technique":"softer|precise","source":"edge|center","choke":0..1,"size":px,"range":0.01..1=0.5,"contour":name,"noise":0..1,"add":bool}"##
        ),
        style_cmd!(
            "stroke",
            "Stroke…",
            r##"{"hidden":bool,"width":px=3,"position":"outside|inside|center","fill":"color|gradient|pattern"?,"color":object,"from":object,"to":object,"style":"linear|radial|angle|reflected|diamond","angle":deg,"pattern":name?,"opacity":0..1,"blend":str,"add":bool}"##
        ),
        style_cmd!("colorOverlay", "Color Overlay…", r##"{"hidden":bool,"color":object,"opacity":0..1=1,"blend":str,"add":bool}"##),
        style_cmd!(
            "gradientOverlay",
            "Gradient Overlay…",
            r##"{"hidden":bool,"from":object,"to":object,"style":"linear|radial|angle|reflected|diamond","angle":deg=-90,"scale":0.1..1.5=1,"reverse":bool,"dither":bool,"opacity":0..1,"blend":str,"add":bool}"##
        ),
        style_cmd!(
            "patternOverlay",
            "Pattern Overlay…",
            r##"{"hidden":bool,"pattern":id|name?=first library pattern,"opacity":0..1=1,"blend":str,"scale":0.01..10=1,"angle":deg=0,"link":bool=true,"phaseX":px,"phaseY":px,"add":bool}"##
        ),
        style_cmd!(
            "bevelEmboss",
            "Bevel & Emboss…",
            r##"{"hidden":bool,"style":"outerBevel|innerBevel|emboss|pillowEmboss|strokeEmboss","technique":"smooth|chiselHard|chiselSoft","contour":bool,"contourRange":0.01..1=0.5,"texture":pattern id|name?,"textureScale":0.01..10=1,"textureDepth":-10..10=1,"textureInvert":bool,"textureLink":bool=true,"depth":0.01..10=1,"direction":"up|down","size":px=5,"soften":px,"angle":deg,"altitude":deg,"useGlobalLight":bool,"glossContour":name?,"contourName":name?,"add":bool}"##
        ),
        style_cmd!(
            "satin",
            "Satin…",
            r##"{"hidden":bool,"color":object,"opacity":0..1=0.5,"blend":str,"angle":deg,"distance":px,"size":px,"invert":bool,"contour":name,"add":bool}"##
        ),
        CommandSpec {
            id: "layer.layerStyle.replace",
            label: "Edit Layer Style",
            menu: &[],
            shortcut: None,
            params: r##"{"layer":id,"effects":[{"kind":"dropShadow|innerShadow|outerGlow|innerGlow|stroke|colorOverlay|gradientOverlay|patternOverlay|satin|bevelEmboss","params":{…layer.layerStyle.<kind> params…},"fx":<effect snapshot carried through the Layer Style dialog, optional>}]} (replaces the layer's whole effect list; an entry with `fx` edits that effect with the params present, one without builds from params)"##,
            enabled: has_layer,
            run: replace_effects,
            journal: true,
        },
        CommandSpec {
            id: "layer.layerStyle.get",
            label: "Layer Style Settings",
            menu: &[],
            shortcut: None,
            params: r##"{"layer":id?} → {"layer":id,"hidden":bool,"items":[{"kind","label","hidden","params":{…layer.layerStyle.<kind> params…},"fx":<snapshot for layer.layerStyle.replace>}]} (changes nothing)"##,
            enabled: has_layer,
            run: get_effects,
            journal: false,
        },
        CommandSpec {
            id: "layer.layerStyle.makeDefault",
            label: "Make Layer Style Default",
            menu: &[],
            shortcut: None,
            params: r##"{"kind":"stroke|dropShadow|innerShadow|outerGlow|innerGlow|colorOverlay|gradientOverlay|patternOverlay|satin|bevelEmboss","params":{…param set…}} (stores the user default the Layer Style dialog's Reset to Default restores)"##,
            enabled: always,
            run: make_default,
            journal: false,
        },
        CommandSpec {
            id: "layer.layerStyle.defaultFor",
            label: "Layer Style Default",
            menu: &[],
            shortcut: None,
            params: r##"{"kind":str} → {"params":{…},"user":bool} (the saved user default, else the factory defaults)"##,
            enabled: always,
            run: default_for,
            journal: false,
        },
        CommandSpec {
            id: "layer.layerStyle.clear",
            label: "Clear Layer Style",
            menu: &["Layer", "Layer Style"],
            shortcut: None,
            params: r##"{"layer":id}"##,
            enabled: has_layer,
            run: |s, p| {
                let id = match p.get("layer").and_then(Value::as_u64) {
                    Some(id) => kition_photo_doc::LayerId(id),
                    None => s.active().and_then(|d| d.active_layer).ok_or(EngineError::Other("no active layer".into()))?,
                };
                s.edit("Clear Layer Style", |doc, _| {
                    let l = doc.layer_mut(id).ok_or(EngineError::NoLayer(id))?;
                    l.effects = kition_photo_doc::Effects { enabled: true, ..Default::default() };
                    Ok(())
                })?;
                Ok(Value::Null)
            },
            journal: true,
        },
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn session() -> Session {
        let mut s = Session::new();
        s.execute("file.new", json!({"width": 32, "height": 32})).unwrap();
        s.execute("layer.new.layer", json!({})).unwrap();
        s
    }

    fn effects(s: &Session) -> Vec<Effect> {
        let d = s.active().unwrap();
        d.doc.layer(d.active_layer.unwrap()).unwrap().effects.items.clone()
    }

    #[test]
    fn get_reads_back_what_each_command_set() {
        let mut s = session();
        for kind in ["dropShadow", "innerShadow", "outerGlow", "innerGlow", "stroke", "colorOverlay", "gradientOverlay", "satin", "bevelEmboss"] {
            s.execute(&format!("layer.layerStyle.{kind}"), json!({"add": true})).unwrap();
        }
        s.execute(
            "layer.layerStyle.dropShadow",
            json!({"color": {"rgb": "#ff8000"}, "opacity": 0.4, "distance": 9, "spread": 0.2, "size": 12, "angle": 45, "blend": "colorBurn", "noise": 0.05}),
        )
        .unwrap();
        let got = s.execute("layer.layerStyle.get", json!({})).unwrap();
        let items = got["items"].as_array().unwrap();
        assert_eq!(items.len(), 9);
        let shadow = &items[0]["params"];
        assert_eq!(items[0]["kind"], "dropShadow");
        assert_eq!(
            (shadow["color"].clone(), shadow["opacity"].as_f64(), shadow["distance"].as_f64()),
            (json!({"rgb": "#FF8000"}), Some(0.4), Some(9.0))
        );
        assert_eq!(
            (shadow["spread"].as_f64(), shadow["size"].as_f64(), shadow["angle"].as_f64(), shadow["noise"].as_f64()),
            (Some(0.2), Some(12.0), Some(45.0), Some(0.05))
        );
        assert_eq!(shadow["blend"], "colorBurn");
        assert_eq!(got["hidden"], false);
        // Every effect's params rebuild it exactly, and its snapshot round-trips through replace.
        for item in items {
            let kind = item["kind"].as_str().unwrap();
            let rebuilt = effect_from_params(kind, &item["params"]).unwrap();
            assert_eq!(effect_params(&rebuilt), item["params"], "{kind}");
        }
        let before = effects(&s);
        let entries: Vec<Value> = items.iter().map(|item| json!({"kind": item["kind"], "fx": item["fx"], "params": item["params"]})).collect();
        s.execute("layer.layerStyle.replace", json!({ "effects": entries })).unwrap();
        assert_eq!(effects(&s), before);
    }

    #[test]
    fn get_refuses_a_missing_layer_gracefully() {
        let mut s = session();
        assert!(s.execute("layer.layerStyle.get", json!({"layer": 999})).is_err());
        assert!(s.execute("layer.layerStyle.get", json!({"layer": "nonsense"})).unwrap_err().to_string().contains("`layer`"));
        let empty = s.execute("layer.layerStyle.get", json!({})).unwrap();
        assert_eq!(empty["items"], json!([]));
    }

    #[test]
    fn bevel_command_sets_technique_contour_and_texture() {
        let mut s = session();
        s.execute("layer.layerStyle.bevelEmboss", json!({"style": "pillowEmboss", "technique": "chiselHard", "contour": true, "contourRange": 0.7, "texture": "Bubbles", "textureDepth": -2, "textureInvert": true})).unwrap();
        let fx = effects(&s);
        let Effect::BevelEmboss(b) = &fx[0] else { panic!("{fx:?}") };
        assert_eq!((b.style, b.technique), (kition_photo_doc::BevelStyle::PillowEmboss, BevelTechnique::ChiselHard));
        assert!((b.contour.as_ref().unwrap().range - 0.7).abs() < 1e-6);
        let t = b.texture.as_ref().unwrap();
        assert_eq!((t.name.as_str(), t.depth, t.invert), ("Bubbles", -2.0, true));
    }

    #[test]
    fn every_style_command_adds_its_effect() {
        for kind in ["dropShadow", "innerShadow", "outerGlow", "innerGlow", "stroke", "colorOverlay", "gradientOverlay", "bevelEmboss", "satin"] {
            let mut s = session();
            s.execute(&format!("layer.layerStyle.{kind}"), json!({})).unwrap();
            let fx = effects(&s);
            assert_eq!(fx.len(), 1, "{kind}");
            assert!(fx[0].enabled());
        }
    }

    /// A Satin or Bevel & Emboss size or softness far past the dialog's range rendered a
    /// blur kernel of 2^62 taps ("capacity overflow"), or ran for minutes at 1e6. The blur width
    /// is capped at the effect reach, so the document still renders, quickly.
    #[test]
    fn oversized_satin_and_bevel_sizes_render() {
        for (cmd, p) in [
            ("satin", json!({"size": 1e308})),
            ("satin", json!({"size": 1_000_000})),
            ("bevelEmboss", json!({"size": 1e308})),
            ("bevelEmboss", json!({"soften": 1e308})),
            ("bevelEmboss", json!({"size": 1_000_000, "soften": 1_000_000})),
        ] {
            let mut s = session();
            s.execute("edit.fill", json!({"color": {"rgb": "#ff0000"}})).unwrap();
            s.execute(&format!("layer.layerStyle.{cmd}"), p.clone()).unwrap();
            let start = std::time::Instant::now();
            s.execute("file.pixel", json!({"x": 0, "y": 0})).unwrap_or_else(|e| panic!("{cmd} {p}: {e}"));
            assert!(start.elapsed().as_secs() < 20, "{cmd} {p}: {:?}", start.elapsed());
        }
    }

    #[test]
    fn params_are_applied_and_replace_or_add() {
        let mut s = session();
        s.execute("layer.layerStyle.stroke", json!({"width": 7, "position": "inside", "color": {"rgb": "#00ff00"}, "opacity": 0.5})).unwrap();
        match &effects(&s)[0] {
            Effect::Stroke(st) => {
                assert_eq!(st.size, 7.0);
                assert_eq!(st.position, StrokePosition::Inside);
                assert_eq!(st.common.opacity, 0.5);
                assert_eq!(st.paint, FxPaint::Color(Color::rgb(0.0, 1.0, 0.0)));
            }
            other => panic!("{other:?}"),
        }
        s.execute("layer.layerStyle.stroke", json!({"width": 2})).unwrap();
        assert_eq!(effects(&s).len(), 1, "replaces");
        s.execute("layer.layerStyle.stroke", json!({"width": 4, "add": true})).unwrap();
        assert_eq!(effects(&s).len(), 2, "adds a second instance");
        s.execute("layer.layerStyle.dropShadow", json!({"blend": "normal", "distance": 12})).unwrap();
        assert!(matches!(&effects(&s)[2], Effect::DropShadow(sh) if sh.common.blend == BlendMode::Normal && sh.distance == 12.0));
    }

    #[test]
    fn clear_and_undo() {
        let mut s = session();
        s.execute("layer.layerStyle.colorOverlay", json!({"color": {"rgb": "#ff0000"}})).unwrap();
        s.execute("layer.layerStyle.clear", json!({})).unwrap();
        assert!(effects(&s).is_empty());
        s.execute("edit.undo", json!({})).unwrap();
        assert_eq!(effects(&s).len(), 1);
    }

    #[test]
    fn color_overlay_renders() {
        let mut s = Session::new();
        s.execute("file.new", json!({"width": 8, "height": 8})).unwrap();
        s.execute("layer.layerStyle.colorOverlay", json!({"color": {"rgb": "#ff0000"}})).unwrap();
        let px: Vec<f32> = serde_json::from_value(s.execute("file.pixel", json!({"x": 3, "y": 3})).unwrap()).unwrap();
        assert!(px[0] > 0.99 && px[1] < 0.01, "{px:?}");
    }

    #[test]
    fn gradient_styles_parse() {
        assert_eq!(gradient_style("radial"), Some(GradientStyle::Radial));
        assert_eq!(gradient_style("diamond"), Some(GradientStyle::Diamond));
        assert_eq!(gradient_style("?"), None);
    }

    fn snapshot(fx: &Effect) -> Value {
        kition_photo_doc::stored::to_value(fx).unwrap()
    }

    #[test]
    fn every_kind_has_factory_defaults() {
        for kind in [
            "dropShadow",
            "innerShadow",
            "outerGlow",
            "innerGlow",
            "stroke",
            "colorOverlay",
            "gradientOverlay",
            "patternOverlay",
            "satin",
            "bevelEmboss",
        ] {
            assert!(effect_defaults(kind).as_object().is_some_and(|o| !o.is_empty()), "{kind}");
            assert!(effect_from_params(kind, &json!({})).is_ok(), "{kind}");
        }
        assert!(effect_from_params("nope", &json!({})).is_err());
    }

    #[test]
    fn replace_builds_edits_and_preserves_instances() {
        let mut s = session();
        // Two strokes: the first edits a snapshot (params overlay), the second is fresh.
        let first = Effect::Stroke(StrokeFx {
            common: kition_photo_doc::FxCommon::new(BlendMode::Normal, 1.0),
            size: 7.0,
            position: StrokePosition::Outside,
            paint: FxPaint::Gradient(LayerGradient {
                stops: vec![(0.0, Color::rgb(0.0, 0.0, 1.0)), (1.0, Color::WHITE)],
                ..LayerGradient::default()
            }),
        });
        let r = s
            .execute(
                "layer.layerStyle.replace",
                json!({"effects": [
                    {"kind": "stroke", "fx": snapshot(&first), "params": {"opacity": 0.5}},
                    {"kind": "stroke", "params": {"width": 2, "color": {"rgb": "#ffffff"}}},
                ]}),
            )
            .unwrap();
        assert_eq!(r["effects"], 2);
        let fx = effects(&s);
        assert_eq!(fx.len(), 2, "order preserved");
        match (&fx[0], &fx[1]) {
            (Effect::Stroke(a), Effect::Stroke(b)) => {
                assert_eq!(a.common.opacity, 0.5);
                // The overlay must not clobber the gradient paint it doesn't model.
                assert!(matches!(&a.paint, FxPaint::Gradient(g) if g.stops.len() == 2 && g.stops[0].1 == Color::rgb(0.0, 0.0, 1.0)));
                assert_eq!(b.size, 2.0);
                assert_eq!(b.paint, FxPaint::Color(Color::rgb(1.0, 1.0, 1.0)));
            }
            other => panic!("{other:?}"),
        }
        // Replacing with an empty list clears the layer.
        s.execute("layer.layerStyle.replace", json!({"effects": []})).unwrap();
        assert!(effects(&s).is_empty());
    }

    #[test]
    fn replace_rejects_bad_entries_gracefully() {
        let mut s = session();
        let stroke = Effect::Stroke(StrokeFx {
            common: kition_photo_doc::FxCommon::new(BlendMode::Normal, 1.0),
            size: 3.0,
            position: StrokePosition::Outside,
            paint: FxPaint::Color(Color::BLACK),
        });
        for p in [
            json!({}),
            json!({"effects": "nope"}),
            json!({"effects": [{"params": {}}]}),
            json!({"effects": [{"kind": "nope"}]}),
            json!({"effects": [{"kind": "stroke", "fx": {"Bogus": {}}}]}),
            json!({"effects": [{"kind": "stroke", "fx": 3}]}),
            json!({"effects": [{"kind": "dropShadow", "fx": snapshot(&stroke)}]}),
            json!({"effects": [{"kind": "stroke", "fx": snapshot(&stroke), "params": "nope"}]}),
        ] {
            assert!(s.execute("layer.layerStyle.replace", p).is_err());
        }
        // A long list is refused, not run.
        let many: Vec<_> = (0..257).map(|_| json!({"kind": "stroke"})).collect();
        assert!(s.execute("layer.layerStyle.replace", json!({"effects": many})).is_err());
        assert!(effects(&s).is_empty(), "nothing was applied");
    }

    #[test]
    fn contour_and_noise_params_edit_existing_effects() {
        let mut s = session();
        s.execute("layer.layerStyle.dropShadow", json!({})).unwrap();
        let before = effects(&s);
        let Effect::DropShadow(_) = &before[0] else { panic!("{before:?}") };
        let fx0 = snapshot(&before[0]);
        // Unknown contour names are carried, not clobbered to Linear.
        s.execute("layer.layerStyle.replace", json!({"effects": [{"kind": "dropShadow", "fx": fx0, "params": {"contour": "cone", "noise": 0.3}}]}))
            .unwrap();
        let fx = effects(&s);
        let Effect::DropShadow(sh) = &fx[0] else { panic!("{fx:?}") };
        assert_eq!(sh.contour, builtin_contour("cone").unwrap(), "known preset applies");
        assert!((sh.noise - 0.3).abs() < 1e-6, "noise as a ratio");
        // An imported contour with an unknown name survives the same round trip.
        let imported = Contour::Custom {
            name: "Imported contour".into(),
            points: vec![
                kition_photo_doc::adjust::CurvePoint { input: 0.0, output: 1.0 },
                kition_photo_doc::adjust::CurvePoint { input: 1.0, output: 0.0 },
            ],
        };
        let mut carried = before[0].clone();
        if let Effect::DropShadow(c) = &mut carried {
            c.contour = imported.clone();
        }
        overlay_effect(&mut carried, &json!({"contour": "Imported contour"})).unwrap();
        let Effect::DropShadow(after) = &carried else { panic!() };
        assert_eq!(after.contour, imported);
        // Linear applies by name.
        let mut back = carried;
        overlay_effect(&mut back, &json!({"contour": "linear"})).unwrap();
        let Effect::DropShadow(lin) = &back else { panic!() };
        assert_eq!(lin.contour, Contour::Linear);
    }

    #[test]
    fn make_default_then_reset_restores_it() {
        let mut s = session();
        // Factory default first: Reset without a saved default gives the factory set.
        let r = s.execute("layer.layerStyle.defaultFor", json!({"kind": "stroke"})).unwrap();
        assert_eq!(r["user"], json!(false));
        assert_eq!(r["params"]["width"], json!(3));
        s.execute(
            "layer.layerStyle.makeDefault",
            json!({"kind": "stroke", "params": {"width": 9, "position": "inside", "blend": "normal", "opacity": 1, "color": {"rgb": "#000000"}}}),
        )
        .unwrap();
        let r = s.execute("layer.layerStyle.defaultFor", json!({"kind": "stroke"})).unwrap();
        assert_eq!(r["user"], json!(true));
        assert_eq!(r["params"]["width"], json!(9));
        // Bad kinds and params are graceful errors.
        assert!(s.execute("layer.layerStyle.makeDefault", json!({"kind": "nope", "params": {}})).is_err());
        assert!(s.execute("layer.layerStyle.makeDefault", json!({"kind": "stroke", "params": "x"})).is_err());
        assert!(s.execute("layer.layerStyle.defaultFor", json!({"kind": "nope"})).is_err());
    }

    #[test]
    fn layer_style_defaults_persist_with_presets() {
        let mut s = session();
        s.execute("layer.layerStyle.makeDefault", json!({"kind": "stroke", "params": {"width": 9}})).unwrap();
        let blob = s.presets.to_json(&s);
        let mut t = Session::new();
        t.load_presets_json(blob);
        let r = t.execute("layer.layerStyle.defaultFor", json!({"kind": "stroke"})).unwrap();
        assert_eq!(r["user"], json!(true));
        assert_eq!(r["params"]["width"], json!(9));
    }

    #[test]
    fn double_stroke_bands_render_and_survive_an_edit() {
        // The manga/typesetting case: a 7 px white stroke under a 3 px black one.
        let mut s = Session::new();
        s.execute("file.new", json!({"width": 48, "height": 48})).unwrap();
        s.execute("layer.new.layer", json!({})).unwrap();
        s.execute("select.rect", json!({"x": 16, "y": 16, "width": 16, "height": 16})).unwrap();
        s.execute("edit.fill", json!({"color": {"rgb": "#000000"}})).unwrap();
        s.execute("edit.deselectAll", json!({})).unwrap();
        s.execute("layer.layerStyle.stroke", json!({"width": 3, "color": {"rgb": "#000000"}, "position": "outside"})).unwrap();
        s.execute("layer.layerStyle.stroke", json!({"width": 7, "color": {"rgb": "#ffffff"}, "position": "outside", "add": true})).unwrap();
        let px = |s: &mut Session, x: i32, y: i32| -> [f32; 4] {
            let mut v: Vec<f32> = serde_json::from_value(s.execute("file.pixel", json!({"x": x, "y": y})).unwrap()).unwrap();
            v.resize(4, 1.0);
            [v[0], v[1], v[2], v[3]]
        };
        // Bands from the square edge outward: 0..3 px black (the first stroke renders on top),
        // 3..7 px white, then the white background.
        assert!(px(&mut s, 24, 24)[0] < 0.1, "the square is black");
        assert!(px(&mut s, 24, 14)[0] < 0.1, "the first stroke covers the wider one");
        assert!(px(&mut s, 24, 11)[0] > 0.9, "the second stroke shows outside it");
        assert!(px(&mut s, 24, 5)[0] > 0.9, "background beyond both");
        // A dialog round trip (replace with the same snapshots) keeps both bands.
        let before = px(&mut s, 24, 14);
        let st = s.active().unwrap();
        let id = st.active_layer.unwrap();
        let items = st.doc.layer(id).unwrap().effects.items.clone();
        let entries: Vec<Value> =
            items.iter().map(|fx| json!({"kind": "stroke", "fx": kition_photo_doc::stored::to_value(fx).unwrap(), "params": {}})).collect();
        s.execute("layer.layerStyle.replace", json!({"layer": id.0, "effects": entries})).unwrap();
        assert_eq!(px(&mut s, 24, 14), before, "both strokes render identically after the round trip");
    }
}
