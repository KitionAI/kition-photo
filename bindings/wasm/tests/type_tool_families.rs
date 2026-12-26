//! Regression (`regressions/issue-type-tool-families`): a document whose type is set in a family the
//! Type tool offers makes the engine name the file it needs (engine contract E9c), and not again once
//! it came. The page read these files itself before, and `kition-photo` never had them. A test binary
//! of its own, in one test: the fonts are the process's.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use kition_kit::KitDocument;
use kition_photo_kit::PhotoDocument;
use kition_photo_text::package;
use serde_json::{Value, json};

const REGULAR: &str = "fonts/tinos/Tinos-Regular.ttf";
const BOLD: &str = "fonts/tinos/Tinos-Bold.ttf";
const LORA: &str = "fonts/lora/Lora-Variable.ttf";

fn give(path: &str) {
    let file = package::repository_file(path.strip_prefix("fonts/").unwrap());
    assert!(PhotoDocument::add_package_resource(path, file), "{path}");
}

/// The families a command waits for.
fn needs(image: &PhotoDocument, command: &str, params: &Value) -> Vec<String> {
    image.command_fonts(command, params).into_iter().map(|font| font.font_family).collect()
}

fn pixels(image: &PhotoDocument) -> Vec<u8> {
    image.render(0.0, 0.0, 1.0, 400, 200).unwrap()
}

#[test]
fn a_document_set_in_a_family_of_the_type_tool_names_its_file() {
    package::fonts_from_package();
    let mut doc = PhotoDocument::create("families.psd", 400, 200).unwrap();
    // The families are there to choose, for an agent too, before a file is.
    let families = doc.execute("text.fonts", json!({})).unwrap();
    let families: Vec<&str> = families["families"].as_array().unwrap().iter().filter_map(Value::as_str).collect();
    for family in [
        "Arimo",
        "BIZ UDMincho",
        "BIZ UDPGothic",
        "Bricolage Grotesque",
        "Caladea",
        "Carlito",
        "Cousine",
        "Lora",
        "Ma Shan Zheng",
        "Noto Sans Arabic",
        "Shippori Mincho",
        "Tinos",
    ] {
        assert!(families.contains(&family), "{family} is not among {families:?}");
    }
    assert!(needs(&doc, "text.fonts", &json!({ "fontFamily": "Tinos" })).is_empty(), "nor do its styles need a file");
    assert!(doc.package_resources().is_empty(), "an image without type asks for none");

    // A command waits for the file its type is measured with.
    let text = |weight: u16| json!({ "x": 20, "y": 90, "text": "Hamburg", "fontSize": 60, "fontFamily": "Tinos", "weight": weight, "color": { "rgb": "#000000" } });
    assert_eq!(needs(&doc, "text.add", &text(400)), ["Tinos"]);
    assert_eq!(doc.package_resources(), [REGULAR]);
    package::fonts_from_package();

    // Type drawn while the file was on its way is drawn again when it came, with no history step.
    doc.execute("text.add", text(400)).unwrap();
    let without = pixels(&doc);
    assert_eq!(doc.package_resources(), [REGULAR]);
    let steps = doc.inspect().unwrap()["history"].as_array().unwrap().len();
    give(REGULAR);
    doc.resources_came();
    assert!(pixels(&doc) != without, "the type is drawn in it");
    assert_eq!(doc.inspect().unwrap()["history"].as_array().unwrap().len(), steps);
    assert!(doc.package_resources().is_empty(), "it came");

    // Another weight has a file of its own; the one that is there is not asked for again.
    assert_eq!(needs(&doc, "text.add", &text(700)), ["Tinos"]);
    assert_eq!(doc.package_resources(), [BOLD]);
    give(BOLD);
    doc.execute("text.add", text(700)).unwrap();
    assert!(doc.package_resources().is_empty());

    // The text of a drawing becomes outlines when it opens: its faces are asked for before.
    let drawing = r##"<svg xmlns="http://www.w3.org/2000/svg" width="300" height="100"><text x="10" y="70" font-size="48" font-family="Caladea" font-style="italic">Report</text></svg>"##;
    let asked = PhotoDocument::package_resources_to_open("drawing.svg", drawing.as_bytes());
    assert_eq!(asked, ["fonts/caladea/Caladea-Regular.ttf", "fonts/caladea/Caladea-Italic.ttf"]);

    // Of the families an image names, one twice, one compiled in, one whose file is here, one the kit
    // does not know and none at all, only the first one's file is asked for, once.
    package::fonts_from_package();
    give(LORA);
    let mut mixed = PhotoDocument::create("mixed.psd", 400, 200).unwrap();
    for (line, family) in ["Tinos", "Inter", "Lora", "Tinos", "Helvetica", ""].into_iter().enumerate() {
        mixed.execute("text.add", json!({ "x": 10, "y": 30 * (line + 1), "text": "Hamburg", "fontSize": 20, "fontFamily": family })).unwrap();
    }
    pixels(&mixed);
    assert_eq!(mixed.package_resources(), [REGULAR]);
}
