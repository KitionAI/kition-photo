use kition_photo_doc::Effect;
use kition_photo_raster::Tile;
use serde_json::json;

use super::*;

/// A 600 x 400 picture with smooth colors on its Background, and what the session holds of it.
fn session() -> Session {
    let mut s = Session::new();
    s.execute("file.new", json!({ "width": 600, "height": 400 })).unwrap();
    s.edit("Colors", |doc, active| {
        let rect = doc.bounds();
        let layer = doc.layer_mut(active.unwrap()).unwrap();
        let surface = layer.surface_mut().unwrap();
        let n = surface.format().channels();
        let mut px = Vec::new();
        for y in 0..rect.height() {
            for x in 0..rect.width() {
                let color = [x as f32 / 600.0, y as f32 / 400.0, 0.5 + 0.4 * (x as f32 * 0.02).sin(), 1.0];
                px.extend(color.iter().take(n));
            }
        }
        surface.write_region(rect, &px);
        Ok(())
    })
    .unwrap();
    s
}

fn step(command: &str, params: Value) -> Vec<(String, Value)> {
    vec![(command.to_owned(), params)]
}

fn pixels(doc: &Document) -> &Surface {
    doc.layers[0].surface().unwrap()
}

fn tiles(surface: &Surface) -> Vec<Arc<Tile>> {
    surface.tiles().map(|(_, tile)| tile.clone()).collect()
}

/// The largest difference between two surfaces over `area`, in 8-bit levels, and the mean one.
fn difference(a: &Surface, b: &Surface, area: Rect) -> (f32, f32) {
    let (a, b) = (a.read_region(area), b.read_region(area));
    let all: Vec<f32> = a.iter().zip(&b).map(|(a, b)| (a - b).abs() * 255.0).collect();
    (all.iter().copied().fold(0.0, f32::max), all.iter().sum::<f32>() / all.len() as f32)
}

#[test]
fn trying_out_leaves_the_session_as_it_is() {
    let mut s = session();
    let before = s.active().unwrap().clone();
    let (journal, fade) = (s.journal.clone(), s.edit_state.fade.clone());
    let blur = json!({ "radius": 8 });
    let tried = s.try_out(&before.doc, Trial::EXACT, &step("filter.blur.gaussianBlur", blur.clone())).unwrap();
    assert_ne!(pixels(&tried), pixels(&before.doc), "the copy is blurred");
    let after = s.active().unwrap();
    assert!(Arc::ptr_eq(&after.doc, &before.doc));
    assert_eq!((after.revision, after.history.undo_label()), (before.revision, before.history.undo_label()));
    assert!(after.kdm().is_some() || before.kdm().is_none());
    assert_eq!((&s.journal, &s.edit_state.fade), (&journal, &fade));
    // A refused command leaves it as well.
    assert!(s.try_out(&before.doc, Trial::EXACT, &step("filter.blur.gaussianBlur", json!({ "layer": 99 }))).is_err());
    assert!(Arc::ptr_eq(&s.active().unwrap().doc, &before.doc));
    s.execute("filter.blur.gaussianBlur", blur).unwrap();
    assert_eq!(pixels(&s.active().unwrap().doc), pixels(&tried), "the run for good makes the same pixels");
    s.execute("edit.undo", json!({})).unwrap();
    assert_eq!(pixels(&s.active().unwrap().doc), pixels(&before.doc));
}

#[test]
fn the_run_for_good_takes_the_pixels_of_the_same_try_out_only() {
    for (command, params, other) in [
        ("filter.blur.gaussianBlur", json!({ "radius": 8 }), json!({ "radius": 9 })),
        ("image.adjustments.levels", json!({ "inBlack": 20, "gamma": 1.4 }), json!({ "inBlack": 21, "gamma": 1.4 })),
    ] {
        let mut s = session();
        let base = s.active().unwrap().doc.clone();
        let tried = s.try_out(&base, Trial::EXACT, &step(command, params.clone())).unwrap();
        let shared = |s: &Session| tiles(pixels(&s.active().unwrap().doc)).iter().zip(tiles(pixels(&tried))).all(|(a, b)| Arc::ptr_eq(a, &b));
        s.execute(command, other).unwrap();
        assert!(!shared(&s), "{command}: other settings are computed");
        s.execute("edit.undo", json!({})).unwrap();
        s.execute(command, params.clone()).unwrap();
        assert!(shared(&s), "{command}: the same settings are not computed again");
        s.execute(command, params.clone()).unwrap();
        assert!(!shared(&s), "{command}: a second run works on other pixels");
        s.execute("edit.undo", json!({})).unwrap();
        s.execute("edit.undo", json!({})).unwrap();
        s.execute("edit.selectAll", json!({})).unwrap();
        s.execute("select.modify.contract", json!({ "radius": 50, "applyAtCanvasBounds": true })).unwrap();
        s.execute(command, params).unwrap();
        assert!(!shared(&s), "{command}: a selection changes what it makes");
        forget();
    }
}

/// Cut into slices, a command makes the same pixels to the bit; between them the session is as it
/// was, and what is left goes on where it stopped.
#[test]
fn a_try_out_in_slices_makes_the_same_pixels() {
    for (command, params) in [
        ("filter.sharpen.unsharpMask", json!({ "amount": 1.5, "radius": 6 })),
        ("filter.blur.radialBlur", json!({ "amount": 10 })),
        ("filter.blur.surfaceBlur", json!({ "radius": 4, "threshold": 20 })),
        ("filter.blur.gaussianBlur", json!({ "radius": 9 })),
        ("filter.blur.motionBlur", json!({ "angle": 30, "distance": 24 })),
        ("filter.distort.twirl", json!({ "angle": 80 })),
        ("filter.noise.addNoise", json!({ "amount": 0.3, "seed": 4 })),
        ("image.adjustments.levels", json!({ "inBlack": 20, "gamma": 1.4 })),
        ("image.adjustments.vibrance", json!({ "vibrance": 0.5 })),
        ("image.adjustments.gradientMap", json!({ "dither": true })),
    ] {
        // The Background, whose transparency is locked; a selection; a layer partly see-through.
        for (selected, see_through) in [(false, false), (true, false), (false, true)] {
            let mut s = session();
            if see_through {
                s.execute("layer.new.layerFromBackground", json!({})).unwrap();
                s.execute("select.rect", json!({ "x": 300, "y": 0, "width": 200, "height": 300 })).unwrap();
                s.execute("edit.delete", json!({})).unwrap();
                s.execute("edit.deselectAll", json!({})).unwrap();
            }
            if selected {
                s.execute("select.rect", json!({ "x": 90, "y": 30, "width": 420, "height": 330 })).unwrap();
                s.execute("select.modify.feather", json!({ "radius": 12 })).unwrap();
            }
            let base = s.active().unwrap().doc.clone();
            let steps = step(command, params.clone());
            let whole = s.try_out(&base, Trial::EXACT, &steps).unwrap();
            assert!(!unfinished());
            forget();
            let slice = Trial { slice: Some(1), ..Trial::EXACT };
            let mut turns = 1;
            let mut sliced = s.try_out(&base, slice, &steps).unwrap();
            while unfinished() {
                assert_eq!(pixels(&sliced), pixels(&base), "{command}: nothing half done is answered");
                assert!(Arc::ptr_eq(&s.active().unwrap().doc, &base));
                turns += 1;
                sliced = s.try_out(&base, slice, &steps).unwrap();
            }
            assert_eq!(pixels(&sliced), pixels(&whole), "{command}, selected: {selected}, see-through: {see_through}");
            let at_once = command.ends_with("gaussianBlur") || command.ends_with("motionBlur");
            assert!(if at_once { turns == 1 } else { turns >= 4 }, "{command}: {turns} turns");
            // The run for good takes them.
            s.execute(command, params.clone()).unwrap();
            assert!(tiles(pixels(&s.active().unwrap().doc)).iter().zip(tiles(pixels(&sliced))).all(|(a, b)| Arc::ptr_eq(a, &b)), "{command}");
            forget();
        }
    }
}

/// OK while a try-out is still under way finishes it; other values start anew.
#[test]
fn a_run_for_good_goes_on_with_a_try_out_under_way() {
    let mut s = session();
    let base = s.active().unwrap().doc.clone();
    let slice = Trial { slice: Some(1), ..Trial::EXACT };
    let twirl = |angle: i32| step("filter.distort.twirl", json!({ "angle": angle }));
    let want = pixels(&s.try_out(&base, Trial::EXACT, &twirl(80)).unwrap()).clone();
    forget();
    s.try_out(&base, slice, &twirl(80)).unwrap();
    assert!(unfinished());
    s.execute("filter.distort.twirl", json!({ "angle": 80 })).unwrap();
    assert_eq!(pixels(&s.active().unwrap().doc), &want);
    s.execute("edit.undo", json!({})).unwrap();
    s.try_out(&base, slice, &twirl(80)).unwrap();
    s.execute("filter.distort.twirl", json!({ "angle": -80 })).unwrap();
    assert_ne!(pixels(&s.active().unwrap().doc), &want, "other values are not mixed with it");
    s.execute("edit.undo", json!({})).unwrap();
    // A command that has no slices is done at once, whatever was under way.
    s.try_out(&base, slice, &twirl(80)).unwrap();
    s.try_out(&base, slice, &step("layer.newAdjustmentLayer.levels", json!({ "gamma": 1.4 }))).unwrap();
    assert!(!unfinished());
    forget();
}

#[test]
fn a_reduced_try_out_looks_like_the_result_reduced() {
    for (command, params, most) in [
        ("filter.blur.gaussianBlur", json!({ "radius": 9 }), 2.5),
        ("filter.blur.motionBlur", json!({ "angle": 30, "distance": 24 }), 4.0),
        ("filter.sharpen.unsharpMask", json!({ "amount": 1.5, "radius": 6 }), 4.0),
        ("filter.distort.twirl", json!({ "angle": 80 }), 6.0),
        ("image.adjustments.levels", json!({ "inBlack": 20, "gamma": 1.4 }), 2.5),
        ("image.adjustments.hueSaturation", json!({ "hue": 40, "saturation": 0.2 }), 2.5),
    ] {
        let mut s = session();
        let base = s.active().unwrap().doc.clone();
        let mut reducer = Reducer::new(3);
        let small = Arc::new(reducer.reduce(&base));
        assert_eq!((small.size.width, small.size.height), (200, 134));
        let trial = Trial { reduction: 3, ..Trial::EXACT };
        let shown = s.try_out(&small, trial, &step(command, params.clone())).unwrap();
        let full = s.try_out(&base, Trial::EXACT, &step(command, params)).unwrap();
        let want = reducer.reduce(&full);
        let (largest, mean) = difference(pixels(&shown), pixels(&want), Rect::new(2, 2, 198, 131));
        assert!(largest <= most && mean < 1.0, "{command}: {largest} at most, {mean} on average");
    }
}

#[test]
fn a_window_limits_the_work_to_what_is_seen() {
    for (command, params) in [("filter.blur.gaussianBlur", json!({ "radius": 8 })), ("image.adjustments.levels", json!({ "gamma": 1.8 }))] {
        let mut s = session();
        let base = s.active().unwrap().doc.clone();
        let window = Rect::new(280, 100, 400, 220);
        let seen = s.try_out(&base, Trial { window: Some(window), ..Trial::EXACT }, &step(command, params.clone())).unwrap();
        let full = s.try_out(&base, Trial::EXACT, &step(command, params)).unwrap();
        assert_eq!(pixels(&seen).read_region(window), pixels(&full).read_region(window), "{command}: exact inside");
        let far = Rect::new(0, 0, 200, 100);
        assert_eq!(pixels(&seen).read_region(far), pixels(&base).read_region(far), "{command}: untouched far away");
    }
}

#[test]
fn what_a_reduction_cannot_show_is_refused() {
    let mut s = session();
    let base = s.active().unwrap().doc.clone();
    let small = Arc::new(Reducer::new(2).reduce(&base));
    let trial = Trial { reduction: 2, ..Trial::EXACT };
    for (command, params) in [("filter.pixelate.crystallize", json!({})), ("edit.fill", json!({}))] {
        assert!(s.try_out(&small, trial, &step(command, params)).is_err(), "{command}");
        assert!(Arc::ptr_eq(&s.active().unwrap().doc, &base));
    }
}

#[test]
fn a_reduced_document_scales_styles_and_shares_surfaces() {
    let mut s = session();
    s.execute("layer.new.layerViaCopy", json!({})).unwrap();
    s.execute("layer.layerStyle.stroke", json!({ "width": 12 })).unwrap();
    let doc = s.active().unwrap().doc.clone();
    let mut reducer = Reducer::new(4);
    let small = reducer.reduce(&doc);
    let size = |doc: &Document| match &doc.layers[1].effects.items[0] {
        Effect::Stroke(stroke) => stroke.size,
        other => panic!("{other:?}"),
    };
    assert_eq!((size(&doc), size(&small)), (12.0, 3.0));
    assert_eq!(small.layers[1].id, doc.layers[1].id);
    // Another state of the document takes the surfaces already reduced.
    s.execute("layer.layerStyle.stroke", json!({ "width": 20 })).unwrap();
    let next = reducer.reduce(&s.active().unwrap().doc.clone());
    assert_eq!(size(&next), 5.0);
    assert!(tiles(pixels(&small)).iter().zip(tiles(pixels(&next))).all(|(a, b)| Arc::ptr_eq(a, &b)));
}
