use super::{Diagnostic, Document, Found, Layer, LayerContent, Severity, on, poster_layout, reflow};
use kition_photo_doc::TextLayer;

// The em height after character and document-space transforms. DPI is shared by both roles.
fn size(text: &TextLayer) -> f64 {
    let [_, _, c, d, _, _] = text.transform.m;
    text.char_runs().iter().map(|r| f64::from(r.style.font_size * r.style.vertical_scale) * c.hypot(d)).fold(0.0, f64::max)
}

pub(super) fn check(doc: &Document, path: &[usize], layer: &Layer, title: &TextLayer, found: &mut Found) {
    let emit = |found: &mut Found, code, message| {
        found.push(reflow(Diagnostic::new(code, Severity::Warning, message).on(on(layer.id.0))));
    };
    if poster_layout::short_title(&title.text) {
        let mut engine = kition_photo_text::shared().lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let layout = engine.layout(title, doc.resolution_dpi);
        if layout.lines.len() > 1 || layout.lines.last().is_some_and(|l| !title.text[l.range.end..].trim().is_empty()) {
            emit(
                found,
                "photo.short-title-wrapped",
                format!("Short poster title \"{}\" does not fit on one line. Reflow the poster with a wider title area.", layer.name),
            );
        }
    }
    let Some(group) = doc.layer_at(&path[..1]) else { return };
    let title_size = size(title);
    if let Some(minimum) = poster_layout::minimum_title_pt(group)
        && title_size + 0.01 < f64::from(minimum)
    {
        emit(
            found,
            "photo.insufficient-title-growth",
            format!("The emphasized title measures {title_size:.1} pt. Reflow the poster to restore its requested minimum of {minimum:.1} pt."),
        );
    }
    let Some(children) = group.children() else { return };
    let secondary = children
        .iter()
        .filter(|l| l.id != layer.id && l.visible && l.opacity * l.fill_opacity > 0.)
        .filter_map(|l| {
            let LayerContent::Text(t) = &l.content else { return None };
            (!t.text.trim().is_empty()).then(|| (size(t), &l.name))
        })
        .max_by(|a, b| a.0.total_cmp(&b.0));
    if let Some((secondary, name)) = secondary
        && title_size < secondary * 1.5
    {
        emit(
            found,
            "photo.weak-title-hierarchy",
            format!("Poster title \"{}\" should be at least 1.5× the type size of \"{name}\". Reflow the title and supporting type.", layer.name),
        );
    }
}
