use super::*;
use std::path::Path;

// Generate the photograph at its native size. All three references exercise the actual
// placement and typography commands, followed by the kit's PSD reopen and PNG export.
fn coastal_photo(w: i32, h: i32) -> Vec<u8> {
    let mut doc = Document::new("Coast", Size::new(w as u32, h as u32), ColorMode::Rgb, SampleType::U8);
    let mut layer = Layer::raster("Coast", doc.pixel_format());
    let raster = layer.surface_mut().unwrap();
    let horizon = h * 3 / 5;
    let night = h > w;
    for y in 0..h {
        let distance = (y - horizon).abs() as f32 / horizon as f32;
        let glow = (1.0 - distance).clamp(0.0, 1.0).powi(3);
        let c = if night {
            [0.07 + 0.025 * glow, 0.115 + 0.040 * glow, 0.20 + 0.055 * glow, 1.0]
        } else if y < horizon {
            [0.11 + 0.63 * glow, 0.20 + 0.26 * glow, 0.37 + 0.13 * glow, 1.0]
        } else {
            [0.10 + 0.12 * glow, 0.17 + 0.15 * glow, 0.26 + 0.17 * glow, 1.0]
        };
        raster.fill_rect(Rect::new(0, y, w, y + 1), &c);
    }
    let ridge = |x: i32| h * 93 / 100 - x * h / (6 * w) - (x - w / 2).max(0) * h / (4 * w);
    let stone = [0.065, 0.106, 0.15, 1.0];
    let x = w * 7 / 10;
    if night {
        // Isolated lit tower at night, with a small rock shelf visible above the waterline.
        for dx in -w / 6..w / 6 {
            let height = (1.0 - (6.0 * dx as f32 / w as f32).powi(2)) * h as f32 * 0.045;
            let waterline = ridge(x) + h / 24;
            raster.fill_rect(Rect::new(x + dx, waterline - height as i32, x + dx + 1, waterline), &[0.20, 0.25, 0.32, 1.]);
        }
    } else {
        for x in 0..w {
            raster.fill_rect(Rect::new(x, ridge(x), x + 1, h), &stone);
        }
    }
    let top = ridge(x) - h / 5;
    for y in top..ridge(x) + h / 100 {
        let half = h / 100 + (y - top) / 28;
        let painted = if night && (y < top + h / 12 || y > top + h / 8) { [0.74, 0.67, 0.55, 1.] } else { stone };
        raster.fill_rect(Rect::new(x - half, y, x + half, y + 1), &painted);
    }
    raster.fill_rect(Rect::new(x - h / 100, top + 2, x + h / 100, top + h / 70), &[1., 0.83, 0.48, 1.]);
    raster.fill_rect(Rect::new(x - h / 65, top - 2, x + h / 65, top + 2), &stone);
    doc.layers.push(layer);
    kition_photo_io::export(&doc, "coast.png", &Default::default()).unwrap().bytes
}

fn coastal_session(template: &str) -> Session {
    let (w, h) = if template == "band" { (640, 360) } else { (400, 560) };
    let mut s = Session::new();
    s.execute("file.new", json!({"name":"Coastal atlas","width":400,"height":560})).unwrap();
    let data = kition_photo_paint::tile::b64_encode(&coastal_photo(w, h));
    s.execute("file.placeEmbedded", json!({"data":data,"name":"coast.png","cover":true})).unwrap();
    s
}

const REFERENCES: [(&str, &str); 3] = [
    ("band", "coastal-band.COMPOSITE.KITION.png"),
    ("full-bleed", "coastal.COMPOSITE.KITION.png"),
    ("minimal", "coastal-minimal.COMPOSITE.KITION.png"),
];

fn assert_balanced_band(doc: &Document) {
    let photo = crate::poster_frame::photo_layer(doc).unwrap().surface().unwrap().content_bounds();
    let bounds = group(doc)
        .children()
        .unwrap()
        .iter()
        .filter_map(|layer| match &layer.content {
            LayerContent::Text(text) => Some(text.cache.as_ref().unwrap().content_bounds()),
            _ => None,
        })
        .fold(photo, |bounds, ink| bounds.union(&ink));
    let (top, bottom) = (bounds.y0, doc.bounds().y1 - bounds.y1);
    assert!(top.min(bottom) > 0 && top.max(bottom) * 10 <= top.min(bottom) * 16, "band margins {top}px / {bottom}px");
}

fn coastal_export(template: &str) -> Vec<u8> {
    let mut s = coastal_session(template);
    let mut args = json!({"title":"星光海岸","subtitle":"Studies from the coast","date":"12   /   03","credits":"NORTH STUDIO"});
    if template != "band" {
        args["layout"] = json!(template);
    }
    let result = s.execute("text.posterLayout", args).unwrap();
    assert_eq!(result["layout"], template);
    if template == "band" {
        assert_balanced_band(&s.active().unwrap().doc);
    }
    let size = ty(&s.active().unwrap().doc, "title").font_size;
    let revised = s.execute("text.posterLayout", json!({"emphasis":1.25,"tagline":"灯火初明，潮声将至"})).unwrap();
    assert_eq!(revised["layout"], template);
    let doc = &s.active().unwrap().doc;
    assert!(ty(doc, "title").font_size >= size * 1.20);
    let psd = kition_photo_io::export(doc, "atlas.psd", &Default::default()).unwrap().bytes;
    let reopened = kition_photo_io::import("atlas.psd", &psd).unwrap().document;
    if template == "band" {
        assert_balanced_band(&reopened);
    }
    let frame = crate::poster_frame::areas(&reopened).unwrap();
    let obstacle = frame.subject.inflate(16);
    for r in ROLES {
        let ink = ty(&reopened, r.key).cache.as_ref().unwrap().content_bounds();
        assert!(safe_area(&reopened).contains_rect(&ink));
        assert!(frame.subject.is_empty() || obstacle.intersect(&ink).is_empty());
        let field = if r.key == "tagline" { frame.tagline.unwrap_or(frame.free) } else { frame.free };
        assert!(field.contains_rect(&ink), "{template} {} {ink:?} outside field {field:?}", r.key);
    }
    kition_photo_io::export(&reopened, "atlas.png", &Default::default()).unwrap().bytes
}

#[test]
fn coastal_poster_png() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../cases/photo.poster.layout/editable-poster/expected");
    for (template, filename) in REFERENCES {
        let png = coastal_export(template);
        if !kition_photo_text::KITION_FONTS.iter().any(|f| f.family == "Smiley Sans") {
            continue;
        }
        let path = dir.join(filename);
        let expected = kition_photo_codecs::decode(&std::fs::read(path).unwrap()).unwrap();
        let actual = kition_photo_codecs::decode(&png).unwrap();
        assert_eq!((actual.width(), actual.height()), (expected.width(), expected.height()));
        let actual = actual.to_rgba8();
        let expected = expected.to_rgba8();
        let max_delta = actual.iter().zip(expected).map(|(a, b)| a.abs_diff(b)).max().unwrap();
        assert!(max_delta <= 2, "{template} largest channel difference: {max_delta}");
    }
}

#[test]
#[ignore = "writes the synthetic poster PNG references to a new directory"]
fn write_poster_exports() {
    use std::io::Write;
    assert!(kition_photo_text::KITION_FONTS.iter().any(|f| f.family == "Smiley Sans"));
    let dir = std::env::var_os("KITION_POSTER_EXPORT_DIR").expect("choose an empty output directory");
    for (template, name) in REFERENCES {
        std::fs::File::create_new(Path::new(&dir).join(name)).unwrap().write_all(&coastal_export(template)).unwrap();
    }
}

#[test]
fn explicit_auto_clears_forced_layout_and_retains_copy_after_psd_reopen() {
    let mut session = coastal_session("band");
    let result = session.execute("text.posterLayout", json!({"title":"Tidal atlas","layout":"minimal"})).unwrap();
    assert_eq!(result["layout"], "minimal");
    let psd = kition_photo_io::export(&session.active().unwrap().doc, "coast.psd", &Default::default()).unwrap().bytes;
    let reopened = kition_photo_io::import("coast.psd", &psd).unwrap().document;
    let mut session = Session::new();
    session.add_document(reopened, None);
    assert_eq!(session.execute("text.posterLayout", json!({})).unwrap()["layout"], "minimal");
    assert_eq!(session.execute("text.posterLayout", json!({"layout":"auto"})).unwrap()["layout"], "band");
    assert_eq!(ty(&session.active().unwrap().doc, "title").text, "Tidal atlas");
}
