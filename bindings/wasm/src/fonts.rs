//! The fonts type is set in that the engine has not got: those installed where the host runs, which
//! it lends (Kition platform E9b, [`kition_photo_text::lent`]), and the files the kit brings (E9c,
//! [`kition_photo_text::package`]). Which of them a command's type needs is asked for before it is
//! measured, since a poster's sizes and a paragraph's box are kept in the image; and the type layers
//! whose pixels were made while a font of theirs was on its way are drawn again once it came.

use kition_kit::fonts::FontUse;
use kition_photo_engine::doc::{Document, LayerContent, TextLayer};
use kition_photo_text::fonts::{DEFAULT_FAMILY, guess_from_postscript};
use kition_photo_text::{lent, package};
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

/// The families a command's parameters name.
fn families<'a>(params: &'a Value, found: &mut Vec<&'a str>) {
    match params {
        Value::Array(items) => items.iter().for_each(|item| families(item, found)),
        Value::Object(fields) => {
            found.extend(fields.get("fontFamily").and_then(Value::as_str));
            fields.values().for_each(|item| families(item, found));
        }
        _ => {}
    }
}

/// Type of no weight and slant of its own.
const USUAL: (u16, bool) = (400, false);

/// The weights and slants `params` sets type in, as the type commands read them: a `fontStyle` by its
/// name, a `weight`, and `italic`.
fn styles(params: &Value, found: &mut Vec<(u16, bool)>) {
    match params {
        Value::Array(items) => items.iter().for_each(|item| styles(item, found)),
        Value::Object(fields) => {
            let named = fields.get("fontStyle").and_then(Value::as_str).map(|style| guess_from_postscript(&format!("X-{}", style.replace(' ', ""))));
            let weight = fields.get("weight").and_then(Value::as_f64).map(|weight| weight.clamp(1.0, 1000.0) as u16);
            let italic = fields.get("italic").and_then(Value::as_bool);
            if named.is_some() || weight.is_some() || italic.is_some() {
                let weight = weight.or(named.as_ref().map(|style| style.weight)).unwrap_or(USUAL.0);
                found.push((weight, italic.or(named.map(|style| style.italic)).unwrap_or(false)));
            }
            fields.values().for_each(|item| styles(item, found));
        }
        _ => {}
    }
}

/// `styles`, or the usual one when there is none.
fn or_usual(mut styles: Vec<(u16, bool)>) -> Vec<(u16, bool)> {
    if styles.is_empty() {
        styles.push(USUAL);
    }
    styles
}

/// The fonts to ask the host for before `command` runs: the families it names that the host may
/// lend, each in the weights and slants the command sets type in. `text.fonts` lists every face of
/// one.
fn lent_for_command(command: &str, params: &Value) -> Vec<FontUse> {
    let (mut named, mut set_in) = (Vec::new(), Vec::new());
    families(params, &mut named);
    named.retain(|family| lent::may_come(family));
    if command == "text.fonts" {
        return named.into_iter().map(|family| FontUse::family(lent::name_to_ask(family))).collect();
    }
    styles(params, &mut set_in);
    let set_in = or_usual(set_in);
    let mut uses = Vec::new();
    for family in named {
        for (weight, italic) in &set_in {
            add_use(&mut uses, family, *weight, *italic);
        }
    }
    uses
}

fn add_use(uses: &mut Vec<FontUse>, family: &str, weight: u16, italic: bool) {
    let font = FontUse { font_family: lent::name_to_ask(family), weight: Some(weight), italic: Some(italic) };
    if !uses.contains(&font) {
        uses.push(font);
    }
}

impl PhotoDocument {
    /// The fonts the image's type is set in, for the host to lend those it has.
    pub(crate) fn fonts_named(&self) -> Vec<FontUse> {
        let mut uses = Vec::new();
        let Ok(state) = self.state() else { return uses };
        for (_, text) in type_layers(&state.doc) {
            for run in text.char_runs().iter().filter(|run| !run.style.font_family.is_empty()) {
                add_use(&mut uses, &run.style.font_family, run.style.weight, run.style.italic);
            }
        }
        uses
    }

    /// The fonts the type of `command` waits for before it runs: those the host lends, and the kit's
    /// own that are still to come.
    pub(crate) fn fonts_for_command(&self, command: &str, params: &Value) -> Vec<FontUse> {
        let of_kit = self.want_command_fonts(command, params).into_iter().map(FontUse::family);
        of_kit.chain(lent_for_command(command, params)).collect()
    }

    /// Asks for the files of the package that the type of `command` is set in, before it runs, and
    /// answers their families, so the page has the command wait for them: the families and the text in
    /// its parameters, what a poster sets its copy in, and for a type command the type layers that are
    /// there. Type another command lays out is drawn again when its font came, and `text.fonts` lists what the
    /// engine knows without a file.
    fn want_command_fonts(&self, command: &str, params: &Value) -> Vec<&'static str> {
        if !package::awaits() || command == "text.fonts" {
            return Vec::new();
        }
        let (mut found, mut set_in) = (Vec::new(), Vec::new());
        strings(params, &mut found);
        styles(params, &mut set_in);
        let mut set_in = or_usual(set_in);
        if command.starts_with("text.")
            && let Ok(state) = self.state()
        {
            if command == "text.posterLayout" {
                found.extend(kition_photo_engine::poster_families(&state.doc, params));
            }
            for (_, text) in type_layers(&state.doc) {
                found.extend(text.runs.iter().map(|run| run.style.font_family.as_str()));
                set_in.extend(text.runs.iter().map(|run| (run.style.weight, run.style.italic)));
                found.extend([text.font_family.as_str(), text.text.as_str()]);
            }
        }
        if params.get("fontFamily").is_none() {
            found.push(DEFAULT_FAMILY);
        }
        package::want_for_styles(found, set_in)
    }

    /// Draws again the type layers whose pixels were made while a font of theirs was on its way: no
    /// history step, and a clean image stays clean, as [`PhotoDocument::refresh_type_in`].
    pub(crate) fn draw_waiting_type(&mut self) {
        let Some(state) = self.session.active() else { return };
        let texts = package::drawn_without();
        let waits = |text: &TextLayer| texts.contains(&text.text) || lent::came_since_drawn(text);
        let waiting: Vec<_> = type_layers(&state.doc).filter(|(_, text)| waits(text)).map(|(id, _)| (state.doc.id, id)).collect();
        if !waiting.is_empty() {
            self.session.refresh_type_layers(&waiting);
        }
    }
}
