//! An image some of whose tiles have not arrived (a `.kphoto` just opened, a collaborator's new
//! tiles): the missing ones read as empty, so an edit that would store that emptiness over them is
//! refused and changes nothing, the document keeps its KDM state and what it waits for, and the
//! same edit runs once they are here.

use std::sync::Arc;

use kition_photo_engine::loading::PIXELS_LOADING;
use kition_photo_engine::{MemoryBlobs, Session};
use kition_photo_geom::Rect;
use serde_json::{Value, json};

/// A painted image with a masked layer and an alpha channel, all of whose pixels are known.
fn image() -> Session {
    let mut s = Session::new();
    s.execute("file.new", json!({"width": 600, "height": 400, "background": "white"})).unwrap();
    s.execute("layer.new.layer", json!({"name": "Ink"})).unwrap();
    s.execute("edit.fill", json!({"color": {"rgb": "#cc2200"}})).unwrap();
    s.execute("channel.new", json!({"name": "Matte"})).unwrap();
    s.execute("paint.stroke", json!({"points": [[20, 20], [300, 200]], "size": 40, "color": {"rgb": "#ffffff"}, "target": {"channel": 0}})).unwrap();
    s.version().unwrap();
    s
}

/// `from` opened from its state alone, as a file whose pixels the host still has to hand over.
fn arriving(from: &mut Session) -> Session {
    let mut s = Session::new();
    s.open_snapshot(&from.snapshot().unwrap(), MemoryBlobs::default(), "Poster.kphoto").unwrap();
    assert!(!s.wanted_assets().is_empty());
    s
}

fn hand_over(from: &Session, to: &mut Session, keep: impl Fn(&str) -> bool) {
    let found = to.wanted_assets().into_iter().filter(|hash| keep(hash)).filter_map(|hash| Some((hash.clone(), from.asset_bytes(&hash)?))).collect();
    to.add_assets(found).unwrap();
}

fn layer(s: &Session, name: &str) -> u64 {
    s.active().unwrap().doc.walk().into_iter().find(|(_, _, layer)| layer.name == name).unwrap().2.id.0
}

/// Runs `command`, which must be refused and leave everything as it was.
fn refused(s: &mut Session, command: &str, params: Value) {
    let look = |s: &Session| {
        let state = s.active().unwrap();
        (state.doc.clone(), state.history.entries().len(), state.revision, state.is_dirty(), s.wanted_assets(), state.kdm_resets())
    };
    let before = look(s);
    let version = s.version().unwrap();
    let error = s.execute(command, params).unwrap_err().to_string();
    assert!(error.contains(PIXELS_LOADING), "{command}: {error}");
    let after = look(s);
    assert!(Arc::ptr_eq(&before.0, &after.0), "{command}: the document is the one it was");
    assert_eq!((before.1, before.2, before.3, &before.4, before.5), (after.1, after.2, after.3, &after.4, after.5), "{command}");
    assert!(s.active().unwrap().kdm().is_some(), "{command}: it keeps its KDM state");
    assert_eq!(s.version().unwrap(), version, "{command}: nothing was written");
}

#[test]
fn painting_over_pixels_that_have_not_arrived_is_refused_and_changes_nothing() {
    let mut whole = image();
    let mut s = arriving(&mut whole);
    let ink = layer(&s, "Ink");
    let stroke = json!({"layer": ink, "points": [[10, 10], [60, 40]], "size": 9, "color": {"rgb": "#0044ff"}});
    refused(&mut s, "paint.stroke", stroke.clone());
    refused(&mut s, "filter.blur.gaussianBlur", json!({"layer": ink, "radius": 4}));
    refused(&mut s, "image.adjustments.invert", json!({"layer": ink}));
    // The same edit once the pixels are here: the stroke lies on them, and undoes to them.
    hand_over(&whole, &mut s, |_| true);
    assert!(s.wanted_assets().is_empty());
    s.execute("paint.stroke", stroke).unwrap();
    let area = Rect::new(0, 0, 600, 400);
    let pixels = |s: &Session, id: u64| s.active().unwrap().doc.layer(kition_photo_doc::LayerId(id)).unwrap().surface().unwrap().read_region(area);
    assert_ne!(pixels(&s, ink), pixels(&whole, ink));
    assert!(s.undo());
    assert_eq!(pixels(&s, ink), pixels(&whole, ink));
}

/// One tile still on its way is enough for its layer; another layer is edited meanwhile, and a layer
/// is deleted with what it lacks.
#[test]
fn only_what_lacks_pixels_waits() {
    let mut whole = image();
    whole.execute("paint.stroke", json!({"points": [[520, 300]], "size": 30, "color": {"rgb": "#00aa00"}})).unwrap();
    let mut s = arriving(&mut whole);
    let ink = layer(&s, "Ink");
    let last = s.wanted_assets().pop().unwrap();
    hand_over(&whole, &mut s, |hash| hash != last);
    assert_eq!(s.wanted_assets().len(), 1);
    let new = s.execute("layer.new.layer", json!({"name": "Notes"})).unwrap()["layer"].as_u64().unwrap();
    s.execute("paint.stroke", json!({"layer": new, "points": [[10, 10], [60, 40]], "size": 9, "color": {"rgb": "#0044ff"}})).unwrap();
    s.execute("layer.setProps", json!({"layer": ink, "opacity": 0.5})).unwrap();
    s.execute("layer.delete", json!({"layer": ink})).unwrap();
    assert_eq!(s.active().unwrap().kdm_resets(), 0);
    assert!(s.undo(), "the layer is back, waiting for its pixels again");
    assert!(s.active().unwrap().doc.layer(kition_photo_doc::LayerId(ink)).is_some());
}

/// What makes new pixels of all the image has, or moves them, would leave the missing ones behind.
#[test]
fn commands_that_take_every_pixel_wait_for_them() {
    let mut whole = image();
    let mut s = arriving(&mut whole);
    let ink = layer(&s, "Ink");
    s.select_layer(kition_photo_doc::LayerId(ink)).unwrap();
    for (command, params) in [
        ("layer.duplicate", json!({"layer": ink})),
        ("layer.mergeDown", json!({})),
        ("layer.flattenImage", json!({})),
        ("layer.stampVisible", json!({})),
        ("layer.objectLayers.convertToObjectLayer", json!({})),
        ("image.imageRotation.flipCanvasHorizontal", json!({})),
        ("image.imageSize", json!({"width": 300, "height": 200})),
        ("image.canvasSize", json!({"width": 700, "height": 500})),
        ("image.mode.grayscale", json!({})),
        ("channel.duplicate", json!({"index": 0})),
    ] {
        refused(&mut s, command, params);
    }
    // One changed channel writes them all again.
    refused(&mut s, "channel.new", json!({"name": "Second"}));
}

/// An agent's filter names its layer by its typed id: that layer's pixels are asked for, whichever
/// layer the person is on.
#[test]
fn an_agents_filter_waits_for_the_layer_it_names() {
    let mut whole = Session::new();
    whole.execute("file.new", json!({"width": 300, "height": 200, "background": "white"})).unwrap();
    whole.version().unwrap();
    let mut filled = |name: &str, color: &str| -> Vec<String> {
        let hashes = |s: &Session| s.assets().into_iter().map(|(hash, _)| hash).collect::<Vec<_>>();
        let before = hashes(&whole);
        whole.execute("layer.new.layer", json!({ "name": name })).unwrap();
        whole.execute("edit.fill", json!({"color": {"rgb": color}})).unwrap();
        hashes(&whole).into_iter().filter(|hash| !before.contains(hash)).collect()
    };
    let (ink, sky) = (filled("Ink", "#cc2200"), filled("Sky", "#0044cc"));
    let invert = |id: u64| json!({"id": format!("layer:{id}"), "filter": {"kind": "invert"}});
    let area = Rect::new(0, 0, 300, 200);
    for (missing, lacking, other) in [("Ink", &ink, "Sky"), ("Sky", &sky, "Ink")] {
        let mut s = arriving(&mut whole);
        hand_over(&whole, &mut s, |hash| !lacking.iter().any(|lacks| lacks == hash));
        assert_eq!(s.wanted_assets().len(), lacking.len(), "the control: only {missing} lacks pixels");
        let (lacks, has) = (layer(&s, missing), layer(&s, other));
        s.select_layer(kition_photo_doc::LayerId(has)).unwrap();
        refused(&mut s, "filter.apply", invert(lacks));
        s.select_layer(kition_photo_doc::LayerId(lacks)).unwrap();
        let pixels = |s: &Session| s.active().unwrap().doc.layer(kition_photo_doc::LayerId(has)).unwrap().surface().unwrap().read_region(area);
        let before = pixels(&s);
        s.execute("filter.apply", invert(has)).unwrap();
        assert_ne!(pixels(&s), before, "{other} is inverted while {missing} still waits");
    }
}
