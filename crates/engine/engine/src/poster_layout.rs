//! Editable poster typography. The tagged group owns one type layer per role. Copy lives in
//! the type layers themselves, so a later component edit also picks up ordinary text edits.
use std::sync::Arc;

use kition_photo_doc::{Document, Layer, LayerContent, TextLayer};
use kition_photo_geom::Rect;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::{EngineError, Result, Session, poster_frame::Frame};

mod palette;
mod typography;

#[cfg(test)]
mod tests;

#[derive(Debug, Default, Copy, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Style {
    #[default]
    Cinematic,
    Editorial,
    Minimal,
}

#[derive(Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
enum Position {
    #[default]
    Auto,
    TopRight,
}

#[derive(Serialize, Deserialize)]
struct Settings {
    style: Style,
    emphasis: f32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    layout: Option<String>,
    #[serde(default, rename = "minTitlePt", skip_serializing_if = "Option::is_none")]
    min_title_pt: Option<f32>,
    #[serde(default)]
    position: Position,
}

impl Default for Settings {
    fn default() -> Self {
        Self { style: Style::Cinematic, emphasis: 1.0, layout: None, min_title_pt: None, position: Position::Auto }
    }
}

fn bad(message: &str) -> EngineError {
    EngineError::BadParams { cmd: "text.posterLayout".into(), msg: message.into() }
}

fn block<'a>(layer: &'a Layer, key: &[u8; 4]) -> Option<&'a [u8]> {
    // Layer-info blocks from PSD may include one zero pad byte in their stored length.
    let data = layer.psd_blocks.iter().find(|(k, _)| k == key)?.1.as_slice();
    Some(data.strip_suffix(&[0]).unwrap_or(data))
}

pub(crate) fn is_poster(layer: &Layer) -> bool {
    layer.is_group() && block(layer, b"kPst").is_some()
}

pub(crate) fn minimum_title_pt(group: &Layer) -> Option<f32> {
    serde_json::from_slice::<Settings>(block(group, b"kPst")?).ok()?.min_title_pt.filter(|pt| pt.is_finite() && *pt > 0.0)
}

pub(crate) fn role(layer: &Layer) -> Option<&str> {
    std::str::from_utf8(block(layer, b"kRol")?).ok()
}

pub(crate) fn safe_area(doc: &Document) -> Rect {
    let margin = ((doc.size.width.min(doc.size.height) as f32 * 0.06).ceil() as i32).max(1);
    doc.bounds().inflate(-margin)
}

fn settings(group: Option<&Layer>, params: &Value) -> Result<(Settings, f32)> {
    let mut settings: Settings = match group.and_then(|g| block(g, b"kPst")) {
        Some(data) => serde_json::from_slice(data).map_err(|_| bad("invalid stored poster settings"))?,
        None => Settings::default(),
    };
    let prior_emphasis = settings.emphasis;
    if let Some(value) = params.get("style") {
        settings.style = serde_json::from_value(value.clone()).map_err(|_| bad("style must be cinematic, editorial or minimal"))?;
    }
    if let Some(value) = params.get("emphasis") {
        settings.emphasis = value.as_f64().filter(|x| (0.75..=1.6).contains(x)).ok_or_else(|| bad("emphasis must be a number in 0.75..=1.6"))? as f32;
    }
    if let Some(value) = params.get("layout") {
        settings.layout = match value.as_str() {
            Some("auto") => None,
            Some(layout @ ("band" | "fullBleed" | "minimal")) => Some(layout.to_owned()),
            _ => return Err(bad("layout must be auto, band, fullBleed or minimal")),
        };
    }
    if let Some(value) = params.get("position") {
        settings.position = serde_json::from_value(value.clone()).map_err(|_| bad("position must be auto or topRight"))?;
        if settings.position == Position::TopRight {
            if matches!(params.get("layout").and_then(Value::as_str), Some("band" | "minimal")) {
                return Err(bad("topRight placement requires the fullBleed layout"));
            }
            settings.layout = Some("fullBleed".into());
        }
    } else if params.get("layout").is_some() && settings.layout.as_deref() != Some("fullBleed") {
        settings.position = Position::Auto;
    }
    Ok((settings, prior_emphasis))
}

#[derive(Clone, Copy)]
struct Role {
    key: &'static str,
    name: &'static str,
}

const ROLES: [Role; 5] = [
    Role { key: "tagline", name: "Tagline" },
    Role { key: "title", name: "Title" },
    Role { key: "subtitle", name: "Subtitle" },
    Role { key: "date", name: "Date" },
    Role { key: "credits", name: "Credits" },
];
/// The family each line of the copy `text.posterLayout` sets in `doc` with `params` is set in where
/// every preferred one can be had, as in a page, which has them as files of the kit's package. A line
/// `params` leaves out is the poster's own.
pub fn families(doc: &Document, params: &Value) -> Vec<&'static str> {
    let copy = copy(doc.layers.iter().rfind(|l| is_poster(l)), params).unwrap_or_default();
    copy.iter().filter_map(|(role, text)| typography::preferred(text, role.key == "title").first().copied()).collect()
}

const SCRIM: Role = Role { key: "scrim", name: "Contrast scrim" };

fn current_text<'a>(group: Option<&'a Layer>, key: &str) -> Option<&'a TextLayer> {
    let child = group?.children()?.iter().find(|l| role(l) == Some(key))?;
    match &child.content {
        LayerContent::Text(t) => Some(t),
        _ => None,
    }
}

pub(crate) fn short_title(text: &str) -> bool {
    if text.chars().any(|c| c.is_alphanumeric() && kition_photo_text::cjk::classify(c).is_some()) {
        text.chars().filter(|c| c.is_alphanumeric()).count() <= 8
    } else {
        text.split_whitespace().count() <= 3
    }
}

fn single_line(text: &str) -> String {
    let mut result = String::new();
    for line in text.lines().map(str::trim).filter(|s| !s.is_empty()) {
        if !result.is_empty()
            && !(result.ends_with(|c| kition_photo_text::cjk::classify(c).is_some())
                && line.starts_with(|c| kition_photo_text::cjk::classify(c).is_some()))
        {
            result.push(' ');
        }
        result.push_str(line);
    }
    result
}

fn copy(group: Option<&Layer>, params: &Value) -> Result<Vec<(Role, String)>> {
    let mut result = Vec::new();
    for r in ROLES {
        let text = match params.get(r.key) {
            Some(v) => v.as_str().ok_or_else(|| bad("poster copy must be a string"))?,
            None => current_text(group, r.key).map(|t| t.text.as_str()).unwrap_or_default(),
        };
        if text.trim().is_empty() {
            if r.key == "title" {
                return Err(bad("provide a non-empty poster title"));
            }
        } else {
            if text.len() > 8192 {
                return Err(bad("poster copy exceeds 8192 bytes in a role"));
            }
            let mut text = text.replace("\r\n", "\n").replace('\r', "\n");
            if text.contains('\n') && (r.key == "subtitle" || (r.key == "title" && short_title(&text))) {
                text = single_line(&text);
            }
            result.push((r, text));
        }
    }
    Ok(result)
}

// Split at each padded subject and discard contained rectangles after every split.
// The space between two separated subjects can hold a full block of editable type.
fn available(field: Rect, subjects: &[Rect], gap: i32) -> Vec<Rect> {
    let mut areas = vec![field];
    for subject in subjects.iter().filter(|r| !r.is_empty()) {
        let obstacle = subject.inflate(gap);
        let mut choices = Vec::new();
        for area in std::mem::take(&mut areas) {
            let cut = area.intersect(&obstacle);
            if cut.is_empty() {
                choices.push(area);
            } else {
                choices.extend([
                    Rect::new(area.x0, area.y0, area.x1, cut.y0),
                    Rect::new(area.x0, cut.y1, area.x1, area.y1),
                    Rect::new(area.x0, area.y0, cut.x0, area.y1),
                    Rect::new(cut.x1, area.y0, area.x1, area.y1),
                ]);
            }
        }
        choices.sort_by_key(|r| std::cmp::Reverse(r.size().area()));
        for choice in choices {
            if !choice.is_empty() && !areas.iter().any(|r: &Rect| r.contains_rect(&choice)) {
                areas.push(choice);
            }
        }
    }
    areas
}

fn upsert(children: &mut Vec<Layer>, r: Role, content: LayerContent) -> &mut Layer {
    if let Some(i) = children.iter().position(|l| role(l) == Some(r.key)) {
        let l = &mut children[i];
        l.content = content;
        l.fill_cache = None;
        // A reopened PSD keeps the stored type descriptor alongside the editable model.
        l.psd_blocks.retain(|(k, _)| k != b"TySh");
        return l;
    }
    let mut l = Layer::new(r.name, content);
    l.psd_blocks.push((*b"kRol", Arc::new(r.key.as_bytes().to_vec())));
    let i = if r.key == SCRIM.key { 0 } else { children.len() };
    children.insert(i, l);
    &mut children[i]
}

struct Poster {
    settings: Settings,
    copy: Vec<(Role, String)>,
}

impl Poster {
    fn read(doc: &Document, p: &Value) -> Result<Self> {
        if !p.is_object() {
            return Err(bad("expected poster layout parameters"));
        }
        let group = doc.layers.iter().rfind(|l| is_poster(l));
        let (mut settings, previous) = settings(group, p)?;
        let copy = copy(group, p)?;
        let same_title = current_text(group, "title").filter(|prior| copy.iter().any(|(role, text)| role.key == "title" && text == &prior.text));
        if same_title.is_none() || settings.emphasis != previous {
            // Leave fit tolerance for tight fields. A 1.25 revision must still grow at least 20%.
            settings.min_title_pt = same_title
                .filter(|_| settings.emphasis > previous)
                .map(|prior| prior.font_size * (1.0 + (0.8 * (settings.emphasis / previous - 1.0)).min(0.2)));
        }
        Ok(Self { settings, copy })
    }

    fn place(&self, doc: &Document, frame: &Frame) -> Result<Vec<typography::Row>> {
        let gap = (doc.size.width.min(doc.size.height) as f32 * 0.04).ceil() as i32;
        let safe = safe_area(doc);
        let field = if self.settings.position == Position::TopRight {
            let canvas = doc.bounds();
            Rect::new((canvas.x1 + 1) / 2, canvas.y0, canvas.x1, canvas.y1 / 2)
        } else {
            frame.free
        };
        let areas = available(safe.intersect(&field), &frame.subjects, gap);
        let tagline = frame.tagline.and_then(|r| available(safe.intersect(&r), &frame.subjects, gap).into_iter().find(|r| !r.is_empty()));
        typography::place(doc, self, frame.layout, &areas, tagline)
    }
}

fn apply(doc: &mut Document, settings: &Settings, layout: &str, subject: Rect, mut rows: Vec<typography::Row>) -> Result<Value> {
    let index = doc.layers.iter().rposition(is_poster);
    // Evaluate against the graded pixels before type. Revisions cannot accidentally sample
    // their previous glyphs or scrim. Only layers below the group are the actual backdrop.
    let mut backdrop = doc.clone();
    if let Some(i) = index {
        backdrop.layers.truncate(i);
    }
    let palette = palette::choose(&backdrop, &rows, layout == "fullBleed" && doc.size.width > doc.size.height);
    let scrim = palette.scrim(doc, subject, &rows);
    for row in &mut rows {
        row.text.runs[0].style.color = palette.ink(row.role.key);
        row.text.sync_summary();
        crate::type_cmds::refresh(doc, &mut row.text);
        let ink = row.text.cache.as_ref().map(|s| s.content_bounds()).unwrap_or_default();
        if ink.is_empty() || !row.ink.contains_rect(&ink) {
            return Err(bad("poster text could not be rendered in its measured bounds"));
        }
        row.ink = ink;
    }
    let bytes = serde_json::to_vec(settings).map_err(|e| EngineError::Other(e.to_string()))?;
    let group = match index {
        Some(i) => &mut doc.layers[i],
        None => {
            doc.layers.push(Layer::group("Poster typography", vec![]));
            doc.layers.last_mut().ok_or_else(|| bad("missing poster group"))?
        }
    };
    group.psd_blocks.retain(|(k, _)| k != b"kPst");
    group.psd_blocks.push((*b"kPst", Arc::new(bytes)));
    let group_id = group.id;
    let children = group.children_mut().ok_or_else(|| bad("missing poster group"))?;
    children.retain(|child| match role(child) {
        Some("scrim") => scrim.is_some(),
        Some(key) if ROLES.iter().any(|r| r.key == key) => rows.iter().any(|r| r.role.key == key),
        _ => true,
    });
    let has_scrim = scrim.is_some();
    if let Some((fill, mask)) = scrim {
        let l = upsert(children, SCRIM, LayerContent::Fill(fill));
        l.mask = Some(mask);
    }
    let mut layers = Vec::new();
    for row in rows {
        let size = row.text.font_size;
        let layer = upsert(children, row.role, LayerContent::Text(row.text));
        layers.push(json!({"role":row.role.key,"layer":layer.id.0,"size":size,"area":crate::inspect::area(row.ink)}));
    }
    Ok(
        json!({"group":group_id.0,"layout":layout,"position":settings.position,"softScrim":has_scrim,"style":settings.style,"emphasis":settings.emphasis,"layers":layers}),
    )
}

pub(crate) fn layout(s: &mut Session, p: &Value) -> Result<Value> {
    s.edit("Poster layout", |doc, selected| {
        let poster = Poster::read(doc, p)?;
        let requested = poster.settings.layout.as_deref().or_else(|| p.get("layout").and_then(Value::as_str));
        let mut frame = crate::poster_frame::prepare(doc, requested)?;
        let rows = match poster.place(doc, &frame) {
            Ok(rows) => rows,
            Err(_) if matches!(requested, None | Some("auto")) && frame.layout == "fullBleed" => {
                frame = crate::poster_frame::prepare(doc, Some("band"))?;
                poster.place(doc, &frame)?
            }
            Err(error) => return Err(error),
        };
        let result = apply(doc, &poster.settings, frame.layout, frame.subject, rows)?;
        *selected = result["group"].as_u64().map(kition_photo_doc::LayerId);
        Ok(result)
    })
}
