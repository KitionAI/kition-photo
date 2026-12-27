//! Regression (`regressions/issue-computer-fonts`): type is set in the fonts installed where the host
//! runs. The kit names the families of its type, takes the files the host lends (engine contract
//! E9b), draws the type again with no history step, and lists what the host can lend. A test binary
//! of its own, in one test: lent fonts are the process's.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use kition_fontbook::testing::{TestFont, collection};
use kition_kit::KitDocument;
use kition_kit::fonts::{FontFamilyEntry, FontFile, FontUse};
use kition_photo_kit::PhotoDocument;
use kition_photo_text::package;
use serde_json::{Value, json};

const NOTO: &str = "fonts/noto-sans-sc/NotoSansSC-Regular.otf";

fn font(font_family: &str, weight: u16, italic: bool) -> FontUse {
    FontUse { font_family: font_family.into(), weight: Some(weight), italic: Some(italic) }
}

fn type_in(font_family: &str, content: &str, y: u32) -> Value {
    json!({ "x": 10, "y": y, "text": content, "fontSize": 40, "fontFamily": font_family, "color": { "rgb": "#000000" } })
}

fn image(name: &str) -> PhotoDocument {
    PhotoDocument::create(name, 600, 300).unwrap()
}

fn pixels(image: &PhotoDocument) -> Vec<u8> {
    image.render(0.0, 0.0, 1.0, 600, 300).unwrap()
}

/// The pixels of an image whose one type layer is `content` in `font_family`, drawn now.
fn drawn_now(font_family: &str, content: &str) -> Vec<u8> {
    let mut doc = image("now.kphoto");
    doc.execute("text.add", type_in(font_family, content, 100)).unwrap();
    pixels(&doc)
}

fn steps(image: &PhotoDocument) -> usize {
    image.inspect().unwrap()["history"].as_array().unwrap().len()
}

fn families(image: &mut PhotoDocument) -> Vec<Value> {
    image.execute("text.fonts", json!({})).unwrap()["families"].as_array().unwrap().clone()
}

/// The names of the faces `text.fonts` lists of a family.
fn styles(image: &mut PhotoDocument, font_family: &str) -> Vec<Value> {
    let faces = image.execute("text.fonts", json!({ "fontFamily": font_family })).unwrap();
    faces["faces"].as_array().unwrap().iter().map(|face| face["fontStyle"].clone()).collect()
}

#[test]
fn type_is_set_in_the_fonts_the_host_lends() {
    package::fonts_from_package();
    let mut doc = image("lent.kphoto");
    assert!(doc.font_families().is_empty());

    // The families the type names, each with its weights and slants, in a file opened again too.
    doc.execute("text.add", type_in("测试宋体", "中文标题 Q1", 80)).unwrap();
    let mut heavy = type_in("Test Sans", "Report", 160);
    heavy["fontStyle"] = json!("Bold Italic");
    doc.execute("text.add", heavy.clone()).unwrap();
    let named = [font("测试宋体", 400, false), font("Test Sans", 700, true)];
    assert!(named.iter().all(|font| doc.font_families().contains(font)), "{:?}", doc.font_families());
    let saved = PhotoDocument::open("lent.kphoto", &doc.save(None).unwrap()).unwrap();
    assert!(named.iter().all(|font| saved.font_families().contains(font)), "{:?}", saved.font_families());

    // The fonts a command measures its type with, before it runs.
    assert!(doc.command_fonts("text.add", &heavy).contains(&named[1]));
    assert_eq!(doc.command_fonts("text.fonts", &json!({ "fontFamily": "Test Sans" })), [FontUse::family("Test Sans")], "every face, to list them");
    let plain = image("plain.kphoto");
    assert!(plain.command_fonts("text.add", &type_in("Inter", "Report", 80)).is_empty(), "the kit has it");
    assert!(plain.command_fonts("paint.stroke", &json!({ "points": [[0, 0, 1]] })).is_empty());

    // What the host has is there to choose before type names it.
    let entry = |name: &str, local_name: Option<&str>| FontFamilyEntry {
        font_family: name.into(),
        local_names: local_name.map(str::to_owned).into_iter().collect(),
    };
    PhotoDocument::set_font_families(&[entry("Test Song", Some("测试宋体")), entry("Test Sans", None), entry("Tinos", None)]);
    let offered = families(&mut doc);
    assert!(offered.contains(&json!("Test Song")) && offered.contains(&json!("Test Sans")), "{offered:?}");
    // A face an image names as `TestSong` is asked for by the name the host lists.
    assert!(doc.command_fonts("text.setStyle", &json!({ "fontFamily": "TestSong" })).contains(&font("Test Song", 400, false)));

    // One face of a collection, found by its Chinese name.
    let elsewhere = [("Inter", "Report 0"), ("No Such Family", "Report 0")].map(|(family, text)| drawn_now(family, text));
    let before = pixels(&doc);
    let (before_steps, revision) = (steps(&doc), doc.revision());
    let song = collection(&[TestFont::new("Test Hei"), TestFont::new("Test Song").named("测试宋体").chars("中文标题")]);
    let sans = TestFont::new("Test Sans").style("Bold Italic", 700, true).build();
    let tinos = TestFont::new("Tinos").build();
    let lend = || {
        let file = |bytes: &Vec<u8>, indices| FontFile { bytes: bytes.clone(), indices };
        vec![file(&song, vec![1]), file(&sans, vec![]), file(&tinos, vec![])]
    };
    assert_eq!(PhotoDocument::add_fonts(lend()), 3);
    assert_eq!(PhotoDocument::add_fonts(lend()), 0, "lent again");
    doc.resources_came();

    // Type drawn before its font came is drawn again in it, once and with no history step.
    assert!(doc.revision() > revision, "the canvas draws it anew");
    let after = pixels(&doc);
    assert!(after != before, "the type is drawn in the lent fonts");
    assert_eq!(steps(&doc), before_steps);
    let revision = doc.revision();
    doc.resources_came();
    assert_eq!(doc.revision(), revision, "nothing waits any more");

    // A family the host did not list is listed once a face of it is lent. The type of others is left
    // alone, and a loan made again after the redraw adds nothing.
    let kai = || vec![FontFile { bytes: TestFont::new("Test Kai").build(), indices: vec![] }];
    let listed = |doc: &mut PhotoDocument| families(doc).iter().filter(|family| **family == json!("Test Kai")).count();
    assert_eq!(listed(&mut doc), 0);
    assert_eq!(PhotoDocument::add_fonts(kai()), 1);
    assert_eq!(listed(&mut doc), 1);
    let revision = doc.revision();
    assert_eq!((PhotoDocument::add_fonts(lend()), PhotoDocument::add_fonts(kai())), (0, 0), "lent again");
    doc.resources_came();
    assert_eq!(doc.revision(), revision);
    assert_eq!(listed(&mut doc), 1);
    let mut anew = image("anew.kphoto");
    anew.execute("text.add", type_in("Test Song", "中文标题 Q1", 80)).unwrap();
    anew.execute("text.add", heavy).unwrap();
    assert!(pixels(&anew) == after, "as if the fonts had been there, by either name");

    // The faces are listed as they are, and one the host did not lend is not there.
    assert_eq!(styles(&mut doc, "Test Sans"), [json!("Bold Italic")]);
    assert!(!families(&mut doc).contains(&json!("Test Hei")));
    let substituted = doc.check().into_iter().any(|found| found.code == "photo.font-substituted");
    assert!(!substituted, "every family is there");

    // A lent font draws no other type.
    assert!(elsewhere == [("Inter", "Report 0"), ("No Such Family", "Report 0")].map(|(family, text)| drawn_now(family, text)));

    // It goes before the kit's own of the same name, whose file is not asked for.
    package::fonts_from_package();
    assert_eq!(styles(&mut doc, "Tinos"), [json!("Regular")]);
    let mut own = image("own.kphoto");
    own.execute("text.add", type_in("Tinos", "Report", 80)).unwrap();
    assert!(own.package_resources().is_empty(), "{:?}", own.package_resources());
    // A character it lacks is drawn with the kit's.
    own.execute("text.add", type_in("Tinos", "永和", 160)).unwrap();
    assert_eq!(own.package_resources(), [NOTO]);
}
