//! The fonts that are files the kit brings (engine contract E9c): a type command names
//! the family it measures with before it runs, an image without such type asks for nothing, and type
//! drawn while its font was on its way is drawn again when it came, as if it had been there, with
//! no history step.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use kition_kit::KitDocument;
use kition_photo_kit::PhotoDocument;
use kition_photo_text::package;
use serde_json::{Value, json};

const NOTO: &str = "noto-sans-sc/NotoSansSC-Regular.otf";

/// The font files a document needs of the kit, by name.
trait FontsWanted {
    fn fonts_wanted(&self) -> Vec<String>;
}

impl FontsWanted for PhotoDocument {
    fn fonts_wanted(&self) -> Vec<String> {
        font_files(self.package_resources())
    }
}

fn font_files(paths: Vec<String>) -> Vec<String> {
    paths.iter().map(|path| kition_kit::resources::file_of(kition_kit::resources::FONTS, path).expect("a font of the kit").to_owned()).collect()
}

/// Gives the engine a font file of the kit: whether it has something new.
fn give_font(file: &str, bytes: Vec<u8>) -> bool {
    PhotoDocument::add_package_resource(&format!("{}/{file}", kition_kit::resources::FONTS), bytes)
}

fn give(file: &str) {
    assert!(give_font(file, package::repository_file(file)), "{file}");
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
    let poster = json!({ "title": "长安夜雨", "subtitle": "一部电影", "tagline": "A film" });
    // Every font there from the start.
    package::fonts_from_package();
    for file in package::file_names() {
        give(file);
    }
    let mut eager = image();
    eager.execute("text.add", text("Report 永和山水", 60)).unwrap();
    let mut eager_poster = image();
    eager_poster.execute("text.posterLayout", poster.clone()).unwrap();
    let posted = eager_poster.save(Some("poster.psd")).unwrap();

    package::fonts_from_package();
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
    // A poster laid out again waits for its own copy, which the command does not name.
    let laid = PhotoDocument::open("poster.psd", &posted).unwrap();
    assert_eq!(needs(&laid, "text.posterLayout", &json!({})), ["Smiley Sans", "Noto Sans SC"]);
    package::fonts_from_package();

    // It ran before its font came: the Chinese is not there, and then is, with no history step.
    package::fonts_from_package();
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
    package::fonts_from_package();
    let opened = PhotoDocument::open("fonts.psd", &saved).unwrap();
    assert!(opened.fonts_wanted().is_empty());
    assert!(pixels(&opened) == pixels(&eager));
    // Its Chinese is measured again by a command on it.
    assert_eq!(needs(&opened, "text.setStyle", &json!({ "fontSize": 50 })), ["Noto Sans SC"]);
    assert!(needs(&opened, "paint.stroke", &json!({ "points": [[0, 0, 1]] })).is_empty());

    // A poster whose commands waited is the one every font gives.
    package::fonts_from_package();
    let mut waited = image();
    needs(&waited, "text.posterLayout", &poster);
    for file in waited.fonts_wanted() {
        give(&file);
    }
    waited.execute("text.posterLayout", poster).unwrap();
    assert!(pixels(&waited) == pixels(&eager_poster));
    assert!(waited.fonts_wanted().is_empty());
    // A weight Inter has no face here for is asked for before the type is measured.
    package::fonts_from_package();
    let doc = image();
    let mut bold = text("Report", 60);
    bold["weight"] = json!(700);
    assert_eq!(needs(&doc, "text.add", &bold), ["Inter"]);
    assert_eq!(doc.fonts_wanted(), ["inter-static/Inter-SemiBold.ttf"]);

    // The text of a drawing becomes outlines when it opens: its fonts are asked for before.
    package::fonts_from_package();
    let drawing = |text: &str| {
        format!(r#"<svg xmlns="http://www.w3.org/2000/svg" width="300" height="100"><text x="10" y="70" font-size="48">{text}</text></svg>"#)
    };
    let to_open = |text: &str| font_files(PhotoDocument::package_resources_to_open("drawing.svg", drawing(text).as_bytes()));
    assert!(to_open("Report").is_empty());
    let ink = |text: &str| {
        let doc = PhotoDocument::open("drawing.svg", drawing(text).as_bytes()).unwrap();
        doc.render(0.0, 0.0, 1.0, 300, 100).unwrap().chunks(4).filter(|pixel| pixel[3] > 128).count()
    };
    assert!(ink("Report") > 200, "in Inter");
    assert_eq!(to_open("山水"), [NOTO]);
    give(NOTO);
    assert!(to_open("山水").is_empty());
    assert!(ink("山水") > 200);
}
