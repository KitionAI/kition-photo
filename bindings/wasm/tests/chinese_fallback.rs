//! Regression (`regressions/issue-chinese-fallback-face`): with Noto Sans SC and Droid Sans Fallback both
//! there, Chinese in a font without it is drawn in Noto Sans SC, whichever file came first. A test
//! binary of its own, in one test: the fonts are the process's.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use kition_kit::KitDocument;
use kition_photo_kit::PhotoDocument;
use kition_photo_text::package;
use serde_json::json;

const NOTO: &str = "noto-sans-sc/NotoSansSC-Regular.otf";
const DROID: &str = "droid-sans-fallback/DroidSansFallbackFull.ttf";

/// The image's pixels with Chinese in `family`, black on white.
fn drawn(family: &str) -> Vec<u8> {
    let mut image = PhotoDocument::create("chinese.psd", 300, 90).unwrap();
    let text = json!({ "x": 10, "y": 65, "text": "永和山水", "fontSize": 60, "fontFamily": family, "color": { "rgb": "#000000" } });
    image.execute("text.add", text).unwrap();
    image.render(0.0, 0.0, 1.0, 300, 90).unwrap()
}

#[test]
fn chinese_in_a_latin_font_is_drawn_in_noto_sans_sc() {
    let differ = |one: &[u8], other: &[u8]| one.iter().zip(other).filter(|(a, b)| a.abs_diff(**b) > 64).count();
    for files in [[NOTO, DROID], [DROID, NOTO]] {
        // As in the page, which has no font of the machine.
        kition_photo_kit::fonts_from_package();
        for file in files {
            let path = format!("{}/{file}", kition_kit::resources::FONTS);
            assert!(PhotoDocument::add_package_resource(&path, package::repository_file(file)), "{file}");
        }
        let (latin, noto, droid) = (drawn("Inter"), drawn("Noto Sans SC"), drawn("Droid Sans Fallback"));
        assert!(differ(&latin, &vec![255; latin.len()]) > 1000, "it is drawn");
        assert!(latin == noto, "as with Noto Sans SC named: {} values differ", differ(&latin, &noto));
        // The two faces draw the same characters with other outlines.
        assert!(differ(&latin, &droid) > 400, "and not as Droid Sans Fallback: {} values differ", differ(&latin, &droid));
    }
}
