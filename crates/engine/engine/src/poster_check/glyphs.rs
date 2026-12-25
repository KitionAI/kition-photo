//! Retain the stable missing-glyph diagnostic and offer a copy-preserving font change
//! when an installed family outside the current fallback stack covers the offending range.
use super::super::{Fonts, Piece};
use super::{Diagnostic, Found, Severity, json, on};
use std::collections::BTreeSet;

pub(in crate::check) fn missing_glyphs(pieces: &[Piece], fonts: &mut dyn Fonts, found: &mut Found) {
    for group in pieces.chunk_by(|a, b| a.layer == b.layer) {
        let Some(first) = group.first() else {
            continue;
        };
        let (id, name) = (first.layer, &first.name);
        let mut chars = BTreeSet::new();
        let mut fix = None;
        let mut offset = 0;
        for piece in group {
            let missing: BTreeSet<_> = fonts.missing(&piece.family, &piece.text).into_iter().collect();
            if fix.is_none()
                && !missing.is_empty()
                && let Some(start) = piece.text.chars().position(|c| missing.contains(&c))
            {
                // The edit uses character positions across the layer, including earlier style runs.
                let span: String = piece.text.chars().skip(start).take_while(|c| missing.contains(c)).collect();
                let families = ["Noto Sans SC", "Source Han Sans SC", "Smiley Sans", "Noto Sans Symbols 2", "Noto Sans Math", "Apple Symbols"];
                if let Some(family) = families.into_iter().find(|f| fonts.has_family(f) && fonts.missing(f, &span).is_empty()) {
                    fix = Some((offset + start, offset + start + span.chars().count(), family));
                }
            }
            chars.extend(missing);
            offset += piece.text.chars().count();
        }
        if chars.is_empty() {
            continue;
        }
        let mut named: Vec<_> = chars.iter().take(8).map(|c| format!("“{c}” (U+{:04X})", u32::from(*c))).collect();
        if chars.len() > named.len() {
            named.push(format!("{} more", chars.len() - named.len()));
        }
        let mut d = Diagnostic::new(
            "photo.font-substituted",
            // Unlike a family drawn with a substitute (info), this copy cannot be read.
            Severity::Warning,
            format!(
                "Type layer \"{name}\" draws {} as missing-glyph boxes. Select or load a font covering those characters, or revise that copy.",
                named.join(", ")
            ),
        )
        .on(on(id));
        if let Some((start, end, font)) = fix {
            d = d.fix("text.setStyle", Some(json!({"layer":id,"range":[start,end],"fontFamily":font})));
        }
        found.push(d);
    }
}
