use super::*;
use kition_photo_codecs::{ChannelLayout, Format, Image};
use kition_photo_raster::Rgba8Image;
use std::{io::Write, path::Path};

const REFERENCE: &str = "balloons-cover.COMPOSITE.KITION.png";

// Two striped balloons float at different heights against a bright morning sky.
fn balloon_scene() -> Document {
    let mut doc = Document::new("Morning flight", Size::new(960, 540), ColorMode::Rgb, SampleType::U8);
    let mut photo = Layer::raster("Balloon festival", doc.pixel_format());
    let surface = photo.surface_mut().unwrap();
    for y in 0..540 {
        let t = y as f32 / 540.0;
        surface.fill_rect(Rect::new(0, y, 960, y + 1), &[0.46 + 0.47 * t, 0.77 + 0.13 * t, 0.95 - 0.12 * t, 1.0]);
    }
    for (cx, cy, radius) in [(235, 277, 74), (670, 378, 51)] {
        for dy in -radius..radius {
            let t = dy as f32 / radius as f32;
            let half = ((1.0 - t * t).sqrt() * (1.0 - 0.28 * t) * radius as f32 * 0.8).round() as i32;
            for (width, rgba) in [(half, [0.51, 0.21, 0.13, 1.]), (half * 3 / 4, [0.97, 0.60, 0.25, 1.]), (half / 3, [0.93, 0.84, 0.60, 1.])] {
                surface.fill_rect(Rect::new(cx - width, cy + dy, cx + width, cy + dy + 1), &rgba);
            }
        }
        surface.fill_rect(Rect::new(cx - radius / 7, cy + radius + 2, cx + radius / 7, cy + radius + 12), &[0.25, 0.18, 0.15, 1.]);
    }
    doc.layers.push(photo);
    doc
}

fn reopen(doc: &Document) -> Document {
    let psd = kition_photo_io::export(doc, "flight.psd", &Default::default()).unwrap();
    kition_photo_io::import("flight.psd", &psd.bytes).unwrap().document
}

fn cover_thumbnail() -> Rgba8Image {
    let mut session = Session::new();
    let source = balloon_scene();
    let bytes = kition_photo_io::export(&source, "balloons.png", &Default::default()).unwrap().bytes;
    session.execute("file.new", json!({"width":960, "height":540})).unwrap();
    crate::file_cmds::place_bytes(&mut session, "balloons.png", bytes, None, &json!({"cover":true})).unwrap();
    let first = session.execute("text.posterLayout", json!({"title":"晴空来信","subtitle":"沿着晨风去旅行","layout":"full-bleed"})).unwrap();
    let doc = reopen(&session.active().unwrap().doc);
    let title_id = child(&doc, "title").id;
    let mut revised = Session::new();
    revised.add_document(doc, None);
    let moved = revised.execute("text.posterLayout", json!({"position":"top-right"})).unwrap();
    assert_eq!(moved["position"], "top-right");
    assert_eq!(moved["group"], first["group"]);
    let doc = reopen(&revised.active().unwrap().doc);
    assert_eq!(child(&doc, "title").id, title_id);
    let frame = crate::poster_frame::areas(&doc).unwrap();
    assert_eq!(frame.layout, "full-bleed");
    let quadrant = safe_area(&doc).intersect(&Rect::new(480, 0, 960, 270));
    let mut backdrop = doc.clone();
    for (role, copy) in [("title", "晴空来信"), ("subtitle", "沿着晨风去旅行")] {
        let t = ty(&doc, role);
        let ink = t.cache.as_ref().unwrap().content_bounds();
        assert_eq!(t.text, copy);
        assert!(quadrant.contains_rect(&ink), "{role}: {ink:?}");
        assert!(frame.subjects.iter().all(|s| s.inflate(22).intersect(&ink).is_empty()));
        backdrop.layer_mut(child(&doc, role).id).unwrap().visible = false;
    }
    assert!(group(&doc).children().unwrap().iter().all(|l| role(l) != Some("scrim")));
    // Readability after area averaging: count strong stroke pixels and their vertical extent.
    let pixels = kition_photo_compose::thumbnail_buffer(&doc, 320);
    let sky = kition_photo_compose::thumbnail_buffer(&backdrop, 320);
    assert_eq!(pixels.rect, Rect::new(0, 0, 320, 180));
    let title_bounds = ty(&doc, "title").cache.as_ref().unwrap().content_bounds();
    let mut strong = 0;
    let mut extent = Rect::EMPTY;
    for y in title_bounds.y0 / 3..(title_bounds.y1 + 2) / 3 {
        for x in title_bounds.x0 / 3..(title_bounds.x1 + 2) / 3 {
            let [r, g, b, _] = pixels.get(x, y);
            let [sr, sg, sb, _] = sky.get(x, y);
            if palette::contrast([r, g, b], [sr, sg, sb]) >= 4.5 {
                extent = extent.union(&Rect::new(x, y, x + 1, y + 1));
                strong += 1;
            }
        }
    }
    assert!(extent.height() >= 16 && extent.width() >= 80 && strong >= 200, "thumbnail strokes: {extent:?}, {strong} pixels");
    let mut persistent = Session::new();
    persistent.add_document(doc, None);
    assert_eq!(persistent.execute("text.posterLayout", json!({})).unwrap()["position"], "top-right");
    assert_eq!(persistent.execute("text.posterLayout", json!({"position":"auto"})).unwrap()["position"], "auto");
    pixels.to_rgba8()
}

#[test]
fn bright_cover_stays_legible_in_a_320_pixel_thumbnail() {
    let actual = cover_thumbnail();
    if kition_photo_text::KITION_FONTS.iter().any(|f| f.family == "Smiley Sans") {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../cases/photo.poster.layout/editable-poster/expected");
        let expected = kition_photo_codecs::decode(&std::fs::read(dir.join(REFERENCE)).unwrap()).unwrap();
        assert_eq!((expected.width(), expected.height()), (actual.width, actual.height));
        assert!(expected.to_rgba8().iter().zip(&actual.pixels).all(|(a, b)| a.abs_diff(*b) <= 2));
    }
}

#[test]
#[ignore = "writes the synthetic cover thumbnail to a new file"]
fn write_cover_thumbnail() {
    assert!(kition_photo_text::KITION_FONTS.iter().any(|f| f.family == "Smiley Sans"));
    let thumbnail = cover_thumbnail();
    let image = Image::from_u8(thumbnail.width, thumbnail.height, ChannelLayout::Rgba, thumbnail.pixels).unwrap();
    let png = kition_photo_codecs::encode(&image, Format::Png, &Default::default()).unwrap();
    let dir = std::env::var_os("KITION_POSTER_EXPORT_DIR").expect("choose an empty output directory");
    std::fs::File::create_new(Path::new(&dir).join(REFERENCE)).unwrap().write_all(&png).unwrap();
}

#[test]
fn top_right_preserves_the_gap_between_subjects_and_explains_a_blocked_quadrant() {
    let doc = balloon_scene();
    let left = Rect::new(400, 0, 510, 300);
    let right = Rect::new(850, 0, 960, 300);
    let mut frame = Frame { layout: "full-bleed", subjects: vec![left, right], subject: left.union(&right), free: Rect::EMPTY, tagline: None };
    let p = Poster::read(&doc, &json!({"title":"Flight","position":"top-right"})).unwrap();
    let rows = p.place(&doc, &frame).unwrap();
    assert!(Rect::new(left.x1 + 22, 33, right.x0 - 22, 270).contains_rect(&rows[0].ink));
    frame.subjects = vec![frame.subject];
    let err = p.place(&doc, &frame).err().unwrap().to_string();
    assert!(err.contains("top-right") && err.contains("subject clearance"));
    for args in [json!({"position":"nearby"}), json!({"position":25}), json!({"layout":"band","position":"top-right"})] {
        assert!(settings(None, &args).is_err());
    }
}
