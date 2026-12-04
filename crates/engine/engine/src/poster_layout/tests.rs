use super::*;
use kition_photo_color::{ColorMode, SampleType};
use kition_photo_geom::Size;

const FREE: Rect = Rect::new(0, 0, 400, 320);
const SUBJECT: Rect = Rect::new(120, 330, 370, 530);

fn scene(striped: bool) -> Document {
    let mut doc = Document::new("Night watch", Size::new(400, 560), ColorMode::Rgb, SampleType::U8);
    doc.resolution_dpi = 144.0;
    let mut layer = Layer::raster("night-watch.png", doc.pixel_format());
    if let LayerContent::Raster(s) = &mut layer.content {
        s.fill_rect(doc.bounds(), &[0.08, 0.13, 0.24, 1.0]);
        if striped {
            for x in (0..400).step_by(12) {
                s.fill_rect(Rect::new(x, 0, x + 6, 560), &[0.94, 0.98, 1.0, 1.0]);
            }
        }
    }
    doc.layers.push(layer);
    doc
}

fn group(doc: &Document) -> &Layer {
    doc.layers.iter().find(|l| is_poster(l)).unwrap()
}

fn child<'a>(doc: &'a Document, key: &str) -> &'a Layer {
    group(doc).children().unwrap().iter().find(|l| role(l) == Some(key)).unwrap()
}

fn ty<'a>(doc: &'a Document, key: &str) -> &'a TextLayer {
    match &child(doc, key).content {
        LayerContent::Text(t) => t,
        _ => panic!("expected editable {key}"),
    }
}

#[test]
fn revised_poster_after_psd_reopen_keeps_identity_copy_and_measured_bounds() {
    let mut session = Session::new();
    session.add_document(scene(false), None);
    let args = json!({"title":"月光来信", "subtitle":"Letters after dark", "date":"12.03", "style":"editorial"});
    session.edit("Poster layout", |doc, _| compose(doc, &args, SUBJECT, FREE)).unwrap();
    let doc = &session.active().unwrap().doc;
    let ids = (group(doc).id, child(doc, "title").id, child(doc, "subtitle").id, child(doc, "date").id);
    let first_size = ty(doc, "title").size_pt;
    let bytes = kition_photo_io::export(doc, "scene.psd", &Default::default()).unwrap().bytes;
    let mut back = kition_photo_io::import("scene.psd", &bytes).unwrap().document;
    compose(&mut back, &json!({"emphasis":1.3,"tagline":"等下一班列车"}), SUBJECT, FREE).unwrap();
    assert_eq!(ids, (group(&back).id, child(&back, "title").id, child(&back, "subtitle").id, child(&back, "date").id));
    assert!(ty(&back, "title").size_pt > first_size);
    assert_eq!(ty(&back, "title").text, "月光来信");
    assert_eq!(ty(&back, "subtitle").text, "Letters after dark");
    assert_eq!(ty(&back, "tagline").text, "等下一班列车");
    assert_eq!(ty(&back, "date").text, "12.03");
    let safe = safe_area(&back);
    let mut occupied = Vec::new();
    for key in ["title", "subtitle", "tagline", "date"] {
        let t = ty(&back, key);
        let ink = t.cache.as_ref().unwrap().content_bounds();
        assert!(!ink.is_empty() && safe.contains_rect(&ink) && FREE.contains_rect(&ink));
        assert!(ink.intersect(&SUBJECT).is_empty());
        assert!(occupied.iter().all(|r| ink.intersect(r).is_empty()));
        assert!(t.psd_raw.is_some());
        occupied.push(ink);
    }
    let before = ty(&back, "title").clone();
    compose(&mut back, &json!({}), SUBJECT, FREE).unwrap();
    assert_eq!(ty(&back, "title"), &before);
}

#[test]
fn scrim_is_conditional_and_survives_a_psd_round_trip() {
    for stripes in [false, true] {
        let mut doc = scene(stripes);
        compose(&mut doc, &json!({"title":"Signal"}), SUBJECT, FREE).unwrap();
        let bytes = kition_photo_io::export(&doc, "signal.psd", &Default::default()).unwrap().bytes;
        let back = kition_photo_io::import("signal.psd", &bytes).unwrap().document;
        let scrim = group(&back).children().unwrap().iter().find(|l| role(l) == Some("scrim"));
        assert_eq!(scrim.is_some(), stripes);
        if let Some(l) = scrim {
            assert!(matches!(l.content, LayerContent::Fill(_)));
            let t = ty(&back, "title");
            let rect = t.cache.as_ref().unwrap().content_bounds();
            let mut under = back.clone();
            under.layer_mut(child(&back, "title").id).unwrap().visible = false;
            for bg in kition_photo_compose::render(&under, rect).px {
                assert!(palette::contrast(t.color.to_rgb(), [bg[0], bg[1], bg[2]]) >= 4.5);
            }
            assert_eq!(kition_photo_compose::render(&under, SUBJECT).px, kition_photo_compose::render(&scene(true), SUBJECT).px);
        }
    }
}

#[test]
fn kphoto_and_undo_preserve_existing_children_and_user_names() {
    let mut s = Session::new();
    s.add_document(scene(false), None);
    layout(&mut s, &json!({"title":"Night watch","credits":"North studio","date":"12.03"})).unwrap();
    let doc = &s.active().unwrap().doc;
    let gid = group(doc).id;
    let tid = child(doc, "title").id;
    let cid = child(doc, "credits").id;
    let did = child(doc, "date").id;
    s.edit("Rename title", |doc, _| {
        doc.layer_mut(tid).unwrap().name = "Premiere".into();
        Ok(())
    })
    .unwrap();
    layout(&mut s, &json!({"date":"","emphasis":1.2})).unwrap();
    let doc = &s.active().unwrap().doc;
    let bytes = kition_photo_format::save_to_bytes(doc, &Default::default()).unwrap();
    let back = kition_photo_format::load_from_bytes(&bytes).unwrap();
    assert_eq!(group(&back).id, gid);
    assert_eq!(child(&back, "title").id, tid);
    assert_eq!(child(&back, "title").name, "Premiere");
    assert_eq!(child(&back, "credits").id, cid);
    assert_eq!(ty(&back, "credits").text, "North studio");
    assert!(back.layer(did).is_none());
    assert!(s.undo());
    let doc = &s.active().unwrap().doc;
    assert_eq!(child(doc, "date").id, did);
    assert_eq!(child(doc, "title").name, "Premiere");
}

#[test]
fn mixed_wrapped_title_keeps_words_punctuation_and_editable_copy() {
    let mut doc = scene(false);
    let text = "星河尽头的信号，Midnight Express 星河微光。";
    let area = Rect::new(0, 0, 330, 515);
    compose(&mut doc, &json!({"title":text}), Rect::new(280, 0, 400, 510), area).unwrap();
    let t = ty(&doc, "title");
    assert_eq!(t.text, text);
    let lines = kition_photo_text::shared().lock().unwrap().layout(t, doc.resolution_dpi).lines;
    assert!(lines.len() > 1);
    let pieces = lines.iter().map(|l| t.text[l.range.clone()].trim()).collect::<Vec<_>>();
    assert!(pieces.iter().any(|s| s.contains("Midnight")));
    assert!(pieces.iter().any(|s| s.contains("Express")));
    assert!(pieces.iter().all(|s| s.chars().count() > 1 && !s.starts_with(['，', '。'])));
    let rect = t.cache.as_ref().unwrap().content_bounds();
    assert!(rect.x1 <= 280 && safe_area(&doc).contains_rect(&rect));
}

// A synthetic coastal dusk. No external source pixels are needed to reproduce the export.
#[test]
fn coastal_poster_png() {
    let mut doc = scene(false);
    let raster = doc.layers[0].surface_mut().unwrap();
    for y in 0..560 {
        let distance = (y as f32 - 365.0).abs() / 365.0;
        let glow = (1.0 - distance).clamp(0.0, 1.0).powi(3);
        let c = if y < 365 {
            [0.11 + 0.63 * glow, 0.20 + 0.26 * glow, 0.37 + 0.13 * glow, 1.0]
        } else {
            [0.10 + 0.12 * glow, 0.17 + 0.15 * glow, 0.26 + 0.17 * glow, 1.0]
        };
        raster.fill_rect(Rect::new(0, y, 400, y + 1), &c);
    }
    for x in 0..400 {
        let ridge = 526 - x / 5 - (x - 210).max(0) / 3;
        raster.fill_rect(Rect::new(x, ridge, x + 1, 560), &[0.065, 0.106, 0.15, 1.0]);
    }
    let args = json!({"title":"Tidal Atlas","date":"12   /   03","subtitle":"Studies from the coast","style":"cinematic"});
    compose(&mut doc, &args, SUBJECT, FREE).unwrap();
    let psd = kition_photo_io::export(&doc, "atlas.psd", &Default::default()).unwrap().bytes;
    let reopened = kition_photo_io::import("atlas.psd", &psd).unwrap().document;
    let png = kition_photo_io::export(&reopened, "atlas.png", &Default::default()).unwrap().bytes;
    let actual = kition_photo_codecs::decode(&png).unwrap();
    let expected =
        kition_photo_codecs::decode(include_bytes!("../../../../../cases/photo.poster.layout/editable-poster/expected/coastal.COMPOSITE.KITION.png"))
            .unwrap();
    assert_eq!((actual.width(), actual.height()), (expected.width(), expected.height()));
    let actual = actual.to_rgba8();
    let expected = expected.to_rgba8();
    let max_delta = actual.iter().zip(expected).map(|(a, b)| a.abs_diff(b)).max().unwrap();
    assert!(max_delta <= 2, "largest channel difference from coastal.png: {max_delta}");
}

#[test]
fn embedded_poster_faces_shape_cjk_without_missing_glyphs() {
    if !kition_photo_text::KITION_FONTS.iter().any(|f| f.family == "Noto Sans SC") {
        return;
    }
    let mut doc = scene(false);
    compose(&mut doc, &json!({"title":"海边的钟声","subtitle":"从灯塔到海湾"}), SUBJECT, FREE).unwrap();
    let mut engine = kition_photo_text::shared().lock().unwrap();
    for (key, family) in [("title", "Smiley Sans"), ("subtitle", "Noto Sans SC")] {
        let t = ty(&doc, key);
        assert_eq!(t.font_family, family);
        assert!(engine.layout(t, doc.resolution_dpi).glyphs.iter().all(|g| g.id != 0));
    }
}

#[test]
fn embedded_and_raster_backdrops_get_identical_layout_and_contrast() {
    use kition_photo_doc::{Affine, ObjectLayer, SmartSource};
    let mut raster = scene(true);
    let mut embedded = raster.clone();
    let bytes = kition_photo_io::export(&raster, "frame.png", &Default::default()).unwrap().bytes;
    let cache = raster.layers[0].surface().cloned();
    let source = SmartSource::Embedded { file_name: "frame.png".into(), bytes: Arc::new(bytes) };
    embedded.layers[0].content = LayerContent::Smart(ObjectLayer::new(source, Affine::IDENTITY, cache));
    let args = json!({"title":"High tide","style":"minimal"});
    for doc in [&mut raster, &mut embedded] {
        compose(doc, &args, SUBJECT, FREE).unwrap();
    }
    assert_eq!(ty(&raster, "title"), ty(&embedded, "title"));
    assert_eq!(child(&raster, "scrim").mask, child(&embedded, "scrim").mask);
}

#[test]
fn invalid_revisions_leave_the_existing_group_intact() {
    let mut doc = scene(false);
    compose(&mut doc, &json!({"title":"After midnight","style":"minimal"}), SUBJECT, FREE).unwrap();
    let before = doc.layers.clone();
    for params in [json!({"emphasis":"big"}), json!({"title":""}), json!({"style":"unknown"}), json!({"subtitle":4})] {
        assert!(compose(&mut doc, &params, SUBJECT, FREE).is_err());
        assert_eq!(doc.layers, before);
    }
    assert!(compose(&mut doc, &json!({"credits":"All hands"}), FREE, FREE).is_err());
    assert_eq!(doc.layers, before);
}
