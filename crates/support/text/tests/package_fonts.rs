//! The fonts that are files of the kit's package in a page (Kition platform E9c): type asks for the
//! file of the font it is set in and for no other, is not drawn until it came, and is then laid out as
//! with every font compiled in.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::path::PathBuf;

use kition_photo_doc::TextLayer;
use kition_photo_doc::text::{CharStyle, TextRun};
use kition_photo_text::{FaceInfo, TextLayout, package, shared};

const DROID: &str = "DroidSansFallbackFull.ttf";
const SMILEY: &str = "SmileySans-Oblique.otf";
const NOTO: &str = "NotoSansSC-Regular.otf";
const NANUM: &str = "NanumGothic-Regular.ttf";

/// A file of the package, from the kition-fonts checkout build-engine.sh copies it from; `None`
/// without one.
fn bytes(file: &str) -> Option<Vec<u8>> {
    let folder = match file {
        DROID => "fonts/droid-sans-fallback",
        SMILEY => "fonts/smiley-sans",
        NOTO => "photo/fonts/noto-sans-sc",
        _ => "fonts/nanum-gothic",
    };
    let fonts = std::env::var_os("KITION_FONTS_DIR").filter(|dir| !dir.is_empty()).map(PathBuf::from);
    let fonts = fonts.unwrap_or_else(|| PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/../../../../kition-fonts")));
    std::fs::read(fonts.join(folder).join(file)).ok()
}

fn layout(text: &str, family: &str) -> TextLayout {
    let style = CharStyle { font_family: family.into(), font_size: 40.0, ..Default::default() };
    let mut layer = TextLayer { text: text.into(), runs: vec![TextRun { len: text.len(), style }], ..Default::default() };
    layer.sync_summary();
    shared().lock().unwrap().layout(&layer, 72.0)
}

fn faces(family: &str) -> Vec<FaceInfo> {
    shared().lock().unwrap().fonts.faces(family)
}

/// What the layout drew: each glyph with its place.
fn glyphs(layout: &TextLayout) -> Vec<(u32, i32, i32)> {
    layout.glyphs.iter().map(|glyph| (glyph.id, (glyph.x * 8.0).round() as i32, (glyph.y * 8.0).round() as i32)).collect()
}

fn give(file: &str) -> Vec<FaceInfo> {
    let families = package::add(file, bytes(file).unwrap());
    assert!(!families.is_empty(), "{file}");
    assert!(package::add(file, bytes(file).unwrap()).is_empty(), "each file is taken once");
    faces(&families[0])
}

#[test]
fn noto_sans_sc_is_described_as_its_file_is() {
    let Some(file) = bytes(NOTO) else {
        eprintln!("skipping: needs the kition-fonts checkout");
        return;
    };
    assert_eq!(kition_fontbook::packaged::describe(NOTO, &file).unwrap(), package::NOTO_SANS_SC_REGULAR);
}

#[test]
fn type_asks_for_the_file_of_its_font_and_no_other() {
    if [DROID, SMILEY, NOTO, NANUM].iter().any(|file| bytes(file).is_none()) {
        eprintln!("skipping: needs the kition-fonts checkout");
        return;
    }
    let chinese = "永和山水 Report";
    // Every font there, in the order the editor gave them all before a document opened.
    package::as_in_a_page();
    let mut whole = Vec::new();
    for file in [DROID, SMILEY, NOTO, NANUM] {
        whole.push(give(file));
    }
    let eager = [layout(chinese, "Inter"), layout("한국어", "Inter"), layout("风眠", "Smiley Sans"), layout("Report é → ①", "Inter")];
    let families = shared().lock().unwrap().fonts.families();
    assert!(!package::awaits());

    // Before a file came a font is there by name, with the face the file has.
    package::as_in_a_page();
    for face in whole.iter().flatten() {
        let mut told = face.clone();
        told.axes.clear();
        assert_eq!(faces(&face.family), [told], "{}", face.family);
    }
    assert_eq!(shared().lock().unwrap().fonts.families(), families);
    assert!(package::wanted().is_empty(), "listing the fonts asks for none");

    // Latin type needs none of them.
    let latin = layout("Report é", "Inter");
    assert!(!latin.awaits_font && !latin.glyphs.is_empty());
    assert!(package::wanted().is_empty());

    // Chinese in Inter is drawn in Noto Sans SC: only it is asked for, and its characters wait for it.
    let waits = layout(chinese, "Inter");
    assert!(waits.awaits_font);
    assert_eq!(waits.glyphs.len(), " Report".len(), "the Latin is drawn, the Chinese is not");
    assert!(waits.lines[0].x1 > latin.lines[0].x1, "it takes room meanwhile");
    assert_eq!(package::wanted(), [NOTO]);
    give(NOTO);
    assert!(package::wanted().is_empty());
    let came = layout(chinese, "Inter");
    assert!(!came.awaits_font);
    assert_eq!(glyphs(&came), glyphs(&eager[0]));

    // Korean needs NanumGothic, and a family named needs its own file, although Noto Sans SC is here.
    assert!(layout("한국어", "Inter").awaits_font);
    assert_eq!(package::wanted(), [NANUM]);
    assert!(layout("风眠", "Smiley Sans").awaits_font);
    assert_eq!(package::wanted(), [SMILEY, NANUM]);
    give(SMILEY);
    give(NANUM);
    assert_eq!(glyphs(&layout("한국어", "Inter")), glyphs(&eager[1]));
    assert_eq!(glyphs(&layout("风眠", "Smiley Sans")), glyphs(&eager[2]));
    assert_eq!(glyphs(&layout("Report é → ①", "Inter")), glyphs(&eager[3]));
    assert!(package::wanted().is_empty(), "nothing needed Droid Sans Fallback");

    // Before anything is laid out: a command's text and the families it names.
    package::as_in_a_page();
    assert!(package::want_for(["Report", "Inter"]).is_empty());
    assert_eq!(package::want_for(["Smiley Sans", "风眠"]), ["Smiley Sans"], "it has the characters itself");
    assert_eq!(package::want_for(["永和山水", "한국어"]), ["Noto Sans SC", "NanumGothic"]);
    assert_eq!(package::wanted(), [SMILEY, NOTO, NANUM]);

    // A file that could not be read: the next font that has the characters does.
    assert!(package::add(NOTO, Vec::new()).is_empty());
    assert!(!shared().lock().unwrap().fonts.has_family("Noto Sans SC"));
    package::as_in_a_page();
    package::add(NOTO, Vec::new());
    assert!(layout(chinese, "Inter").awaits_font);
    assert_eq!(package::wanted(), [DROID]);
    // One that came as a served font of the Type tool is not asked for again.
    package::came(&["Droid Sans Fallback".into()], bytes(DROID).unwrap().len());
    assert!(package::wanted().is_empty());
}
