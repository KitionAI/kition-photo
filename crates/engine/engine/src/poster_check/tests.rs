use super::*;
use crate::Session;
use crate::check::{Fonts, check_fonts};
use kition_photo_doc::LayerId;
use serde_json::Value;

fn image() -> Session {
    let mut s = Session::new();
    s.execute("file.new", json!({"width": 200, "height": 160, "background": "white"})).unwrap();
    s
}

fn add(s: &mut Session, x: i32, y: i32, color: &str) -> LayerId {
    LayerId(s.execute("text.add", json!({"text": "Title", "x": x, "y": y, "size": 18, "color": color})).unwrap()["layer"].as_u64().unwrap())
}

fn report(s: &Session) -> Vec<Diagnostic> {
    let mut found = Found::default();
    inspect(&s.active().unwrap().doc, || Some((Rect::new(60, 42, 140, 95), Rect::new(10, 105, 190, 150))), &mut found);
    found.finish()
}

fn warning(ds: &[Diagnostic], code: &str, id: LayerId) -> Diagnostic {
    ds.iter().find(|d| d.code == code && d.target == super::super::on(id.0)).unwrap_or_else(|| panic!("{code} missing from {ds:?}")).clone()
}

fn apply(d: Diagnostic, s: &mut Session) {
    let f = d.fix.unwrap();
    s.execute(&f.command, f.params.unwrap_or_else(|| json!({}))).unwrap();
}

#[test]
fn contrast_uses_the_rendered_backdrop_and_offers_a_working_recolor() {
    let mut s = image();
    s.execute("select.rect", json!({"x": 5, "y": 5, "width": 140, "height": 90})).unwrap();
    s.execute("edit.fill", json!({"color": "#111111"})).unwrap();
    s.execute("edit.deselectAll", json!({})).unwrap();
    let id = add(&mut s, 18, 35, "#111111");
    apply(warning(&report(&s), "photo.text-low-contrast", id), &mut s);
    assert!(report(&s).iter().all(|d| d.code != "photo.text-low-contrast"));
    // Changing the backdrop under the same white lettering changes the result.
    s.execute("text.edit", json!({"layer":id.0, "move":[0,100]})).unwrap();
    warning(&report(&s), "photo.text-low-contrast", id);
}

#[test]
fn clipped_safe_and_subject_fixes_move_the_ink_and_preserve_copy() {
    for (x, y, code) in [(-12, 40, "photo.text-clipped"), (0, 40, "photo.text-outside-safe-area"), (65, 77, "photo.text-over-subject")] {
        let mut s = image();
        let id = add(&mut s, x, y, "#000000");
        apply(warning(&report(&s), code, id), &mut s);
        assert!(report(&s).is_empty(), "{:?}", report(&s));
        let LayerContent::Text(t) = &s.active().unwrap().doc.layer(id).unwrap().content else { panic!() };
        assert_eq!(t.text, "Title");
    }
}

#[test]
fn ignores_type_in_a_hidden_parent() {
    let mut s = image();
    add(&mut s, 1, 30, "#ffffff");
    let doc = std::sync::Arc::make_mut(&mut s.active_mut().unwrap().doc);
    let mut group = Layer::group("Hidden", vec![doc.layers.pop().unwrap()]);
    group.visible = false;
    doc.layers.push(group);
    assert!(report(&s).is_empty());
}

#[test]
fn upscaled_photo_has_a_working_centered_transform_fix() {
    let mut s = image();
    let bytes = kition_photo_io::export(&s.active().unwrap().doc, "synthetic.png", &Default::default()).unwrap().bytes;
    let data = kition_photo_paint::tile::b64_encode(&bytes);
    let placed = s.execute("file.placeEmbedded", json!({"name":"synthetic.png","data":data})).unwrap();
    let id = LayerId(placed["layer"].as_u64().unwrap());
    s.execute("edit.transform", json!({"layer":id.0,"matrix":[0,2,-2,0,260,-120]})).unwrap();
    apply(warning(&report(&s), "photo.upscaled-photo", id), &mut s);
    assert!(report(&s).is_empty());
    let LayerContent::Smart(obj) = &s.active().unwrap().doc.layer(id).unwrap().content else { panic!() };
    assert!((obj.transform.m[1] - 1.5).abs() < 1e-6);
}

#[test]
fn missing_glyph_fix_targets_the_range_when_a_display_font_covers_it() {
    struct TestFonts;
    impl Fonts for TestFonts {
        fn has_family(&mut self, _: &str) -> bool {
            true
        }
        fn missing(&mut self, family: &str, text: &str) -> Vec<char> {
            text.chars().filter(|&c| family != "Noto Sans SC" && c == '晨').collect()
        }
    }
    let mut s = image();
    let id = add(&mut s, 20, 40, "#000000");
    s.execute("text.edit", json!({"layer":id.0, "text":"A晨B"})).unwrap();
    let ds = check_fonts(&s.active().unwrap().doc, &mut TestFonts);
    let d = warning(&ds, "photo.font-substituted", id);
    assert!(d.message.contains("U+6668"));
    assert_eq!(d.fix.as_ref().and_then(|f| f.params.as_ref()).and_then(|p| p.get("range")), Some(&Value::from([1, 2])));
    apply(d, &mut s);
    assert!(!check_fonts(&s.active().unwrap().doc, &mut TestFonts).iter().any(|d| d.code == "photo.font-substituted"));
}

#[test]
fn faded_black_type_is_fixed_by_restoring_opacity() {
    let mut s = image();
    let id = add(&mut s, 20, 32, "#000000");
    s.execute("layer.setProps", json!({"layer":id.0,"opacity":0.1})).unwrap();
    let diagnostic = warning(&report(&s), "photo.text-low-contrast", id);
    assert_eq!(diagnostic.fix.as_ref().unwrap().command, "layer.setProps");
    apply(diagnostic, &mut s);
    assert!(report(&s).is_empty());
}

#[test]
fn renamed_managed_type_reflows_existing_copy() {
    let mut s = image();
    let id = add(&mut s, 0, 30, "#ffffff");
    let doc = std::sync::Arc::make_mut(&mut s.active_mut().unwrap().doc);
    let mut title = doc.layers.pop().unwrap();
    title.name = "Renamed type".into();
    title.psd_blocks.push((*b"kRol", std::sync::Arc::new(b"title".to_vec())));
    let mut group = Layer::group("Renamed group", vec![title]);
    group.psd_blocks.push((*b"kPst", std::sync::Arc::new(br#"{"style":"cinematic","emphasis":1.25}"#.to_vec())));
    doc.layers.push(group);
    for code in ["photo.text-low-contrast", "photo.text-outside-safe-area"] {
        let d = warning(&crate::check::check_document(doc), code, id);
        let fix = d.fix.unwrap();
        assert_eq!(fix.command, "text.posterLayout");
        assert_eq!(fix.params, Some(json!({})));
    }
}
