//! `kition-photo` draws with the fonts the kit brings (KHP A39), wherever it runs. They are files the
//! kit's lock lists, beside the executable or in the machine's folder for all kits, as a page has
//! them: the executable holds the one face it draws with until another came, and looks for no other
//! font of the machine.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use kition_kits::tools::{self, CallOptions};
use kition_kits::{KitDefinition, KitManager};
use serde_json::{Value, json};

const PROGRAM: &str = env!("CARGO_BIN_EXE_kition-photo");

async fn call(kits: &KitManager, tool: &str, input: Value) -> Value {
    let answer = tools::call_as(kits, tool, &input, CallOptions::default(), "agent-fonts").await.unwrap_or_else(|| panic!("{tool} is no tool"));
    answer.map(|output| output.output).unwrap_or_else(|error| panic!("{tool} {input}: {}", error.structured()))
}

/// The picture `kition-photo` exports of an image whose one type layer is `text` in `family` at
/// `weight`, as its pixels; a kit's process is started with an empty environment.
async fn exported(kits: &KitManager, dir: &Path, family: &str, weight: u16, text: &str) -> Vec<u8> {
    // Each image has a name of its own: the ones before are open still.
    static PICTURES: AtomicUsize = AtomicUsize::new(0);
    let number = PICTURES.fetch_add(1, Ordering::Relaxed);
    let (image, picture) = (format!("type {number}.kphoto"), format!("type {number}.png"));
    call(kits, "photo_create", json!({ "path": image, "size": { "width": 320, "height": 120 } })).await;
    let layer = json!({ "kind": "text", "text": text, "point": [10, 80], "fontFamily": family, "weight": weight, "fontSize": 64, "color": { "rgb": "#000000" } });
    call(kits, "photo_run", json!({ "path": image, "steps": [{ "command": "layer.add", "params": layer }] })).await;
    call(kits, "photo_export", json!({ "path": image, "to": picture })).await;
    let bytes = std::fs::read(dir.join(picture)).unwrap();
    kition_photo_codecs::decode(&bytes).unwrap().to_rgba8()
}

#[tokio::test(flavor = "multi_thread")]
async fn the_executable_draws_with_the_files_the_kit_brings() {
    let dir = std::env::temp_dir().join(format!("kition-photo-fonts-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let root = std::fs::canonicalize(dir).unwrap();
    let kit = KitDefinition::from_manifest_text(include_str!("../../../kit.json")).unwrap();
    let kits = KitManager::new(Some(root.clone()), vec![(kit, Some(PathBuf::from(PROGRAM)))]);
    let differs = |one: &[u8], other: &[u8]| one.iter().zip(other).filter(|(a, b)| a.abs_diff(**b) > 64).count();
    // Boxes, and type without its font, would be alike. The last is a font of `use`.
    for (family, one, other) in
        [("Inter", "你好", "再见"), ("Inter", "한국", "나라"), ("Smiley Sans", "Hello", "Plans"), ("JetBrains Mono", "Hello", "Plans")]
    {
        let (one, other) = (exported(&kits, &root, family, 400, one).await, exported(&kits, &root, family, 400, other).await);
        assert!(differs(&one, &other) > 400, "two words in {family} differ in {} values", differs(&one, &other));
    }
    // Neither the compiled-in face nor boxes: a family and a weight with files of their own.
    let regular = exported(&kits, &root, "Inter", 400, "Hello").await;
    for (family, weight) in [("Inter", 600), ("JetBrains Mono", 400), ("Smiley Sans", 400), ("Tinos", 400), ("Lora", 700)] {
        let own = exported(&kits, &root, family, weight, "Hello").await;
        assert!(differs(&own, &regular) > 400, "{family} at {weight} differs from Inter Regular in {} values", differs(&own, &regular));
    }
    kits.shutdown().await;
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn the_executable_holds_the_one_face_it_starts_with() {
    let program = std::fs::read(PROGRAM).unwrap();
    let files = kition_resources::RepositoryFiles::of(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")).unwrap();
    for path in files.paths() {
        let font = files.read(path).unwrap();
        // A stretch from its middle, where outlines are: no other file has the same.
        let part = &font[font.len() / 2..font.len() / 2 + 64];
        let held = program.windows(part.len()).any(|window| window == part);
        assert_eq!(held, path == "fonts/inter-static/Inter-Regular.ttf", "{path}");
    }
}
