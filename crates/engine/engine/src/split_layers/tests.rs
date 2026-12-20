//! Split into Layers on the synthetic cel-shaded scene (`kition_photo_algo::layer_split::fixture`):
//! the layer stack, names and masks, the PSD round trip, the split checks and a render's expected result.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]

use std::path::Path;

use kition_photo_algo::layer_split::fixture::{Scene, scene};
use serde_json::json;

use super::*;

const W: usize = 240;
const H: usize = 300;

fn session(scene: &Scene) -> Session {
    let mut s = Session::new();
    s.execute("file.new", json!({"width": scene.img.w, "height": scene.img.h, "name": "Scene"})).unwrap();
    s.edit("paint", |doc, _| {
        let surf = doc.layers[0].surface_mut().unwrap();
        let n = surf.channels();
        let data: Vec<f32> = scene.img.px.iter().flat_map(|p| [p[0], p[1], p[2], 1.0].into_iter().take(n)).collect();
        surf.write_region(Rect::new(0, 0, scene.img.w as i32, scene.img.h as i32), &data);
        Ok(())
    })
    .unwrap();
    s
}

fn split(s: &mut Session, scene: &Scene) -> Value {
    let r = scene.figure_rect;
    s.execute(CMD, json!({"subjects": [{"name": "Figure", "area": {"x": r.x0, "y": r.y0, "width": r.width(), "height": r.height()}}], "names": {"foreground": "Ground"}})).unwrap()
}

fn by_name<'a>(doc: &'a Document, name: &str) -> &'a Layer {
    doc.walk().into_iter().map(|(_, _, l)| l).find(|l| l.name == name).unwrap_or_else(|| panic!("no layer {name}"))
}

#[test]
fn one_call_makes_a_named_masked_stack_over_a_hidden_original() {
    let sc = scene(W, H);
    let mut s = session(&sc);
    let answer = split(&mut s, &sc);
    let names: Vec<&str> = answer["layers"].as_array().unwrap().iter().map(|l| l["name"].as_str().unwrap()).collect();
    assert_eq!(names, ["Embers", "Figure", "Ground", "Buildings", "Sky"]);
    let roles: Vec<&str> = answer["layers"].as_array().unwrap().iter().map(|l| l["role"].as_str().unwrap()).collect();
    assert_eq!(roles, ["overlay", "subject", "foreground", "background", "sky"]);
    assert!(answer["compositeError"].as_f64().unwrap() < 0.01, "{answer}");
    assert_eq!(answer["warnings"], json!([]));
    // Compact: well under a kilobyte for five layers.
    assert!(answer.to_string().len() < 900, "{}", answer.to_string().len());
    let doc = &s.active().unwrap().doc;
    // The flat layer is gone; one group holds the stack with the original hidden at the bottom.
    assert_eq!(doc.layers.len(), 1);
    let group = &doc.layers[0];
    assert!(is_split(group));
    assert_eq!(group.id.0, answer["group"].as_u64().unwrap());
    let children = group.children().unwrap();
    assert_eq!(children[0].name, "Original");
    assert!(!children[0].visible);
    assert_eq!(role(&children[0]), Some("original"));
    // Subjects and strata carry editable masks; the subject's box matches the answer.
    let figure = by_name(doc, "Figure");
    assert!(figure.mask.is_some() && by_name(doc, "Sky").mask.is_some());
    let b = &answer["layers"][1]["area"];
    let truth = sc.figure_rect;
    assert!(
        (b["x"].as_i64().unwrap() - i64::from(truth.x0)).abs() <= 4 && (b["width"].as_i64().unwrap() - i64::from(truth.width())).abs() <= 8,
        "{b}"
    );
    // One undo step restores the flat picture.
    s.execute("edit.undo", json!({})).unwrap();
    let doc = &s.active().unwrap().doc;
    assert_eq!(doc.layers.len(), 1);
    assert!(!doc.layers[0].is_group());
}

#[test]
fn the_split_survives_a_psd_round_trip_and_checks_clean() {
    let sc = scene(W, H);
    let mut s = session(&sc);
    split(&mut s, &sc);
    let bytes = kition_photo_io::export(&s.active().unwrap().doc, "split.psd", &Default::default()).unwrap().bytes;
    let mut t = Session::new();
    crate::file_cmds::open_bytes_as(&mut t, "split.psd", &bytes, None, None).unwrap();
    let doc = &t.active().unwrap().doc;
    let group = doc.layers.iter().find(|l| is_split(l)).expect("the split group after reopening");
    let roles: Vec<Option<&str>> = group.children().unwrap().iter().map(role).collect();
    assert_eq!(roles, [Some("original"), Some("sky"), Some("background"), Some("foreground"), Some("subject"), Some("overlay")]);
    let codes: Vec<String> = crate::check::check_document(doc).into_iter().map(|d| d.code).filter(|c| c.starts_with("photo.split")).collect();
    assert!(codes.is_empty(), "{codes:?}");
}

#[test]
fn moving_the_figure_shows_the_completed_facade() {
    let sc = scene(W, H);
    let mut s = session(&sc);
    let answer = split(&mut s, &sc);
    let figure = answer["layers"][1]["layer"].as_u64().unwrap();
    s.execute("layer.translate", json!({"layer": figure, "dx": 70, "dy": 0})).unwrap();
    let png = kition_photo_io::export(&s.active().unwrap().doc, "moved.png", &Default::default()).unwrap().bytes;
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../cases/photo.image.split/synthetic-scene/expected");
    let path = dir.join("moved.COMPOSITE.KITION.png");
    if std::env::var_os("KITION_SPLIT_WRITE_GOLDEN").is_some() {
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(&path, &png).unwrap();
    }
    let (actual, expected) = (kition_photo_codecs::decode(&png).unwrap(), kition_photo_codecs::decode(&std::fs::read(&path).unwrap()).unwrap());
    assert_eq!((actual.width(), actual.height()), (expected.width(), expected.height()));
    let (actual, expected) = (actual.to_rgba8(), expected.to_rgba8());
    let max_delta = actual.iter().zip(expected.iter()).map(|(a, b)| a.abs_diff(*b)).max().unwrap();
    assert!(max_delta <= 2, "max channel delta {max_delta}");
    // Where the figure stood there is facade now, not a hole.
    let doc = &s.active().unwrap().doc;
    let flat = kition_photo_compose::flatten(doc);
    let (cx, cy) = ((sc.figure_rect.x0 + sc.figure_rect.x1) / 2, (sc.figure_rect.y0 + sc.figure_rect.y1) / 2);
    let p = flat.px[cy as usize * W + cx as usize];
    assert!(p[3] > 0.99, "opaque behind the figure: {p:?}");
}

#[test]
fn bad_parameters_are_refused() {
    let sc = scene(160, 200);
    let mut s = session(&sc);
    for p in [
        json!({"subjects": [{"area": {"x": 1, "y": 2, "width": 3}}]}),
        json!({"subjects": [{"area": {"x": 0, "y": 0, "width": 0, "height": 10}}]}),
        json!({"names": {"moon": "Moon"}}),
        json!({"overlays": "yes"}),
    ] {
        assert!(s.execute(CMD, p.clone()).is_err(), "{p}");
    }
}
