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

fn poster() -> Session {
    let mut s = image();
    s.execute("text.posterLayout", json!({"title":"Sky"})).unwrap();
    s
}

fn add(s: &mut Session, x: i32, y: i32, color: &str) -> LayerId {
    LayerId(
        s.execute("text.add", json!({"text": "Title", "x": x, "y": y, "fontSize": 18, "color": {"rgb": color}})).unwrap()["layer"].as_u64().unwrap(),
    )
}

fn report(s: &Session) -> Vec<Diagnostic> {
    let mut found = Found::default();
    inspect(&s.active().unwrap().doc, || Some((vec![Rect::new(60, 42, 140, 95)], Rect::new(10, 105, 190, 150))), &mut found);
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
    s.execute("edit.fill", json!({"color": {"rgb": "#111111"}})).unwrap();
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
        let mut s = poster();
        let id = add(&mut s, x, y, "#000000");
        apply(warning(&report(&s), code, id), &mut s);
        assert!(report(&s).iter().all(|d| d.target != on(id.0)), "{:?}", report(&s));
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

fn reopen(s: &Session) -> Session {
    let bytes = kition_photo_io::export(&s.active().unwrap().doc, "poster.psd", &Default::default()).unwrap().bytes;
    let mut reopened = Session::new();
    reopened.add_document(kition_photo_io::import("poster.psd", &bytes).unwrap().document, None);
    reopened
}

#[test]
fn reopened_psd_checks_source_pixels_even_when_addressed_by_uuid() {
    let mut s = image();
    let bytes = kition_photo_io::export(&s.active().unwrap().doc, "original.png", &Default::default()).unwrap().bytes;
    let id = LayerId(
        s.execute("file.placeEmbedded", json!({"name":"original.png","data":kition_photo_paint::tile::b64_encode(&bytes)})).unwrap()["layer"]
            .as_u64()
            .unwrap(),
    );
    s.execute("edit.transform", json!({"layer":id.0,"matrix":[2,0,0,2,-100,-80]})).unwrap();
    let mut back = reopen(&s);
    let LayerContent::Smart(obj) = &back.active().unwrap().doc.layer(id).unwrap().content else { panic!() };
    assert!(matches!(&obj.source, SmartSource::Linked{path} if !path.contains('.')));
    let d = warning(&crate::check::check_document(&back.active().unwrap().doc), "photo.upscaled-photo", id);
    assert!(d.message.contains("2.00×"));
    apply(d, &mut back);
    assert!(report(&reopen(&back)).iter().all(|d| d.code != "photo.upscaled-photo"));
}

#[test]
fn distinguishes_a_severe_poster_crop_from_upscaling() {
    let mut source = Session::new();
    source.execute("file.new", json!({"width":320,"height":180,"background":"black"})).unwrap();
    let bytes = kition_photo_io::export(&source.active().unwrap().doc, "horizon.png", &Default::default()).unwrap().bytes;
    let mut s = Session::new();
    s.execute("file.new", json!({"width":180,"height":240,"background":"black"})).unwrap();
    let id = LayerId(
        s.execute("file.placeEmbedded", json!({"name":"horizon.png","data":kition_photo_paint::tile::b64_encode(&bytes)})).unwrap()["layer"]
            .as_u64()
            .unwrap(),
    );
    s.execute("text.posterLayout", json!({"title":"Low tide", "layout":"fullBleed"})).unwrap();
    let forced = crate::check::check_document(&s.active().unwrap().doc);
    assert!(forced.iter().all(|d| d.code != "photo.severe-poster-crop"));
    let doc = std::sync::Arc::make_mut(&mut s.active_mut().unwrap().doc);
    doc.layer_mut(id).unwrap().psd_blocks.retain(|(k, _)| k != b"kFrm");
    let mut back = reopen(&s);
    let ds = crate::check::check_document(&back.active().unwrap().doc);
    assert!(ds.iter().all(|d| d.code != "photo.upscaled-photo"));
    apply(warning(&ds, "photo.severe-poster-crop", id), &mut back);
    assert!(
        crate::check::check_document(&back.active().unwrap().doc)
            .iter()
            .all(|d| d.code != "photo.severe-poster-crop" && d.code != "photo.hard-edged-scrim")
    );
}

#[test]
fn clearance_includes_the_transformed_paragraph_box_and_uses_the_short_edge() {
    let mut s = poster();
    let id = LayerId(
        s.execute("text.add", json!({"text":"I", "frame":{"x":14,"y":48,"width":42,"height":20},"fontSize":12,"color":{"rgb": "#111111"}})).unwrap()
            ["layer"]
            .as_u64()
            .unwrap(),
    );
    let d = warning(&report(&s), "photo.text-subject-gap", id);
    assert!(d.message.contains("7 px"));
    apply(d, &mut s);
    assert!(report(&s).iter().all(|d| d.code != "photo.text-subject-gap" || d.target != on(id.0)));
    s.execute("text.edit", json!({"layer":id.0,"frame":{"x":14,"y":48,"width":39,"height":20}})).unwrap();
    assert!(report(&s).iter().all(|d| d.code != "photo.text-subject-gap" || d.target != on(id.0)));
}

#[test]
fn ordinary_image_with_type_next_to_or_over_a_subject_skips_subject_checks() {
    let mut s = image();
    s.execute("select.rect", json!({"x":60,"y":42,"width":80,"height":53})).unwrap();
    s.execute("edit.fill", json!({"color":{"rgb": "#1f4e8c"}})).unwrap();
    s.execute("edit.deselectAll", json!({})).unwrap();
    s.execute("text.add", json!({"text":"I","frame":{"x":14,"y":48,"width":42,"height":20},"fontSize":12})).unwrap();
    add(&mut s, 65, 77, "#ffffff");

    let doc = &s.active().unwrap().doc;
    assert!(!poster_frame::areas(doc).unwrap().subject.is_empty());
    let ds = crate::check::check_document(doc);
    assert!(ds.iter().all(|d| !matches!(d.code.as_str(), "photo.text-subject-gap" | "photo.text-over-subject")), "{ds:?}");
}

#[test]
fn rectangular_backdrop_must_be_visible_and_behind_type() {
    for (kind, rect, above, color, flagged) in [
        ("rectangle", [15, 15, 130, 70], false, "#111111", true),
        ("ellipse", [15, 15, 130, 70], false, "#111111", false),
        ("rectangle", [0, 0, 200, 70], false, "#111111", false),
        ("rectangle", [15, 15, 130, 70], true, "#111111", false),
        ("rectangle", [15, 15, 130, 70], false, "#ffffff", false),
        ("rectangle", [15, 90, 130, 50], false, "#111111", false),
    ] {
        let mut s = image();
        if above {
            add(&mut s, 38, 50, "#eeeeee");
        }
        let id = LayerId(
            s.execute(
                "shape.add",
                json!({"kind":kind,"frame": {"x": rect[0], "y": rect[1], "width": rect[2], "height": rect[3]},"fill":{"rgb": color}}),
            )
            .unwrap()["layer"]
                .as_u64()
                .unwrap(),
        );
        if !above {
            add(&mut s, 38, 50, "#eeeeee");
        }
        let mut back = reopen(&s);
        let ds = report(&back);
        assert_eq!(ds.iter().any(|d| d.code == "photo.hard-edged-scrim"), flagged, "{kind} {rect:?}: {ds:?}");
        if flagged {
            apply(warning(&ds, "photo.hard-edged-scrim", id), &mut back);
            assert!(report(&back).iter().all(|d| d.code != "photo.hard-edged-scrim"));
        }
    }
}

/// What colours the lettering is part of it: an overlay effect or a layer clipped to the type is measured
/// against what lies behind, not against itself, and recolouring the type under it is no repair.
#[test]
fn lettering_painted_by_an_overlay_or_a_clipped_layer_is_measured_as_it_shows() {
    for (own, shown, flagged) in [("#ffffff", "#000000", false), ("#000000", "#ffffff", true)] {
        for paint in ["color", "gradient", "clipped"] {
            let mut s = image();
            let id = add(&mut s, 38, 50, own);
            match paint {
                "color" => s.execute("layer.layerStyle.colorOverlay", json!({"layer": id.0, "color": {"rgb": shown}})).map(|_| ()).unwrap(),
                "gradient" => s
                    .execute("layer.layerStyle.gradientOverlay", json!({"layer": id.0, "from": {"rgb": shown}, "to": {"rgb": shown}}))
                    .map(|_| ())
                    .unwrap(),
                _ => {
                    let fill = s.execute("layer.newFillLayer.solidColor", json!({"color": {"rgb": shown}})).unwrap()["layer"].clone();
                    s.execute("layer.setProps", json!({"layer": fill, "clipped": true})).unwrap();
                }
            }
            let ds = report(&reopen(&s));
            let found = ds.iter().find(|d| d.code == "photo.text-low-contrast");
            assert_eq!(found.is_some(), flagged, "{own} type shown {shown} by {paint}: {ds:?}");
            assert!(found.is_none_or(|d| d.fix.is_none()), "{paint}: {ds:?}");
        }
    }
}

/// An outline that lettering stands out from is what it is read by, and the shaded side of a bevel is not
/// its colour. An outline that is switched off, or close to the lettering's colour, changes nothing.
#[test]
fn lettering_with_an_outline_or_a_bevel_is_measured_by_its_own_colour() {
    for (what, own, effect, flagged) in [
        ("no outline", "#ffd23f", None, true),
        ("a dark outline", "#ffd23f", Some(("stroke", json!({"width": 3, "position": "outside", "color": {"rgb": "#111111"}}))), false),
        (
            "an outline switched off",
            "#ffd23f",
            Some(("stroke", json!({"width": 3, "position": "outside", "color": {"rgb": "#111111"}, "hidden": true}))),
            true,
        ),
        ("a pale outline", "#ffd23f", Some(("stroke", json!({"width": 3, "position": "outside", "color": {"rgb": "#fff6d8"}}))), true),
        ("a bevel on dark type", "#333333", Some(("bevelEmboss", json!({"style": "innerBevel", "size": 8, "depth": 1.8}))), false),
        ("a bevel on pale type", "#ffd23f", Some(("bevelEmboss", json!({"style": "innerBevel", "size": 8, "depth": 1.8}))), true),
    ] {
        let mut s = image();
        let id = add(&mut s, 38, 50, own);
        if let Some((kind, mut effect)) = effect {
            effect["layer"] = json!(id.0);
            s.execute(&format!("layer.layerStyle.{kind}"), effect).unwrap();
        }
        let ds = report(&reopen(&s));
        assert_eq!(ds.iter().any(|d| d.code == "photo.text-low-contrast"), flagged, "{what}: {ds:?}");
    }
}

/// A card or a button behind type is a panel with an edge of its own (rounded corners, a stroke, a
/// shadow), not a scrim whose edge was meant to disappear; an effect that is switched off draws
/// no edge.
#[test]
fn a_panel_with_a_drawn_edge_is_no_scrim() {
    for (what, extra, effect, flagged) in [
        ("rounded corners", json!({"kind": "roundedRectangle", "radii": 8}), None, false),
        ("a stroke", json!({"stroke": {"width": 2, "paint": {"rgb": "#ffffff"}}}), None, false),
        ("a drop shadow", json!({}), Some(json!({"distance": 4, "size": 8})), false),
        ("a drop shadow switched off", json!({}), Some(json!({"distance": 4, "size": 8, "hidden": true})), true),
        ("a plain rectangle", json!({}), None, true),
    ] {
        let mut s = image();
        let mut shape = json!({"kind": "rectangle", "frame": {"x": 15, "y": 15, "width": 130, "height": 70}, "fill": {"rgb": "#111111"}});
        shape.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
        let id = s.execute("shape.add", shape).unwrap()["layer"].as_u64().unwrap();
        if let Some(mut effect) = effect {
            effect["layer"] = json!(id);
            s.execute("layer.layerStyle.dropShadow", effect).unwrap();
        }
        add(&mut s, 38, 50, "#eeeeee");
        let ds = report(&reopen(&s));
        assert_eq!(ds.iter().any(|d| d.code == "photo.hard-edged-scrim"), flagged, "{what}: {ds:?}");
    }
}

#[test]
fn detects_a_local_mask_with_baked_short_fades_and_a_flat_core() {
    use kition_photo_color::Color;
    use kition_photo_doc::{LayerFill, LayerMask};
    let mut s = image();
    let mut mask = LayerMask::hide_all();
    for i in 0..8 {
        mask.surface.fill_rect(Rect::new(10 + i, 12 + i, 154 - i, 92 - i), &[0.6 * (i + 1) as f32 / 8.]);
    }
    let id = s
        .edit("Add backing", |doc, active| {
            let mut backing = Layer::new("Contrast", LayerContent::Fill(LayerFill::Solid(Color::BLACK)));
            backing.mask = Some(mask);
            let id = doc.insert_new(*active, backing);
            *active = Some(id);
            Ok(id)
        })
        .unwrap();
    add(&mut s, 42, 48, "#ffffff");
    let mut back = reopen(&s);
    let d = warning(&report(&back), "photo.hard-edged-scrim", id);
    apply(d, &mut back);
    assert!(report(&back).iter().all(|d| d.code != "photo.hard-edged-scrim"));
}

#[test]
fn reopening_wrapped_short_title_and_weak_hierarchy_offers_reflow() {
    let mut s = image();
    let poster = s.execute("text.posterLayout", json!({"title":"Red moon","subtitle":"A film"})).unwrap();
    let id = LayerId(poster["layers"].as_array().unwrap().iter().find(|l| l["role"] == "title").unwrap()["layer"].as_u64().unwrap());
    s.execute("text.edit", json!({"layer":id.0,"text":"Red\nmoon"})).unwrap();
    s.execute("text.setStyle", json!({"layer":id.0,"fontSize":3})).unwrap();
    let mut back = reopen(&s);
    let ds = crate::check::check_document(&back.active().unwrap().doc);
    let w = warning(&ds, "photo.short-title-wrapped", id);
    assert_eq!(warning(&ds, "photo.weak-title-hierarchy", id).fix, w.fix);
    apply(w, &mut back);
    let ds = crate::check::check_document(&back.active().unwrap().doc);
    assert!(ds.iter().all(|d| d.code != "photo.short-title-wrapped" && d.code != "photo.weak-title-hierarchy"), "{ds:?}");
}

#[test]
fn recorded_title_growth_survives_both_formats_and_has_a_reflow_fix() {
    let mut s = image();
    s.execute("text.posterLayout", json!({"title":"Sky", "layout":"band"})).unwrap();
    let result = s.execute("text.posterLayout", json!({"emphasis":1.25})).unwrap();
    let id = LayerId(result["layers"].as_array().unwrap().iter().find(|l| l["role"] == "title").unwrap()["layer"].as_u64().unwrap());
    assert!(crate::check::check_document(&s.active().unwrap().doc).iter().all(|d| d.code != "photo.insufficient-title-growth"));
    s.execute("text.setStyle", json!({"layer":id.0, "fontSize":9})).unwrap();
    let doc = &s.active().unwrap().doc;
    let bundle = crate::kition_photo_bridge::save_document(doc).unwrap();
    let mut from_bundle = Session::new();
    from_bundle.add_document(crate::kition_photo_bridge::open_document(&bundle).unwrap(), None);
    for mut back in [from_bundle, reopen(&s)] {
        apply(warning(&crate::check::check_document(&back.active().unwrap().doc), "photo.insufficient-title-growth", id), &mut back);
        assert!(crate::check::check_document(&back.active().unwrap().doc).iter().all(|d| d.code != "photo.insufficient-title-growth"));
    }
}

#[test]
fn painted_rectangles_are_reported_only_when_they_reach_the_composite() {
    let mut s = image();
    let panel = |s: &mut Session, color| {
        let id = LayerId(s.execute("layer.new.layer", json!({"name":"Painted panel"})).unwrap()["layer"].as_u64().unwrap());
        s.execute("select.rect", json!({"x":15,"y":15,"width":125,"height":65})).unwrap();
        s.execute("edit.fill", json!({"color":{"rgb": color}})).unwrap();
        s.execute("edit.deselectAll", json!({})).unwrap();
        id
    };
    let covered = panel(&mut s, "#505050");
    let visible = panel(&mut s, "#151515");
    add(&mut s, 38, 50, "#eeeeee");
    let findings = report(&reopen(&s));
    warning(&findings, "photo.hard-edged-scrim", visible);
    assert!(!findings.iter().any(|d| d.code == "photo.hard-edged-scrim" && d.target == on(covered.0)));
}

#[test]
fn both_subjects_survive_full_bleed_and_text_can_use_the_space_between_them() {
    let mut s = image();
    for (x, color) in [(20, "#2e3658"), (154, "#574763")] {
        s.execute("select.rect", json!({"x":x,"y":38,"width":26,"height":122})).unwrap();
        s.execute("edit.fill", json!({"color":{"rgb": color}})).unwrap();
    }
    s.execute("edit.deselectAll", json!({})).unwrap();
    let frame = s.execute("image.reframe", json!({"layout":"fullBleed"})).unwrap();
    assert_eq!(frame["layout"], "fullBleed");
    assert_eq!(frame["scale"], 1.);
    assert_eq!(frame["subjectAreas"].as_array().unwrap().len(), 2);
    // The corresponding portrait crop cannot retain both subjects.
    assert!(s.execute("image.reframe", json!({"layout":"fullBleed","aspect":"9:16"})).is_err());
    // An empty poster group opts the document into design diagnostics.
    let mut group = Layer::group("Layout", vec![]);
    group.psd_blocks.push((*b"kPst", std::sync::Arc::new(b"{}".to_vec())));
    std::sync::Arc::make_mut(&mut s.active_mut().unwrap().doc).layers.push(group);
    let left = add(&mut s, 22, 81, "#ffffff");
    let right = add(&mut s, 151, 81, "#ffffff");
    let middle = add(&mut s, 75, 81, "#333333");
    let s = reopen(&s);
    let doc = &s.active().unwrap().doc;
    let regions = poster_frame::areas(doc).unwrap().subjects;
    assert!(regions.iter().any(|r| r.contains(30, 152)));
    assert!(regions.iter().any(|r| r.contains(164, 152)));
    let ds = crate::check::check_document(doc);
    for id in [left, right] {
        warning(&ds, "photo.text-over-subject", id);
    }
    assert!(ds.iter().all(|d| d.target != on(middle.0) || !matches!(d.code.as_str(), "photo.text-over-subject" | "photo.text-subject-gap")));
}
