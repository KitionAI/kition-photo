//! `text.*` commands: create and edit type (text) layers.
//!
//! Text offsets in parameters and results are **character** indices (Unicode scalar values),
//! so JSON clients never split a UTF-8 sequence. Sizes, leading, indents and spacing are in
//! points (converted with the document resolution); tracking is in 1/1000 em; positions and
//! boxes are document pixels. Every edit re-renders the layer with `kition-photo-text` and
//! regenerates its PSD `TySh` data, so the layer saves as editable text.

use std::sync::Arc;

use kition_photo_color::Color;
use kition_photo_doc::text::{
    AntiAlias, Caps, CharStyle, FontFeature, FontVariation, Kerning, Orientation, ParagraphRun, ParagraphStyle, TextAlign, TextDirection, TextRun,
    TextShape,
};
use kition_photo_doc::{Affine, Document, Layer, LayerContent, LayerId, TextLayer, stored};
use serde_json::{Value, json};

use crate::commands::CommandSpec;
use crate::{EngineError, Result, Session};

fn has_doc(s: &Session) -> std::result::Result<(), String> {
    s.active().map(|_| ()).ok_or_else(|| "no document open".into())
}

fn layer_id(s: &Session, p: &Value) -> Result<LayerId> {
    match p.get("layer").and_then(Value::as_u64) {
        Some(id) => Ok(LayerId(id)),
        None => s.active().and_then(|d| d.active_layer).ok_or(EngineError::Other("no active layer".into())),
    }
}

fn bad(cmd: &str, msg: impl Into<String>) -> EngineError {
    EngineError::BadParams { cmd: cmd.into(), msg: msg.into() }
}

/// The `"frame"` param of `text.add` and `text.edit`, paragraph text's box: `{x, y, width,
/// height}` in pixels (finite numbers, positive width and height). Anything else given as `frame`
/// is an error, never silently ignored: an agent that wrote only a size would otherwise get point
/// text.
fn frame_param(cmd: &str, p: &Value) -> Result<Option<[f64; 4]>> {
    let Some(frame) = crate::vector_cmds::frame_param(cmd, p, "frame")? else { return Ok(None) };
    if !frame.iter().all(|v| v.is_finite()) {
        return Err(bad(cmd, format!("`frame`: got {}; x, y, width and height must be finite numbers", p["frame"])));
    }
    if frame[2] <= 0.0 || frame[3] <= 0.0 {
        return Err(bad(cmd, format!("`frame`: got {}; width and height must be positive", p["frame"])));
    }
    Ok(Some(frame))
}

fn f32p(p: &Value, k: &str) -> Option<f32> {
    p.get(k).and_then(Value::as_f64).map(|v| v as f32)
}

fn color(v: &Value) -> Option<Color> {
    crate::vector_cmds::color(v)
}

/// Normalises line breaks to `\n`.
fn norm_text(s: &str) -> String {
    s.replace("\r\n", "\n").replace('\r', "\n")
}

fn byte_at(text: &str, ci: usize) -> usize {
    text.char_indices().nth(ci).map_or(text.len(), |(b, _)| b)
}

fn char_at(text: &str, bi: usize) -> usize {
    text[..bi.min(text.len())].chars().count()
}

/// `range: [start, end]` in characters → byte range (whole text when absent).
fn range_param(text: &str, p: &Value) -> (usize, usize) {
    match p.get("range").and_then(Value::as_array) {
        Some(r) if r.len() == 2 => {
            let a = r[0].as_u64().unwrap_or(0) as usize;
            let b = r[1].as_u64().unwrap_or(a as u64) as usize;
            let (a, b) = (a.min(b), a.max(b));
            (byte_at(text, a), byte_at(text, b))
        }
        _ => (0, text.len()),
    }
}

/// Manual kerning range (1/1000 em).
pub const KERN_MIN: f64 = -1000.0;
pub const KERN_MAX: f64 = 10_000.0;
pub const TYPE_SIZE_MIN_PT: f64 = 0.1;
pub const TYPE_SIZE_MAX_PT: f64 = 1296.0;
pub const TRACKING_MIN: f64 = -1000.0;
pub const TRACKING_MAX: f64 = 10_000.0;

/// Validates the `kerning` key of character params: a number in [`KERN_MIN`]..=[`KERN_MAX`] or
/// `"metrics"`, `"optical"`, `"off"` (`"none"`, `"0"`).
pub fn check_kerning(p: &Value) -> std::result::Result<(), String> {
    match p.get("kerning") {
        None => Ok(()),
        Some(Value::Number(n)) => match n.as_f64() {
            Some(k) if (KERN_MIN..=KERN_MAX).contains(&k) => Ok(()),
            _ => Err(format!("kerning must be between {KERN_MIN} and {KERN_MAX} (1/1000 em)")),
        },
        Some(Value::String(v)) if matches!(v.to_ascii_lowercase().as_str(), "metrics" | "optical" | "off" | "none" | "0") => Ok(()),
        Some(_) => Err("kerning must be a number (1/1000 em) or \"metrics\", \"optical\" or \"off\"".into()),
    }
}

/// Validates text metrics that can otherwise exceed the rasterizer's supported range.
pub fn check_size_tracking(p: &Value) -> std::result::Result<(), String> {
    for key in ["align", "alignLast"] {
        if let Some(v) = p.get(key)
            && v.as_str().and_then(kition_photo_doc::text::Align::from_word).is_none()
        {
            return Err(format!("`{key}` must be one of left, center, right, justify; got {v}"));
        }
    }
    if let Some(v) = p.get("fontSize") {
        match v.as_f64() {
            Some(size) if size.is_finite() && (TYPE_SIZE_MIN_PT..=TYPE_SIZE_MAX_PT).contains(&size) => {}
            _ => return Err(format!("fontSize must be between {TYPE_SIZE_MIN_PT} and {TYPE_SIZE_MAX_PT} pt; got {v}")),
        }
    }
    if let Some(v) = p.get("tracking") {
        match v.as_f64() {
            Some(tracking) if tracking.is_finite() && (TRACKING_MIN..=TRACKING_MAX).contains(&tracking) => {}
            _ => return Err(format!("tracking must be between {TRACKING_MIN} and {TRACKING_MAX} (1/1000 em)")),
        }
    }
    Ok(())
}

/// Applies character-style keys from JSON. Returns true if any key was present.
pub fn apply_char_props(s: &mut CharStyle, p: &Value) -> bool {
    let mut any = false;
    let mut hit = |b: bool| any |= b;
    if let Some(v) = p.get("fontFamily").and_then(Value::as_str) {
        s.font_family = v.to_string();
        s.postscript_name = None;
        hit(true);
    }
    if let Some(v) = p.get("fontStyle").and_then(Value::as_str) {
        s.font_style = v.to_string();
        s.postscript_name = None;
        let l = v.to_lowercase();
        s.italic = l.contains("italic") || l.contains("oblique");
        let g = kition_photo_text::fonts::guess_from_postscript(&format!("X-{}", v.replace(' ', "")));
        s.weight = g.weight;
        if let Some(face) = kition_photo_text::shared().lock().unwrap_or_else(|e| e.into_inner()).fonts.named_face(&s.font_family, v) {
            s.weight = face.weight.round() as u16;
            s.italic = face.italic;
            s.postscript_name = face.postscript_name;
        }
        hit(true);
    }
    if let Some(v) = p.get("weight").and_then(Value::as_f64) {
        let weight = v.clamp(1.0, 1000.0) as u16;
        if s.weight != weight {
            s.postscript_name = None;
            s.font_style.clear();
        }
        s.weight = weight;
        hit(true);
    }
    if let Some(v) = p.get("italic").and_then(Value::as_bool) {
        if s.italic != v {
            s.postscript_name = None;
            s.font_style.clear();
        }
        s.italic = v;
        hit(true);
    }
    if let Some(v) = p.get("postscriptName").and_then(Value::as_str) {
        s.postscript_name = Some(v.to_string());
        hit(true);
    }
    if let Some(v) = f32p(p, "fontSize") {
        s.font_size = v.max(0.01);
        hit(true);
    }
    if let Some(c) = p.get("color").and_then(color) {
        s.color = c;
        hit(true);
    }
    if let Some(v) = f32p(p, "tracking") {
        s.tracking = v;
        hit(true);
    }
    match p.get("leading") {
        Some(Value::Null) => {
            s.leading = None;
            hit(true);
        }
        Some(Value::String(a)) if a == "auto" => {
            s.leading = None;
            hit(true);
        }
        Some(v) if v.is_number() => {
            s.leading = v.as_f64().map(|x| x as f32);
            hit(true);
        }
        _ => {}
    }
    for (k, f) in [("baselineShift", &mut s.baseline_shift), ("horizontalScale", &mut s.horizontal_scale), ("verticalScale", &mut s.vertical_scale)] {
        if let Some(v) = f32p(p, k) {
            *f = if k == "baselineShift" { v } else { v.max(0.01) };
            hit(true);
        }
    }
    for (k, f) in [
        ("underline", &mut s.underline),
        ("strikethrough", &mut s.strikethrough),
        ("fauxBold", &mut s.faux_bold),
        ("fauxItalic", &mut s.faux_italic),
        ("ligatures", &mut s.ligatures),
        ("discretionaryLigatures", &mut s.discretionary_ligatures),
    ] {
        if let Some(v) = p.get(k).and_then(Value::as_bool) {
            *f = v;
            hit(true);
        }
    }
    match p.get("kerning") {
        // A number is manual kerning: no automatic pair kerning plus the value.
        Some(v) if v.is_number() => {
            if let Some(k) = v.as_f64().filter(|k| k.is_finite()) {
                s.kerning = Kerning::Off;
                s.kern = k.clamp(KERN_MIN, KERN_MAX) as f32;
                hit(true);
            }
        }
        Some(Value::String(v)) => {
            s.kerning = match v.to_ascii_lowercase().as_str() {
                "optical" => Kerning::Optical,
                "none" | "off" | "0" => Kerning::Off,
                _ => Kerning::Metrics,
            };
            s.kern = 0.0;
            hit(true);
        }
        _ => {}
    }
    if let Some(v) = p.get("caps").and_then(Value::as_str) {
        s.caps = match v {
            "small" | "smallCaps" => Caps::SmallCaps,
            "all" | "allCaps" => Caps::AllCaps,
            _ => Caps::Normal,
        };
        hit(true);
    }
    if let Some(Value::Object(m)) = p.get("features") {
        for (tag, v) in m {
            let value = v.as_u64().map(|x| x as u16).or_else(|| v.as_bool().map(u16::from)).unwrap_or(1);
            s.features.retain(|f| &f.tag != tag);
            s.features.push(FontFeature { tag: tag.clone(), value });
        }
        hit(true);
    }
    if let Some(Value::Object(m)) = p.get("variations") {
        for (axis, v) in m {
            s.variations.retain(|f| &f.axis != axis);
            if let Some(x) = v.as_f64() {
                s.variations.push(FontVariation { axis: axis.clone(), value: x as f32 });
            }
        }
        hit(true);
    }
    if let Some(v) = p.get("language") {
        s.language = v.as_str().map(str::to_string);
        hit(true);
    }
    any
}

/// Applies paragraph-style keys from JSON. Returns true if any key was present.
pub fn apply_para_props(s: &mut ParagraphStyle, p: &Value) -> bool {
    let mut any = false;
    // `align` and, for a justified paragraph, its last line's `alignLast`: either one alone keeps
    // the other as the paragraph has it.
    let word = |key: &str| p.get(key).and_then(Value::as_str).and_then(kition_photo_doc::text::Align::from_word);
    if p.get("align").is_some() || p.get("alignLast").is_some() {
        let (align, last) = s.align.words();
        let align = word("align").unwrap_or(align);
        let last = if p.get("alignLast").is_some() { word("alignLast") } else { last };
        s.align = TextAlign::from_words(align, last);
        any = true;
    }
    for (k, f) in [
        ("firstLineIndent", &mut s.first_line_indent),
        ("startIndent", &mut s.start_indent),
        ("endIndent", &mut s.end_indent),
        ("spaceBefore", &mut s.space_before),
        ("spaceAfter", &mut s.space_after),
        ("autoLeading", &mut s.auto_leading),
    ] {
        if let Some(v) = f32p(p, k) {
            *f = v;
            any = true;
        }
    }
    if let Some(v) = p.get("direction").and_then(Value::as_str) {
        s.direction = match v {
            "ltr" => TextDirection::Ltr,
            "rtl" => TextDirection::Rtl,
            _ => TextDirection::Auto,
        };
        any = true;
    }
    if let Some(v) = p.get("hyphenate").and_then(Value::as_bool) {
        s.hyphenate = v;
        any = true;
    }
    any
}

fn push_merge<S: PartialEq>(out: &mut Vec<(usize, S)>, len: usize, st: S) {
    if len == 0 {
        return;
    }
    match out.last_mut() {
        Some(last) if last.1 == st => last.0 += len,
        _ => out.push((len, st)),
    }
}

/// Applies `f` to the character style of bytes `a..b` (splitting runs at the edges).
pub fn style_range(t: &mut TextLayer, a: usize, b: usize, f: &dyn Fn(&mut CharStyle)) {
    // A reversed range styles nothing; `b < a` would underflow the styled run's length.
    let b = b.max(a);
    let runs = t.char_runs();
    if t.text.is_empty() {
        let mut st = runs.into_iter().next().map(|r| r.style).unwrap_or_default();
        f(&mut st);
        t.runs = vec![TextRun { len: 0, style: st }];
        t.sync_summary();
        return;
    }
    let mut out: Vec<(usize, CharStyle)> = Vec::new();
    let mut at = 0;
    for r in runs {
        let (rs, re) = (at, at + r.len);
        at = re;
        let (ca, cb) = (a.clamp(rs, re), b.clamp(rs, re));
        push_merge(&mut out, ca - rs, r.style.clone());
        let mut st = r.style.clone();
        f(&mut st);
        push_merge(&mut out, cb - ca, st);
        push_merge(&mut out, re - cb, r.style);
    }
    t.runs = out.into_iter().map(|(len, style)| TextRun { len, style }).collect();
    t.sync_summary();
}

/// Applies `f` to every paragraph touching bytes `a..b` (paragraph runs follow paragraphs).
pub fn style_paragraphs(t: &mut TextLayer, a: usize, b: usize, f: &dyn Fn(&mut ParagraphStyle)) {
    let old = t.paragraph_runs();
    let starts: Vec<usize> = old
        .iter()
        .scan(0, |acc, r| {
            let s = *acc;
            *acc += r.len;
            Some(s)
        })
        .collect();
    let style_at = |off: usize| old[starts.iter().rposition(|&s| s <= off).unwrap_or(0)].style.clone();
    let mut out: Vec<(usize, ParagraphStyle)> = Vec::new();
    for pr in kition_photo_text::layout::split_paragraphs(&t.text) {
        let mut st = style_at(pr.start);
        let touches = (pr.start < b && pr.end > a) || (a == b && a >= pr.start && (a < pr.end || pr.end == t.text.len()));
        if touches {
            f(&mut st);
        }
        push_merge(&mut out, pr.len(), st.clone());
        if out.is_empty() {
            out.push((0, st));
        }
    }
    t.paragraphs = out.into_iter().map(|(len, style)| ParagraphRun { len, style }).collect();
}

/// Replaces bytes `a..b` with `new`, keeping styles: inserted text takes the style of the
/// character before it (or after it at the start).
pub fn replace_text(t: &mut TextLayer, a: usize, b: usize, new: &str) {
    fn adjust<S: Clone + PartialEq>(runs: Vec<(usize, S)>, a: usize, b: usize, ins: usize) -> Vec<(usize, S)> {
        let mut out: Vec<(usize, S)> = Vec::new();
        let mut at = 0;
        let host = runs
            .iter()
            .scan(0, |acc, r| {
                let s = *acc;
                *acc += r.0;
                Some((s, s + r.0))
            })
            .position(|(s, e)| if a == 0 { e > 0 || s == 0 } else { a > s && a <= e })
            .unwrap_or(0);
        for (i, (len, st)) in runs.into_iter().enumerate() {
            let (rs, re) = (at, at + len);
            at = re;
            let keep = (a.clamp(rs, re) - rs) + (re - b.clamp(rs, re));
            let add = if i == host { ins } else { 0 };
            push_merge(&mut out, keep + add, st);
        }
        out
    }
    let (a, b) = (a.min(t.text.len()), b.min(t.text.len()).max(a.min(t.text.len())));
    let new = norm_text(new);
    let cr: Vec<(usize, CharStyle)> = t.char_runs().into_iter().map(|r| (r.len, r.style)).collect();
    let pr: Vec<(usize, ParagraphStyle)> = t.paragraph_runs().into_iter().map(|r| (r.len, r.style)).collect();
    let first_c = cr.first().map(|r| r.1.clone()).unwrap_or_default();
    let first_p = pr.first().map(|r| r.1.clone()).unwrap_or_default();
    let mut cr = adjust(cr, a, b, new.len());
    let mut pr = adjust(pr, a, b, new.len());
    t.text.replace_range(a..b, &new);
    if cr.is_empty() {
        cr.push((t.text.len(), first_c));
    }
    if pr.is_empty() {
        pr.push((t.text.len(), first_p));
    }
    t.runs = cr.into_iter().map(|(len, style)| TextRun { len, style }).collect();
    t.paragraphs = pr.into_iter().map(|(len, style)| ParagraphRun { len, style }).collect();
    t.sync_summary();
}

/// Re-renders the layer's pixels and regenerates its PSD `TySh` data.
pub fn refresh(doc: &Document, t: &mut TextLayer) {
    let dpi = doc.resolution_dpi;
    let mut eng = kition_photo_text::shared().lock().unwrap_or_else(|e| e.into_inner());
    let (layout, r) = eng.render(t, dpi, doc.pixel_format());
    t.cache = Some(r.surface);
    t.psd_raw = Some(Arc::new(kition_photo_text::psd::build_tysh(t, dpi, layout.bounds())));
}

/// Runs `f` on a type layer as one undo step. `f` may set an explicit layer name (`text.edit`'s
/// `name`), which is applied in the same step; otherwise an auto-named layer follows its text.
fn with_text_layer<R>(
    s: &mut Session,
    p: &Value,
    label: &str,
    f: impl FnOnce(&mut TextLayer, &Document, &mut Option<String>) -> Result<R>,
) -> Result<R> {
    let id = layer_id(s, p)?;
    let (r, damage) = s.edit(label, |doc, _| {
        let snapshot = doc.clone();
        let l = doc.layer_mut(id).ok_or(EngineError::NoLayer(id))?;
        let auto_named = is_auto_named(l);
        let LayerContent::Text(t) = &mut l.content else {
            return Err(EngineError::Other(format!("layer {} is {} {} layer, not a type layer", id.0, l.content.article(), l.content.kind_name())));
        };
        let before = t.cache.as_ref().map(|c| c.tile_bounds());
        let mut rename = None;
        let r = f(t, &snapshot, &mut rename)?;
        refresh(&snapshot, t);
        // Only this layer's pixels changed: the canvas recomposites their old and new area
        // instead of the whole document. Unknown old pixels mean a full refresh.
        let damage = before.zip(t.cache.as_ref().map(|c| c.tile_bounds())).map(|(a, b)| a.union(&b));
        let name = rename.or_else(|| auto_named.then(|| layer_name(&t.text)));
        if let Some(n) = name {
            l.name = n;
        }
        Ok((r, damage))
    })?;
    if let Some(st) = s.active_mut() {
        st.last_damage = damage;
    }
    Ok(r)
}

/// Whether a type layer still has the name it got from its text, so the name follows edits to
/// the text. A layer renamed to anything else keeps its name.
pub(crate) fn is_auto_named(l: &Layer) -> bool {
    matches!(&l.content, LayerContent::Text(t) if l.name == layer_name(&t.text))
}

/// The name a type layer gets from its text: its first non-empty line, at most 40 characters.
/// The Type tool names new layers with this too, so `is_auto_named` recognises them.
pub fn layer_name(text: &str) -> String {
    kdm_model::type_layer_name(text)
}

fn info(s: &Session, p: &Value) -> Result<Value> {
    let id = layer_id(s, p)?;
    let d = s.active().ok_or(EngineError::NoDocument)?;
    let l = d.doc.layer(id).ok_or(EngineError::NoLayer(id))?;
    let LayerContent::Text(t) = &l.content else {
        return Err(EngineError::Other(format!("layer {} is not a type layer", id.0)));
    };
    let text = &t.text;
    let mut at = 0;
    let runs: Vec<Value> = t
        .char_runs()
        .into_iter()
        .map(|r| {
            let v =
                json!({ "start": char_at(text, at), "end": char_at(text, at + r.len), "style": stored::to_value(&r.style).unwrap_or(Value::Null) });
            at += r.len;
            v
        })
        .collect();
    // One entry per paragraph (each with its terminator), with the paragraph style at its start:
    // the stored runs merge neighbouring paragraphs that share a style.
    let para_runs = t.paragraph_runs();
    let mut starts = Vec::with_capacity(para_runs.len());
    let mut at = 0;
    for r in &para_runs {
        starts.push(at);
        at += r.len;
    }
    let paragraphs: Vec<Value> = kition_photo_text::layout::split_paragraphs(text)
        .into_iter()
        .map(|range| {
            let run = starts.iter().rposition(|&s| s <= range.start).and_then(|i| para_runs.get(i));
            json!({ "start": char_at(text, range.start), "end": char_at(text, range.end), "style": run.map(|r| stored::to_value(&r.style).unwrap_or(Value::Null)) })
        })
        .collect();
    let layout = kition_photo_text::shared().lock().unwrap_or_else(|e| e.into_inner()).layout(t, d.doc.resolution_dpi);
    let lines: Vec<Value> = layout
        .lines
        .iter()
        .map(|ln| json!({ "start": char_at(text, ln.range.start), "end": char_at(text, ln.range.end), "baseline": ln.baseline, "x0": ln.x0, "x1": ln.x1, "ascent": ln.ascent, "descent": ln.descent }))
        .collect();
    let area = t.cache.as_ref().map(|c| c.content_bounds()).filter(|r| !r.is_empty()).map(crate::inspect::area);
    // Paragraph text's frame as text.edit takes it: where the box's top-left lands in the
    // document, and the box's size.
    let frame = match t.shape {
        TextShape::Box { x, y, width, height } => {
            let (m, bx, by) = (t.transform.m, f64::from(x), f64::from(y));
            Some(crate::inspect::area_of([m[0] * bx + m[2] * by + m[4], m[1] * bx + m[3] * by + m[5], f64::from(width), f64::from(height)]))
        }
        TextShape::Point => None,
    };
    Ok(crate::inspect::without_nulls(json!({
        "layer": id.0,
        "text": text,
        // In the stored form (`kition_photo_doc::stored`), as the document holds them.
        "shape": stored::to_value(&t.shape).unwrap_or(Value::Null),
        "transform": t.transform.m,
        "frame": frame,
        "antialias": stored::to_value(&t.antialias).unwrap_or(Value::Null),
        "orientation": stored::to_value(&t.orientation).unwrap_or(Value::Null),
        "warp": t.warp.as_ref().map(crate::type_extra_cmds::text_warp_json),
        "runs": runs,
        "paragraphs": paragraphs,
        "lines": lines,
        "area": area,
        "pxPerPt": layout.px_per_pt,
    })))
}

/// The `"antialias"` param of `text.add` and `text.edit`: `none|sharp|crisp|strong|smooth`
/// (anything else is Smooth, the default).
fn antialias_param(p: &Value) -> Option<AntiAlias> {
    p.get("antialias").and_then(Value::as_str).map(|a| match a {
        "none" => AntiAlias::None,
        "sharp" => AntiAlias::Sharp,
        "crisp" => AntiAlias::Crisp,
        "strong" => AntiAlias::Strong,
        _ => AntiAlias::Smooth,
    })
}

const CHAR_PARAMS: &str = r##""fontFamily":str,"fontStyle":str,"weight":100..900,"italic":bool,"fontSize":0.1..=1296 pt,"color":object,"tracking":-1000..=10000 (1/1000 em),"leading":pt|"auto","baselineShift":pt,"horizontalScale":ratio (1 = 100%),"verticalScale":ratio,"underline":bool,"strikethrough":bool,"fauxBold":bool,"fauxItalic":bool,"kerning":1/1000em (manual, after each character)|"metrics"|"optical"|"off","caps":"normal|small|all","ligatures":bool,"discretionaryLigatures":bool,"features":{"ss01":1},"variations":{"wght":650},"language":str"##;

pub fn specs() -> Vec<CommandSpec> {
    vec![
        CommandSpec {
            id: "text.add",
            label: "New Type Layer",
            menu: &["Layer", "New"],
            shortcut: None,
            params: r##"{"x":px,"y":px (baseline anchor of point text),"text":str,"frame":{x,y,width,height}? (paragraph text),"name":str?,"align":"left|center|right|justify"?,"alignLast":"left|center|right|justify"?,"orientation":"horizontal|vertical"="horizontal","antialias":"none|sharp|crisp|strong|smooth"="smooth", …character keys: "fontFamily","fontSize":pt=12,"color",…}"##,
            enabled: has_doc,
            journal: true,
            run: |s, p| {
                let orientation = match p.get("orientation") {
                    None => Orientation::Horizontal,
                    Some(Value::String(value)) if value == "horizontal" => Orientation::Horizontal,
                    Some(Value::String(value)) if value == "vertical" => Orientation::Vertical,
                    _ => return Err(bad("text.add", "orientation must be horizontal or vertical")),
                };
                check_kerning(p).map_err(|m| bad("text.add", m))?;
                check_size_tracking(p).map_err(|m| bad("text.add", m))?;
                let text = norm_text(p.get("text").and_then(Value::as_str).unwrap_or(""));
                // Type › Save Default Type Styles sets the starting styles; the colour is always
                // the foreground colour.
                let (mut style, mut para) = s.type_defaults.clone().unwrap_or_else(|| (CharStyle { font_family: kition_photo_text::fonts::DEFAULT_FAMILY.into(), ..Default::default() }, ParagraphStyle::default()));
                let fg = s.tools.foreground;
                style.color = Color::rgba(fg[0], fg[1], fg[2], fg[3]);
                apply_char_props(&mut style, p);
                apply_para_props(&mut para, p);
                let (shape, transform) = match frame_param("text.add", p)? {
                    Some([x, y, w, h]) => (TextShape::Box { x: 0.0, y: 0.0, width: w as f32, height: h as f32 }, Affine::translate(x, y)),
                    None => (TextShape::Point, Affine::translate(f32p(p, "x").unwrap_or(0.0).into(), f32p(p, "y").unwrap_or(0.0).into())),
                };
                let mut t = TextLayer {
                    runs: vec![TextRun { len: text.len(), style }],
                    paragraphs: vec![ParagraphRun { len: text.len(), style: para }],
                    text,
                    shape,
                    transform,
                    orientation,
                    antialias: antialias_param(p).unwrap_or_default(),
                    ..Default::default()
                };
                t.sync_summary();
                let name = p.get("name").and_then(Value::as_str).map(str::to_string).unwrap_or_else(|| layer_name(&t.text));
                let id = s.edit("New Type Layer", |doc, active| {
                    refresh(doc, &mut t);
                    let id = doc.insert_new(*active, Layer::new(name, LayerContent::Text(t)));
                    *active = Some(id);
                    Ok(id)
                })?;
                let bounds = s.active().and_then(|d| d.doc.layer(id)).and_then(|l| l.surface()).map(|c| c.content_bounds());
                Ok(crate::inspect::without_nulls(json!({ "layer": id.0, "area": bounds.filter(|r| !r.is_empty()).map(crate::inspect::area) })))
            },
        },
        CommandSpec {
            id: "text.edit",
            label: "Edit Type",
            menu: &[],
            shortcut: None,
            params: r##"{"layer":id?,"text":str? (replace all, styles kept),"replace":{"start":char,"end":char,"text":str}?,"runs":[{"start":char,"end":char,…character keys}]?,"frame":{x,y,width,height}? (to paragraph text),"point":[x,y]? (to point text),"move":[dx,dy]?,"transform":[a,b,c,d,e,f]?,"antialias":"none|sharp|crisp|strong|smooth"?,"name":str?,"kerning":1/1000em|"metrics"|"optical"|"off"? (with "range":[startChar,endChar]?, default all),"kernPair":{"at":caretChar,"by":1/1000em}? (Alt+Left or Alt+Right: the pair before the caret becomes manual, its current kerning + by)}"##,
            enabled: has_doc,
            journal: true,
            run: |s, p| {
                let id = layer_id(s, p)?;
                let name = p.get("name").and_then(Value::as_str).map(str::to_string);
                let new_box = frame_param("text.edit", p)?;
                check_kerning(p).map_err(|m| bad("text.edit", m))?;
                check_size_tracking(p).map_err(|m| bad("text.edit", m))?;
                if let Some(Value::Array(runs)) = p.get("runs") {
                    for (i, r) in runs.iter().enumerate() {
                        check_kerning(r).map_err(|m| bad("text.edit", m))?;
                        // Checked before anything changes, so a bad run leaves the layer untouched.
                        let start = r.get("start").and_then(Value::as_u64).unwrap_or(0);
                        if let Some(end) = r.get("end").and_then(Value::as_u64)
                            && end < start
                        {
                            return Err(bad("text.edit", format!("runs[{i}]: `end` ({end}) is before `start` ({start})")));
                        }
                        check_size_tracking(r).map_err(|m| bad("text.edit", m))?;
                    }
                }
                // Checked before anything changes: a `replace` that is not `{start, end, text}`
                // would otherwise read as "replace everything with nothing".
                if let Some(r) = p.get("replace") {
                    let text = r.get("text").is_some_and(Value::is_string);
                    let index = |k: &str| r.get(k).is_none_or(|v| v.as_u64().is_some());
                    if !r.is_object() || !text || !index("start") || !index("end") {
                        return Err(bad("text.edit", "replace must be {\"start\":char,\"end\":char,\"text\":str}"));
                    }
                }
                let kern_pair = match p.get("kernPair") {
                    None => None,
                    Some(k) => {
                        let at = k.get("at").and_then(Value::as_u64).ok_or_else(|| bad("text.edit", "kernPair.at must be a caret position (character index)"))?;
                        let by = k
                            .get("by")
                            .and_then(Value::as_f64)
                            .filter(|v| v.is_finite() && v.abs() <= KERN_MAX)
                            .ok_or_else(|| bad("text.edit", "kernPair.by must be a number of 1/1000 em"))?;
                        Some((at as usize, by))
                    }
                };
                let label = if kern_pair.is_some() { "Kerning" } else { "Edit Type" };
                with_text_layer(s, p, label, |t, doc, rename| {
                    if let Some((at, by)) = kern_pair {
                        // Alt+←/→: the pair before the caret becomes manually kerned,
                        // starting from what it shows now (its metrics/optical or manual value).
                        let n = t.text.chars().count();
                        if at == 0 || at >= n {
                            return Err(bad("text.edit", "kernPair needs a caret between two characters"));
                        }
                        let a = byte_at(&t.text, at - 1);
                        let b = byte_at(&t.text, at);
                        let now = {
                            let mut eng = kition_photo_text::shared().lock().unwrap_or_else(|e| e.into_inner());
                            eng.pair_kerning(t, doc.resolution_dpi, a)
                        }
                        .ok_or_else(|| bad("text.edit", "no kerning pair at the caret (line break or line end)"))?;
                        let value = (f64::from(now.round()) + by).clamp(KERN_MIN, KERN_MAX) as f32;
                        style_range(t, a, b, &|st| {
                            st.kerning = Kerning::Off;
                            st.kern = value;
                        });
                    }
                    if p.get("kerning").is_some() {
                        let (a, b) = range_param(&t.text, p);
                        style_range(t, a, b, &|st| {
                            apply_char_props(st, &json!({ "kerning": p.get("kerning") }));
                        });
                    }
                    if let Some(v) = p.get("text").and_then(Value::as_str) {
                        let n = t.text.len();
                        replace_text(t, 0, n, v);
                    }
                    if let Some(r) = p.get("replace") {
                        let a = byte_at(&t.text, r.get("start").and_then(Value::as_u64).unwrap_or(0) as usize);
                        let b = byte_at(&t.text, r.get("end").and_then(Value::as_u64).map_or(usize::MAX, |x| x as usize));
                        let new = r.get("text").and_then(Value::as_str).unwrap_or("");
                        replace_text(t, a, b.max(a), new);
                    }
                    if let Some(Value::Array(runs)) = p.get("runs") {
                        for r in runs {
                            let a = byte_at(&t.text, r.get("start").and_then(Value::as_u64).unwrap_or(0) as usize);
                            let b = byte_at(&t.text, r.get("end").and_then(Value::as_u64).map_or(usize::MAX, |x| x as usize));
                            style_range(t, a, b, &|st| {
                                apply_char_props(st, r);
                            });
                        }
                    }
                    let lin = t.transform.m;
                    if let Some([x, y, w, h]) = new_box {
                        t.shape = TextShape::Box { x: 0.0, y: 0.0, width: w.max(1.0) as f32, height: h.max(1.0) as f32 };
                        t.transform = Affine { m: [lin[0], lin[1], lin[2], lin[3], x, y] };
                    }
                    if let Some(pt) = p.get("point").and_then(Value::as_array).filter(|b| b.len() == 2) {
                        t.shape = TextShape::Point;
                        t.transform = Affine { m: [lin[0], lin[1], lin[2], lin[3], pt[0].as_f64().unwrap_or(0.0), pt[1].as_f64().unwrap_or(0.0)] };
                    }
                    if let Some(d) = p.get("move").and_then(Value::as_array).filter(|b| b.len() == 2) {
                        t.transform.m[4] += d[0].as_f64().unwrap_or(0.0);
                        t.transform.m[5] += d[1].as_f64().unwrap_or(0.0);
                    }
                    if let Some(m) = p.get("transform").and_then(Value::as_array).filter(|b| b.len() == 6) {
                        for (i, v) in m.iter().enumerate() {
                            t.transform.m[i] = v.as_f64().unwrap_or(t.transform.m[i]);
                        }
                    }
                    if let Some(a) = antialias_param(p) {
                        t.antialias = a;
                    }
                    // The rename lands in the same undo step as the edit.
                    *rename = name.clone();
                    Ok(())
                })?;
                info(s, &json!({ "layer": id.0 }))
            },
        },
        CommandSpec {
            id: "text.setStyle",
            label: "Set Type Style",
            menu: &[],
            shortcut: None,
            params: Box::leak(
                format!(r##"{{"layer":id?,"range":[startChar,endChar]? (default all), {CHAR_PARAMS},"align":"left|center|right|justify","alignLast":"left|center|right|justify" (a justified paragraph's last line),"firstLineIndent":pt,"startIndent":pt,"endIndent":pt,"spaceBefore":pt,"spaceAfter":pt,"autoLeading":ratio (of the type size, 1.2 = 120%),"direction":"auto|ltr|rtl","hyphenate":bool}}"##)
                    .into_boxed_str(),
            ),
            enabled: has_doc,
            journal: true,
            run: |s, p| {
                let id = layer_id(s, p)?;
                check_kerning(p).map_err(|m| bad("text.setStyle", m))?;
                check_size_tracking(p).map_err(|m| bad("text.setStyle", m))?;
                with_text_layer(s, p, "Set Type Style", |t, _, _| {
                    let (a, b) = range_param(&t.text, p);
                    let mut probe = CharStyle::default();
                    if apply_char_props(&mut probe, p) {
                        style_range(t, a, b, &|st| {
                            apply_char_props(st, p);
                        });
                    }
                    let mut pprobe = ParagraphStyle::default();
                    if apply_para_props(&mut pprobe, p) {
                        style_paragraphs(t, a, b, &|st| {
                            apply_para_props(st, p);
                        });
                    }
                    Ok(())
                })?;
                info(s, &json!({ "layer": id.0 }))
            },
        },
        CommandSpec {
            id: "text.rasterize",
            label: "Rasterize Type",
            menu: &["Layer", "Rasterize"],
            shortcut: None,
            params: r##"{"layer":id?}"##,
            enabled: has_doc,
            journal: true,
            run: |s, p| {
                let id = layer_id(s, p)?;
                s.edit("Rasterize Type", |doc, _| {
                    let snapshot = doc.clone();
                    let l = doc.layer_mut(id).ok_or(EngineError::NoLayer(id))?;
                    let LayerContent::Text(t) = &mut l.content else {
                        return Err(EngineError::Other(format!("layer {} is not a type layer", id.0)));
                    };
                    if t.cache.is_none() {
                        refresh(&snapshot, t);
                    }
                    let surface = t.cache.take().unwrap_or_else(|| kition_photo_raster::Surface::new(snapshot.pixel_format()));
                    let surface = if surface.format() == snapshot.pixel_format() { surface } else { surface.convert(snapshot.pixel_format()) };
                    l.content = LayerContent::Raster(surface);
                    l.psd_blocks.retain(|(k, _)| k != b"TySh");
                    Ok(())
                })?;
                Ok(json!({ "layer": id.0 }))
            },
        },
        CommandSpec {
            id: "text.info",
            label: "Type Layer Info",
            menu: &[],
            shortcut: None,
            params: r##"{"layer":id?} → text, runs/paragraphs (char offsets + styles), shape, transform, frame? {x, y, width, height} (paragraph text, as text.edit takes it), laid-out lines (text space px), area {x, y, width, height} in document pixels"##,
            enabled: has_doc,
            journal: false,
            run: |s, p| info(s, p),
        },
        CommandSpec {
            id: "text.fonts",
            label: "List Fonts",
            menu: &[],
            shortcut: None,
            params: r##"{"fontFamily":str? (faces of one family)} → {families} | {faces:[{fontFamily,fontStyle,postscriptName?,weight,italic,axes}]}"##,
            enabled: |_| Ok(()),
            journal: false,
            run: |_, p| {
                let mut eng = kition_photo_text::shared().lock().unwrap_or_else(|e| e.into_inner());
                match p.get("fontFamily").and_then(Value::as_str) {
                    Some(f) => {
                        let faces: Vec<Value> = eng
                            .fonts
                            .faces(f)
                            .into_iter()
                            .map(|x| {
                                let mut face = json!({ "fontFamily": x.family, "fontStyle": x.style, "weight": x.weight, "italic": x.italic, "axes": x.axes });
                                // A face without a PostScript name leaves the member out.
                                if let Some(name) = &x.postscript_name {
                                    face["postscriptName"] = json!(name);
                                }
                                face
                            })
                            .collect();
                        Ok(json!({ "faces": faces }))
                    }
                    None => Ok(json!({ "families": eng.fonts.families() })),
                }
            },
        },
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn session() -> Session {
        let mut s = Session::new();
        s.execute("file.new", json!({"width": 200, "height": 100, "background": "transparent"})).unwrap();
        s
    }

    fn text_layer(s: &Session, id: u64) -> TextLayer {
        match &s.active().unwrap().doc.layer(LayerId(id)).unwrap().content {
            LayerContent::Text(t) => t.clone(),
            other => panic!("{}", other.kind_name()),
        }
    }

    #[test]
    fn named_face_metadata_replaces_old_postscript_identity() {
        let mut style = CharStyle { font_family: "Inter".into(), postscript_name: Some("Inter-Regular".into()), ..Default::default() };
        apply_char_props(&mut style, &json!({"fontStyle": "SemiBold"}));
        assert_eq!(style.weight, 600);
        assert_eq!(style.postscript_name.as_deref(), Some("Inter-SemiBold"));
        apply_char_props(&mut style, &json!({"weight": 400}));
        assert!(style.postscript_name.is_none());
        assert!(style.font_style.is_empty());
        apply_char_props(&mut style, &json!({"fontStyle": "unknown-style"}));
        assert!(style.postscript_name.is_none());
        apply_char_props(&mut style, &json!({"fontStyle": "Regular", "postscriptName": "ExplicitFace"}));
        assert_eq!(style.postscript_name.as_deref(), Some("ExplicitFace"));
    }

    #[test]
    fn absurd_type_size_and_tracking_are_rejected_as_bad_params() {
        let mut s = session();
        assert!(matches!(
            s.execute("text.add", json!({"text": "abc", "fontSize": 1e30})),
            Err(EngineError::BadParams { cmd, .. }) if cmd == "text.add"
        ));

        let id = s.execute("text.add", json!({"text": "abc", "fontSize": 12})).unwrap()["layer"].as_u64().unwrap();
        let before = text_layer(&s, id);
        for params in [json!({"layer": id, "tracking": 1e30}), json!({"layer": id, "runs": [{"start": 0, "end": 3, "tracking": 1e30}]})] {
            assert!(matches!(
                s.execute("text.edit", params),
                Err(EngineError::BadParams { cmd, .. }) if cmd == "text.edit"
            ));
            assert_eq!(text_layer(&s, id).runs, before.runs);
        }
        assert!(matches!(
            s.execute("text.setStyle", json!({"layer": id, "tracking": 1e30})),
            Err(EngineError::BadParams { cmd, .. }) if cmd == "text.setStyle"
        ));
        assert_eq!(text_layer(&s, id).runs, before.runs);
    }

    /// A font that arrives after the layer was drawn (served fonts on the web) re-renders it with
    /// no history step, and a clean document stays clean.
    #[test]
    fn refreshing_type_layers_takes_no_history_step() {
        let mut s = session();
        let id = LayerId(s.execute("text.add", json!({"text": "Hello", "fontSize": 24})).unwrap()["layer"].as_u64().unwrap());
        let doc_id = s.active().unwrap().doc.id;
        // Stale pixels, and a document saved in this state.
        {
            let st = s.active_mut().unwrap();
            let Some(Layer { content: LayerContent::Text(t), .. }) = Arc::make_mut(&mut st.doc).layer_mut(id) else { panic!("not a type layer") };
            t.cache = None;
            st.saved_revision = st.revision;
        }
        let rev = s.active().unwrap().revision;
        let unknown = [(doc_id, LayerId(9999)), (kition_photo_doc::DocId(u64::MAX), id)];
        assert!(s.refresh_type_layers(&[&[(doc_id, id)][..], &unknown].concat()).is_empty());
        assert!(text_layer(&s, id.0).cache.is_some());
        let st = s.active().unwrap();
        assert!(st.revision > rev);
        assert_eq!(st.saved_revision, st.revision, "still clean");
        // The only history step is still the creation.
        assert!(s.undo());
        assert!(s.active().unwrap().doc.layer(id).is_none());
    }

    #[test]
    fn create_renders_and_is_undoable() {
        let mut s = session();
        let r = s.execute("text.add", json!({"x": 10, "y": 50, "text": "Hello", "fontSize": 24, "color": {"rgb": "#ff0000"}})).unwrap();
        let id = r["layer"].as_u64().unwrap();
        let b = &r["area"];
        assert!(b["x"].as_i64().unwrap() >= 9 && b["height"].as_i64().unwrap() <= 56, "{b:?}");
        let t = text_layer(&s, id);
        assert_eq!(t.text, "Hello");
        assert_eq!(t.runs[0].style.font_size, 24.0);
        assert!(t.cache.is_some() && t.psd_raw.is_some());
        let l = s.active().unwrap().doc.layer(LayerId(id)).unwrap();
        assert_eq!(l.name, "Hello");
        // Red pixels exist.
        let c = t.cache.as_ref().unwrap();
        let r = c.content_bounds();
        assert!(c.read_region(r).as_chunks::<4>().0.iter().any(|p| p[3] > 0.9 && p[0] > 0.9 && p[1] < 0.1));
        // The TySh we generated parses back to the same model.
        let back = kition_photo_text::psd::text_layer_from_tysh(t.psd_raw.as_ref().unwrap(), 72.0).unwrap();
        assert_eq!(back.text, "Hello");
        let strip = |mut r: Vec<TextRun>| {
            for x in &mut r {
                x.style.postscript_name = None;
            }
            r
        };
        assert_eq!(strip(back.char_runs()), strip(t.char_runs()));
        assert_eq!(back.char_runs()[0].style.postscript_name.as_deref(), Some("Inter-Regular"));
        assert!(s.undo());
        assert!(s.active().unwrap().doc.layer(LayerId(id)).is_none());
    }

    fn layer_name_of(s: &Session, id: u64) -> String {
        s.active().unwrap().doc.layer(LayerId(id)).unwrap().name.clone()
    }

    #[test]
    fn auto_name_follows_the_text() {
        // The Type tool's flow: a placeholder, selected, then replaced by typing.
        let mut s = session();
        let id = s.execute("text.add", json!({"x": 0, "y": 40, "text": "Lorem Ipsum", "coalesce": "k"})).unwrap()["layer"].as_u64().unwrap();
        assert_eq!(layer_name_of(&s, id), "Lorem Ipsum");
        s.execute("text.edit", json!({"layer": id, "replace": {"start": 0, "end": 11, "text": "H"}, "coalesce": "k"})).unwrap();
        s.execute("text.edit", json!({"layer": id, "replace": {"start": 1, "end": 1, "text": "eading\nsecond line"}, "coalesce": "k"})).unwrap();
        assert_eq!(layer_name_of(&s, id), "Heading");
        // Emptied, the name is the default one and keeps following.
        s.execute("text.edit", json!({"layer": id, "text": ""})).unwrap();
        assert_eq!(layer_name_of(&s, id), "Type Layer");
        s.execute("text.edit", json!({"layer": id, "text": "Title"})).unwrap();
        assert_eq!(layer_name_of(&s, id), "Title");
        assert!(s.undo());
        assert_eq!(layer_name_of(&s, id), "Type Layer");
    }

    #[test]
    fn auto_name_skips_leading_blank_lines() {
        let mut s = session();
        let id = s.execute("text.add", json!({"x": 0, "y": 40, "text": "\n  \nHello\nworld"})).unwrap()["layer"].as_u64().unwrap();
        assert_eq!(layer_name_of(&s, id), "Hello");
        s.execute("text.edit", json!({"layer": id, "replace": {"start": 0, "end": 0, "text": "\n"}})).unwrap();
        s.execute("text.edit", json!({"layer": id, "text": "\n\nGoodbye"})).unwrap();
        assert_eq!(layer_name_of(&s, id), "Goodbye");
    }

    #[test]
    fn custom_name_survives_text_edits() {
        let mut s = session();
        let id = s.execute("text.add", json!({"x": 0, "y": 40, "text": "Hello", "name": "Logo"})).unwrap()["layer"].as_u64().unwrap();
        s.execute("text.edit", json!({"layer": id, "text": "Goodbye"})).unwrap();
        assert_eq!(layer_name_of(&s, id), "Logo");
        // Renamed after creation: kept too.
        let id = s.execute("text.add", json!({"x": 0, "y": 80, "text": "Hello"})).unwrap()["layer"].as_u64().unwrap();
        s.execute("layer.renameLayer", json!({"layer": id, "name": "Caption"})).unwrap();
        s.execute("text.edit", json!({"layer": id, "text": "Goodbye"})).unwrap();
        assert_eq!(layer_name_of(&s, id), "Caption");
        // A name given with the edit wins over the text.
        s.execute("text.edit", json!({"layer": id, "text": "Again", "name": "Footer"})).unwrap();
        assert_eq!(layer_name_of(&s, id), "Footer");
    }

    #[test]
    fn edit_with_name_is_one_undo_step_for_text_name_and_bounds() {
        let mut s = session();
        let id = s.execute("text.add", json!({"x": 10, "y": 50, "text": "Before", "fontSize": 20, "name": "Original"})).unwrap()["layer"]
            .as_u64()
            .unwrap();
        let layer = s.active().unwrap().doc.layer(LayerId(id)).unwrap();
        let before_bounds = text_layer(&s, id).cache.unwrap().content_bounds();
        assert_eq!(layer.name, "Original");
        let steps = s.active().unwrap().history.entries().len();

        s.execute("text.edit", json!({"layer": id, "text": "A much longer edited title that wraps", "frame": {"x": 10, "y": 10, "width": 50, "height": 60}, "name": "Renamed"}))
            .unwrap();

        let edited = s.active().unwrap().doc.layer(LayerId(id)).unwrap();
        let edited_bounds = text_layer(&s, id).cache.unwrap().content_bounds();
        assert_eq!(edited.name, "Renamed");
        assert_eq!(text_layer(&s, id).text, "A much longer edited title that wraps");
        assert_ne!(edited_bounds, before_bounds);
        assert_eq!(s.active().unwrap().history.entries().len(), steps + 1);

        assert!(s.undo());
        let restored = s.active().unwrap().doc.layer(LayerId(id)).unwrap();
        assert_eq!(restored.name, "Original");
        assert_eq!(text_layer(&s, id).text, "Before");
        assert_eq!(text_layer(&s, id).cache.unwrap().content_bounds(), before_bounds);
    }

    #[test]
    fn edit_replace_keeps_styles() {
        let mut s = session();
        let id = s.execute("text.add", json!({"x": 0, "y": 40, "text": "Hello world"})).unwrap()["layer"].as_u64().unwrap();
        s.execute("text.setStyle", json!({"layer": id, "range": [6, 11], "fauxBold": true, "color": {"rgbFloat": [0, 0, 1]}})).unwrap();
        let t = text_layer(&s, id);
        assert_eq!(t.runs.len(), 2);
        assert_eq!(t.runs[0].len, 6);
        assert!(t.runs[1].style.faux_bold);
        // Insert inside the bold word: inherits bold.
        s.execute("text.edit", json!({"layer": id, "replace": {"start": 8, "end": 8, "text": "XX"}})).unwrap();
        let t = text_layer(&s, id);
        assert_eq!(t.text, "Hello woXXrld");
        assert_eq!(t.runs[1].len, 7);
        // Delete across the style boundary.
        s.execute("text.edit", json!({"layer": id, "replace": {"start": 3, "end": 8, "text": ""}})).unwrap();
        let t = text_layer(&s, id);
        assert_eq!(t.text, "HelXXrld");
        assert_eq!(t.runs.iter().map(|r| r.len).collect::<Vec<_>>(), vec![3, 5]);
        // Whole-text replace with a multi-byte string.
        let info = s.execute("text.edit", json!({"layer": id, "text": "Größe ✓\nzwei"})).unwrap();
        assert_eq!(info["lines"].as_array().unwrap().len(), 2);
        let t = text_layer(&s, id);
        assert_eq!(t.runs.iter().map(|r| r.len).sum::<usize>(), t.text.len());
    }

    #[test]
    fn set_style_paragraph_and_box() {
        let mut s = session();
        let id = s
            .execute(
                "text.add",
                json!({"frame": {"x": 10, "y": 10, "width": 80, "height": 80}, "text": "one two three four five six seven", "fontSize": 12}),
            )
            .unwrap()["layer"]
            .as_u64()
            .unwrap();
        let info = s.execute("text.setStyle", json!({"layer": id, "align": "center", "leading": 20})).unwrap();
        let lines = info["lines"].as_array().unwrap();
        assert!(lines.len() >= 3);
        let b0 = lines[0]["baseline"].as_f64().unwrap();
        let b1 = lines[1]["baseline"].as_f64().unwrap();
        assert!((b1 - b0 - 20.0).abs() < 1e-3, "explicit leading {b0} {b1}");
        assert_eq!(info["paragraphs"][0]["style"]["align"], "center");
        let t = text_layer(&s, id);
        assert!(matches!(t.shape, TextShape::Box { width, .. } if width == 80.0));
        // Pixels stay inside the box horizontally.
        let r = t.cache.as_ref().unwrap().content_bounds();
        assert!(r.x0 >= 9 && r.x1 <= 91, "{r:?}");
        // Convert to point text and move.
        s.execute("text.edit", json!({"layer": id, "point": [5, 30]})).unwrap();
        s.execute("text.edit", json!({"layer": id, "move": [10, 0]})).unwrap();
        let t = text_layer(&s, id);
        assert_eq!(t.shape, TextShape::Point);
        assert_eq!(t.transform.m[4], 15.0);
    }

    #[test]
    fn rasterize_and_fonts() {
        let mut s = session();
        let id = s.execute("text.add", json!({"x": 5, "y": 30, "text": "Raster"})).unwrap()["layer"].as_u64().unwrap();
        s.execute("text.rasterize", json!({"layer": id})).unwrap();
        let l = s.active().unwrap().doc.layer(LayerId(id)).unwrap();
        assert!(matches!(l.content, LayerContent::Raster(_)));
        assert!(l.surface().unwrap().content_bounds().width() > 10);
        assert!(s.execute("text.edit", json!({"layer": id, "text": "x"})).is_err());
        let fonts = s.execute("text.fonts", json!({})).unwrap();
        assert!(fonts["families"].as_array().unwrap().iter().any(|f| f == "Inter"));
        let faces = s.execute("text.fonts", json!({"fontFamily": "Inter"})).unwrap();
        assert!(!faces["faces"].as_array().unwrap().is_empty());
    }

    /// A type edit damages only the layer's old and new pixels (the canvas recomposites
    /// that, not the document), and a drag's coalesced steps are one history step.
    #[test]
    fn type_edits_damage_only_the_layer_and_coalesce() {
        let mut s = Session::new();
        s.execute("file.new", json!({"width": 3000, "height": 2000})).unwrap();
        let id = s.execute("text.add", json!({"x": 100, "y": 100, "text": "Hi", "fontSize": 20})).unwrap()["layer"].as_u64().unwrap();
        let steps = s.active().unwrap().history.entries().len();
        for k in 0..5 {
            s.execute("text.setStyle", json!({"layer": id, "fontSize": 30 + k * 10, "coalesce": "drag"})).unwrap();
            let d = s.active().unwrap().last_damage.expect("damage rect");
            let r = text_layer(&s, id).cache.unwrap().content_bounds();
            assert!(d.intersect(&r) == r && d.width() <= 512 && d.height() <= 512, "{d:?} {r:?}");
        }
        assert_eq!(s.active().unwrap().history.entries().len(), steps + 1);
        assert!(s.undo());
        assert_eq!(text_layer(&s, id).runs[0].style.font_size, 20.0);
    }

    #[test]
    fn edit_rejects_a_reversed_runs_range() {
        let mut s = session();
        let id = s.execute("text.add", json!({"x": 0, "y": 40, "text": "Hello world", "fontSize": 20})).unwrap()["layer"].as_u64().unwrap();
        let before = text_layer(&s, id).char_runs();
        let steps = s.active().unwrap().history.entries().len();
        for runs in [
            json!([{"start": 5, "end": 2, "fauxBold": true}]),
            json!([{"start": 0, "end": 3, "fauxBold": true}, {"start": 8, "end": 7}]),
            json!([{"end": 0, "start": 1}]),
        ] {
            let e = s.execute("text.edit", json!({"layer": id, "runs": runs})).unwrap_err();
            assert!(matches!(e, EngineError::BadParams { .. }) && e.to_string().contains("is before `start`"), "{e}");
        }
        // Nothing changed and nothing was recorded, not even the valid run before the bad one.
        assert_eq!(text_layer(&s, id).char_runs(), before);
        assert_eq!(s.active().unwrap().history.entries().len(), steps);
        // The same range the right way round still styles it.
        s.execute("text.edit", json!({"layer": id, "runs": [{"start": 2, "end": 5, "fauxBold": true}]})).unwrap();
        let runs = text_layer(&s, id).char_runs();
        assert_eq!(runs.iter().map(|r| (r.len, r.style.faux_bold)).collect::<Vec<_>>(), [(2, false), (3, true), (6, false)]);
    }

    #[test]
    fn style_range_reversed_is_a_no_op() {
        let mut t = TextLayer::default();
        replace_text(&mut t, 0, 0, "Hello world");
        let before = t.char_runs();
        style_range(&mut t, 5, 2, &|s| s.font_size = 40.0);
        assert_eq!(t.char_runs(), before);
        assert_eq!(t.runs.iter().map(|r| r.len).sum::<usize>(), t.text.len());
    }

    #[test]
    fn style_range_on_empty_text() {
        let mut t = TextLayer::default();
        style_range(&mut t, 0, 0, &|s| s.font_size = 40.0);
        assert_eq!(t.runs[0].style.font_size, 40.0);
        replace_text(&mut t, 0, 0, "abc");
        assert_eq!(t.runs.len(), 1);
        assert_eq!(t.runs[0].len, 3);
        assert_eq!(t.runs[0].style.font_size, 40.0);
    }

    fn kerning_of(s: &Session, id: u64) -> Vec<(Kerning, f32)> {
        let t = text_layer(s, id);
        let mut out = Vec::new();
        let mut at = 0;
        for r in t.char_runs() {
            out.extend(std::iter::repeat_n((r.style.kerning, r.style.kern), t.text[at..at + r.len].chars().count()));
            at += r.len;
        }
        out
    }

    /// `text.edit {"kerning"}` over a range takes a number (manual, 1/1000 em) or a mode.
    #[test]
    fn edit_sets_kerning_over_a_range() {
        let mut s = session();
        let id = s.execute("text.add", json!({"x": 5, "y": 50, "text": "AVAT", "fontSize": 30})).unwrap()["layer"].as_u64().unwrap();
        s.execute("text.edit", json!({"layer": id, "range": [0, 1], "kerning": 100})).unwrap();
        s.execute("text.edit", json!({"layer": id, "range": [2, 4], "kerning": "optical"})).unwrap();
        assert_eq!(kerning_of(&s, id), vec![(Kerning::Off, 100.0), (Kerning::Metrics, 0.0), (Kerning::Optical, 0.0), (Kerning::Optical, 0.0)]);
        s.execute("text.edit", json!({"layer": id, "kerning": "metrics"})).unwrap();
        assert!(kerning_of(&s, id).iter().all(|k| *k == (Kerning::Metrics, 0.0)));
        // Runs and setStyle take the same values; text.info reports them.
        s.execute("text.edit", json!({"layer": id, "runs": [{"start": 1, "end": 2, "kerning": -50}]})).unwrap();
        s.execute("text.setStyle", json!({"layer": id, "range": [3, 4], "kerning": "off"})).unwrap();
        assert_eq!(kerning_of(&s, id)[1], (Kerning::Off, -50.0));
        assert_eq!(kerning_of(&s, id)[3], (Kerning::Off, 0.0));
        let info = s.execute("text.info", json!({"layer": id})).unwrap();
        assert_eq!(info["runs"][1]["style"]["manualKerning"], json!(-50.0));
    }

    /// Bad kerning params are errors, never panics, and leave the layer alone.
    #[test]
    fn kerning_params_fail_gracefully() {
        let mut s = session();
        let id = s.execute("text.add", json!({"x": 5, "y": 50, "text": "AV\nT", "fontSize": 30})).unwrap()["layer"].as_u64().unwrap();
        let before = text_layer(&s, id);
        for p in [
            json!({"kerning": "tight"}),
            json!({"kerning": 1e9}),
            json!({"kerning": -5000}),
            json!({"kerning": true}),
            json!({"kerning": [1]}),
            json!({"runs": [{"start": 0, "end": 1, "kerning": "x"}]}),
            json!({"kernPair": 3}),
            json!({"kernPair": {"by": 20}}),
            json!({"kernPair": {"at": 1}}),
            json!({"kernPair": {"at": 1, "by": "20"}}),
            json!({"kernPair": {"at": 1, "by": 1e12}}),
            json!({"kernPair": {"at": 0, "by": 20}}),
            json!({"kernPair": {"at": 4, "by": 20}}),
            json!({"kernPair": {"at": 99, "by": 20}}),
            json!({"kernPair": {"at": 2, "by": 20}}),
            json!({"kernPair": {"at": 3, "by": 20}}),
            json!({"kernPair": {"at": -1, "by": 20}}),
        ] {
            let mut p = p;
            p["layer"] = json!(id);
            assert!(s.execute("text.edit", p.clone()).is_err(), "{p}");
        }
        assert!(s.execute("text.setStyle", json!({"layer": id, "kerning": "tight"})).is_err());
        assert_eq!(text_layer(&s, id).runs, before.runs);
        // text.add rejects the same values and creates no layer.
        let layers = s.active().unwrap().doc.layer_count();
        for k in [json!("tight"), json!(1e9), json!(-5000), json!(true), json!([1])] {
            let p = json!({"x": 0, "y": 10, "text": "AV", "kerning": k});
            assert!(s.execute("text.add", p.clone()).is_err(), "{p}");
        }
        assert_eq!(s.active().unwrap().doc.layer_count(), layers);
        let id = s.execute("text.add", json!({"x": 0, "y": 10, "text": "AV", "kerning": "optical"})).unwrap()["layer"].as_u64().unwrap();
        assert!(kerning_of(&s, id).iter().all(|k| *k == (Kerning::Optical, 0.0)));
        let id = s.execute("text.add", json!({"x": 0, "y": 10, "text": "AV", "kerning": -50})).unwrap()["layer"].as_u64().unwrap();
        assert!(kerning_of(&s, id).iter().all(|k| *k == (Kerning::Off, -50.0)));
    }

    /// Cost of one Alt+←/→ press (`kernPair`: two measuring layouts + the edit's re-render) on
    /// a headline and on a 2000-character paragraph. Release timings for the dev log:
    /// `cargo test --release -p kition-photo-engine kern_pair_cost -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn kern_pair_cost() {
        let para = "The quick brown fox jumps over the lazy dog. ".repeat(45);
        for (name, text, size, bx, kerning) in [
            ("headline", "AVATAR Wave", 72, false, "metrics"),
            ("paragraph", para.as_str(), 12, true, "metrics"),
            ("optical paragraph", para.as_str(), 12, true, "optical"),
        ] {
            let mut s = Session::new();
            s.execute("file.new", json!({"width": 2000, "height": 1500})).unwrap();
            let mut p = json!({"x": 20, "y": 100, "text": text, "fontSize": size, "fontFamily": "Inter", "kerning": kerning});
            if bx {
                p["frame"] = json!({"x": 20, "y": 20, "width": 900, "height": 1400});
            }
            let id = s.execute("text.add", p).unwrap()["layer"].as_u64().unwrap();
            let n = 20;
            let t0 = std::time::Instant::now();
            for i in 0..n {
                s.execute("text.edit", json!({"layer": id, "kernPair": {"at": 1 + i % 3, "by": 20}})).unwrap();
            }
            let per = t0.elapsed().as_secs_f64() * 1000.0 / f64::from(n);
            let t1 = std::time::Instant::now();
            for i in 0..n {
                s.execute("text.setStyle", json!({"layer": id, "range": [1 + i % 3, 2 + i % 3], "tracking": i})).unwrap();
            }
            let base = t1.elapsed().as_secs_f64() * 1000.0 / f64::from(n);
            eprintln!("{name} ({} chars): kernPair {per:.2} ms/press; a plain style edit {base:.2} ms", text.chars().count());
        }
    }

    /// Alt+←/→: the pair before the caret becomes manual, starting from the kerning
    /// it shows (the font's pair kerning for "AV"), ±20 per press, one history step each.
    #[test]
    fn kern_pair_steps_from_the_shown_kerning() {
        let mut s = session();
        let id =
            s.execute("text.add", json!({"x": 5, "y": 50, "text": "AVA", "fontSize": 40, "fontFamily": "Inter"})).unwrap()["layer"].as_u64().unwrap();
        let metric = {
            let t = text_layer(&s, id);
            kition_photo_text::shared().lock().unwrap().pair_kerning(&t, 72.0, 0).unwrap()
        };
        assert!(metric < -10.0, "Inter kerns AV: {metric}");
        let steps = s.active().unwrap().history.entries().len();
        s.execute("text.edit", json!({"layer": id, "kernPair": {"at": 1, "by": 20}})).unwrap();
        let k0 = kerning_of(&s, id)[0];
        assert_eq!(k0, (Kerning::Off, metric.round() + 20.0));
        s.execute("text.edit", json!({"layer": id, "kernPair": {"at": 1, "by": 100}})).unwrap();
        assert_eq!(kerning_of(&s, id)[0].1, metric.round() + 120.0);
        s.execute("text.edit", json!({"layer": id, "kernPair": {"at": 1, "by": -20}})).unwrap();
        assert_eq!(kerning_of(&s, id)[0].1, metric.round() + 100.0);
        // Other characters are untouched; each press is its own undoable step.
        assert_eq!(&kerning_of(&s, id)[1..], &[(Kerning::Metrics, 0.0), (Kerning::Metrics, 0.0)]);
        assert_eq!(s.active().unwrap().history.entries().len(), steps + 3);
        assert!(s.undo());
        assert_eq!(kerning_of(&s, id)[0].1, metric.round() + 120.0);
        assert!(s.undo() && s.undo());
        assert_eq!(kerning_of(&s, id)[0], (Kerning::Metrics, 0.0));
    }
    #[test]
    fn create_vertical_type_is_atomic_and_invalid_orientation_is_rejected() {
        for boxed in [false, true] {
            let mut s = session();
            let before = s.active().unwrap().history.entries().len();
            for orientation in [json!("diagonal"), json!(null), json!(true)] {
                assert!(s.execute("text.add", json!({"text": "test", "orientation": orientation})).is_err());
                assert_eq!(s.active().unwrap().history.entries().len(), before);
            }
            let mut p = json!({"text": "test", "orientation": "vertical", "x": 20, "y": 20});
            if boxed {
                p["frame"] = json!({"x": 20, "y": 20, "width": 80, "height": 60});
            }
            let id = s.execute("text.add", p).unwrap()["layer"].as_u64().unwrap();
            let t = text_layer(&s, id);
            assert_eq!(t.orientation, Orientation::Vertical);
            assert_eq!(matches!(t.shape, TextShape::Box { .. }), boxed);
            s.execute("edit.undo", json!({})).unwrap();
            assert!(s.active().unwrap().doc.layer(LayerId(id)).is_none());
        }
    }
}
