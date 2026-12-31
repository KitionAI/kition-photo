use super::*;

mod nested;
mod selection;

const DEPTHS: [u64; 3] = [8, 16, 32];
const W: i32 = 64;
const H: i32 = 48;

fn session(depth: u64) -> Session {
    let mut s = Session::new();
    s.execute("file.new", json!({"width": W, "height": H, "bitDepth": depth})).unwrap();
    s.execute("layer.new.layer", json!({})).unwrap();
    s
}

/// Paints a textured block on the active layer, partly outside the canvas (top-left), so
/// conversion has to keep off-canvas pixels and crop/translate correctly.
fn paint(s: &mut Session) {
    s.edit("setup", |doc, active| {
        let surf = doc.layer_mut(active.unwrap()).unwrap().surface_mut().unwrap();
        let fmt = surf.format();
        let r = Rect::new(-6, 5, 40, 38);
        let mut data = Vec::new();
        for y in r.y0..r.y1 {
            for x in r.x0..r.x1 {
                let v = ((x * 7 + y * 13) % 23) as f32 / 22.0;
                let a = if (x + y) % 5 == 0 { 0.5 } else { 1.0 };
                data.extend(kition_photo_raster::from_rgba(&fmt, [v, 1.0 - v, ((x * y) % 7) as f32 / 6.0, a]));
            }
        }
        surf.write_region(r, &data);
        Ok(())
    })
    .unwrap();
}

fn flat(s: &Session) -> Vec<[f32; 4]> {
    kition_photo_compose::flatten(&s.active().unwrap().doc).px
}

fn max_diff(a: &[[f32; 4]], b: &[[f32; 4]]) -> f32 {
    a.iter().zip(b).flat_map(|(p, q)| (0..4).map(move |c| (p[c] - q[c]).abs())).fold(0.0, f32::max)
}

fn mean_diff(a: &[[f32; 4]], b: &[[f32; 4]]) -> f32 {
    let sum: f32 = a.iter().zip(b).map(|(p, q)| (0..4).map(|c| (p[c] - q[c]).abs()).sum::<f32>()).sum();
    sum / (a.len() * 4) as f32
}

fn active_smart(s: &Session) -> ObjectLayer {
    let d = s.active().unwrap();
    match &d.doc.layer(d.active_layer.unwrap()).unwrap().content {
        LayerContent::Smart(sm) => sm.clone(),
        other => panic!("not smart: {}", other.kind_name()),
    }
}

fn convert(s: &mut Session) -> u64 {
    s.execute("layer.objectLayers.convertToObjectLayer", json!({})).unwrap()["layer"].as_u64().unwrap()
}

#[test]
fn conversion_is_pixel_identical_at_every_depth() {
    for depth in DEPTHS {
        let mut s = session(depth);
        paint(&mut s);
        let id = s.active().unwrap().active_layer.unwrap();
        s.edit("opacity", |doc, _| {
            doc.layer_mut(id).unwrap().opacity = 0.6;
            Ok(())
        })
        .unwrap();
        let before = flat(&s);
        convert(&mut s);
        assert_eq!(max_diff(&flat(&s), &before), 0.0, "depth {depth}");
        let d = s.active().unwrap();
        let l = d.doc.layer(d.active_layer.unwrap()).unwrap();
        assert!((l.opacity - 0.6).abs() < 1e-6, "opacity stays on the smart layer");
        let sm = active_smart(&s);
        let SmartSource::Embedded { file_name, bytes } = &sm.source else { panic!() };
        assert!(file_name.ends_with(".kphoto"));
        // The nested document is cropped to the content, including the off-canvas part.
        let inner = decode_source(file_name, bytes).unwrap();
        assert_eq!((inner.size.width, inner.size.height), (46, 33));
        assert_eq!(inner.depth, d.doc.depth);
        assert_eq!(sm.transform, Affine::translate(-6.0, 5.0));
        // Re-rendering from the source reproduces the conversion cache exactly.
        let rendered = render(&d.doc, &sm).unwrap().unwrap();
        let b = Rect::new(-6, 5, 40, 38);
        assert_eq!(rendered.read_region(b), sm.cache.as_ref().unwrap().read_region(b), "depth {depth}");
        s.undo();
        assert_eq!(flat(&s), before);
    }
}

#[test]
fn masked_layer_and_group_convert_within_rounding() {
    let mut s = session(8);
    paint(&mut s);
    s.edit("mask", |doc, active| {
        let l = doc.layer_mut(active.unwrap()).unwrap();
        let mut m = LayerMask::reveal_all();
        m.surface.fill_rect(Rect::new(0, 0, 20, 20), &[0.3]);
        l.mask = Some(m);
        Ok(())
    })
    .unwrap();
    let before = flat(&s);
    convert(&mut s);
    assert!(max_diff(&flat(&s), &before) <= 1.0 / 255.0 + 1e-6);
    // A group converts too (its children move into the nested document).
    s.execute("layer.new.layer", json!({})).unwrap();
    paint(&mut s);
    s.execute("layer.groupLayers", json!({})).unwrap();
    let before = flat(&s);
    convert(&mut s);
    assert!(max_diff(&flat(&s), &before) <= 1.0 / 255.0 + 1e-6);
}

#[test]
fn pattern_fill_converts_to_editable_object_layer_without_losing_its_pattern() {
    let mut s = session(8);
    s.execute("layer.newFillLayer.pattern", json!({"pattern": "Bricks"})).unwrap();
    let before = flat(&s);
    let pattern_id = s.active().unwrap().doc.patterns[0].id.clone();
    assert!(before.iter().any(|p| p[3] > 0.0), "the pattern fill is visible");

    convert(&mut s);
    assert!(max_diff(&flat(&s), &before) < 1e-6, "conversion keeps every pattern pixel");
    let sm = active_smart(&s);
    let SmartSource::Embedded { file_name, bytes } = &sm.source else { panic!("not embedded") };
    let inner = decode_source(file_name, bytes).unwrap();
    assert!(inner.patterns.iter().any(|p| p.id == pattern_id), "the embedded source keeps the pattern resource");

    // The object layer's source remains live after opening and editing its contents.
    let child = s.execute("layer.objectLayers.editContents", json!({})).unwrap()["document"].as_u64().unwrap() as usize;
    assert_eq!(s.active_index(), Some(child));
    assert!(s.active().unwrap().doc.patterns.iter().any(|p| p.id == pattern_id));
    s.set_active(0);
    assert!(max_diff(&flat(&s), &before) < 1e-6);
    s.undo();
    assert!(max_diff(&flat(&s), &before) < 1e-6);
}

#[test]
fn empty_layer_cannot_be_converted() {
    let mut s = session(8);
    assert!(s.execute("layer.objectLayers.convertToObjectLayer", json!({})).is_err());
}

#[test]
fn editable_filters_are_re_editable() {
    for depth in [8, 16] {
        let mut s = session(depth);
        paint(&mut s);
        // Contents of this test's own: the decode cache is the process's, keyed by the contents'
        // bytes, and a `.kphoto` names no document handle, so other tests' identical layers would
        // share its entry and its count.
        let active = s.active().unwrap().active_layer.unwrap();
        s.execute("layer.setProps", json!({"layer": active.0, "name": format!("Re-editable at {depth} bits")})).unwrap();
        let original = flat(&s);
        s.execute("filter.convertForEditableFilters", json!({})).unwrap();
        assert!(!s.is_enabled("filter.convertForEditableFilters"), "already smart");
        s.execute("filter.blur.gaussianBlur", json!({"radius": 2})).unwrap();
        let r2 = flat(&s);
        assert!(max_diff(&r2, &original) > 0.05);
        let sm = active_smart(&s);
        assert_eq!(sm.editable_filters.len(), 1);
        let SmartSource::Embedded { bytes, .. } = &sm.source else { panic!() };
        // Change the radius: the result comes from the source, not from the blurred pixels.
        s.execute("layer.editableFilter.setParams", json!({"index": 0, "params": {"radius": 6}})).unwrap();
        let r6 = flat(&s);
        assert!(max_diff(&r6, &r2) > 0.01);
        s.execute("layer.editableFilter.setParams", json!({"params": {"radius": 2}})).unwrap();
        assert!(max_diff(&flat(&s), &r2) < 1e-6, "same params, same pixels");
        // Hiding the filter shows the original exactly.
        s.execute("layer.editableFilter.setVisible", json!({"index": 0})).unwrap();
        assert_eq!(flat(&s), original);
        assert!(!active_smart(&s).editable_filters[0].visible);
        s.undo();
        assert!(max_diff(&flat(&s), &r2) < 1e-6);
        s.redo();
        assert_eq!(flat(&s), original);
        // All of that decoded the contents at most once (the conversion seeded the cache).
        assert!(source_decode_count(bytes, s.active().unwrap().doc.pixel_format()) <= 1);
    }
}

#[test]
fn filter_stack_order_blend_disable_and_clear() {
    let mut s = session(8);
    paint(&mut s);
    let original = flat(&s);
    convert(&mut s);
    s.execute("filter.other.offset", json!({"horizontal": 5, "undefinedAreas": "transparent"})).unwrap();
    s.execute("filter.blur.gaussianBlur", json!({"radius": 3})).unwrap();
    let ab = flat(&s);
    s.execute("layer.editableFilter.move", json!({"index": 1, "to": 0})).unwrap();
    assert_eq!(active_smart(&s).editable_filters[0].command, "filter.blur.gaussianBlur");
    assert!(max_diff(&flat(&s), &ab) > 1e-3, "order matters");
    s.undo();
    assert_eq!(flat(&s), ab);
    // 0 % opacity on both filters = original.
    s.execute("layer.editableFilter.blendingOptions", json!({"index": 0, "opacity": 0})).unwrap();
    s.execute("layer.editableFilter.blendingOptions", json!({"index": 1, "opacity": 0, "blend": "multiply"})).unwrap();
    assert!(max_diff(&flat(&s), &original) < 1e-6);
    assert_eq!(active_smart(&s).editable_filters[1].blend, BlendMode::Multiply);
    assert!(s.execute("layer.editableFilter.blendingOptions", json!({"blend": "nope"})).is_err());
    s.undo();
    s.undo();
    s.execute("layer.editableFilter.disableEditableFilters", json!({})).unwrap();
    assert_eq!(flat(&s), original);
    assert!(!active_smart(&s).filters_enabled);
    s.execute("layer.editableFilter.disableEditableFilters", json!({})).unwrap();
    assert_eq!(flat(&s), ab);
    s.execute("layer.editableFilter.delete", json!({"index": 0})).unwrap();
    assert_eq!(active_smart(&s).editable_filters.len(), 1);
    assert!(s.execute("layer.editableFilter.delete", json!({"index": 5})).is_err());
    s.execute("layer.editableFilter.clearEditableFilters", json!({})).unwrap();
    assert_eq!(flat(&s), original);
    assert!(!s.is_enabled("layer.editableFilter.clearEditableFilters"));
}

/// An explicit `layer` target is checked instead of the active layer, which stays
/// active; without one the commands still follow the active layer (menus).
#[test]
fn editable_filter_commands_check_an_explicit_layer_target() {
    let mut s = session(8);
    paint(&mut s);
    let so = convert(&mut s);
    s.execute("filter.sharpen.smartSharpen", json!({"amount": 0.65, "radius": 1})).unwrap();
    let curves = s.execute("layer.newAdjustmentLayer.curves", json!({"points": [[0, 0], [255, 255]]})).unwrap()["layer"].as_u64().unwrap();
    let active = |s: &Session| s.active().unwrap().active_layer.unwrap().0;
    assert_eq!(active(&s), curves);
    let filter = |s: &Session| match &s.active().unwrap().doc.layer(LayerId(so)).unwrap().content {
        LayerContent::Smart(sm) => sm.editable_filters[0].clone(),
        other => panic!("not smart: {}", other.kind_name()),
    };
    // No target: the active Curves layer decides, as the menu shows.
    assert!(!s.is_enabled("layer.editableFilter.setParams"));
    assert!(matches!(s.execute("layer.editableFilter.setParams", json!({"params": {"amount": 0.8}})), Err(EngineError::Disabled(..))));
    let r = s.execute("layer.editableFilter.setParams", json!({"layer": so, "index": 0, "params": {"amount": 0.8}})).unwrap();
    assert_eq!(r, json!({"layer": so}));
    assert_eq!(filter(&s).params["amount"], json!(0.8));
    s.execute("layer.editableFilter.setVisible", json!({"layer": so, "hidden": true})).unwrap();
    assert!(!filter(&s).visible);
    assert_eq!(active(&s), curves, "the active layer stays");
    // A target that isn't an object layer with filters is still refused, and the active layer stays.
    assert!(matches!(s.execute("layer.editableFilter.setParams", json!({"layer": curves, "params": {}})), Err(EngineError::Disabled(..))));
    assert!(s.execute("layer.editableFilter.setParams", json!({"layer": 999_999, "params": {}})).is_err());
    assert_eq!(active(&s), curves);
}

/// An editable filter's word parameters take only the filter's words, as the filter command does:
/// Extrude's `kind` is refused, not drawn as blocks, and the filter keeps its parameters.
#[test]
fn an_unknown_word_in_an_editable_filter_is_refused() {
    let mut s = session(8);
    paint(&mut s);
    let so = convert(&mut s);
    assert!(s.execute("filter.stylize.extrude", json!({"kind": "cubes", "size": 4, "depth": 4})).is_err());
    s.execute("filter.stylize.extrude", json!({"kind": "pyramids", "size": 4, "depth": 4})).unwrap();
    let error = s.execute("layer.editableFilter.setParams", json!({"layer": so, "params": {"kind": "cubes"}})).unwrap_err().to_string();
    assert!(error.contains("kind") && error.contains("cubes") && error.contains("blocks, pyramids"), "{error}");
    match &s.active().unwrap().doc.layer(LayerId(so)).unwrap().content {
        LayerContent::Smart(sm) => assert_eq!(sm.editable_filters[0].params["kind"], json!("pyramids")),
        other => panic!("not smart: {}", other.kind_name()),
    }
    s.execute("layer.editableFilter.setParams", json!({"layer": so, "params": {"kind": "blocks"}})).unwrap();
}

#[test]
fn selection_becomes_the_filter_mask() {
    let mut s = session(8);
    paint(&mut s);
    let original = flat(&s);
    convert(&mut s);
    s.execute("select.rect", json!({"x": 0, "y": 0, "width": 16, "height": 48})).unwrap();
    s.execute("filter.blur.gaussianBlur", json!({"radius": 3})).unwrap();
    assert!(active_smart(&s).filter_mask.is_some());
    let px = flat(&s);
    let at = |v: &Vec<[f32; 4]>, x: i32, y: i32| v[(y * W + x) as usize];
    assert_eq!(at(&px, 30, 20), at(&original, 30, 20), "outside the mask: unfiltered");
    assert_ne!(at(&px, 6, 20), at(&original, 6, 20), "inside the mask: filtered");
    s.execute("layer.editableFilter.disableFilterMask", json!({})).unwrap();
    assert_ne!(at(&flat(&s), 30, 20), at(&original, 30, 20));
    s.execute("layer.editableFilter.deleteFilterMask", json!({})).unwrap();
    assert!(active_smart(&s).filter_mask.is_none());
    assert!(!s.is_enabled("layer.editableFilter.deleteFilterMask"));
}

/// Scales `id` to 10 % around the origin and back, returning the composite.
fn shrink_and_grow(s: &mut Session, id: u64) -> Vec<[f32; 4]> {
    s.execute("edit.transform", json!({"layer": id, "matrix": [0.1, 0, 0, 0.1, 0, 0]})).unwrap();
    s.execute("edit.transform", json!({"layer": id, "matrix": [10, 0, 0, 10, 0, 0]})).unwrap();
    flat(s)
}

#[test]
fn transforms_re_render_from_source_losslessly() {
    let mut raster = session(8);
    paint(&mut raster);
    let original = flat(&raster);
    let rid = raster.active().unwrap().active_layer.unwrap().0;
    let raster_result = shrink_and_grow(&mut raster, rid);

    let mut smart = session(8);
    paint(&mut smart);
    let sid = convert(&mut smart);
    // Scaled down, the object layer really is small...
    smart.execute("edit.transform", json!({"layer": sid, "matrix": [0.1, 0, 0, 0.1, 0, 0]})).unwrap();
    let small = active_smart(&smart).cache.unwrap().content_bounds();
    assert!(small.width() <= 7, "{small:?}");
    // ...and scaled back up it is the original again.
    smart.execute("edit.transform", json!({"layer": sid, "matrix": [10, 0, 0, 10, 0, 0]})).unwrap();
    let smart_result = flat(&smart);
    let (es, er) = (mean_diff(&smart_result, &original), mean_diff(&raster_result, &original));
    assert!(es < 1e-6, "smart error {es}");
    assert!(er > 0.02, "raster error {er}");
    // A non-integer move re-renders with bicubic; moving back is exact again.
    smart.execute("edit.transform", json!({"layer": sid, "matrix": [1, 0, 0, 1, 0.5, 0.25]})).unwrap();
    assert!(max_diff(&flat(&smart), &original) > 0.01);
    smart.execute("edit.transform", json!({"layer": sid, "matrix": [1, 0, 0, 1, -0.5, -0.25]})).unwrap();
    assert!(max_diff(&flat(&smart), &original) < 1e-6);
    // Whole-pixel moves (Move tool) shift without re-rendering.
    smart.execute("layer.translate", json!({"dx": 3, "dy": -2})).unwrap();
    assert_eq!(active_smart(&smart).transform, Affine::translate(-3.0, 3.0));
    // Perspective keeps the full projective placement (and stays an object layer).
    smart.execute("edit.transform", json!({"layer": sid, "quad": [[0, 0], [10, 0], [12, 10], [-2, 10]]})).unwrap();
    assert!(active_smart(&smart).perspective.is_some());
}

#[test]
fn filters_follow_transforms() {
    let mut s = session(16);
    paint(&mut s);
    let id = convert(&mut s);
    s.execute("filter.blur.gaussianBlur", json!({"radius": 2})).unwrap();
    let blurred = flat(&s);
    s.execute("edit.transform", json!({"layer": id, "matrix": [2, 0, 0, 2, 0, 0]})).unwrap();
    assert_eq!(active_smart(&s).editable_filters.len(), 1);
    s.execute("edit.transform", json!({"layer": id, "matrix": [0.5, 0, 0, 0.5, 0, 0]})).unwrap();
    assert!(max_diff(&flat(&s), &blurred) < 1e-6, "filter re-applied to the re-rendered source");
}

#[test]
fn edit_contents_updates_the_parent() {
    let mut s = session(8);
    paint(&mut s);
    let id = convert(&mut s);
    let before = flat(&s);
    let r = s.execute("layer.objectLayers.editContents", json!({})).unwrap();
    let child = r["document"].as_u64().unwrap() as usize;
    assert_eq!(s.active_index(), Some(child));
    assert!(s.is_enabled("layer.objectLayers.saveContents"));
    // Paint the nested document's layer solid red.
    s.edit("paint", |doc, _| {
        let l = &mut doc.layers[0];
        let b = Rect::new(0, 0, 46, 33);
        l.surface_mut().unwrap().fill_rect(b, &[1.0, 0.0, 0.0, 1.0]);
        Ok(())
    })
    .unwrap();
    s.execute("layer.objectLayers.saveContents", json!({})).unwrap();
    assert!(!s.active().unwrap().is_dirty());
    s.set_active(0);
    let after = flat(&s);
    assert_eq!(after[(20 * W + 10) as usize], [1.0, 0.0, 0.0, 1.0]);
    assert_ne!(after, before);
    s.undo();
    assert_eq!(flat(&s), before, "the update is one undoable step in the parent");
    s.redo();
    // Editing the same object layer again switches to the open document, no second copy.
    let open = s.documents().len();
    let again = s.execute("layer.objectLayers.editContents", json!({})).unwrap();
    assert_eq!((again["document"].as_u64(), s.active_index(), s.documents().len()), (Some(child as u64), Some(child), open));
    // Closing an edited contents document also commits it.
    s.set_active(child);
    s.edit("paint2", |doc, _| {
        doc.layers[0].surface_mut().unwrap().fill_rect(Rect::new(0, 0, 46, 33), &[0.0, 0.0, 1.0, 1.0]);
        Ok(())
    })
    .unwrap();
    s.execute("file.close", json!({})).unwrap();
    assert!(s.smart_links.is_empty());
    s.set_active(0);
    assert_eq!(flat(&s)[(20 * W + 10) as usize], [0.0, 0.0, 1.0, 1.0]);
    let d = s.active().unwrap();
    assert!(matches!(d.doc.layer(LayerId(id)).unwrap().content, LayerContent::Smart(_)));
}

#[test]
fn rasterize_and_via_copy() {
    let mut s = session(8);
    paint(&mut s);
    convert(&mut s);
    s.execute("filter.blur.gaussianBlur", json!({"radius": 2})).unwrap();
    let blurred = flat(&s);
    // Via copy: an independent object layer above.
    let copy = s.execute("layer.objectLayers.newObjectLayerViaCopy", json!({})).unwrap()["layer"].as_u64().unwrap();
    assert_eq!(s.active().unwrap().active_layer, Some(LayerId(copy)));
    s.execute("layer.editableFilter.setParams", json!({"params": {"radius": 8}})).unwrap();
    let d = s.active().unwrap();
    let n_smart = d.doc.walk().iter().filter(|(_, _, l)| matches!(l.content, LayerContent::Smart(_))).count();
    assert_eq!(n_smart, 2);
    s.execute("edit.undo", json!({})).unwrap();
    s.execute("edit.undo", json!({})).unwrap();
    s.execute("layer.objectLayers.rasterize", json!({})).unwrap();
    let d = s.active().unwrap();
    assert!(matches!(d.doc.layer(d.active_layer.unwrap()).unwrap().content, LayerContent::Raster(_)));
    assert!(max_diff(&flat(&s), &blurred) <= 1.0 / 255.0 + 1e-6);
    assert!(!s.is_enabled("layer.objectLayers.rasterize"));
}

#[test]
fn kition_photo_round_trip_keeps_live_object_layers() {
    for depth in [8, 16] {
        let mut s = session(depth);
        paint(&mut s);
        convert(&mut s);
        s.execute("filter.blur.gaussianBlur", json!({"radius": 2})).unwrap();
        s.execute("select.rect", json!({"x": 0, "y": 0, "width": 30, "height": 30})).unwrap();
        s.execute("filter.noise.addNoise", json!({"amount": 0.2, "seed": 3})).unwrap();
        s.execute("layer.editableFilter.blendingOptions", json!({"opacity": 0.5, "blend": "screen"})).unwrap();
        let doc = s.active().unwrap().doc.clone();
        let bytes = crate::kition_photo_bridge::save_document(&doc).unwrap();
        let back = crate::kition_photo_bridge::open_document(&bytes).unwrap();
        let id = s.active().unwrap().active_layer.unwrap();
        let (a, b) = (smart(&doc, id).unwrap(), smart(&back, id).unwrap());
        assert_eq!(a, b, "depth {depth}");
        assert_eq!(b.editable_filters.len(), 2);
        assert!(b.filter_mask.is_some());
        // Still live after loading: re-editing works and matches a fresh render.
        let mut s2 = Session::new();
        s2.add_document(back, None);
        s2.select_layer(id).unwrap();
        s2.execute("layer.editableFilter.setVisible", json!({"index": 1, "hidden": true})).unwrap();
        s.execute("layer.editableFilter.setVisible", json!({"index": 1, "hidden": true})).unwrap();
        assert_eq!(flat(&s2), flat(&s));
    }
}

#[test]
fn psd_placed_layer_renders_from_lnk2_data() {
    // A PNG embedded the way PSD files store placed files: a global lnk2 block keyed by uuid.
    let mut inner = Document::with_background(
        "in",
        Size::new(10, 8),
        kition_photo_color::ColorMode::Rgb,
        kition_photo_color::SampleType::U8,
        kition_photo_color::Color::rgba(0.0, 1.0, 0.0, 1.0),
    );
    inner.layers[0].surface_mut().unwrap().fill_rect(Rect::new(0, 0, 5, 8), &[1.0, 0.0, 0.0, 1.0]);
    let png = kition_photo_io::export(&inner, "png", &Default::default()).unwrap().bytes;
    let lnk2 = kition_photo_io::linked::encode_linked_file(&kition_photo_io::linked::LinkedFile {
        uuid: "uuid-1".into(),
        file_name: "in.png".into(),
        bytes: png,
    });
    let mut s = session(8);
    s.edit("place", |doc, active| {
        doc.metadata.psd_global_blocks.push((*b"8BIM", *b"lnk2", Arc::new(lnk2)));
        // The file's stored rendering (deliberately different, to see the re-render happen).
        let mut cache = Surface::new(doc.pixel_format());
        cache.fill_rect(Rect::new(20, 10, 40, 26), &[0.0, 0.0, 1.0, 1.0]);
        let mut sm = ObjectLayer::new(SmartSource::Linked { path: "uuid-1".into() }, Affine { m: [2.0, 0.0, 0.0, 2.0, 20.0, 10.0] }, Some(cache));
        sm.psd_raw = Some(Arc::new(vec![1, 2, 3]));
        let mut l = Layer::new("placed", LayerContent::Smart(sm));
        l.psd_blocks.push((*b"SoLd", Arc::new(vec![1, 2, 3])));
        *active = Some(doc.insert_above(*active, l));
        Ok(())
    })
    .unwrap();
    // Nothing re-renders until something changes (PSD round trips stay byte-stable).
    assert_eq!(active_smart(&s).cache.unwrap().rgba(25, 12), [0.0, 0.0, 1.0, 1.0]);
    s.execute("filter.other.offset", json!({"horizontal": 0})).unwrap();
    let c = active_smart(&s).cache.unwrap();
    assert_eq!(c.rgba(23, 15), [1.0, 0.0, 0.0, 1.0], "left half red, from the source");
    assert_eq!(c.rgba(37, 15), [0.0, 1.0, 0.0, 1.0]);
    assert!(active_smart(&s).psd_raw.is_some(), "filters alone keep the placed-layer block");
    // Embedding resolves the lnk2 data.
    assert!(s.is_enabled("layer.objectLayers.convertToEmbedded"));
    s.execute("layer.objectLayers.convertToEmbedded", json!({})).unwrap();
    assert!(matches!(active_smart(&s).source, SmartSource::Embedded { ref file_name, .. } if file_name == "in.png"));
}

#[test]
fn export_replace_and_linked_contents() {
    let dir = std::env::temp_dir().join(format!("kition-photo-smart-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut s = session(8);
    paint(&mut s);
    convert(&mut s);
    let out = dir.join("contents.kphoto");
    s.execute("layer.objectLayers.exportContents", json!({"path": out.to_str().unwrap()})).unwrap();
    assert!(kition_photo_format::is_kphoto(&std::fs::read(&out).unwrap()));
    // Replace with a flat PNG.
    let png_doc = Document::with_background(
        "p",
        Size::new(4, 4),
        kition_photo_color::ColorMode::Rgb,
        kition_photo_color::SampleType::U8,
        kition_photo_color::Color::rgba(1.0, 1.0, 0.0, 1.0),
    );
    let png = dir.join("yellow.png");
    std::fs::write(&png, kition_photo_io::export(&png_doc, "png", &Default::default()).unwrap().bytes).unwrap();
    s.execute("layer.objectLayers.replaceContents", json!({"path": png.to_str().unwrap()})).unwrap();
    let sm = active_smart(&s);
    assert_eq!(sm.cache.as_ref().unwrap().content_bounds(), Rect::new(-6, 5, -2, 9), "transform kept");
    assert!(s.execute("layer.objectLayers.replaceContents", json!({})).is_err());
    // Linked: write out, edit the file, update.
    let linked = dir.join("linked.png");
    s.execute("layer.objectLayers.convertToLinked", json!({"path": linked.to_str().unwrap()})).unwrap();
    assert!(matches!(active_smart(&s).source, SmartSource::Linked { .. }));
    let mut red = png_doc.clone();
    let rb = red.bounds();
    red.layers[0].surface_mut().unwrap().fill_rect(rb, &[1.0, 0.0, 0.0, 1.0]);
    std::fs::write(&linked, kition_photo_io::export(&red, "png", &Default::default()).unwrap().bytes).unwrap();
    s.execute("layer.objectLayers.updateAllModifiedContent", json!({})).unwrap();
    assert_eq!(active_smart(&s).cache.unwrap().rgba(-5, 6), [1.0, 0.0, 0.0, 1.0]);
    s.execute("layer.objectLayers.convertToEmbedded", json!({})).unwrap();
    std::fs::remove_dir_all(&dir).ok();
    // Missing linked file: re-rendering fails cleanly and changes nothing.
    s.execute("layer.objectLayers.relinkToFile", json!({"path": dir.join("gone.png").to_str().unwrap()})).unwrap_err();
    assert!(matches!(active_smart(&s).source, SmartSource::Embedded { .. }));
}

#[test]
fn commands_are_registered_with_catalog_ids() {
    for id in [
        "layer.objectLayers.convertToObjectLayer",
        "filter.convertForEditableFilters",
        "layer.objectLayers.newObjectLayerViaCopy",
        "layer.objectLayers.rasterize",
        "layer.objectLayers.editContents",
        "layer.objectLayers.replaceContents",
        "layer.objectLayers.exportContents",
        "layer.objectLayers.updateModifiedContent",
        "layer.objectLayers.updateAllModifiedContent",
        "layer.objectLayers.convertToEmbedded",
        "layer.objectLayers.convertToLinked",
        "layer.objectLayers.relinkToFile",
        "layer.editableFilter.disableEditableFilters",
        "layer.editableFilter.clearEditableFilters",
        "layer.editableFilter.blendingOptions",
        "layer.editableFilter.deleteFilterMask",
        "layer.editableFilter.disableFilterMask",
    ] {
        let spec = crate::commands::find(id).unwrap_or_else(|| panic!("{id}"));
        assert!(!spec.menu.is_empty(), "{id}");
    }
    let s = Session::new();
    assert!(!s.is_enabled("layer.objectLayers.convertToObjectLayer"));
    assert!(!s.is_enabled("layer.objectLayers.editContents"));
}

#[test]
fn editable_filter_blur_repeats_the_canvas_edge_like_a_layer_filter() {
    for depth in [8, 32] {
        let fill_canvas = |s: &mut Session| {
            s.edit("setup", |doc, active| {
                let surf = doc.layer_mut(active.unwrap()).unwrap().surface_mut().unwrap();
                let fmt = surf.format();
                let r = Rect::new(0, 0, W, H);
                let mut data = Vec::new();
                for y in r.y0..r.y1 {
                    for x in r.x0..r.x1 {
                        let v = if (x / 8 + y / 8) % 2 == 0 { 0.2 } else { 0.9 };
                        data.extend(kition_photo_raster::from_rgba(&fmt, [v, 0.5, 1.0 - v, 1.0]));
                    }
                }
                surf.write_region(r, &data);
                Ok(())
            })
            .unwrap();
        };
        let mut layer = session(depth);
        fill_canvas(&mut layer);
        layer.execute("filter.blur.gaussianBlur", json!({"radius": 4})).unwrap();
        let mut smart = session(depth);
        fill_canvas(&mut smart);
        convert(&mut smart);
        smart.execute("filter.blur.gaussianBlur", json!({"radius": 4})).unwrap();
        let (a, b) = (flat(&layer), flat(&smart));
        // The corner stays opaque (no transparency fades in from outside the canvas).
        assert!((b[0][3] - 1.0).abs() < 1e-3, "corner alpha {}", b[0][3]);
        assert!(max_diff(&a, &b) < 2.0 / 255.0, "smart re-render matches the layer filter ({depth}-bit)");
    }
}

/// A distorted object layer keeps its fourth corner: through Edit Contents → Save (which
/// re-renders from the source) the placement and the rendered corners don't move.
#[test]
fn distort_survives_edit_contents() {
    let mut s = session(8);
    paint(&mut s);
    let id = convert(&mut s);
    let r = active_smart(&s).cache.unwrap().content_bounds();
    let (x0, y0, x1, y1) = (r.x0, r.y0, r.x1, r.y1);
    // Distort: only the bottom-right corner moves (in by 12, up by 8): not a parallelogram.
    let quad = json!([[x0, y0], [x1, y0], [x1 - 12, y1 - 8], [x0, y1]]);
    s.execute("edit.transform", json!({"layer": id, "frame": {"x": x0, "y": y0, "width": x1 - x0, "height": y1 - y0}, "quad": quad})).unwrap();
    let placed = active_smart(&s);
    assert!(placed.perspective.is_some(), "Distort keeps a projective placement");
    let before = flat(&s);
    s.execute("layer.objectLayers.editContents", json!({})).unwrap();
    s.execute("layer.objectLayers.saveContents", json!({})).unwrap();
    s.set_active(0);
    assert_eq!(active_smart(&s).perspective, placed.perspective, "the placement survives the save");
    assert!(mean_diff(&before, &flat(&s)) < 0.01, "the re-render matches the distorted look");
    // The bottom-right of the original frame is now empty: the corner really moved in.
    let sm = active_smart(&s);
    let c = sm.cache.as_ref().unwrap();
    assert_eq!(c.rgba(x1 - 2, y1 - 2)[3], 0.0, "no pixels where the corner used to be");
}

/// Warp handles on a distorted object layer sit on its four distorted corners (the warp is mapped
/// through the full projective placement, not its affine approximation), and warping it keeps the
/// Distort placement.
#[test]
fn warp_on_a_distorted_object_layer_follows_the_corners() {
    let mut s = session(8);
    paint(&mut s);
    let id = convert(&mut s);
    let r = active_smart(&s).cache.unwrap().content_bounds();
    let (x0, y0, x1, y1) = (f64::from(r.x0), f64::from(r.y0), f64::from(r.x1), f64::from(r.y1));
    let quad = [[x0, y0], [x1, y0], [x1 - 12.0, y1 - 8.0], [x0, y1]];
    s.execute("edit.transform", json!({"layer": id, "frame": {"x": x0, "y": y0, "width": x1 - x0, "height": y1 - y0}, "quad": quad})).unwrap();
    let mut sm = active_smart(&s);
    let h = placement(&sm);
    let inv = h.inverse().unwrap();
    let src: Vec<(f64, f64)> = quad.iter().map(|p| inv.apply(p[0], p[1])).collect();
    let b = src.iter().fold([f64::MAX, f64::MAX, f64::MIN, f64::MIN], |b, p| [b[0].min(p.0), b[1].min(p.1), b[2].max(p.0), b[3].max(p.1)]);
    sm.warp = Some(kition_photo_geom::warp::Warp::custom(kition_photo_geom::warp::BezierMesh::identity(b, 1, 1), b));
    let layer = Layer::new("w", LayerContent::Smart(sm));
    let doc_warp = crate::warp_cmds::smart_warp_doc_space(&layer).unwrap();
    let pts = doc_warp.mesh.unwrap().points;
    for (q, i) in quad.iter().zip([0usize, 3, 15, 12]) {
        let p = pts[i];
        assert!((p[0] - q[0]).abs() < 1e-6 && (p[1] - q[1]).abs() < 1e-6, "corner {i}: {p:?} vs {q:?}");
    }
    // Warping the distorted object layer works and keeps its projective placement.
    let before = active_smart(&s).perspective;
    assert!(before.is_some());
    s.execute("edit.transform.warp", json!({"style": "arc", "bend": 0.3})).unwrap();
    let after = active_smart(&s);
    assert!(after.warp.is_some());
    assert_eq!(after.perspective, before);
}

fn convert_to_layers(s: &mut Session) -> Value {
    s.execute("layer.objectLayers.convertToLayers", json!({})).unwrap()
}

fn active_layer(s: &Session) -> Layer {
    let d = s.active().unwrap();
    d.doc.layer(d.active_layer.unwrap()).unwrap().clone()
}

#[test]
fn convert_to_layers_round_trips_a_layer_at_every_depth() {
    for depth in DEPTHS {
        let mut s = session(depth);
        paint(&mut s);
        let id = s.active().unwrap().active_layer.unwrap();
        s.edit("props", |doc, _| {
            let l = doc.layer_mut(id).unwrap();
            l.name = "Sky".into();
            l.opacity = 0.6;
            l.blend = BlendMode::Multiply;
            Ok(())
        })
        .unwrap();
        let before = flat(&s);
        convert(&mut s);
        let smart = flat(&s);
        let r = convert_to_layers(&mut s);
        assert_eq!(r["group"], false, "one layer replaces the object layer");
        let l = active_layer(&s);
        assert_eq!(l.id.0, r["layer"].as_u64().unwrap());
        assert!(matches!(&l.content, LayerContent::Raster(px) if px.format() == s.active().unwrap().doc.pixel_format()), "depth {depth}");
        assert_eq!((l.name.as_str(), l.blend), ("Sky", BlendMode::Multiply));
        assert!((l.opacity - 0.6).abs() < 1e-6);
        assert_eq!(max_diff(&flat(&s), &before), 0.0, "depth {depth}: whole-pixel placement is exact");
        s.undo();
        assert!(matches!(active_layer(&s).content, LayerContent::Smart(_)), "one undoable step");
        assert_eq!(flat(&s), smart);
    }
}

#[test]
fn convert_to_layers_unpacks_several_layers_into_a_group_with_the_smart_layers_properties() {
    let mut s = session(8);
    paint(&mut s);
    let id = convert(&mut s);
    s.execute("layer.setProps", json!({"layer": id, "name": "Placed", "opacity": 0.5})).unwrap();
    // A second layer inside the contents (Edit Contents, then save).
    let child = s.execute("layer.objectLayers.editContents", json!({})).unwrap()["document"].as_u64().unwrap() as usize;
    s.execute("layer.new.layer", json!({"name": "Top"})).unwrap();
    s.edit("paint", |doc, active| {
        doc.layer_mut(active.unwrap()).unwrap().surface_mut().unwrap().fill_rect(Rect::new(2, 2, 8, 8), &[0.0, 0.0, 1.0, 1.0]);
        Ok(())
    })
    .unwrap();
    s.execute("layer.objectLayers.saveContents", json!({})).unwrap();
    s.execute("file.close", json!({})).unwrap();
    assert_ne!(s.active_index(), Some(child));
    s.execute("filter.blur.gaussianBlur", json!({"radius": 2})).unwrap();
    s.execute("filter.blur.gaussianBlur", json!({"radius": 1})).unwrap();
    // Without the filters, the object layer looks exactly like the unpacked group.
    s.execute("layer.editableFilter.disableEditableFilters", json!({})).unwrap();
    let before = flat(&s);
    let r = convert_to_layers(&mut s);
    assert_eq!((r["group"].as_bool(), r["discardedEditableFilters"].as_u64()), (Some(true), Some(2)));
    let g = active_layer(&s);
    assert_eq!((g.name.as_str(), g.blend), ("Placed", BlendMode::Normal), "named after the object layer, isolated");
    assert!((g.opacity - 0.5).abs() < 1e-6);
    let names: Vec<_> = g.children().unwrap().iter().map(|c| c.name.as_str()).collect();
    assert_eq!(names.last(), Some(&"Top"));
    assert_eq!(names.len(), 2);
    assert!(max_diff(&flat(&s), &before) <= 1.0 / 255.0 + 1e-6);
    assert!(!s.is_enabled("layer.objectLayers.convertToLayers"), "a group isn't an object layer");
}

#[test]
fn convert_to_layers_keeps_a_smart_layer_mask_on_a_group() {
    let mut s = session(16);
    paint(&mut s);
    convert(&mut s);
    s.execute("layer.layerMask.hideAll", json!({})).unwrap();
    let before = flat(&s);
    assert!(convert_to_layers(&mut s)["group"].as_bool().unwrap(), "the mask can't fold into the layer");
    let g = active_layer(&s);
    assert!(g.mask.is_some() && g.children().unwrap()[0].mask.is_none());
    assert_eq!(max_diff(&flat(&s), &before), 0.0);
}

#[test]
fn convert_to_layers_applies_the_placement() {
    let mut s = session(8);
    paint(&mut s);
    let id = convert(&mut s);
    s.execute("edit.transform", json!({"layer": id, "matrix": [0.5, 0, 0, 0.5, 10.25, 3]})).unwrap();
    let before = flat(&s);
    convert_to_layers(&mut s);
    let l = active_layer(&s);
    assert!(matches!(l.content, LayerContent::Raster(_)));
    assert!(mean_diff(&flat(&s), &before) < 2e-3, "{}", mean_diff(&flat(&s), &before));
    // Distort keeps the projective placement for pixels.
    let mut s = session(8);
    paint(&mut s);
    let id = convert(&mut s);
    s.execute("edit.transform", json!({"layer": id, "quad": [[0, 0], [30, 0], [36, 30], [-4, 30]]})).unwrap();
    let before = flat(&s);
    convert_to_layers(&mut s);
    assert!(mean_diff(&flat(&s), &before) < 2e-3);
}

#[test]
fn convert_to_layers_rejects_what_it_cannot_unpack() {
    let mut s = session(8);
    assert!(!s.is_enabled("layer.objectLayers.convertToLayers"));
    assert!(s.execute("layer.objectLayers.convertToLayers", json!({})).is_err());
    paint(&mut s);
    let raster = s.active().unwrap().active_layer.unwrap().0;
    let id = convert(&mut s);
    // Bad targets fail without panicking: a pixel layer, a missing layer.
    for p in [json!({"layer": raster}), json!({"layer": u64::MAX})] {
        assert!(s.execute("layer.objectLayers.convertToLayers", p).is_err());
    }
    // A warp can't be applied to the unpacked layers: an error, and the document is unchanged.
    s.execute("edit.transform.warp", json!({"layer": id, "style": "arc", "bend": 0.3})).unwrap();
    let steps = s.active().unwrap().history.entries().len();
    assert!(s.execute("layer.objectLayers.convertToLayers", json!({})).is_err());
    assert_eq!(s.active().unwrap().history.entries().len(), steps);
}

#[test]
fn convert_to_layers_conforms_the_contents_to_the_document_mode_and_depth() {
    let mut s = session(8);
    paint(&mut s);
    convert(&mut s);
    // The contents stay 8-bit RGB while the document becomes 16-bit grayscale.
    s.execute("image.mode.bits16", json!({})).unwrap();
    s.execute("image.mode.grayscale", json!({})).unwrap();
    convert_to_layers(&mut s);
    let fmt = s.active().unwrap().doc.pixel_format();
    assert!(matches!(&active_layer(&s).content, LayerContent::Raster(px) if px.format().mode == fmt.mode && px.format().sample == fmt.sample));
}

fn deny_contents_paths(cmd: &str, p: &Value) -> Result<()> {
    if matches!(cmd, "layer.objectLayers.editContents" | "layer.objectLayers.convertToLayers" | "layer.objectLayers.saveContents")
        && p.get("path").is_some()
    {
        return Err(other(format!("source path refused: {cmd}: {}", p["path"])));
    }
    Ok(())
}

#[test]
fn automation_smart_contents_accepts_memory_sources_and_explicit_targets() {
    for (depth, psd_uuid) in [(8, false), (16, true), (32, false)] {
        let mut s = session(depth);
        paint(&mut s);
        let id = convert(&mut s);
        if psd_uuid {
            s.edit("PSD source", |doc, _| {
                let SmartSource::Embedded { file_name, bytes } = smart(doc, LayerId(id))?.source.clone() else { panic!() };
                let linked = kition_photo_io::linked::LinkedFile { uuid: "embedded-id".into(), file_name, bytes: bytes.to_vec() };
                doc.metadata.psd_global_blocks.push((*b"8BIM", *b"lnk2", Arc::new(kition_photo_io::linked::encode_linked_file(&linked))));
                smart_mut(doc, LayerId(id))?.source = SmartSource::Linked { path: linked.uuid };
                Ok(())
            })
            .unwrap();
        }
        // An explicit object-layer target must work while a pixel layer is selected.
        let raster = s.execute("layer.new.layer", json!({})).unwrap()["layer"].as_u64().unwrap();
        s.authorize = Some(deny_contents_paths);
        let child = s.execute("layer.objectLayers.editContents", json!({"layer": id})).unwrap()["document"].as_u64().unwrap() as usize;
        assert_eq!(s.active().unwrap().doc.depth.bits(), depth as u32);
        assert!(s.active().unwrap().path.is_none());
        assert_eq!(s.documents()[0].active_layer, Some(LayerId(raster)));
        s.close(child).unwrap();
        let r = s.execute("layer.objectLayers.convertToLayers", json!({"layer": id})).unwrap();
        assert!(matches!(s.active().unwrap().doc.layer(LayerId(r["layer"].as_u64().unwrap())).unwrap().content, LayerContent::Raster(_)));
    }
}

fn contents_file() -> std::path::PathBuf {
    let doc = Document::with_background(
        "source",
        Size::new(4, 4),
        kition_photo_doc::ColorMode::Rgb,
        kition_photo_doc::SampleType::U8,
        kition_photo_color::Color::rgb(1.0, 0.0, 0.0),
    );
    let path = std::env::temp_dir().join(format!("kition-photo-contents-{}-{}.kphoto", std::process::id(), doc.id.0));
    std::fs::write(&path, encode_source(&doc).unwrap()).unwrap();
    path
}

#[test]
fn automation_smart_contents_refuses_disk_sources_before_changes() {
    let path = contents_file();
    let source_bytes = std::fs::read(&path).unwrap();
    for cmd in ["layer.objectLayers.editContents", "layer.objectLayers.convertToLayers"] {
        let mut s = session(8);
        paint(&mut s);
        let id = convert(&mut s);
        let sibling = s
            .edit("linked sources", |doc, _| {
                let source = SmartSource::Linked { path: path.to_string_lossy().into_owned() };
                smart_mut(doc, LayerId(id))?.source = source.clone();
                let mut cache = Surface::new(doc.pixel_format());
                cache.fill_rect(Rect::new(0, 0, 4, 4), &[0.0, 0.0, 1.0, 1.0]);
                let sibling = Layer::new("linked sibling", LayerContent::Smart(ObjectLayer::new(source, Affine::IDENTITY, Some(cache))));
                let sid = sibling.id;
                doc.layers.insert(0, sibling);
                Ok(sid)
            })
            .unwrap();
        s.authorize = Some(deny_contents_paths);
        let before = s.active().unwrap().doc.clone();
        let revision = s.active().unwrap().revision;
        let history = s.active().unwrap().history.entries().len();
        let error = s.execute(cmd, json!({"layer": id})).unwrap_err().to_string();
        // The error Debug-quotes the path (doubled backslashes on Windows), so match its file name.
        assert!(error.contains("source path refused") && error.contains(path.file_name().unwrap().to_str().unwrap()), "{error}");
        assert!(Arc::ptr_eq(&before, &s.active().unwrap().doc));
        assert_eq!((s.documents().len(), s.active().unwrap().revision, s.active().unwrap().history.entries().len()), (1, revision, history));

        // Human commands retain their linked-file behavior. Returning to an already-open child
        // reads no source, and saving it updates only its parent layer, never a linked sibling.
        s.authorize = None;
        let r = s.execute(cmd, json!({"layer": id})).unwrap();
        if cmd.ends_with("editContents") {
            let child = r["document"].as_u64().unwrap() as usize;
            s.set_active(0);
            s.authorize = Some(deny_contents_paths);
            let again = s.execute(cmd, json!({"layer": id})).unwrap();
            assert_eq!(again["document"], r["document"]);
            assert_eq!(s.documents().len(), 2);
            s.execute("image.adjustments.invert", json!({})).unwrap();
            s.execute("layer.objectLayers.saveContents", json!({})).unwrap();
            assert!(!s.active().unwrap().is_dirty());
            let parent = &s.documents()[0].doc;
            assert!(matches!(smart(parent, LayerId(id)).unwrap().source, SmartSource::Embedded { .. }));
            assert_eq!(smart(parent, sibling).unwrap().cache.as_ref().unwrap().rgba(1, 1), [0.0, 0.0, 1.0, 1.0]);
            s.close(child).unwrap();
        } else {
            assert_eq!(
                s.active().unwrap().doc.layer(LayerId(r["layer"].as_u64().unwrap())).unwrap().surface().unwrap().rgba(-5, 6),
                [1.0, 0.0, 0.0, 1.0]
            );
        }
    }
    assert_eq!(std::fs::read(&path).unwrap(), source_bytes, "committing contents does not overwrite the linked file");
    std::fs::remove_file(path).unwrap();
}

#[test]
fn automation_smart_contents_checks_nested_reads_at_nontrivial_placements() {
    let path = contents_file();
    for (scale, psd_uuid, allowed) in [(1.0, false, true), (1.5, false, false), (1.5, true, true)] {
        let mut inner = Document::new("inner", Size::new(4, 4), kition_photo_doc::ColorMode::Rgb, kition_photo_doc::SampleType::U8);
        let source_path = if psd_uuid {
            let linked = kition_photo_io::linked::LinkedFile {
                uuid: "nested-id".into(),
                file_name: "source.kphoto".into(),
                bytes: std::fs::read(&path).unwrap(),
            };
            inner.metadata.psd_global_blocks.push((*b"8BIM", *b"lnk2", Arc::new(kition_photo_io::linked::encode_linked_file(&linked))));
            linked.uuid
        } else {
            path.to_string_lossy().into_owned()
        };
        let mut cache = Surface::new(inner.pixel_format());
        cache.fill_rect(Rect::new(0, 0, 4, 4), &[0.0, 0.0, 1.0, 1.0]);
        let nested = Layer::new(
            "nested",
            LayerContent::Smart(ObjectLayer::new(SmartSource::Linked { path: source_path }, Affine::IDENTITY, Some(cache.clone()))),
        );
        inner.layers.push(Layer::group("group", vec![nested]));
        let mut parent = Document::new("parent", Size::new(8, 8), inner.mode, inner.depth);
        parent.layers.push(Layer::new(
            "outer",
            LayerContent::Smart(ObjectLayer::new(
                SmartSource::Embedded { file_name: "inner.kphoto".into(), bytes: Arc::new(encode_source(&inner).unwrap()) },
                Affine { m: [scale, 0.0, 0.0, scale, 0.0, 0.0] },
                Some(cache),
            )),
        ));
        let mut s = Session::new();
        s.add_document(parent, None);
        s.authorize = Some(deny_contents_paths);
        let before = s.active().unwrap().doc.clone();
        let r = s.execute("layer.objectLayers.convertToLayers", json!({}));
        if !allowed {
            assert!(r.unwrap_err().to_string().contains("source path refused"));
            assert!(Arc::ptr_eq(&before, &s.active().unwrap().doc));
            assert_eq!(s.active().unwrap().revision, 1);
        } else {
            r.unwrap();
            let sm = s
                .active()
                .unwrap()
                .doc
                .walk()
                .into_iter()
                .find_map(|(_, _, l)| match &l.content {
                    LayerContent::Smart(sm) => Some(sm),
                    _ => None,
                })
                .unwrap();
            // The embedded `.kphoto` holds no rendered appearance (its KDM state holds none), so the
            // nested layer is drawn again from its source, which it may read, in both cases.
            assert_eq!(sm.cache.as_ref().unwrap().rgba(1, 1), [1.0, 0.0, 0.0, 1.0], "psd uuid {psd_uuid}");
        }
    }
    std::fs::remove_file(path).unwrap();
}

#[test]
fn automation_smart_contents_malformed_embedded_sources_leave_documents_unchanged() {
    for cmd in ["layer.objectLayers.editContents", "layer.objectLayers.convertToLayers"] {
        let mut s = session(8);
        paint(&mut s);
        let id = convert(&mut s);
        s.edit("bad source", |doc, _| {
            smart_mut(doc, LayerId(id))?.source = SmartSource::Embedded { file_name: "broken.psd".into(), bytes: Arc::new(b"8BPS".to_vec()) };
            Ok(())
        })
        .unwrap();
        s.authorize = Some(deny_contents_paths);
        let before = s.active().unwrap().doc.clone();
        let revision = s.active().unwrap().revision;
        assert!(s.execute(cmd, json!({})).is_err());
        assert!(Arc::ptr_eq(&before, &s.active().unwrap().doc));
        assert_eq!((s.documents().len(), s.active().unwrap().revision), (1, revision));
    }
}

#[test]
fn inspect_reports_the_smart_source() {
    // A PSD placed layer: its file in the global `lnk2` block, the layer linked to its uuid.
    let inner = Document::with_background(
        "in",
        Size::new(4, 4),
        kition_photo_color::ColorMode::Rgb,
        kition_photo_color::SampleType::U8,
        kition_photo_color::Color::rgba(0.0, 1.0, 0.0, 1.0),
    );
    let png = kition_photo_io::export(&inner, "png", &Default::default()).unwrap().bytes;
    let lnk2 = kition_photo_io::linked::encode_linked_file(&kition_photo_io::linked::LinkedFile {
        uuid: "uuid-1".into(),
        file_name: "in.png".into(),
        bytes: png,
    });
    let mut s = session(8);
    s.edit("place", |doc, active| {
        doc.metadata.psd_global_blocks.push((*b"8BIM", *b"lnk2", Arc::new(lnk2)));
        let sm = ObjectLayer::new(SmartSource::Linked { path: "uuid-1".into() }, Affine::IDENTITY, None);
        *active = Some(doc.insert_above(*active, Layer::new("front", LayerContent::Smart(sm))));
        Ok(())
    })
    .unwrap();
    let source =
        |s: &Session| crate::inspect::layer(s.active().unwrap().doc.layer(s.active().unwrap().active_layer.unwrap()).unwrap())["smartSource"].clone();
    let front = source(&s);
    assert_eq!(front, json!({"kind": "linked", "path": "uuid-1"}));
    // A duplicate shares the file; New Object Layer via Copy gets its own.
    s.execute("layer.duplicate", json!({})).unwrap();
    assert_eq!(source(&s), front, "a duplicate shares its source");
    s.execute("layer.objectLayers.newObjectLayerViaCopy", json!({})).unwrap();
    assert_eq!(source(&s), json!({"kind": "embedded", "fileName": "in.png"}), "via copy embeds its own");

    let mut s = session(8);
    paint(&mut s);
    convert(&mut s);
    assert_eq!(source(&s)["kind"], "embedded");
    assert!(source(&s)["fileName"].is_string());
}

/// Two pictures of one source look alike when they were only reduced or turned by other means, and not when something is
/// missing in one, or is elsewhere, in another colour or blurred. A single pixel is something when it is all there is.
#[test]
fn pictures_look_alike_but_for_how_they_were_reduced() {
    let picture = |alpha: &dyn Fn(i32, i32) -> f32| {
        let mut surface = Surface::new(PixelFormat::RGBA8);
        let at = Rect::new(0, 0, 64, 64);
        let px: Vec<f32> = (at.y0..at.y1).flat_map(|y| (at.x0..at.x1).map(move |x| (x, y))).flat_map(|(x, y)| [1.0, 0.0, 0.0, alpha(x, y)]).collect();
        surface.write_region(at, &px);
        surface
    };
    let disc = |x: i32, y: i32| (20.5 - f64::from((x - 32).pow(2) + (y - 32).pow(2)).sqrt() as f32).clamp(0.0, 1.0);
    let smoothed = |by: i32| {
        move |x: i32, y: i32| {
            let around = (y - by..=y + by).flat_map(|y| (x - by..=x + by).map(move |x| disc(x, y)));
            around.sum::<f32>() / ((2 * by + 1) * (2 * by + 1)) as f32
        }
    };
    let shown = picture(&disc);
    let other: [(&str, Surface, bool); 9] = [
        ("the same", picture(&disc), true),
        ("its edge softer", picture(&smoothed(1)), true),
        ("a pixel on", picture(&|x, y| disc(x - 1, y)), true),
        ("eight pixels on", picture(&|x, y| disc(x - 8, y)), false),
        ("with a pixel astray", picture(&|x, y| if (x, y) == (2, 2) { 1.0 } else { disc(x, y) }), true),
        ("with one at its edge, in what is less than a cell", picture(&|x, y| if (x, y) == (52, 20) { 1.0 } else { disc(x, y) }), true),
        ("with a spot", picture(&|x, y| if x < 4 && y < 4 { 1.0 } else { disc(x, y) }), false),
        ("paler", picture(&|x, y| disc(x, y) * 0.9), false),
        ("blurred", picture(&smoothed(7)), false),
    ];
    for (how, surface, alike) in other {
        assert_eq!((look_alike(&shown, &surface), look_alike(&surface, &shown)), (alike, alike), "{how}");
    }
    let (dot, nothing) = (picture(&|x, y| if (x, y) == (9, 9) { 1.0 } else { 0.0 }), Surface::new(PixelFormat::RGBA8));
    assert!(!look_alike(&dot, &nothing) && !look_alike(&nothing, &dot));
    let mut white = Surface::new(PixelFormat::RGBA8);
    white.fill_rect(Rect::new(0, 0, 8, 8), &[1.0, 1.0, 1.0, 0.0]);
    assert!(look_alike(&white, &nothing), "nothing shows in either");
}

/// The objects of real files that another program reduced, turned and blurred are drawn alike here. The first file has a
/// photo with a light edge, 491 x 540 px, reduced to 58 x 64 px. Run with `cargo xtask test-corpus`.
#[cfg(feature = "corpus")]
#[test]
fn objects_of_real_files_are_drawn_alike() {
    let corpus = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../corpus");
    for (file, objects) in [
        ("psd-tools/blend-modes/rgb-blend-modes.psd", 54),
        ("authored/smart-filters/sf-none-transformed.psd", 1),
        ("authored/smart-filters/sf-transformed-gaussian.psd", 1),
    ] {
        if file.starts_with("authored/") && !corpus.join("authored").is_dir() {
            eprintln!("{file} is missing (the maintainers' private authored corpus, not distributed): skipped");
            continue;
        }
        let path = corpus.join(file);
        let bytes = std::fs::read(&path).unwrap_or_else(|e| panic!("{}: {e} (run `cargo xtask corpus --all`)", path.display()));
        let doc = decode_source(file, &bytes).unwrap();
        assert_eq!(doc.walk().iter().filter(|(_, _, layer)| matches!(layer.content, LayerContent::Smart(_))).count(), objects, "{file}");
        let lost: Vec<&str> = lost_pictures(&doc).iter().map(|layer| layer.name.as_str()).collect();
        assert_eq!(lost, [""; 0], "{file}");
    }
}

/// A text, a path or a pattern fill of a PSD of which nothing can be drawn is only in the picture that the PSD has of it.
#[test]
fn what_only_the_picture_in_a_psd_shows_is_found() {
    let mut picture = Surface::new(PixelFormat::RGBA8);
    picture.fill_rect(Rect::new(4, 4, 20, 20), &[1.0, 0.0, 0.0, 1.0]);
    let dots = LayerFill::Pattern { name: "Dots".into(), scale: 1.0, id: String::new(), angle: 0.0, link: true, phase: (0.0, 0.0) };
    let image = |known: bool| {
        let mut doc = Document::new("card", Size::new(32, 32), kition_photo_color::ColorMode::Rgb, kition_photo_color::SampleType::U8);
        let text = kition_photo_doc::TextLayer { text: if known { "Logo" } else { "" }.into(), cache: Some(picture.clone()), ..Default::default() };
        let mut path = kition_photo_doc::ShapeLayer {
            fill: Some(LayerFill::Solid(kition_photo_color::Color::rgb(1.0, 0.0, 0.0))),
            cache: Some(picture.clone()),
            ..Default::default()
        };
        if known {
            path.path = kition_photo_vector::shapes::rect(4.0, 4.0, 16.0, 16.0);
            doc.patterns.push(kition_photo_doc::Pattern { id: "dots".into(), name: "Dots".into(), width: 8, height: 8, surface: picture.clone() });
        }
        doc.layers = vec![
            Layer::new("Text", LayerContent::Text(text)),
            Layer::new("Path", LayerContent::Shape(path)),
            Layer::new("Dots", LayerContent::Fill(dots.clone())),
        ];
        doc.layers[2].fill_cache = Some(kition_photo_doc::FillCache { fill: dots.clone(), surface: picture.clone() });
        for layer in &mut doc.layers {
            layer.psd_blocks.push((*b"shmd", Arc::default()));
        }
        doc
    };
    let lost = |doc: &Document| -> Vec<String> { lost_pictures(doc).iter().map(|layer| layer.name.clone()).collect() };
    assert_eq!(lost(&image(false)), ["Text", "Path", "Dots"]);
    assert_eq!(lost(&image(true)), [""; 0]);
}
