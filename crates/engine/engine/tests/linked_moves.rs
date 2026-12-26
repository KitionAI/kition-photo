//! An agent's transform of several layers moves each once: a layer linked to another of the call, or
//! inside a group of it, is not moved again for itself.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing, clippy::panic)]

use kition_photo_doc::LayerId;
use kition_photo_engine::{Origin, Session};
use kition_photo_geom::Rect;
use serde_json::{Value, json};

/// An image of 200 x 200 px with a filled square per name, each 20 px wide and 40 px further right.
fn image(names: &[&str]) -> (Session, Vec<LayerId>) {
    let mut s = Session::new();
    s.execute("file.new", json!({"width": 200, "height": 200, "background": "white"})).unwrap();
    let ids = names.iter().enumerate().map(|(i, name)| {
        let id = s.execute("layer.new.layer", json!({"name": name})).unwrap()["layer"].as_u64().unwrap();
        s.execute("select.rect", json!({"x": 40 * i, "y": 10, "width": 20, "height": 20})).unwrap();
        s.execute("edit.fill", json!({"color": {"rgb": "#cc2200"}})).unwrap();
        LayerId(id)
    });
    let ids = ids.collect();
    s.execute("edit.deselectAll", json!({})).unwrap();
    (s, ids)
}

fn typed(ids: &[LayerId]) -> Vec<String> {
    ids.iter().map(|id| format!("layer:{}", id.0)).collect()
}

fn bounds(s: &Session, id: LayerId) -> Rect {
    s.active().unwrap().doc.layer(id).unwrap().surface().unwrap().content_bounds()
}

fn agent(s: &mut Session, command: &str, params: Value) -> kition_photo_engine::Result<Value> {
    let previous = s.set_origin(Some(Origin::agent("agent:a")));
    let answer = s.execute(command, params);
    s.set_origin(previous);
    answer
}

#[test]
fn linked_layers_of_one_call_move_once() {
    let (mut s, ids) = image(&["A", "B", "C"]);
    s.execute("layer.select", json!({"layer": ids[0].0})).unwrap();
    s.execute("layer.select", json!({"layer": ids[1].0, "mode": "toggle"})).unwrap();
    assert_eq!(s.execute("layer.linkLayers", json!({})).unwrap()["linked"], true);
    agent(&mut s, "layer.transform", json!({"ids": typed(&ids[..2]), "dx": 7, "dy": 3})).unwrap();
    assert_eq!(bounds(&s, ids[0]), Rect::new(7, 13, 27, 33));
    assert_eq!(bounds(&s, ids[1]), Rect::new(47, 13, 67, 33));
    // A layer linked to one of the call comes along, and the third is moved for itself.
    agent(&mut s, "layer.transform", json!({"ids": typed(&[ids[1], ids[2]]), "dx": -7, "dy": -3})).unwrap();
    assert_eq!((bounds(&s, ids[0]), bounds(&s, ids[1])), (Rect::new(0, 10, 20, 30), Rect::new(40, 10, 60, 30)));
    assert_eq!(bounds(&s, ids[2]), Rect::new(73, 7, 93, 27));
}

#[test]
fn a_group_and_a_layer_in_it_move_once() {
    let (mut s, ids) = image(&["A", "B"]);
    s.execute("layer.select", json!({"layer": ids[0].0})).unwrap();
    let group = LayerId(s.execute("layer.groupLayers", json!({})).unwrap()["layer"].as_u64().unwrap());
    agent(&mut s, "layer.transform", json!({"ids": typed(&[group, ids[0]]), "dx": 5})).unwrap();
    assert_eq!(bounds(&s, ids[0]), Rect::new(5, 10, 25, 30), "moved with its group, not again by itself");
}
