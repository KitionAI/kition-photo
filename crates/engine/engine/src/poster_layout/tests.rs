use super::*;
use kition_photo_color::{ColorMode, SampleType};
use kition_photo_geom::Size;

mod cover;
mod goldens;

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

fn compose(doc: &mut Document, p: &Value, subject: Rect, free: Rect) -> Result<Value> {
    let poster = Poster::read(doc, p)?;
    let rows = poster.place(doc, &Frame { layout: "full-bleed", subject, subjects: vec![subject], free, tagline: None })?;
    apply(doc, &poster.settings, "full-bleed", subject, rows)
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
    let first_size = ty(doc, "title").font_size;
    let bytes = kition_photo_io::export(doc, "scene.psd", &Default::default()).unwrap().bytes;
    let mut back = kition_photo_io::import("scene.psd", &bytes).unwrap().document;
    compose(&mut back, &json!({"emphasis":1.3,"tagline":"等下一班列车"}), SUBJECT, FREE).unwrap();
    assert_eq!(ids, (group(&back).id, child(&back, "title").id, child(&back, "subtitle").id, child(&back, "date").id));
    assert!(ty(&back, "title").font_size >= first_size * 1.2);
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
        assert!(ink.intersect(&SUBJECT.inflate(16)).is_empty());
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
    let bytes = crate::kition_photo_bridge::save_document(doc).unwrap();
    let back = crate::kition_photo_bridge::open_document(&bytes).unwrap();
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
        let layout = engine.layout(t, doc.resolution_dpi);
        let asset = kition_photo_text::KITION_FONTS.iter().find(|f| f.family == family).unwrap();
        assert!(!layout.glyphs.is_empty());
        assert!(layout.glyphs.iter().all(|g| g.id != 0 && layout.faces[g.face as usize].font.data.as_ref() == asset.bytes));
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
    for params in [json!({"emphasis":"big"}), json!({"title":""}), json!({"style":"unknown"}), json!({"subtitle":4}), json!({"layout":"other"})] {
        assert!(compose(&mut doc, &params, SUBJECT, FREE).is_err());
        assert_eq!(doc.layers, before);
    }
    assert!(compose(&mut doc, &json!({"credits":"All hands"}), FREE, FREE).is_err());
    assert_eq!(doc.layers, before);
}

#[test]
fn short_titles_are_measured_by_script() {
    assert!(short_title("Midnight at Sea"));
    assert!(short_title("星光穿过静静海湾。"));
    assert!(!short_title("The Lighthouse at Midnight"));
    assert!(!short_title("星光穿过静静的海湾。"));
}

#[test]
fn display_title_fills_safe_width_and_grows_with_supporting_copy() {
    let mut doc = scene(false);
    doc.size = Size::new(1080, 1440);
    let free = Rect::new(0, 720, 1080, 1440);
    let subject = Rect::new(760, 200, 1050, 710);
    let args = json!({"title":"星光海岸。","subtitle":"穿过夜色，遇见温柔海风。","date":"12.03","credits":"Coastal Studio"});
    let safe_width = safe_area(&doc).width() as f32;
    compose(&mut doc, &args, subject, free).unwrap();
    let title = ty(&doc, "title");
    let first = title.font_size;
    let width = title.cache.as_ref().unwrap().content_bounds().width() as f32 / safe_width;
    assert!((0.70..=0.85).contains(&width), "ink occupies {width:.3} of safe width");
    compose(&mut doc, &json!({"emphasis":1.25,"tagline":"潮汐为你而来"}), subject, free).unwrap();
    let title = ty(&doc, "title");
    assert!(title.font_size >= first * 1.20);
    let mut engine = kition_photo_text::shared().lock().unwrap();
    assert_eq!(engine.layout(title, doc.resolution_dpi).lines.len(), 1);
    let mut previous = title;
    for key in ["subtitle", "date", "credits"] {
        let next = ty(&doc, key);
        assert!(previous.font_size > next.font_size);
        assert!(previous.cache.as_ref().unwrap().content_bounds().y1 <= next.cache.as_ref().unwrap().content_bounds().y0);
        previous = next;
    }
}

#[test]
fn short_latin_and_cjk_titles_fit_one_line_in_a_narrow_field() {
    let mut doc = scene(false);
    for (text, single) in [("海岸的\n灯火", "海岸的灯火"), ("Waiting for\nMidnight", "Waiting for Midnight")] {
        compose(&mut doc, &json!({"title":text,"subtitle":"A night at the northern lighthouse station"}), SUBJECT, Rect::new(0, 0, 196, 320))
            .unwrap();
        let mut engine = kition_photo_text::shared().lock().unwrap();
        let t = ty(&doc, "title");
        assert_eq!(t.text, single);
        assert_eq!(engine.layout(t, doc.resolution_dpi).lines.len(), 1);
        let sub = engine.layout(ty(&doc, "subtitle"), doc.resolution_dpi);
        let longest = sub.lines.iter().map(|l| l.x1 - l.x0).fold(0., f32::max);
        assert!(sub.lines.iter().all(|l| l.x1 - l.x0 >= 0.62 * longest));
    }
}
