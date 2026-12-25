//! A served font file the engine already has (the editor's eager fonts are also served by family)
//! is not registered again, and type drawn in it needs no redraw: a redraw would move the image's
//! revision under a save in progress. A new file is registered once.

#[test]
fn a_font_file_the_engine_has_is_given_once() {
    let dir = std::env::var_os("KITION_RESOURCES_DIR")
        .filter(|dir| !dir.is_empty())
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| std::path::PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../../../kition-resources")));
    let bytes = std::fs::read(dir.join("fonts/inter/Inter-Variable.ttf")).expect("needs the kition-resources checkout");
    kition_photo_kit::add_font(&bytes);
    let (families, new) = kition_photo_kit::add_new_face(&bytes);
    assert!(!new, "the eager font's own file needs no redraw");
    assert!(!families.is_empty(), "its families are still named: {families:?}");
    let mut other = bytes.clone();
    other.push(0);
    let (_, first) = kition_photo_kit::add_new_face(&other);
    let (_, again) = kition_photo_kit::add_new_face(&other);
    assert!(first && !again, "a new file is given once");
}
