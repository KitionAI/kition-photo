//! The fonts that are files of the kit's package in a page (Kition platform E9c,
//! [`kition_photo_text::package`]): which of them a command's type needs, asked for before it is
//! measured, since a poster's sizes and a paragraph's box are kept in the image; and the type layers
//! whose pixels were made while a font of theirs was on its way, drawn again once it came. Natively
//! every font is compiled in, and all of this answers nothing.

use kition_photo_engine::doc::{Document, LayerContent, TextLayer};
use kition_photo_text::package;
use serde_json::Value;

use crate::PhotoDocument;

/// The image's type layers.
fn type_layers(doc: &Document) -> impl Iterator<Item = (kition_photo_engine::doc::LayerId, &TextLayer)> {
    doc.walk().into_iter().filter_map(|(_, _, layer)| if let LayerContent::Text(text) = &layer.content { Some((layer.id, text)) } else { None })
}

/// Every string in a command's parameters.
fn strings<'a>(value: &'a Value, found: &mut Vec<&'a str>) {
    match value {
        Value::String(text) => found.push(text),
        Value::Array(items) => items.iter().for_each(|item| strings(item, found)),
        Value::Object(fields) => fields.values().for_each(|item| strings(item, found)),
        _ => {}
    }
}

impl PhotoDocument {
    /// Asks for the files of the package that the type of `command` is set in, before it runs, and
    /// answers their families, so the page has the command wait for them: the families and the text in
    /// its parameters, what a poster sets its copy in, and for a type command the type layers that are
    /// there. Type another command lays out is drawn again when its font came.
    pub(crate) fn want_command_fonts(&self, command: &str, params: &Value) -> Vec<&'static str> {
        if !package::awaits() {
            return Vec::new();
        }
        let mut found = Vec::new();
        strings(params, &mut found);
        if command == "text.posterLayout" {
            found.extend(kition_photo_engine::poster_families(params));
        }
        if command.starts_with("text.")
            && command != "text.fonts"
            && let Ok(state) = self.state()
        {
            for (_, text) in type_layers(&state.doc) {
                found.extend(text.runs.iter().map(|run| run.style.font_family.as_str()));
                found.extend([text.font_family.as_str(), text.text.as_str()]);
            }
        }
        package::want_for(found)
    }

    /// Draws again the type layers whose pixels were made while a font of theirs was on its way: no
    /// history step, and a clean image stays clean, as [`PhotoDocument::refresh_type_in`].
    pub(crate) fn draw_waiting_type(&mut self) {
        let texts = package::drawn_without();
        let Some(state) = self.session.active().filter(|_| !texts.is_empty()) else { return };
        let waiting: Vec<_> = type_layers(&state.doc).filter(|(_, text)| texts.contains(&text.text)).map(|(id, _)| (state.doc.id, id)).collect();
        if !waiting.is_empty() {
            self.session.refresh_type_layers(&waiting);
        }
    }
}
