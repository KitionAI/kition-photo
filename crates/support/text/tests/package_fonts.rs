//! The fonts that are files the kit brings (Kition platform E9c): type asks for the file of the font
//! it is set in and for no other, is not drawn until it came, and is then laid out as with every font
//! there from the start.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use kition_photo_doc::TextLayer;
use kition_photo_doc::text::{CharStyle, TextRun};
use kition_photo_text::{FaceInfo, TextLayout, package, shared};

const DROID: &str = "droid-sans-fallback/DroidSansFallbackFull.ttf";
const SMILEY: &str = "smiley-sans/SmileySans-Oblique.otf";
const NOTO: &str = "noto-sans-sc/NotoSansSC-Regular.otf";
const NANUM: &str = "nanum-gothic/NanumGothic-Regular.ttf";
const MEDIUM: &str = "inter-static/Inter-Medium.ttf";
const SEMI_BOLD: &str = "inter-static/Inter-SemiBold.ttf";
const MONO: &str = "jetbrains-mono-static/JetBrainsMono-Regular.ttf";

/// The fonts are the process's: one test at a time has them.
fn alone() -> std::sync::MutexGuard<'static, ()> {
    static ALONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
    ALONE.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// A file of the kit, from the kition-resources checkout.
fn bytes(file: &str) -> Vec<u8> {
    package::repository_file(file)
}

fn layout(text: &str, family: &str) -> TextLayout {
    layout_at(text, family, 400)
}

fn layout_at(text: &str, family: &str, weight: u16) -> TextLayout {
    let style = CharStyle { font_family: family.into(), font_size: 40.0, weight, ..Default::default() };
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
    let families = package::add(file, bytes(file));
    assert!(!families.is_empty(), "{file}");
    assert!(package::add(file, bytes(file)).is_empty(), "each file is taken once");
    faces(&families[0])
}

#[test]
fn noto_sans_sc_is_described_as_its_file_is() {
    assert_eq!(kition_fontbook::packaged::describe(NOTO, &bytes(NOTO)).unwrap(), kition_fontbook::kition_fonts::NOTO_SANS_SC_REGULAR);
}

#[test]
fn type_asks_for_the_file_of_its_font_and_no_other() {
    let _alone = alone();
    let chinese = "永和山水 Report";
    // Every font there, in the order the editor gave them all before a document opened.
    package::fonts_from_package();
    let mut whole = Vec::new();
    for file in [DROID, SMILEY, NOTO, NANUM] {
        whole.push(give(file));
    }
    let eager = [layout(chinese, "Inter"), layout("한국어", "Inter"), layout("风眠", "Smiley Sans"), layout("Report é → ①", "Inter")];
    let families = shared().lock().unwrap().fonts.families();
    assert!([DROID, SMILEY, NOTO, NANUM].iter().all(|file| package::add(file, bytes(file)).is_empty()), "none of them is to come");

    // Before a file came a font is there by name, with the face the file has.
    package::fonts_from_package();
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
    package::fonts_from_package();
    assert!(package::want_for(["Report", "Inter"]).is_empty());
    assert_eq!(package::want_for(["Smiley Sans", "风眠"]), ["Smiley Sans"], "it has the characters itself");
    assert_eq!(package::want_for(["永和山水", "한국어"]), ["Noto Sans SC", "NanumGothic"]);
    assert_eq!(package::wanted(), [SMILEY, NOTO, NANUM]);

    // A file that could not be read: the next font that has the characters does.
    assert!(package::add(NOTO, Vec::new()).is_empty());
    assert!(!shared().lock().unwrap().fonts.has_family("Noto Sans SC"));
    package::fonts_from_package();
    package::add(NOTO, Vec::new());
    assert!(layout(chinese, "Inter").awaits_font);
    assert_eq!(package::wanted(), [DROID]);
    // One that came as a served font of the Type tool is not asked for again.
    package::came(&["Droid Sans Fallback".into()], &bytes(DROID));
    assert!(package::wanted().is_empty());
}

/// Of a family with several files each is asked for by the type set in it: the one compiled in
/// draws type of the usual weight, and no other.
#[test]
fn type_asks_for_the_file_of_its_weight() {
    let _alone = alone();
    package::fonts_from_package();
    let styles = || faces("Inter").into_iter().map(|face| face.style).collect::<Vec<_>>();
    assert_eq!(styles(), ["Regular", "Medium", "SemiBold"]);
    assert!(!layout_at("Report", "Inter", 400).awaits_font && !layout_at("Report", "Inter", 300).awaits_font);
    assert!(package::wanted().is_empty());
    let waits = layout_at("Report", "Inter", 700);
    assert!(waits.awaits_font && waits.glyphs.is_empty());
    assert_eq!(package::wanted(), [SEMI_BOLD]);
    give(SEMI_BOLD);
    assert_eq!(styles(), ["Regular", "Medium", "SemiBold"], "in the kit's order, whichever came first");
    let came = layout_at("Report", "Inter", 700);
    assert!(!came.awaits_font && came.glyphs.len() == 6);
    assert_ne!(glyphs(&came), glyphs(&layout("Report", "Inter")), "its own widths");
    // Letters another family lacks are drawn in Inter of the type's weight.
    assert!(layout_at("Report", "No Such Family", 500).awaits_font);
    assert_eq!(package::wanted(), [MEDIUM]);
    assert!(layout("0.12", "JetBrains Mono").awaits_font);
    assert_eq!(package::wanted(), [MEDIUM, MONO]);
    give(MONO);
    assert!(!layout("0.12", "JetBrains Mono").awaits_font);

    // Before anything is laid out, by the styles a command sets.
    package::fonts_from_package();
    assert!(package::want_for_styles(["Inter"], [(400, false), (300, false)]).is_empty());
    assert_eq!(package::want_for_styles(["Inter"], [(700, false)]), ["Inter"]);
    assert_eq!(package::want_for(["Inter-Medium", "JetBrains Mono"]), ["Inter", "JetBrains Mono"]);
    assert_eq!(package::wanted(), [MEDIUM, SEMI_BOLD, MONO]);

    // A file that could not be read: the nearest weight that is here draws the type.
    package::fonts_from_package();
    assert!(package::add(SEMI_BOLD, Vec::new()).is_empty());
    assert_eq!(styles(), ["Regular", "Medium"]);
    assert!(layout_at("Report", "Inter", 700).awaits_font);
    assert_eq!(package::wanted(), [MEDIUM]);
    assert!(package::add(MEDIUM, Vec::new()).is_empty());
    assert_eq!(glyphs(&layout_at("Report", "Inter", 700)), glyphs(&layout("Report", "Inter")));
}

/// Type of `family` at `weight`, upright or italic.
fn layout_in(text: &str, family: &str, weight: u16, italic: bool) -> TextLayout {
    let style = CharStyle { font_family: family.into(), font_size: 40.0, weight, italic, ..Default::default() };
    let mut layer = TextLayer { text: text.into(), runs: vec![TextRun { len: text.len(), style }], ..Default::default() };
    layer.sync_summary();
    shared().lock().unwrap().layout(&layer, 72.0)
}

/// Regression (`regressions/issue-type-tool-families`): the families the Type tool offers beside the
/// kit's own are known before a file of theirs came. Type set in one asks for the file of its weight
/// and slant, once, and is told of with the same faces before and after.
#[test]
fn type_in_a_family_of_the_type_tool_asks_for_its_file() {
    let _alone = alone();
    const LATIN: &str = "Hamburg";
    for (family, weight, italic, text, file) in [
        ("Arimo", 400, false, LATIN, "arimo/Arimo-Variable.ttf"),
        ("Arimo", 700, true, LATIN, "arimo/Arimo-Italic-Variable.ttf"),
        ("Carlito", 600, false, LATIN, "carlito/Carlito-Bold.ttf"),
        ("Bricolage Grotesque", 400, false, LATIN, "bricolage-grotesque/BricolageGrotesque-Variable.ttf"),
        ("Lora", 700, false, LATIN, "lora/Lora-Variable.ttf"),
        ("Tinos", 400, false, LATIN, "tinos/Tinos-Regular.ttf"),
        ("Tinos", 700, true, LATIN, "tinos/Tinos-BoldItalic.ttf"),
        ("Caladea", 400, true, LATIN, "caladea/Caladea-Italic.ttf"),
        ("Cousine", 700, false, LATIN, "cousine/Cousine-Bold.ttf"),
        ("Ma Shan Zheng", 400, false, "永和山水", "ma-shan-zheng/MaShanZheng-Regular.ttf"),
        ("Shippori Mincho", 400, false, "永和山水", "shippori-mincho/ShipporiMincho-Regular.ttf"),
        ("BIZ UDMincho", 400, false, "永和山水", "biz-udmincho/BIZUDMincho-Regular.ttf"),
        ("BIZ UDPGothic", 400, false, "永和山水", "biz-udpgothic/BIZUDPGothic-Regular.ttf"),
        ("Noto Sans Arabic", 700, false, "سلام", "noto-sans-arabic/NotoSansArabic-Variable.ttf"),
        // Arabic in a font without it.
        ("Inter", 400, false, "سلام", "noto-sans-arabic/NotoSansArabic-Variable.ttf"),
    ] {
        package::fonts_from_package();
        assert!(shared().lock().unwrap().fonts.families().iter().any(|known| known == family), "{family}");
        let told = faces(family);
        assert!(package::wanted().is_empty(), "listing {family} asks for no file");
        let waits = layout_in(text, family, weight, italic);
        assert!(waits.awaits_font && waits.glyphs.is_empty(), "{family}");
        assert_eq!(package::wanted(), [file], "{family} at {weight}");
        give(file);
        assert_eq!(faces(family), told, "{family} has the faces it was told with");
        let came = layout_in(text, family, weight, italic);
        assert!(!came.awaits_font && !came.glyphs.is_empty() && came.glyphs.iter().all(|glyph| glyph.id != 0), "{family}");
        assert!(package::wanted().is_empty(), "{file} is not asked for again");
        if text == LATIN {
            assert_ne!(glyphs(&came), glyphs(&layout_in(text, "Inter", 400, false)), "{family} has its own letters");
        }
    }
}
