//! The fonts that are files of the kit's package in a page (engine contract E9c): a type command names
//! the family it measures with before it runs, an image without such type asks for nothing, and type
//! drawn while its font was on its way is drawn again when it came, as if it had been there, with
//! no history step.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::path::PathBuf;

use kition_kit::KitDocument;
use kition_photo_kit::PhotoDocument;
use kition_photo_text::package;
use serde_json::{Value, json};

const DROID: &str = "DroidSansFallbackFull.ttf";
const SMILEY: &str = "SmileySans-Oblique.otf";
const NOTO: &str = "NotoSansSC-Regular.otf";
const NANUM: &str = "NanumGothic-Regular.ttf";

/// The font files a document needs of the kit's package, by name.
trait FontsWanted {
    fn fonts_wanted(&self) -> Vec<String>;
}

impl FontsWanted for PhotoDocument {
    fn fonts_wanted(&self) -> Vec<String> {
        font_files(self.package_resources())
    }
}

fn font_files(paths: Vec<String>) -> Vec<String> {
    paths.iter().map(|path| kition_kit::resources::file_of(kition_kit::resources::FONTS, path).expect("a font of the package").to_owned()).collect()
}

/// Gives the engine a font file of the kit's package: whether it has something new.
fn give_font(file: &str, bytes: Vec<u8>) -> bool {
    PhotoDocument::add_package_resource(&format!("{}/{file}", kition_kit::resources::FONTS), bytes)
}

/// A file of the package, from the kition-fonts checkout; `None` without one.
fn bytes(file: &str) -> Option<Vec<u8>> {
    let folder = match file {
        DROID => "fonts/droid-sans-fallback",
        SMILEY => "fonts/smiley-sans",
        NOTO => "photo/fonts/noto-sans-sc",
        _ => "fonts/nanum-gothic",
    };
    let fonts = std::env::var_os("KITION_FONTS_DIR").filter(|dir| !dir.is_empty()).map(PathBuf::from);
    let fonts = fonts.unwrap_or_else(|| PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../../../kition-fonts")));
    std::fs::read(fonts.join(folder).join(file)).ok()
}

fn give(file: &str) {
    assert!(give_font(file, bytes(file).unwrap()), "{file}");
}

fn image() -> PhotoDocument {
    PhotoDocument::create("fonts.psd", 600, 300).unwrap()
}

fn text(content: &str, y: u32) -> Value {
    json!({ "x": 10, "y": y, "text": content, "fontSize": 40, "fontFamily": "Inter", "color": {"rgb": "#000000"} })
}

fn pixels(image: &PhotoDocument) -> Vec<u8> {
    image.render(0.0, 0.0, 1.0, 600, 300).unwrap()
}

/// The families a command waits for.
fn needs(image: &PhotoDocument, command: &str, params: &Value) -> Vec<String> {
    image.command_fonts(command, params).into_iter().map(|font| font.font_family).collect()
}

#[test]
fn a_type_command_names_its_fonts_and_late_type_is_drawn_again() {
    if [DROID, SMILEY, NOTO, NANUM].iter().any(|file| bytes(file).is_none()) {
        eprintln!("skipping: needs the kition-fonts checkout");
        return;
    }
    let poster = json!({ "title": "长安夜雨", "subtitle": "一部电影", "tagline": "A film" });
    // Every font there from the start.
    package::as_in_a_page();
    for file in package::file_names() {
        give(file);
    }
    let mut eager = image();
    eager.execute("text.add", text("Report 永和山水", 60)).unwrap();
    let mut eager_poster = image();
    eager_poster.execute("text.posterLayout", poster.clone()).unwrap();

    package::as_in_a_page();
    let mut doc = image();
    assert!(needs(&doc, "text.add", &text("Report", 60)).is_empty());
    doc.execute("text.add", text("Report", 200)).unwrap();
    doc.execute("edit.undo", json!({})).unwrap();
    assert!(doc.fonts_wanted().is_empty(), "Latin type needs no file");

    // What a command measures with, before it runs.
    assert_eq!(needs(&doc, "text.add", &text("Report 永和山水", 60)), ["Noto Sans SC"]);
    assert_eq!(needs(&doc, "text.setStyle", &json!({ "fontFamily": "Smiley Sans" })), ["Smiley Sans"]);
    assert_eq!(needs(&doc, "text.posterLayout", &json!({ "title": "Night Rain" })), ["Smiley Sans"], "a title is set in it");
    assert_eq!(needs(&doc, "text.posterLayout", &poster), ["Smiley Sans", "Noto Sans SC"]);

    // It ran before its font came: the Chinese is not there, and then is, with no history step.
    package::as_in_a_page();
    let mut doc = image();
    doc.execute("text.add", text("Report 永和山水", 60)).unwrap();
    assert!(pixels(&doc) != pixels(&eager));
    assert_eq!(doc.fonts_wanted(), [NOTO]);
    let steps = doc.inspect().unwrap()["history"].as_array().unwrap().len();
    let revision = doc.revision();
    give(NOTO);
    doc.resources_came();
    assert!(doc.revision() > revision, "the canvas draws it anew");
    assert!(pixels(&doc) == pixels(&eager), "as if the font had been there");
    assert_eq!(doc.inspect().unwrap()["history"].as_array().unwrap().len(), steps);
    assert!(doc.fonts_wanted().is_empty());
    let revision = doc.revision();
    doc.resources_came();
    assert_eq!(doc.revision(), revision, "nothing waits any more");
    // A command on a layer that is there names what the layer is set in.
    doc.execute("text.add", text("한국어", 200)).unwrap();
    assert_eq!(needs(&doc, "text.setStyle", &json!({ "fontSize": 50 })), ["NanumGothic"]);

    // A saved image opens with the pixels it was saved with and asks for nothing.
    let saved = eager.save(Some("fonts.psd")).unwrap();
    package::as_in_a_page();
    let opened = PhotoDocument::open("fonts.psd", &saved).unwrap();
    assert!(opened.fonts_wanted().is_empty());
    assert!(pixels(&opened) == pixels(&eager));
    // Its Chinese is measured again by a command on it.
    assert_eq!(needs(&opened, "text.setStyle", &json!({ "fontSize": 50 })), ["Noto Sans SC"]);
    assert!(needs(&opened, "paint.stroke", &json!({ "points": [[0, 0, 1]] })).is_empty());

    // A poster whose commands waited is the one every font gives.
    package::as_in_a_page();
    let mut waited = image();
    needs(&waited, "text.posterLayout", &poster);
    for file in waited.fonts_wanted() {
        give(&file);
    }
    waited.execute("text.posterLayout", poster).unwrap();
    assert!(pixels(&waited) == pixels(&eager_poster));
    assert!(waited.fonts_wanted().is_empty());
}
