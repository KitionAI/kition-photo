use super::{Document, Position, Poster, Rect, Result, Role, Style, TextLayer, bad, short_title};
use kition_photo_doc::text::{CharStyle, ParagraphRun, ParagraphStyle, TextAlign, TextRun, TextShape};
use kition_photo_geom::Affine;
use kition_photo_text::{FontDb, TextEngine, TextLayout, cjk, render::ink_rect};

pub(super) struct Row {
    pub role: Role,
    pub text: TextLayer,
    pub ink: Rect,
}

/// The families a title or another line with this `text` is set in, most preferred first.
pub(super) fn preferred(text: &str, title: bool) -> &'static [&'static str] {
    let cjk = text.chars().any(|c| cjk::classify(c).is_some());
    match (title, cjk) {
        (true, true) => &["Smiley Sans", "Noto Sans SC", "Source Han Sans SC", "Noto Sans CJK SC", "PingFang SC", "Droid Sans Fallback"],
        (true, false) => &["Smiley Sans", "Inter"],
        (false, true) => &["Noto Sans SC", "Source Han Sans SC", "Noto Sans CJK SC", "PingFang SC", "Droid Sans Fallback"],
        (false, false) => &["Inter"],
    }
}

fn face(db: &mut FontDb, text: &str, title: bool) -> CharStyle {
    let family = preferred(text, title).iter().copied().find(|f| db.has_family(f)).unwrap_or("Inter");
    let weight = if title { 600 } else { 400 };
    let face = db.faces(family).into_iter().min_by(|a, b| (a.weight - weight as f32).abs().total_cmp(&(b.weight - weight as f32).abs()));
    let mut run = CharStyle { font_family: family.into(), weight, ..Default::default() };
    if let Some(f) = face {
        run.font_style = f.style;
        run.postscript_name = f.postscript_name;
        run.weight = f.weight.round() as u16;
        run.italic = f.italic;
    }
    run
}

fn acceptable_breaks(layout: &TextLayout, text: &str) -> bool {
    let word = |c| char::is_alphanumeric(c) && cjk::classify(c).is_none();
    for lines in layout.lines.windows(2).filter(|lines| lines[0].paragraph == lines[1].paragraph) {
        let before = &text[lines[0].range.clone()];
        let after = &text[lines[1].range.clone()];
        let head = after.trim_start();
        let tail = before.trim_end();
        if head.chars().count() == 1
            || tail.chars().count() == 1
            || head.starts_with(['。', '、', '，', '：', '；', '！', '？', '」', '』', '）', '】', '》', '…'])
            || tail.ends_with(['「', '『', '（', '【', '《'])
            || (before.ends_with(word) && after.starts_with(word))
        {
            return false;
        }
    }
    true
}

fn balanced(layout: &TextLayout) -> bool {
    let mut widths = layout.lines.iter().map(|line| line.x1 - line.x0);
    let longest = widths.clone().fold(0.0_f32, f32::max);
    widths.all(|w| w >= longest * 0.62)
}

fn measure(engine: &mut TextEngine, text: &mut TextLayer, dpi: f32, area: Rect, role: Role) -> Option<(Rect, Rect)> {
    text.shape = TextShape::Point;
    let layout = engine.layout(text, dpi);
    let width = area.width() as f32;
    let single = role.key == "title" && short_title(&text.text);
    // Point type is positioned by its visible outlines, including the narrower final CJK punctuation.
    let ink = ink_rect(&layout, &Affine::IDENTITY);
    if !ink.is_empty()
        && ink.width() <= area.width()
        && ink.height() <= area.height()
        && (single || layout.lines.iter().all(|line| line.x1 - line.x0 <= width))
        && (role.key != "subtitle" || balanced(&layout))
    {
        return Some((ink, ink));
    }
    if single {
        return None;
    }
    for fraction in [1.0, 0.95, 0.90, 0.85, 0.80, 0.72, 0.66] {
        let measure = (width * fraction - 4.0).floor().max(1.0);
        text.shape = TextShape::Box { x: 0.0, y: 0.0, width: measure, height: area.height() as f32 };
        let layout = engine.layout(text, dpi);
        // The paragraph engine clips rows at the box bottom. Never commit an incomplete line set.
        let end = layout.lines.last()?.range.end;
        if !text.text[end..].trim().is_empty() || !acceptable_breaks(&layout, &text.text) || (role.key == "subtitle" && !balanced(&layout)) {
            continue;
        }
        let bottom = layout.bounds()?[3].ceil().max(1.0);
        let ink = ink_rect(&layout, &Affine::IDENTITY);
        let frame = ink.union(&Rect::new(0, 0, measure as i32, bottom as i32));
        if !ink.is_empty() && frame.width() <= area.width() && frame.height() <= area.height() {
            text.shape = TextShape::Box { x: 0.0, y: 0.0, width: measure, height: bottom };
            return Some((ink, frame));
        }
    }
    None
}

fn size(text: &mut TextLayer, px: f32, dpi: f32) {
    let run = &mut text.runs[0].style;
    run.font_size = px * 72.0 / dpi;
    run.leading = Some(run.font_size * 1.22);
    text.sync_summary();
}

struct Typesetter<'a> {
    engine: &'a mut TextEngine,
    dpi: f32,
    edge: f32,
    align: TextAlign,
    cover: bool,
    minimal: bool,
    band_height: Option<i32>,
}

impl Typesetter<'_> {
    // Measure this face and this particular string. A nominal em count overestimates
    // condensed display faces and counts terminal punctuation as a full visible glyph.
    fn title_size(&mut self, template: &TextLayer, area: Rect, emphasis: f32) -> f32 {
        let max = self.edge * if self.minimal { 0.084 } else { 0.30 };
        let base = if short_title(&template.text) {
            let mut probe = template.clone();
            size(&mut probe, 96.0, self.dpi);
            let ink = ink_rect(&self.engine.layout(&probe, self.dpi), &Affine::IDENTITY);
            let width = area.width() as f32 * 0.77;
            (96.0 * width / (ink.width() as f32 - 2.0).max(1.0)).min(max)
        } else {
            max * 0.59
        };
        // Leave room to grow on revision even in a shallow full-bleed field.
        base.min(area.height() as f32 * 0.45) * emphasis
    }

    fn fit(&mut self, templates: &[(Role, TextLayer)], area: Rect, tagline: Option<Rect>, title_px: f32, secondary: f32) -> Option<Vec<Row>> {
        let mut rows = Vec::new();
        let mut height = 0;
        // Constrain supporting type to the title scale even for very long one-line titles.
        let unit = (self.edge * if self.minimal { 0.77 } else { 1.0 }).min(title_px * 13.0) * secondary;
        for (role, template) in templates {
            let separate = tagline.filter(|_| role.key == "tagline");
            let field = separate.unwrap_or(area);
            let px = match role.key {
                "title" => title_px,
                "subtitle" | "tagline" if self.cover => unit * 0.055,
                "subtitle" => unit * 0.040,
                "date" => unit * 0.031,
                "tagline" => unit * 0.027,
                _ => unit * 0.020,
            };
            let mut text = template.clone();
            size(&mut text, px, self.dpi);
            let (ink, frame) = measure(self.engine, &mut text, self.dpi, field, *role)?;
            let spare_width = (field.width() - frame.width()) as i32;
            let dx = field.x0 - frame.x0
                + match self.align {
                    TextAlign::Center => spare_width / 2,
                    TextAlign::Right => spare_width,
                    _ => 0,
                };
            let dy = if separate.is_some() {
                field.y0 + (field.height() - frame.height()) as i32 / 2 - frame.y0
            } else {
                if height > 0 {
                    let gap = match role.key {
                        "title" => 0.042,
                        "date" => 0.032,
                        "credits" => 0.020,
                        _ => 0.024,
                    };
                    height += (unit * gap).round().max(2.0) as i32;
                }
                let y = height - frame.y0;
                height += frame.height() as i32;
                if height > area.height() as i32 {
                    return None;
                }
                y
            };
            text.transform = Affine::translate(dx.into(), dy.into());
            rows.push(Row { role: *role, text, ink: ink.translate(dx, dy) });
        }
        let spare = area.height() as i32 - height;
        let anchor = if self.align == TextAlign::Right {
            0.0
        } else if self.minimal {
            if area.y0 as f32 <= self.edge * 0.07 { 0.0 } else { 1.0 }
        } else {
            0.43
        };
        let mut dy = area.y0 + (spare as f32 * anchor).round() as i32;
        let mut tagline_shift = 0;
        if let Some(canvas_height) = self.band_height {
            if let Some(upper) = tagline {
                // Equalise the visible outside margins, sharing any adjustment between
                // the upper tagline and lower block within their subject-free fields.
                let top_row = rows.iter().find(|row| row.role.key == "tagline");
                let top = top_row.map_or(upper.y1, |row| row.ink.y0);
                let bottom_ink = rows.iter().filter(|row| row.role.key != "tagline").map(|row| row.ink.y1).max()?;
                let bottom = canvas_height - dy - bottom_ink;
                let desired = (top + bottom) / 2;
                let top_goal = top_row.map_or(top, |row| desired.clamp(upper.y0, upper.y1 - row.ink.height() as i32));
                dy = (canvas_height - bottom_ink - top_goal).clamp(area.y0, area.y0 + spare);
                if let Some(row) = top_row {
                    let achieved = canvas_height - bottom_ink - dy;
                    tagline_shift = achieved.clamp(upper.y0, upper.y1 - row.ink.height() as i32) - top;
                }
            } else {
                // On a side band the photo is vertically centred beside the type.
                dy = area.y0 + spare / 2;
            }
        }
        for row in &mut rows {
            let shift = if row.role.key == "tagline" && tagline.is_some() { tagline_shift } else { dy };
            row.ink = row.ink.translate(0, shift);
            row.text.transform.m[5] += f64::from(shift);
        }
        Some(rows)
    }
}

pub(super) fn place(doc: &Document, poster: &Poster, layout: &str, areas: &[Rect], tagline: Option<Rect>) -> Result<Vec<Row>> {
    if !(doc.resolution_dpi > 0.0 && doc.resolution_dpi.is_finite()) {
        return Err(bad("invalid document resolution"));
    }
    let mut engine = kition_photo_text::shared().lock().unwrap_or_else(|e| e.into_inner());
    let align = if poster.settings.position == Position::TopRight {
        TextAlign::Right
    } else if layout != "minimal" && poster.settings.style == Style::Cinematic {
        TextAlign::Center
    } else {
        TextAlign::Left
    };
    let templates: Vec<_> = poster
        .copy
        .iter()
        .map(|(role, text)| {
            let mut style = face(&mut engine.fonts, text, role.key == "title");
            style.tracking = match role.key {
                "title" => match poster.settings.style {
                    Style::Cinematic => 15.0,
                    Style::Editorial => -12.0,
                    Style::Minimal => 48.0,
                },
                "date" => 120.0,
                "tagline" => 90.0,
                _ => 40.0,
            };
            (
                *role,
                TextLayer {
                    text: text.clone(),
                    runs: vec![TextRun { len: text.len(), style }],
                    paragraphs: vec![ParagraphRun { len: text.len(), style: ParagraphStyle { align, ..Default::default() } }],
                    ..Default::default()
                },
            )
        })
        .collect();
    let title = &templates.iter().find(|(r, _)| r.key == "title").ok_or_else(|| bad("missing poster title"))?.1;
    let mut typesetter = Typesetter {
        engine: &mut engine,
        dpi: doc.resolution_dpi,
        edge: doc.size.width.min(doc.size.height) as f32,
        align,
        cover: layout == "fullBleed" && doc.size.width > doc.size.height,
        minimal: layout == "minimal",
        band_height: (layout == "band").then_some(doc.bounds().y1),
    };
    let min_px = poster.settings.min_title_pt.unwrap_or_default() * doc.resolution_dpi / 72.0;
    // At 320 px wide, a cover title needs enough pixels per glyph to retain its strokes.
    let min_px = if typesetter.cover { min_px.max(doc.size.width as f32 * 16.0 / 320.0) } else { min_px };
    for area in areas.iter().copied().filter(|r| !r.is_empty()) {
        let desired = typesetter.title_size(title, area, poster.settings.emphasis).max(min_px);
        // Tighten supporting copy and spacing before giving up display size.
        for step in 0..24 {
            let px = (desired * 0.91_f32.powi(step)).max(min_px);
            for secondary in [1.0, 0.85, 0.70, 0.56] {
                if let Some(rows) = typesetter.fit(&templates, area, tagline, px, secondary) {
                    return Ok(rows);
                }
            }
            if px <= min_px {
                break;
            }
        }
    }
    if poster.settings.position == Position::TopRight {
        return Err(bad(
            "The copy cannot fit in the safe top-right quadrant (`position`: `topRight`) with subject clearance. Shorten the copy or set `position` to `auto`.",
        ));
    }
    Err(bad("poster copy does not fit in the subject-free area; shorten the copy or reframe the photo"))
}
