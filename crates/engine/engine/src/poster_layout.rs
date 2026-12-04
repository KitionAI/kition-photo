//! Editable poster typography. The tagged group owns one type layer per role. Copy lives in
//! the type layers themselves, so a later component edit also picks up ordinary text edits.
use std::sync::Arc;

use kition_photo_doc::{Document, Layer, LayerContent, TextLayer};
use kition_photo_geom::Rect;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::{EngineError, Result, Session};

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

#[derive(Serialize, Deserialize)]
struct Settings {
    style: Style,
    emphasis: f32,
}

impl Default for Settings {
    fn default() -> Self {
        Self { style: Style::Cinematic, emphasis: 1.0 }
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
    Ok((settings, prior_emphasis))
}

#[derive(Clone, Copy)]
struct Role {
    key: &'static str,
    name: &'static str,
}

const ROLES: [Role; 5] = [
    Role { key: "date", name: "Date" },
    Role { key: "title", name: "Title" },
    Role { key: "subtitle", name: "Subtitle" },
    Role { key: "tagline", name: "Tagline" },
    Role { key: "credits", name: "Credits" },
];
const SCRIM: Role = Role { key: "scrim", name: "Contrast scrim" };

fn current_text<'a>(group: Option<&'a Layer>, key: &str) -> Option<&'a TextLayer> {
    let child = group?.children()?.iter().find(|l| role(l) == Some(key))?;
    match &child.content {
        LayerContent::Text(t) => Some(t),
        _ => None,
    }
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
            result.push((r, text.replace("\r\n", "\n").replace('\r', "\n")));
        }
    }
    Ok(result)
}

// The frame finder can return a free rectangle touching the subject. Clip to safe canvas
// margins, then offer only rectangles with guaranteed subject clearance.
fn available(safe: Rect, free: Rect, subject: Rect) -> Vec<Rect> {
    let area = free.intersect(&safe);
    let obstacle = subject.intersect(&area);
    if obstacle.is_empty() {
        return vec![area];
    }
    let mut choices = vec![
        Rect::new(area.x0, area.y0, area.x1, obstacle.y0),
        Rect::new(area.x0, obstacle.y1, area.x1, area.y1),
        Rect::new(area.x0, area.y0, obstacle.x0, area.y1),
        Rect::new(obstacle.x1, area.y0, area.x1, area.y1),
    ];
    choices.retain(|r| !r.is_empty());
    choices.sort_by_key(|r| std::cmp::Reverse(r.size().area()));
    choices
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

fn compose(doc: &mut Document, p: &Value, subject: Rect, free: Rect) -> Result<Value> {
    if !p.is_object() {
        return Err(bad("expected poster layout parameters"));
    }
    let index = doc.layers.iter().rposition(is_poster);
    let group = index.map(|i| &doc.layers[i]);
    let (settings, prior_emphasis) = settings(group, p)?;
    let copy = copy(group, p)?;
    let areas = available(safe_area(doc), free, subject);
    let mut rows = typography::place(doc, &copy, &settings, &areas)?;
    if settings.emphasis > prior_emphasis
        && let Some(prior) = current_text(group, "title")
        && rows.iter().any(|r| r.role.key == "title" && r.text.text == prior.text && r.text.size_pt <= prior.size_pt)
    {
        return Err(bad("a larger title does not fit with this copy; shorten the supporting text or reframe the photo"));
    }
    // Evaluate against the graded pixels before type. Revisions cannot accidentally sample
    // their previous glyphs or scrim. Only layers below the group are the actual backdrop.
    let mut backdrop = doc.clone();
    if let Some(i) = index {
        backdrop.layers.truncate(i);
    }
    let palette = palette::choose(&backdrop, &rows);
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
    let bytes = serde_json::to_vec(&settings).map_err(|e| EngineError::Other(e.to_string()))?;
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
    if let Some((fill, mask)) = scrim {
        let l = upsert(children, SCRIM, LayerContent::Fill(fill));
        l.mask = Some(mask);
    }
    let mut layers = Vec::new();
    for row in rows {
        let size = row.text.size_pt;
        let layer = upsert(children, row.role, LayerContent::Text(row.text));
        layers.push(json!({"role":row.role.key,"layer":layer.id.0,"size":size,"bounds":row.ink}));
    }
    Ok(json!({"group":group_id.0,"style":settings.style,"emphasis":settings.emphasis,"layers":layers}))
}

pub(crate) fn layout(s: &mut Session, p: &Value) -> Result<Value> {
    s.edit("Poster layout", |doc, selected| {
        let a = crate::poster_frame::areas(doc)?;
        let result = compose(doc, p, a.subject, a.free)?;
        *selected = result["group"].as_u64().map(kition_photo_doc::LayerId);
        Ok(result)
    })
}
