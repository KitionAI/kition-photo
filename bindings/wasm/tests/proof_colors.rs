//! View › Proof Colors, its Proof Setup and Gamut Warning change what the canvas shows, and only
//! that (feature `photo.color.management`, case `regressions/issue-proof-colors-on-canvas`): the
//! rows answered that they were on, and the picture stayed as it was.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing, clippy::panic)]

use kition_kit::KitDocument;
use kition_photo_kit::PhotoDocument;
use serde_json::json;

/// A picture filled with a green no press can print.
fn green() -> PhotoDocument {
    let mut doc = PhotoDocument::create("Green.kphoto", 16, 16).unwrap();
    doc.execute("edit.selectAll", json!({})).unwrap();
    doc.execute("edit.fill", json!({ "color": { "rgb": "#00c040" } })).unwrap();
    doc.execute("edit.deselectAll", json!({})).unwrap();
    doc
}

/// The first pixel the canvas draws, the same whole, enlarged, and asked for as an area.
fn shown(doc: &PhotoDocument) -> [u8; 4] {
    let whole = doc.render(0.0, 0.0, 1.0, 16, 16).unwrap();
    assert_eq!(doc.render(0.0, 0.0, 4.0, 16, 16).unwrap()[..4], whole[..4], "enlarged");
    assert_eq!(doc.render_area(0, 0, 8, 8, 8, 8).unwrap()[..4], whole[..4], "an area");
    whole[..4].try_into().unwrap()
}

const PLAIN: [u8; 4] = [0, 0xc0, 0x40, 255];

#[test]
fn proof_colors_change_the_canvas_and_nothing_else() {
    let mut doc = green();
    assert_eq!(shown(&doc), PLAIN);
    let (file, drawn) = (doc.save(Some("Green.kphoto")).unwrap(), doc.execute("file.render", json!({})).unwrap());
    doc.execute("view.proofColors", json!({})).unwrap();
    let proofed = shown(&doc);
    assert!(proofed[0] > 20 && proofed[3] == 255, "the printed green is duller: {proofed:?}");
    assert_eq!(doc.save(Some("Green.kphoto")).unwrap(), file, "the file is as it was");
    assert_eq!(doc.execute("file.render", json!({})).unwrap(), drawn, "and so is a render of it");
    doc.execute("view.proofColors", json!({})).unwrap();
    assert_eq!(shown(&doc), PLAIN, "off again");
}

#[test]
fn every_proof_setup_row_shows_its_own_picture() {
    let mut seen = vec![PLAIN];
    for row in
        ["workingCyanPlate", "workingBlackPlate", "workingCmyPlate", "legacyMacintoshRgb", "colorBlindnessProtanopia", "colorBlindnessDeuteranopia"]
    {
        let mut doc = green();
        doc.execute(&format!("view.proofSetup.{row}"), json!({})).unwrap();
        let pixel = shown(&doc);
        assert!(!seen.contains(&pixel), "{row}: {pixel:?} is shown already in {seen:?}");
        seen.push(pixel);
    }
    // Magenta and yellow differ from the picture too; a plate is shown in gray.
    for row in ["workingMagentaPlate", "workingYellowPlate"] {
        let mut doc = green();
        doc.execute(&format!("view.proofSetup.{row}"), json!({})).unwrap();
        let pixel = shown(&doc);
        assert!(pixel[0].abs_diff(pixel[1]) < 4 && pixel[1].abs_diff(pixel[2]) < 4, "{row}: {pixel:?}");
    }
}

#[test]
fn gamut_warning_marks_what_the_proof_cannot_print() {
    let mut doc = green();
    let answer = doc.execute("view.gamutWarning", json!({})).unwrap();
    assert_eq!(answer["on"], true);
    assert_eq!(shown(&doc), [0x80, 0x80, 0x80, 255], "the warning's gray");
    // Its colour and how much it covers are the person's (Transparency & Gamut).
    doc.execute("prefs.set", json!({ "path": "transparencyAndGamut.gamutWarningColor", "value": { "rgb": "#ff00ff" } })).unwrap();
    assert_eq!(shown(&doc), [0xff, 0, 0xff, 255], "the colour chosen");
    doc.execute("prefs.set", json!({ "path": "transparencyAndGamut.gamutWarningOpacity", "value": 50 })).unwrap();
    let half = shown(&doc);
    assert!((100..200).contains(&half[0]) && (40..140).contains(&half[1]), "half of it: {half:?}");
    // A colour the press can print stays as it is.
    doc.execute("edit.selectAll", json!({})).unwrap();
    doc.execute("edit.fill", json!({ "color": { "rgb": "#9a8a80" } })).unwrap();
    let kept = shown(&doc);
    assert!(kept[0].abs_diff(0x9a) < 3 && kept[1].abs_diff(0x8a) < 3 && kept[2].abs_diff(0x80) < 3, "{kept:?}");
}
