use super::*;
use kition_photo_color::{Color, ColorMode, SampleType};
use kition_photo_doc::{LayerFill, LayerMask};

fn document(size: Size) -> Document {
    Document::new("Field study", size, ColorMode::Rgb, SampleType::U8)
}

// A source with two distinct edges and an off-centre subject makes cache-only crops detectable.
fn synthetic_photo(size: Size) -> (Vec<u8>, Document) {
    let mut source = document(size);
    let mut surface = Surface::new(source.pixel_format());
    surface.fill_rect(source.bounds(), &[0.16, 0.25, 0.34, 1.]);
    let (w, h) = (size.width as i32, size.height as i32);
    surface.fill_rect(Rect::new(3 * w / 4, h / 2, 7 * w / 8, 3 * h / 4), &[0.95, 0.45, 0.05, 1.]);
    surface.fill_rect(Rect::new(0, 0, 3, h), &[0.2, 0.25, 0.34, 1.]);
    source.layers.push(Layer::new("Coastal light", LayerContent::Raster(surface)));
    let png = kition_photo_io::export(&source, "coastal.png", &Default::default()).unwrap().bytes;
    (png, source)
}

fn smart(doc: &Document) -> &ObjectLayer {
    let LayerContent::Smart(obj) = &photo_layer(doc).unwrap().content else { panic!("embedded photograph") };
    obj
}

#[test]
fn band_keeps_the_source_and_editable_field_through_native_and_psd_reflow() {
    let (bytes, _) = synthetic_photo(Size::new(192, 108));
    let mut session = Session::new();
    session.add_document(document(Size::new(108, 144)), None);
    crate::file_cmds::place_bytes(&mut session, "coastal.png", bytes.clone(), None, &json!({"cover":true})).unwrap();
    // The original cover trims the left edge. Band needs to recover it from the embedded source.
    let original = &session.active().unwrap().doc;
    let psd = kition_photo_io::export(original, "cover.psd", &Default::default()).unwrap().bytes;
    let mut doc = kition_photo_io::import("cover.psd", &psd).unwrap().document;
    let frame = prepare(&mut doc, None).unwrap();
    assert_eq!(frame.layout, "band");
    let transform = smart(&doc).transform;
    assert!((transform.m[0] - 108. / 192.).abs() < 1e-6);
    let photo = smart(&doc).cache.as_ref().unwrap().content_bounds();
    let upper = frame.tagline.unwrap();
    assert_eq!((photo.x0, photo.x1), (0, 108));
    assert!((42..=53).contains(&((photo.y0 + photo.y1) / 2)), "{photo:?}");
    assert_eq!((upper.y1, frame.free.y0), (photo.y0, photo.y1));
    assert!(frame.free.height() > 2 * upper.height());
    assert!(frame.subject.contains(87, photo.y0 + 38));
    assert!(doc.bounds().inflate(-4).contains_rect(&frame.subject));
    let expected = kition_photo_compose::flatten(&doc);
    for name in ["coast.kphoto", "coast.psd"] {
        let mut back = if name.ends_with(".psd") {
            let file = kition_photo_io::export(&doc, name, &Default::default()).unwrap().bytes;
            kition_photo_io::import(name, &file).unwrap().document
        } else {
            let file = crate::kition_photo_bridge::save_document(&doc).unwrap();
            crate::kition_photo_bridge::open_document(&file).unwrap()
        };
        let (source_name, embedded) = object_layer_cmds::embedded_source_bytes(&back.metadata, &smart(&back).source).unwrap();
        assert_eq!(source_name, "coastal.png");
        assert_eq!(*embedded, bytes);
        assert_eq!(smart(&back).transform, transform);
        let overlay = band::field(&back, photo_layer(&back).unwrap().id).unwrap();
        assert!(matches!(overlay.content, LayerContent::Fill(LayerFill::Gradient { .. })));
        let mask = overlay.mask.as_ref().unwrap();
        let x = photo.x1 / 2;
        for (edge, direction) in [(photo.y0, 1), (photo.y1 - 1, -1)] {
            assert_eq!(mask.value(x, edge), 1.);
            assert!((0.05..0.95).contains(&mask.value(x, edge + 3 * direction)));
            assert_eq!(mask.value(x, edge + 8 * direction), 0.);
        }
        assert_eq!(areas(&back).unwrap().free, frame.free);
        let field_id = overlay.id;
        let field = back.layer_mut(field_id).unwrap();
        field.name = "Blue-black paper".into();
        field.mask.as_mut().unwrap().density = 0.8;
        assert_eq!(prepare(&mut back, None).unwrap().subject, frame.subject);
        let field = back.layer(field_id).unwrap();
        assert_eq!(field.name, "Blue-black paper");
        assert_eq!(field.mask.as_ref().unwrap().density, 0.8);
        assert_eq!(prepare(&mut back, Some("fullBleed")).unwrap().layout, "fullBleed");
        assert_eq!(back.layers.len(), 1);
        assert_eq!(prepare(&mut back, None).unwrap().layout, "fullBleed");
        assert_eq!(prepare(&mut back, Some("auto")).unwrap().free, frame.free);
        let actual = kition_photo_compose::flatten(&back);
        let max_difference = actual.px.iter().flatten().zip(expected.px.iter().flatten()).map(|(a, b)| (a - b).abs()).fold(0., f32::max);
        assert!(max_difference <= 1. / 255. + 1e-5, "{name} pixel difference {max_difference}");
    }
}

#[test]
fn automatic_threshold_and_subject_clearance_choose_the_template() {
    let source = Rect::new(0, 0, 130, 100);
    let size = Size::new(100, 100);
    let small = Rect::new(40, 30, 55, 60);
    let fit = placement::choose(source, size, small, "auto").unwrap();
    assert!(!fit.band && fit.transform.m[0] == 1.);
    assert!(placement::choose(Rect::new(0, 0, 131, 100), size, small, "auto").unwrap().band);
    let wide = Rect::new(2, 10, 128, 90);
    let unsafe_crop = placement::choose(source, size, wide, "auto").unwrap();
    assert!(unsafe_crop.band);
    assert!(Rect::from_size(size).inflate(-4).contains_rect(&placement::mapped(wide, unsafe_crop.transform)));
    assert!(placement::choose(source, size, wide, "fullBleed").is_err());
    let at_edge = Rect::new(50, 0, 80, 90);
    assert!(placement::choose(source, size, at_edge, "auto").unwrap().band);
    assert!(placement::choose(source, size, at_edge, "fullBleed").is_err());
}

#[test]
fn tall_photo_on_a_landscape_canvas_leaves_a_side_field() {
    let (_, mut doc) = synthetic_photo(Size::new(80, 160));
    doc.size = Size::new(192, 108);
    let mut s = Session::new();
    s.add_document(doc, None);
    let reply = s.execute("image.reframe", json!({})).unwrap();
    assert_eq!(reply["layout"], "band");
    let doc = &s.active().unwrap().doc;
    let frame = areas(doc).unwrap();
    assert!(frame.tagline.is_none());
    assert_eq!(frame.free.height(), 108);
    assert!(frame.free.width() >= 96);
    let photo = smart(doc).cache.as_ref().unwrap().content_bounds();
    assert!(photo.x1 <= frame.free.x0 && doc.bounds().contains_rect(&photo));
    assert!(photo.contains_rect(&frame.subject) && !frame.subject.is_empty());
    assert!(s.execute("image.reframe", json!({"layout":false})).is_err());
    assert!(s.undo());
    assert!(matches!(s.active().unwrap().doc.layers[0].content, LayerContent::Raster(_)));
}

#[test]
fn poster_layout_uses_the_saved_preview_of_an_offline_linked_photo() {
    let (_, mut doc) = synthetic_photo(Size::new(320, 400));
    let preview = doc.layers[0].surface().cloned().unwrap();
    let linked = ObjectLayer::new(SmartSource::Linked { path: "missing/photo.png".into() }, Affine::IDENTITY, Some(preview));
    doc.layers[0].content = LayerContent::Smart(linked.clone());
    let mut s = Session::new();
    s.add_document(doc, None);
    let reply = s.execute("text.posterLayout", json!({"title":"Coastal light"})).unwrap();
    assert_eq!(reply["layout"], "fullBleed");
    assert_eq!(*smart(&s.active().unwrap().doc), linked);
    assert!(reply["layers"].as_array().unwrap().iter().any(|l| l["role"] == "title"));
}

#[test]
fn an_unmasked_field_below_the_photograph_is_not_the_band() {
    let (_, mut doc) = synthetic_photo(Size::new(192, 108));
    doc.size = Size::new(108, 144);
    let id = doc.layers[0].id;
    let mut source_mask = LayerMask::reveal_all();
    source_mask.surface.fill_rect(Rect::new(11, 15, 14, 20), &[0.25]);
    doc.layer_mut(id).unwrap().mask = Some(source_mask.clone());
    let mut below = Layer::new("Custom paper", LayerContent::Fill(LayerFill::Solid(Color::BLACK)));
    set_tag(&mut below, *b"kFld", "horizontal");
    doc.layers.insert(0, below);
    let bytes = kition_photo_io::export(&doc, "below.psd", &Default::default()).unwrap().bytes;
    let mut back = kition_photo_io::import("below.psd", &bytes).unwrap().document;
    assert!(band::field(&back, photo_layer(&back).unwrap().id).is_none());
    prepare(&mut back, Some("band")).unwrap();
    assert_eq!(back.layers.len(), 3);
    let field = band::field(&back, photo_layer(&back).unwrap().id).unwrap();
    assert_ne!(field.name, "Custom paper");
    let kept = back.layers.iter().find(|l| l.name == "Custom paper").unwrap();
    assert!(matches!(kept.content, LayerContent::Fill(LayerFill::Solid(_))) && kept.mask.is_none(), "the layer below is left as it is");
    // The band's field takes the mask window; the photograph keeps its own layer mask.
    assert!(field.mask.is_some());
    let photo = photo_layer(&back).unwrap();
    assert_eq!(photo.mask.as_ref().unwrap().value(12, 16), source_mask.value(12, 16));
}

#[test]
fn band_gradient_extends_each_photo_edge_into_its_field() {
    let mut doc = document(Size::new(128, 192));
    let mut photo = Layer::raster("Two-colour study", doc.pixel_format());
    let pixels = photo.surface_mut().unwrap();
    pixels.fill_rect(Rect::new(0, 32, 128, 64), &[0.80, 0.24, 0.06, 1.]);
    pixels.fill_rect(Rect::new(0, 64, 128, 96), &[0.06, 0.24, 0.80, 1.]);
    let id = photo.id;
    doc.layers.push(photo);
    band::update(&mut doc, id, Some("horizontal")).unwrap();
    let render = kition_photo_compose::flatten(&doc);
    let top = render.get(64, 0);
    let lower = render.get(64, 191);
    assert!(top[0] > top[2] * 4. && lower[2] > lower[0] * 4.);
    assert!(render.get(64, 31)[0] > top[0] + 0.3);
    assert!(render.get(64, 96)[2] > lower[2] + 0.3);
    for edge in [32, 96] {
        let jump = render.get(64, edge).into_iter().zip(render.get(64, edge - 1)).map(|(a, b)| (a - b).abs()).fold(0., f32::max);
        assert!(jump < 0.04, "hard seam at y={edge}: {jump}");
    }
}
