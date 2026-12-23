//! Korean type without a chosen Korean font is drawn with the faces the editor gives the engine
//! before a document opens (web/src/engine.ts `fonts`), not as missing-glyph boxes; what those
//! faces drew before NanumGothic joined them keeps its face.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::path::PathBuf;

use kition_kit::KitDocument;
use kition_photo_kit::PhotoDocument;
use serde_json::json;

const ENGINE_TS: &str = include_str!("../../../web/src/engine.ts");
const BUILD_ENGINE: &str = include_str!("../../../web/scripts/build-engine.sh");
const NANUM: &str = "nanum-gothic/NanumGothic-Regular.ttf";

/// The files `engine.ts` lists, in order, below the page's `fonts/`.
fn served() -> Vec<&'static str> {
    let (_, list) = ENGINE_TS.split_once("fonts: [").expect("engine.ts lists the fonts");
    let (list, _) = list.split_once(']').unwrap();
    list.split('\'').filter_map(|file| file.strip_prefix("./fonts/")).collect()
}

/// A served file's bytes in the kition-fonts checkout build-engine.sh copies it from.
fn bytes(file: &str) -> Vec<u8> {
    let fonts = std::env::var_os("KITION_FONTS_DIR")
        .filter(|dir| !dir.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../../../kition-fonts")));
    let inside = format!("fonts/{}", if file.contains('/') { file.to_owned() } else { format!("droid-sans-fallback/{file}") });
    [fonts.join(&inside), fonts.join("photo").join(&inside)]
        .iter()
        .find_map(|path| std::fs::read(path).ok())
        .unwrap_or_else(|| panic!("needs the kition-fonts checkout: {inside}"))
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
    kition_photo_text::no_system_access();
    let served = served();
    assert_eq!(served.first(), Some(&"DroidSansFallbackFull.ttf"), "{served:?}");
    assert_eq!(served.last(), Some(&NANUM), "after the faces that drew everything else: {served:?}");
    assert!(BUILD_ENGINE.lines().any(|line| line.starts_with("served=") && line.contains("nanum-gothic")), "build-engine.sh copies it");
    let others = "永和山水、。「」→①あア";
    for file in &served[..served.len() - 1] {
        assert!(kition_photo_kit::add_font(&bytes(file)) > 0, "{file}");
    }
    let before = drawn(others);
    assert!(kition_photo_kit::add_font(&bytes(NANUM)) > 0);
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
