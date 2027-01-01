use kition_photo_color::{ColorMode, PixelFormat, SampleType};
use kition_photo_doc::{Document, LayerContent, LayerFill, LayerId, Pattern};
use kition_photo_geom::Rect;
use kition_photo_raster::Surface;
use serde_json::{Value, json};

use crate::Session;

/// Document 0 (`w`×`h`, `depth`) with a red 10×10 square at (4, 6) on layer "paint" above the
/// Background, and document 1 (60×50, 8-bit RGB). Document 0 is active.
fn two_docs(w: u32, h: u32, depth: u32) -> (Session, LayerId) {
    let mut s = Session::new();
    s.execute("file.new", json!({"width": w, "height": h, "bitDepth": depth})).unwrap();
    let paint = LayerId(s.execute("layer.new.layer", json!({"name": "paint"})).unwrap()["layer"].as_u64().unwrap());
    s.execute("select.rect", json!({"x": 4, "y": 6, "width": 10, "height": 10})).unwrap();
    s.execute("edit.fill", json!({"color": {"rgb": "#ff0000"}})).unwrap();
    s.execute("edit.deselectAll", json!({})).unwrap();
    s.execute("file.new", json!({"width": 60, "height": 50})).unwrap();
    s.set_active(0);
    (s, paint)
}

fn doc(s: &Session, i: usize) -> &Document {
    &s.documents()[i].doc
}

fn copied(r: &Value) -> LayerId {
    LayerId(r["layers"][0].as_u64().unwrap())
}

fn bounds(s: &Session, i: usize, id: LayerId) -> Rect {
    crate::layer_multi_cmds::layer_bounds(doc(s, i).layer(id).unwrap()).unwrap()
}

#[test]
fn copies_the_selected_layers_above_the_destinations_active_layer_in_one_step() {
    let (mut s, paint) = two_docs(40, 30, 8);
    let source_before = doc(&s, 0).clone();
    let r = s.execute("layer.copyToDocument", json!({"document": 1})).unwrap();
    assert_eq!(r["document"], 1);
    assert_eq!(s.active_index(), Some(1), "the destination becomes the active document");
    let d = doc(&s, 1);
    let id = copied(&r);
    // Layer ids are numbered per document: the copy's is one the destination had not given out
    // (its Background's), whatever number the source layer has in the source.
    assert_ne!(id, d.layers[0].id, "a copy has its own id in the destination");
    assert_eq!(d.layers.len(), 2);
    assert_eq!(d.layers[1].id, id, "above the Background, the destination's active layer");
    assert_eq!(d.layers[1].name, "paint");
    assert_eq!(s.active().unwrap().active_layer, Some(id));
    assert_eq!(bounds(&s, 1, id), Rect::new(4, 6, 14, 16), "same canvas position by default");
    assert_eq!(d.layers[1].surface().unwrap().read_region(Rect::new(5, 7, 6, 8)), vec![1.0, 0.0, 0.0, 1.0]);
    assert_eq!(*doc(&s, 0), source_before, "the source is untouched");
    assert_eq!(doc(&s, 0).layer(paint).map(|l| l.name.as_str()), Some("paint"), "and keeps its layer under its id");
    // One history step in the destination.
    assert!(s.undo());
    assert_eq!(doc(&s, 1).layers.len(), 1);
}

#[test]
fn converts_to_the_destinations_depth_and_colour_mode() {
    for depth in [8, 16, 32] {
        let (mut s, _) = two_docs(40, 30, depth);
        s.set_active(1);
        s.execute("image.mode.grayscale", json!({})).unwrap();
        s.execute("image.mode.bits16", json!({})).unwrap();
        s.set_active(0);
        let r = s.execute("layer.copyToDocument", json!({"document": 1})).unwrap();
        let id = copied(&r);
        let surf = doc(&s, 1).layer(id).unwrap().surface().unwrap();
        assert_eq!(surf.format(), PixelFormat::new(ColorMode::Grayscale, SampleType::U16, true), "from {depth}-bit RGB");
        let px = surf.read_region(Rect::new(5, 7, 6, 8));
        assert!(px[0] > 0.1 && px[0] < 0.9 && px[1] == 1.0, "red as a mid grey, opaque: {px:?}");
    }
}

#[test]
fn places_the_copies_centred_on_the_canvas_on_a_point_or_offset() {
    let (mut s, paint) = two_docs(40, 30, 8);
    let place = |s: &mut Session, p: Value| {
        s.set_active(0);
        let mut p = p;
        p["document"] = json!(1);
        p["layers"] = json!([paint.0]);
        let r = s.execute("layer.copyToDocument", p).unwrap();
        bounds(s, 1, copied(&r))
    };
    assert_eq!(place(&mut s, json!({"center": true})), Rect::new(25, 20, 35, 30));
    assert_eq!(place(&mut s, json!({"at": [10.0, 40.0]})), Rect::new(5, 35, 15, 45));
    assert_eq!(place(&mut s, json!({"offset": [-4, 20]})), Rect::new(0, 26, 10, 36));
    assert_eq!(doc(&s, 1).layers.len(), 4);
}

#[test]
fn a_copied_background_is_an_ordinary_layer_and_several_layers_keep_their_order() {
    let (mut s, paint) = two_docs(40, 30, 8);
    let bg = doc(&s, 0).layers[0].id;
    let r = s.execute("layer.copyToDocument", json!({"document": 1, "layers": [paint.0, bg]})).unwrap();
    let d = doc(&s, 1);
    let names: Vec<&str> = d.layers.iter().map(|l| l.name.as_str()).collect();
    assert_eq!(names, ["Background", "Layer 1", "paint"]);
    assert!(!d.layers[1].locks.transparency && !d.layers[1].locks.position);
    assert_eq!(r["layers"].as_array().unwrap().len(), 2);
    assert_eq!(s.active().unwrap().selected_layers().len(), 2, "the copies are selected");
}

#[test]
fn the_sources_patterns_come_along_once() {
    let (mut s, _) = two_docs(40, 30, 8);
    let mut tile = Surface::new(PixelFormat::new(ColorMode::Rgb, SampleType::U8, true));
    tile.fill_rect(Rect::new(0, 0, 2, 2), &[0.0, 1.0, 0.0, 1.0]);
    let pat = Pattern::new("dots", tile, 2, 2);
    s.edit("add pattern", |d, _| {
        d.patterns.push(pat.clone());
        Ok(())
    })
    .unwrap();
    s.execute("layer.copyToDocument", json!({"document": 1})).unwrap();
    assert_eq!(doc(&s, 1).patterns.iter().filter(|p| p.id == pat.id).count(), 1);
    s.set_active(0);
    s.execute("layer.copyToDocument", json!({"document": 1})).unwrap();
    assert_eq!(doc(&s, 1).patterns.iter().filter(|p| p.id == pat.id).count(), 1, "not twice");
}

#[test]
fn bad_params_and_states_fail_without_changing_anything() {
    let (mut s, _) = two_docs(40, 30, 8);
    let cmd = "layer.copyToDocument";
    for p in [
        json!({}),
        json!({"document": 0}),
        json!({"document": 7}),
        json!({"document": -1}),
        json!({"document": "1"}),
        json!({"document": 1, "source": 9}),
        json!({"document": 1, "layers": [999_999]}),
        json!({"document": 1, "layers": "all"}),
        json!({"document": 1, "layers": []}),
        json!({"document": 1, "at": [1.0]}),
        json!({"document": 1, "at": [f64::MAX, 0.0]}),
        json!({"document": 1, "offset": ["a", 2]}),
        Value::Null,
    ] {
        assert!(s.execute(cmd, p.clone()).is_err(), "{p}");
        assert_eq!(s.active_index(), Some(0), "{p}: the source stays active");
        assert_eq!(doc(&s, 1).layers.len(), 1, "{p}");
    }
    // An Indexed destination has no layers to add to.
    s.set_active(1);
    s.edit("indexed", |d, _| {
        d.mode = ColorMode::Indexed;
        Ok(())
    })
    .unwrap();
    s.set_active(0);
    assert!(s.execute(cmd, json!({"document": 1})).is_err());
    // A single open document: nothing to copy to.
    s.close(1);
    assert!(!s.is_enabled(cmd));
}

#[test]
fn copied_shapes_render_on_the_destination_canvas() {
    let (mut s, _) = two_docs(20, 20, 16);
    s.execute("shape.add", json!({"frame": {"x": 4, "y": 6, "width": 10, "height": 10}, "fill": {"rgb": "#ff0000"}})).unwrap();
    let r = s.execute("layer.copyToDocument", json!({"document": 1, "center": true})).unwrap();
    let id = copied(&r);
    assert_eq!(r["offset"], json!([21, 14]));
    let surface = doc(&s, 1).layer(id).unwrap().surface().unwrap();
    assert_eq!(surface.content_bounds(), Rect::new(25, 20, 35, 30));
    assert_eq!(surface.format(), PixelFormat::RGBA8);
    assert_eq!(s.execute("file.pixel", json!({"x": 30, "y": 25})).unwrap(), json!([1.0, 0.0, 0.0, 1.0]));
    assert!(s.undo());
    assert_eq!(doc(&s, 1).layers.len(), 1);
    assert!(s.redo());
    assert_eq!(bounds(&s, 1, id), Rect::new(25, 20, 35, 30));
}

#[test]
fn copied_shapes_reveal_whats_beyond_the_source_canvas_without_an_offset() {
    let (mut s, _) = two_docs(20, 20, 8);
    s.execute("shape.add", json!({"frame": {"x": 15, "y": 6, "width": 10, "height": 10}})).unwrap();
    let source = s.active().unwrap().active_layer.unwrap();
    let r = s.execute("layer.copyToDocument", json!({"document": 1})).unwrap();
    assert_eq!(bounds(&s, 0, source), Rect::new(15, 6, 20, 16));
    assert_eq!(bounds(&s, 1, copied(&r)), Rect::new(15, 6, 25, 16));
}

#[test]
fn copied_shapes_that_only_their_file_can_draw_keep_their_pixels() {
    let (mut s, _) = two_docs(20, 20, 8);
    s.execute("shape.add", json!({"frame": {"x": 4, "y": 6, "width": 10, "height": 10}, "fill": {"rgb": "#ff0000"}})).unwrap();
    let source = s.active().unwrap().active_layer.unwrap();
    // As a PSD brings it: a pattern in the fill, and the pixels that the file has for the shape.
    s.edit("Pattern fill", |doc, _| {
        let Some(LayerContent::Shape(sh)) = doc.layer_mut(source).map(|l| &mut l.content) else { panic!("a shape") };
        let pattern = LayerFill::Pattern { name: "dots".into(), scale: 1.0, id: "dots".into(), angle: 0.0, link: true, phase: (0.0, 0.0) };
        sh.fill = Some(pattern);
        Ok(())
    })
    .unwrap();
    let pixels = doc(&s, 0).layer(source).unwrap().surface().unwrap().clone();
    let r = s.execute("layer.copyToDocument", json!({"document": 1})).unwrap();
    assert_eq!(r["offset"], json!([0, 0]));
    let all = Rect::new(0, 0, 20, 20);
    assert_eq!(doc(&s, 1).layer(copied(&r)).unwrap().surface().unwrap().read_region(all), pixels.read_region(all));
    assert_eq!(s.execute("file.pixel", json!({"x": 8, "y": 10})).unwrap(), json!([1.0, 0.0, 0.0, 1.0]));
}

#[test]
fn a_color_fill_over_the_whole_canvas_covers_a_larger_one() {
    let (mut s, _) = two_docs(20, 20, 8);
    s.execute("file.activate", json!({"document": 0})).unwrap();
    s.execute("shape.add", json!({"frame": {"x": 0, "y": 0, "width": 20, "height": 20}, "fill": {"rgb": "#ff0000"}})).unwrap();
    let fill = s.active().unwrap().active_layer.unwrap();
    // As a PSD brings a colour fill layer whose vector mask is empty: no outline, and everything inside.
    s.edit("Empty mask", |doc, _| {
        let Some(LayerContent::Shape(sh)) = doc.layer_mut(fill).map(|l| &mut l.content) else { panic!("a shape") };
        sh.path.subpaths.clear();
        sh.path.inverted = true;
        assert!(sh.cache.is_some());
        Ok(())
    })
    .unwrap();
    s.execute("image.canvasSize", json!({"width": 40, "height": 40, "origin": "topLeft"})).unwrap();
    assert_eq!(s.execute("file.pixel", json!({"x": 35, "y": 35})).unwrap(), json!([1.0, 0.0, 0.0, 1.0]));
}
