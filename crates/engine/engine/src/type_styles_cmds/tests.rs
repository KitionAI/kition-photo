use super::*;

fn session(text: &str) -> (Session, u64) {
    let mut s = Session::new();
    s.execute("file.new", json!({"width": 400, "height": 200, "background": "transparent"})).unwrap();
    let r = s.execute("text.add", json!({"x": 10, "y": 50, "text": text, "fontSize": 12})).unwrap();
    (s, r["layer"].as_u64().unwrap())
}

fn layer(s: &Session, id: u64) -> TextLayer {
    text_of(&s.active().unwrap().doc, LayerId(id)).unwrap().clone()
}

fn run_at(t: &TextLayer, ci: usize) -> CharStyle {
    let b = byte_at(&t.text, ci);
    let mut at = 0;
    for r in t.char_runs() {
        if b < at + r.len {
            return r.style;
        }
        at += r.len;
    }
    t.char_runs().last().unwrap().style.clone()
}

#[test]
fn character_style_lifecycle() {
    let (mut s, id) = session("Hello world");
    let r = s.execute("text.characterStyle.new", json!({"attrs": {"fontSize": 30, "underline": true}, "fromSelection": false})).unwrap();
    let cs = r["id"].as_u64().unwrap();
    assert_eq!(r["name"], "Character Style 1");
    let l = s.execute("text.characterStyle.list", json!({})).unwrap();
    assert_eq!(l["styles"][0]["name"], "None");
    assert_eq!(l["styles"][1]["attrs"], json!({"fontSize": 30, "underline": true}));

    // Apply to "world": its runs take the style; "Hello " keeps None.
    s.execute("text.characterStyle.apply", json!({"id": cs, "layer": id, "range": [6, 11]})).unwrap();
    let t = layer(&s, id);
    let w = run_at(&t, 7);
    assert_eq!((w.font_size, w.underline, w.style_sheet), (30.0, true, Some(cs as u32)));
    assert_eq!(run_at(&t, 0).style_sheet, None);
    let cur = s.execute("text.characterStyle.list", json!({"layer": id, "range": [6, 11]})).unwrap()["current"].clone();
    assert_eq!((cur["character"].as_u64(), cur["characterOverride"].as_bool()), (Some(cs), Some(false)));

    // A local change is an override ("+"); redefining the style changes other text too.
    s.execute("text.setStyle", json!({"layer": id, "range": [6, 8], "italic": true})).unwrap();
    let cur = s.execute("text.characterStyle.list", json!({"layer": id, "range": [6, 8]})).unwrap()["current"].clone();
    assert_eq!(cur["characterOverride"], true);
    s.execute("text.characterStyle.set", json!({"id": cs, "attrs": {"fontSize": 40.0}})).unwrap();
    let t = layer(&s, id);
    assert_eq!((run_at(&t, 6).font_size, run_at(&t, 6).italic), (40.0, true));
    assert_eq!((run_at(&t, 9).font_size, run_at(&t, 9).italic), (40.0, false));
    assert_eq!(run_at(&t, 0).font_size, 12.0);

    // Clear Override drops the italic but keeps the style.
    s.execute("text.characterStyle.clearOverride", json!({"layer": id, "range": [6, 11]})).unwrap();
    let t = layer(&s, id);
    assert!(!run_at(&t, 6).italic);
    assert_eq!(run_at(&t, 6).style_sheet, Some(cs as u32));

    // Rename, duplicate, delete (text keeps its look).
    s.execute("text.characterStyle.rename", json!({"id": cs, "name": "Emphasis"})).unwrap();
    let d = s.execute("text.characterStyle.duplicate", json!({"id": cs})).unwrap();
    assert_eq!(d["name"], "Emphasis copy");
    s.execute("text.characterStyle.delete", json!({"id": cs})).unwrap();
    let t = layer(&s, id);
    assert_eq!((run_at(&t, 7).font_size, run_at(&t, 7).style_sheet), (40.0, None));
    let l = s.execute("text.characterStyle.list", json!({})).unwrap();
    assert_eq!(l["styles"].as_array().unwrap().len(), 2);

    // Each command is one undo step.
    s.execute("edit.undo", json!({})).unwrap();
    assert_eq!(run_at(&layer(&s, id), 7).style_sheet, Some(cs as u32));
}

#[test]
fn new_style_from_selection_and_redefine() {
    let (mut s, id) = session("Title");
    s.execute("text.setStyle", json!({"layer": id, "fontSize": 48, "color": {"rgb": "#ff0000"}})).unwrap();
    let r = s.execute("text.characterStyle.new", json!({"layer": id, "apply": true})).unwrap();
    let cs = r["id"].as_u64().unwrap() as u32;
    let st = s.active().unwrap().doc.text_styles.char_style(cs).unwrap().clone();
    assert_eq!(st.attrs.get("fontSize"), Some(&json!(48)));
    assert_eq!(run_at(&layer(&s, id), 0).style_sheet, Some(cs));
    // Change the text, then redefine the style from it: no override remains.
    s.execute("text.setStyle", json!({"layer": id, "fontSize": 60})).unwrap();
    s.execute("text.characterStyle.redefine", json!({"layer": id})).unwrap();
    let cur = s.execute("text.characterStyle.list", json!({"layer": id})).unwrap()["current"].clone();
    assert_eq!((cur["character"].as_u64(), cur["characterOverride"].as_bool()), (Some(u64::from(cs)), Some(false)));
    assert_eq!(s.active().unwrap().doc.text_styles.char_style(cs).unwrap().attrs.get("fontSize"), Some(&json!(60)));
}

#[test]
fn paragraph_styles_and_basic_paragraph() {
    let (mut s, id) = session("One\nTwo");
    // A fresh layer is Basic Paragraph with no paragraph override.
    let cur = s.execute("text.paragraphStyle.list", json!({"layer": id})).unwrap()["current"].clone();
    assert_eq!((cur["paragraph"].as_u64(), cur["paragraphOverride"].as_bool()), (Some(0), Some(false)));
    let r = s
        .execute(
            "text.paragraphStyle.new",
            json!({"name": "Head", "fromSelection": false, "attrs": {"align": "center", "fontSize": 24, "weight": 700}}),
        )
        .unwrap();
    let ps = r["id"].as_u64().unwrap() as u32;
    s.execute("text.paragraphStyle.apply", json!({"id": ps, "layer": id, "range": [0, 1]})).unwrap();
    let t = layer(&s, id);
    let p = t.paragraph_runs();
    assert_eq!(p[0].style.style_sheet, Some(ps));
    assert_eq!(p[0].style.align, kition_photo_doc::text::TextAlign::Center);
    assert_eq!(p.last().unwrap().style.style_sheet, None);
    // The first paragraph's characters are on the style's basis.
    assert_eq!((run_at(&t, 0).font_size, run_at(&t, 0).weight), (24.0, 700));
    assert_eq!(run_at(&t, 5).font_size, 12.0);
    // Redefining Basic Paragraph moves the second paragraph only.
    s.execute("text.paragraphStyle.set", json!({"id": 0, "attrs": {"spaceBefore": 6}})).unwrap();
    let t = layer(&s, id);
    let p = t.paragraph_runs();
    assert_eq!(p.last().unwrap().style.space_before, 6.0);
    assert_eq!(p[0].style.space_before, 6.0, "Head inherits Basic Paragraph for unset attributes");
    // Basic Paragraph can't be deleted or renamed; bad ids and attributes are rejected.
    assert!(s.execute("text.paragraphStyle.delete", json!({"id": 0})).is_err());
    assert!(s.execute("text.paragraphStyle.rename", json!({"id": 0, "name": "x"})).is_err());
    assert!(s.execute("text.characterStyle.apply", json!({"id": 99})).is_err());
    assert!(s.execute("text.characterStyle.new", json!({"attrs": {"bogus": 1}})).is_err());
    assert!(s.execute("text.characterStyle.new", json!({"attrs": {"fontSize": "big"}})).is_err());
    // Delete keeps the look.
    s.execute("text.paragraphStyle.delete", json!({"id": ps})).unwrap();
    let t = layer(&s, id);
    assert_eq!(t.paragraph_runs()[0].style.align, kition_photo_doc::text::TextAlign::Center);
    assert_eq!(t.paragraph_runs()[0].style.style_sheet, None);
}

/// A character style is not made without what was asked of it: `align` is a paragraph's.
#[test]
fn a_character_style_refuses_paragraph_attributes() {
    let (mut s, _) = session("ab");
    let before = s.active().unwrap().doc.text_styles.clone();
    for attrs in [json!({"fontSize": 36, "align": "center"}), json!({"align": "center"}), json!({"spaceBefore": 6})] {
        for from_selection in [true, false] {
            let error = s.execute("text.characterStyle.new", json!({"fromSelection": from_selection, "attrs": attrs})).unwrap_err();
            assert!(error.to_string().contains("character styles have no paragraph attributes"), "{attrs}: {error}");
        }
    }
    assert_eq!(s.active().unwrap().doc.text_styles, before, "nothing was made");
    // The description of each names what it takes.
    let described = |id: &str| crate::commands::find(id).unwrap().params;
    for id in ["text.characterStyle.new", "text.characterStyle.set"] {
        assert!(!described(id).contains("align"), "{id}: {}", described(id));
    }
    for id in ["text.paragraphStyle.new", "text.paragraphStyle.set"] {
        assert!(described(id).contains("\"align\":\"center\""), "{id}: {}", described(id));
    }
}

#[test]
fn styles_survive_typing_and_save() {
    let (mut s, id) = session("ab");
    let r = s.execute("text.characterStyle.new", json!({"attrs": {"fontSize": 20}, "fromSelection": false})).unwrap();
    let cs = r["id"].as_u64().unwrap() as u32;
    s.execute("text.characterStyle.apply", json!({"id": cs, "layer": id})).unwrap();
    // Typed text inherits the run (and its style reference).
    s.execute("text.edit", json!({"layer": id, "replace": {"start": 2, "end": 2, "text": "cd"}})).unwrap();
    let t = layer(&s, id);
    assert_eq!(run_at(&t, 3).style_sheet, Some(cs));
    // .kphoto round trip keeps the styles and references.
    let doc = s.active().unwrap().doc.clone();
    let bytes = crate::kition_photo_bridge::save_document(&doc).unwrap();
    let back = crate::kition_photo_bridge::open_document(&bytes).unwrap();
    assert_eq!(back.text_styles, doc.text_styles);
    let LayerContent::Text(t2) = &back.walk().into_iter().find(|(_, _, l)| matches!(l.content, LayerContent::Text(_))).unwrap().2.content else {
        panic!()
    };
    assert_eq!(run_at(t2, 0).style_sheet, Some(cs));
}

#[test]
fn disabled_states() {
    let mut s = Session::new();
    assert!(!s.is_enabled("text.characterStyle.new"));
    s.execute("file.new", json!({"width": 10, "height": 10})).unwrap();
    assert!(s.is_enabled("text.characterStyle.new"));
    assert!(!s.is_enabled("text.characterStyle.apply"));
    assert!(s.execute("text.characterStyle.list", json!({})).unwrap()["current"].is_null());
}

#[test]
fn shared_attribute_names_accept_both_spellings() {
    let (mut s, _) = session("x");
    let r = s
        .execute("text.characterStyle.new", json!({"fromSelection": false, "attrs": {"color": {"rgb": "#ff0000"}, "caps": "all", "kerning": "Off"}}))
        .unwrap();
    let id = r["id"].as_u64().unwrap() as u32;
    let st = s.active().unwrap().doc.text_styles.resolve_char(None, Some(id), FAMILY);
    assert_eq!(st.color.to_rgb(), [1.0, 0.0, 0.0]);
    assert_eq!(st.caps, kition_photo_doc::text::Caps::AllCaps);
    assert_eq!(st.kerning, kition_photo_doc::text::Kerning::Off);
    let r = s.execute("text.paragraphStyle.new", json!({"fromSelection": false, "attrs": {"align": "center", "direction": "rtl"}})).unwrap();
    let p = s.active().unwrap().doc.text_styles.resolve_para(Some(r["id"].as_u64().unwrap() as u32));
    assert_eq!((p.align, p.direction), (kition_photo_doc::text::TextAlign::Center, kition_photo_doc::text::TextDirection::Rtl));
}

#[test]
fn exhausted_style_ids_return_errors_without_history_changes() {
    let (mut s, _) = session("x");
    let mut doc = (*s.active().unwrap().doc).clone();
    doc.text_styles.character.push(CharacterStyleDef { id: u32::MAX, name: "Max".into(), ..Default::default() });
    doc.text_styles.paragraph.push(ParagraphStyleDef { id: u32::MAX, name: "Max".into(), ..Default::default() });
    s.active_mut().unwrap().doc = std::sync::Arc::new(doc);
    let past = s.active().unwrap().history.past_len();
    let revision = s.active().unwrap().revision;

    assert!(
        s.execute("text.characterStyle.new", json!({"fromSelection": false})).unwrap_err().to_string().contains("character style id space exhausted")
    );
    assert!(
        s.execute("text.characterStyle.duplicate", json!({"id": u32::MAX})).unwrap_err().to_string().contains("character style id space exhausted")
    );
    assert!(
        s.execute("text.paragraphStyle.new", json!({"fromSelection": false})).unwrap_err().to_string().contains("paragraph style id space exhausted")
    );
    assert!(
        s.execute("text.paragraphStyle.duplicate", json!({"id": u32::MAX})).unwrap_err().to_string().contains("paragraph style id space exhausted")
    );
    assert_eq!(s.active().unwrap().history.past_len(), past);
    assert_eq!(s.active().unwrap().revision, revision);
    assert_eq!(s.active().unwrap().doc.text_styles.next_char_id(), None);
    assert_eq!(s.active().unwrap().doc.text_styles.next_para_id(), None);
}
