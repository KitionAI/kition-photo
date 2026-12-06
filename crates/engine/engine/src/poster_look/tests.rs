use std::path::Path;

use kition_photo_doc::{BlendMode, ColorMode, Document, SampleType};

use super::*;

const STYLES: [&str; 5] = ["cinematic", "night-neon", "japanese-film", "golden-hour", "mono"];
const SIZE: Size = Size::new(96, 128);
const EXPECTED: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../../cases/photo.poster.look/editable-grades/expected");

/// Twilight over a harbor. Integer gradients, a distant ridge, a lit
/// waterfront and a reflection put shadows, midtones and highlights in the
/// same small frame. All geometry and colors are original to this fixture.
fn scene(x: i32, y: i32) -> [u8; 3] {
    let dx = x - 66;
    let dy = y - 48;
    let glow = (45 - dx.abs() - dy.abs()).max(0);
    if y >= 83 {
        let ripple = (x / 3 + y * 7 + y * y) % 11;
        let reflection = (20 - (dx + ripple - 5).abs()).max(0) * (128 - y) / 16;
        return [(23 + reflection * 2 + ripple) as u8, (45 + reflection + ripple) as u8, (65 + reflection / 2 + ripple) as u8];
    }
    let block = x / 8;
    let roof = 66 + (17 * block * block + 3 * block) % 13;
    if y >= roof {
        return if x % 4 == 1 && (y - roof) % 5 == 2 { [231, 175, 104] } else { [29, (34 + block) as u8, 53] };
    }
    if y > 59 + (x % 36 - 18).abs() / 2 {
        return [61, 76, 101];
    }
    if dx * dx + dy * dy <= 36 {
        return [250, 215, 154];
    }
    if y < 33 && (x * 19 + y * 101 + x * y) % 239 == 5 {
        return [173, 192, 216];
    }
    [(17 + 2 * y + glow) as u8, (35 + y + glow) as u8, (78 + y / 2 + glow / 2) as u8]
}

fn session() -> Session {
    let mut doc = Document::new("Harbor", SIZE, ColorMode::Rgb, SampleType::U8);
    let mut photo = Layer::raster("Harbor at dusk", doc.pixel_format());
    let mut pixels = Vec::new();
    for y in 0..SIZE.height as i32 {
        for x in 0..SIZE.width as i32 {
            pixels.extend(scene(x, y).map(|v| f32::from(v) / 255.0));
            pixels.push(1.0);
        }
    }
    photo.surface_mut().unwrap().write_region(doc.bounds(), &pixels);
    doc.layers.push(photo);
    let mut s = Session::new();
    s.add_document(doc, None);
    s
}

fn export(s: &Session, ext: &str) -> Vec<u8> {
    let result = kition_photo_io::export(&s.active().unwrap().doc, ext, &crate::kition_photo_bridge::export_options()).unwrap();
    assert!(result.warnings.iter().all(|w| ext == "png" && w.contains("layer(s) flattened")), "{:?}", result.warnings);
    result.bytes
}

fn reopen(s: &Session, ext: &str) -> Session {
    let bytes = if ext == "kphoto" { s.active().unwrap().save_kphoto().unwrap() } else { export(s, ext) };
    let mut reopened = Session::new();
    reopened.open_file(&format!("Harbor.{ext}"), &bytes).unwrap();
    reopened
}

fn rgba(bytes: &[u8]) -> Vec<u8> {
    let image = kition_photo_codecs::decode(bytes).unwrap();
    assert_eq!((image.width(), image.height()), (SIZE.width, SIZE.height));
    image.to_rgba8()
}

fn pixels(s: &Session) -> Vec<u8> {
    rgba(&export(s, "png"))
}

fn graded(style: &str) -> Session {
    let mut s = session();
    apply(&mut s, &json!({"style":style})).unwrap();
    s
}

fn file_name(style: &str) -> String {
    format!("{style}.COMPOSITE.KITION.png")
}

fn mean_delta(a: &[u8], b: &[u8]) -> f64 {
    assert_eq!(a.len(), b.len());
    let sum: u64 =
        a.as_chunks::<4>().0.iter().zip(b.as_chunks::<4>().0).map(|(p, q)| (0..3).map(|c| u64::from(p[c].abs_diff(q[c]))).sum::<u64>()).sum();
    sum as f64 / (3 * a.len() / 4) as f64
}

#[test]
fn five_distinct_exported_grades_round_trip_with_editable_controls() {
    let before = pixels(&session());
    let mut prior_exports = Vec::<Vec<u8>>::new();
    for style in STYLES {
        let s = graded(style);
        let full = pixels(&s);
        assert!(mean_delta(&full, &before) > 3.0, "{style} did not grade the backdrop");
        for other in &prior_exports {
            assert!(mean_delta(&full, other) > 3.0, "{style} indistinguishable from another grade");
        }
        if style == "mono" {
            assert!(full.as_chunks::<4>().0.iter().all(|p| p[0] == p[1] && p[1] == p[2]));
        }
        let original = &s.active().unwrap().doc.layers[1];
        for ext in ["psd", "kphoto"] {
            let mut r = reopen(&s, ext);
            let state = r.active().unwrap();
            assert_eq!(state.doc.layers.len(), 2);
            let group = &state.doc.layers[1];
            assert_eq!(group.id, original.id);
            assert_eq!(group.blend, BlendMode::PassThrough);
            assert_eq!(group.fill_opacity, 1.0);
            let children = group.children().unwrap();
            assert_eq!(children.len(), original.children().unwrap().len());
            for (layer, source) in children.iter().zip(original.children().unwrap()) {
                assert_eq!(layer.id, source.id);
                assert_eq!(layer.name, source.name);
                assert_eq!(layer.content, source.content, "{ext} {style} {}", layer.name);
            }
            let edge = children.iter().find(|l| l.name == "Edge vignette").unwrap();
            let mask = edge.mask.as_ref().unwrap();
            assert!(mask.value(0, 0) > 0.98 && mask.value(48, 64) == 0.0);
            assert_eq!(children.iter().any(|l| l.name == "Fine grain" && l.mask.is_some()), matches!(style, "mono" | "japanese-film"));
            assert_eq!(tag(group, GROUP_KEY), Some(style));
            let id = group.id;
            let ev = edge.id;
            let revision = state.revision;
            assert!(pixels(&r) == full, "{style} {ext} changed the output");
            assert_eq!(apply(&mut r, &json!({"style":style})).unwrap()["groupId"], id.0);
            assert_eq!(r.active().unwrap().revision, revision);
            r.execute("layer.setAdjustment", json!({"layer":ev.0,"exposure":-1.5})).unwrap();
            assert!(mean_delta(&full, &pixels(&r)) > 1.0, "{ext} {style} mask edit");
        }

        let expected = std::fs::read(Path::new(EXPECTED).join(file_name(style))).unwrap();
        let reference = rgba(&expected);
        assert!(full.iter().zip(&reference).all(|(v, r)| v.abs_diff(*r) <= 1) && mean_delta(&full, &reference) < 0.03, "{style} export golden");
        prior_exports.push(full);
    }
}

#[test]
fn partial_strength_mixes_the_backdrop_and_retries_keep_manual_edits() {
    let mut s = session();
    let before = pixels(&s);
    let answer = apply(&mut s, &json!({"style":"cinematic","amount":0})).unwrap();
    assert!(before == pixels(&s));
    let id = LayerId(answer["groupId"].as_u64().unwrap());
    apply(&mut s, &json!({"amount":1})).unwrap();
    let full = pixels(&s);
    apply(&mut s, &json!({"amount":0.5})).unwrap();
    let half = pixels(&s);
    assert!(mean_delta(&full, &half) > 1.0 && mean_delta(&before, &half) > 1.0);
    for ((lo, hi), mid) in before.iter().zip(&full).zip(&half) {
        let target = (f32::from(*lo) * 127.0 + f32::from(*hi) * 128.0) / 255.0;
        assert!((target - f32::from(*mid)).abs() <= 1.1);
    }
    s.edit("Customize grade", |doc, _| {
        let group = doc.layer_mut(id).unwrap();
        group.name = "My grade".into();
        let children = group.children_mut().unwrap();
        children[0].name = "My contrast".into();
        children[0].opacity = 0.0;
        children.push(Layer::new("Personal correction", LayerContent::Adjustment(exposure(0.15))));
        Ok(())
    })
    .unwrap();
    for ext in ["psd", "kphoto"] {
        let mut r = reopen(&s, ext);
        let previous = pixels(&r);
        let state = r.active().unwrap();
        let rev = state.revision;
        let ids: Vec<_> = state.doc.layer(id).unwrap().children().unwrap().iter().map(|l| l.id).collect();
        apply(&mut r, &json!({"style":"cinematic","amount":0.5})).unwrap();
        assert_eq!(r.active().unwrap().revision, rev);
        assert_eq!(apply(&mut r, &json!({"style":"mono"})).unwrap()["groupId"], id.0);
        let doc = &r.active().unwrap().doc;
        assert_eq!(doc.layers.len(), 2);
        assert_eq!(doc.layer(id).unwrap().name, "My grade");
        assert_eq!(doc.layer(ids[0]).unwrap().name, "My contrast");
        assert_eq!(doc.layer(ids[0]).unwrap().opacity, 0.0);
        assert_eq!(doc.layer(*ids.last().unwrap()).unwrap().name, "Personal correction");
        let changed = pixels(&r);
        assert!(mean_delta(&previous, &changed) > 3.0);
        assert!(r.undo());
        assert!(pixels(&r) == previous, "{ext} undo");
        assert!(r.redo());
        assert!(pixels(&r) == changed, "{ext} redo");
    }
}

#[test]
fn invalid_parameters_leave_the_document_and_revision_alone() {
    let mut s = session();
    let before = s.active().unwrap().revision;
    for p in [
        json!({}),
        json!({"style":"unknown"}),
        json!({"style":1}),
        json!({"style":"mono","amount":-0.1}),
        json!({"style":"mono","amount":1.01}),
        json!({"style":"mono","amount":"half"}),
    ] {
        assert!(apply(&mut s, &p).is_err());
    }
    assert_eq!(s.active().unwrap().revision, before);
    assert_eq!(s.active().unwrap().doc.layers.len(), 1);
}

#[test]
#[ignore = "writes reference candidates to KITION_LOOK_EXPORT_DIR"]
fn write_look_exports() {
    let dir = std::env::var_os("KITION_LOOK_EXPORT_DIR").expect("choose an empty output directory");
    for style in STYLES {
        let path = Path::new(&dir).join(file_name(style));
        let png = export(&reopen(&graded(style), "psd"), "png");
        // Catch accidental replacement of an existing reference.
        use std::io::Write;
        std::fs::File::create_new(path).unwrap().write_all(&png).unwrap();
    }
}
