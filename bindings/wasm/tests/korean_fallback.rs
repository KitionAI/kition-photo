//! Korean type without a chosen Korean font is drawn with the fonts of the editor's package
//! (`kition_photo_text::package`), not as missing-glyph boxes; what the others drew before NanumGothic
//! joined them keeps its face.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::path::PathBuf;

use kition_kit::KitDocument;
use kition_photo_kit::PhotoDocument;
use serde_json::json;

const BUILD_ENGINE: &str = include_str!("../../../web/scripts/build-engine.sh");
const NANUM: &str = "NanumGothic-Regular.ttf";

/// Gives the engine a font file of the kit's package: whether it has something new.
fn give_font(file: &str, bytes: Vec<u8>) -> bool {
    PhotoDocument::add_package_resource(&format!("{}/{file}", kition_kit::resources::FONTS), bytes)
}

/// The files of the package, in the order they stand in for a character.
fn served() -> Vec<&'static str> {
    kition_photo_text::package::file_names().collect()
}

/// A served file's bytes in the kition-fonts checkout build-engine.sh copies it from.
fn bytes(file: &str) -> Vec<u8> {
    let fonts = std::env::var_os("KITION_FONTS_DIR")
        .filter(|dir| !dir.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../../../kition-fonts")));
    let copied = BUILD_ENGINE.lines().find_map(|line| line.strip_prefix("own ")?.split_once(' ').filter(|(_, rest)| rest.starts_with(file)));
    let (inside, _) = copied.unwrap_or_else(|| panic!("build-engine.sh copies {file}"));
    std::fs::read(fonts.join(inside).join(file)).unwrap_or_else(|_| panic!("needs the kition-fonts checkout: {inside}/{file}"))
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
    kition_photo_text::package::as_in_a_page();
    let served = served();
    assert_eq!(served.first(), Some(&"DroidSansFallbackFull.ttf"), "{served:?}");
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
