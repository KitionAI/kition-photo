//! Korean type without a chosen Korean font is drawn with the fonts the kit brings
//! (`kition_photo_text::package`), not as missing-glyph boxes; what the others drew before NanumGothic
//! joined them keeps its face.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use kition_kit::KitDocument;
use kition_photo_kit::PhotoDocument;
use serde_json::json;

const NANUM: &str = "nanum-gothic/NanumGothic-Regular.ttf";

/// Gives the engine a font file of the kit: whether it has something new.
fn give_font(file: &str, bytes: Vec<u8>) -> bool {
    PhotoDocument::add_package_resource(&format!("{}/{file}", kition_kit::resources::FONTS), bytes)
}

/// The files of the kit, in the order they stand in for a character.
fn served() -> Vec<&'static str> {
    kition_photo_text::package::file_names().collect()
}

/// A file's bytes in the kition-resources checkout.
fn bytes(file: &str) -> Vec<u8> {
    kition_photo_text::package::repository_file(file)
}

/// The image's pixels with `text` in Inter, black on white.
fn drawn(text: &str) -> Vec<u8> {
    let mut image = PhotoDocument::create("korean.psd", 600, 80).unwrap();
    image.execute("text.add", json!({ "x": 10, "y": 60, "text": text, "fontSize": 40, "fontFamily": "Inter", "color": {"rgb": "#000000"} })).unwrap();
    image.render(0.0, 0.0, 1.0, 600, 80).unwrap()
}

#[test]
fn korean_type_falls_back_to_the_korean_face_the_editor_gives() {
    // As in the page, which has no font of the machine.
    kition_photo_kit::fonts_from_package();
    let served = served();
    assert_eq!(served.first(), Some(&"droid-sans-fallback/DroidSansFallbackFull.ttf"), "{served:?}");
    assert_eq!(served.last(), Some(&NANUM), "after the faces that drew everything else: {served:?}");
    let others = "永和山水、。「」→①あア";
    for file in &served[..served.len() - 1] {
        assert!(give_font(file, bytes(file)), "{file}");
    }
    let before = drawn(others);
    assert!(give_font(NANUM, bytes(NANUM)));
    let missing = kition_photo_text::shared().lock().unwrap().fonts.missing_chars("Inter", "한국어 텍스트 가힣");
    assert!(missing.is_empty(), "no face for {missing:?}");
    // Boxes would be alike; three syllables are three shapes.
    let shapes = ["한", "국", "어"].map(drawn);
    for (one, other) in [(0, 1), (1, 2), (0, 2)] {
        let differs = shapes[one].iter().zip(&shapes[other]).filter(|(a, b)| a.abs_diff(**b) > 64).count();
        assert!(differs > 200, "syllables {one} and {other} differ in {differs} values");
    }
    assert!(drawn(others) == before, "a character the other faces have keeps its face");
}
