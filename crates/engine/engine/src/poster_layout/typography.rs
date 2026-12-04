use super::{Document, Rect, Result, Role, Settings, Style, TextLayer, bad};
use kition_photo_doc::text::{CharStyle, ParagraphRun, ParagraphStyle, TextAlign, TextRun, TextShape};
use kition_photo_geom::Affine;
use kition_photo_text::{FontDb, TextEngine, TextLayout, cjk, render::ink_rect};

pub(super) struct Row {
    pub role: Role,
    pub text: TextLayer,
    pub ink: Rect,
}

// The optional font manifest exposes native headless assets. Older font databases eagerly
// register only its Japanese entries. Use the same shared database as text.edit and TySh.
fn register_poster_fonts(db: &mut FontDb) {
    for font in kition_photo_text::KITION_FONTS.iter().filter(|f| matches!(f.family, "Smiley Sans" | "Noto Sans SC" | "Source Han Sans SC")) {
        if !db.has_family(font.family) {
            db.register_font_data(font.bytes.to_vec());
        }
    }
}

fn face(db: &mut FontDb, text: &str, title: bool, style: Style) -> CharStyle {
    let cjk = text.chars().any(|c| cjk::classify(c).is_some());
    let display = title && style != Style::Minimal;
    let preferred: &[&str] = match (cjk, display) {
        (true, true) => &["Smiley Sans", "Noto Sans SC", "Source Han Sans SC", "Noto Sans CJK SC", "PingFang SC", "Droid Sans Fallback"],
        (true, false) => &["Noto Sans SC", "Source Han Sans SC", "Noto Sans CJK SC", "PingFang SC", "Droid Sans Fallback"],
        (false, _) => &["Inter"],
    };
    let family = preferred.iter().copied().find(|f| db.has_family(f)).unwrap_or("Inter");
    let weight = if display { 600 } else { 400 };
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

// Prefer point text when the whole line fits. For a wrapped row the original copy remains
// intact in a real paragraph box. Narrow the measure to move a second character to a short
// final line, then try a smaller scale if no legal set of breaks fits.
fn measure(engine: &mut TextEngine, text: &mut TextLayer, dpi: f32, area: Rect) -> Option<(Rect, Rect)> {
    text.shape = TextShape::Point;
    let layout = engine.layout(text, dpi);
    let width = area.width() as f32;
    if layout.lines.iter().all(|line| line.x1 - line.x0 <= width) {
        let ink = ink_rect(&layout, &Affine::IDENTITY);
        if ink.width() <= area.width() && !ink.is_empty() {
            return Some((ink, ink));
        }
    }
    for fraction in [1.0, 0.95, 0.90, 0.85, 0.80, 0.72, 0.66] {
        let measure = (width * fraction - 4.0).floor().max(1.0);
        text.shape = TextShape::Box { x: 0.0, y: 0.0, width: measure, height: area.height() as f32 };
        let layout = engine.layout(text, dpi);
        // The paragraph engine clips rows at the box bottom. Never commit an incomplete line set.
        let end = layout.lines.last()?.range.end;
        if !text.text[end..].trim().is_empty() || !acceptable_breaks(&layout, &text.text) {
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

fn scale_for(key: &str, settings: &Settings) -> (f32, f32) {
    match key {
        "title" => {
            let (scale, tracking) = match settings.style {
                Style::Cinematic => (0.132, 32.0),
                Style::Editorial => (0.15, -12.0),
                Style::Minimal => (0.115, 55.0),
            };
            (scale * settings.emphasis, tracking)
        }
        "subtitle" => (0.039, 55.0),
        "tagline" => (0.031, 45.0),
        "date" => (0.024, 150.0),
        _ => (0.021, 65.0),
    }
}

fn fit(engine: &mut TextEngine, doc: &Document, area: Rect, unit: f32, templates: &[(Role, TextLayer)], settings: &Settings) -> Option<Vec<Row>> {
    let mut rows = Vec::new();
    let mut height = 0;
    for (role, template) in templates {
        let mut text = template.clone();
        let (scale, tracking) = scale_for(role.key, settings);
        let run = &mut text.runs[0].style;
        run.size_pt = (unit * scale).max(5.0) * 72.0 / doc.resolution_dpi;
        run.tracking = tracking;
        run.leading_pt = Some(run.size_pt * 1.22);
        text.sync_summary();
        let (ink, frame) = measure(engine, &mut text, doc.resolution_dpi, area)?;
        let gap = match role.key {
            "subtitle" => 0.015,
            "credits" | "title" => 0.032,
            _ => 0.023,
        };
        if !rows.is_empty() {
            height += (unit * gap).round().max(2.0) as i32;
        }
        // Center the cinematic lockup. The other styles use a common left edge.
        let inset = if settings.style == Style::Cinematic { (area.width() - frame.width()) as i32 / 2 } else { 0 };
        let dx = area.x0 + inset - frame.x0;
        let dy = height - frame.y0;
        text.transform = Affine::translate(dx.into(), dy.into());
        rows.push(Row { role: *role, text, ink: ink.translate(dx, dy) });
        height += frame.height() as i32;
        if height > area.height() as i32 {
            return None;
        }
    }
    let spare = area.height() as i32 - height;
    // Optical centering leaves a little more breathing room below the last baseline.
    let y = area.y0 + (spare as f32 * 0.43).round() as i32;
    for row in &mut rows {
        row.ink = row.ink.translate(0, y);
        row.text.transform.m[5] += f64::from(y);
    }
    Some(rows)
}

pub(super) fn place(doc: &Document, copy: &[(Role, String)], settings: &Settings, areas: &[Rect]) -> Result<Vec<Row>> {
    if !(doc.resolution_dpi > 0.0 && doc.resolution_dpi.is_finite()) {
        return Err(bad("invalid document resolution"));
    }
    let mut engine = kition_photo_text::shared().lock().unwrap_or_else(|e| e.into_inner());
    register_poster_fonts(&mut engine.fonts);
    let align = if settings.style == Style::Cinematic { TextAlign::Center } else { TextAlign::Left };
    let templates: Vec<_> = copy
        .iter()
        .map(|(role, text)| {
            let style = face(&mut engine.fonts, text, role.key == "title", settings.style);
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
    let base = doc.size.width.min(doc.size.height) as f32;
    for step in 0..23 {
        let unit = base * 0.93f32.powi(step);
        for area in areas.iter().filter(|r| !r.is_empty()) {
            if let Some(rows) = fit(&mut engine, doc, *area, unit, &templates, settings) {
                return Ok(rows);
            }
        }
    }
    Err(bad("poster copy does not fit in the subject-free area; shorten the copy or reframe the photo"))
}
