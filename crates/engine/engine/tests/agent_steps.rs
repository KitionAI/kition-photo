//! An agent's command over several layers is one step: one that fails partway leaves nothing behind,
//! neither a change nor a step to redo, whether or not the image has a KDM state.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing, clippy::panic)]

use kition_photo_doc::{Layer, LayerId};
use kition_photo_engine::{Origin, Session};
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

fn agent(s: &mut Session, command: &str, params: Value) -> kition_photo_engine::Result<Value> {
    let previous = s.set_origin(Some(Origin::agent("agent:a")));
    let answer = s.execute(command, params);
    s.set_origin(previous);
    answer
}

/// Runs a call that fails at its second layer and answers what is left of it.
fn fails_partway(s: &mut Session, ids: &[LayerId]) {
    let look = |s: &Session| {
        let state = s.active().unwrap();
        (state.doc.clone(), state.history.entries().len(), state.history.can_redo())
    };
    let before = look(s);
    let error = agent(s, "layer.transform", json!({"ids": typed(ids), "rotation": 90})).unwrap_err().to_string();
    assert!(error.contains("locked"), "{error}");
    let after = look(s);
    assert!(before.0 == after.0, "the first layer is where it was");
    assert_eq!((before.1, before.2), (after.1, after.2), "no step, and none to redo");
    let previous = s.set_origin(Some(Origin::agent("agent:a")));
    assert!(!s.redo(), "an agent's Redo has nothing of it");
    s.set_origin(previous);
    assert!(before.0 == s.active().unwrap().doc);
}

#[test]
fn a_call_that_fails_partway_leaves_nothing() {
    let (mut s, ids) = image(&["A", "B"]);
    s.execute("layer.setProps", json!({"layer": ids[1].0, "locks": {"position": true}})).unwrap();
    let hash = s.state_hash().unwrap();
    fails_partway(&mut s, &ids);
    assert_eq!(s.state_hash().unwrap(), hash, "the KDM state holds what it held");
    assert!(s.undo(), "the person's own steps are still there");
    assert!(s.redo());
}

/// Groups nested past what a KDM state holds: the image has none, and an agent's failed call is
/// taken back all the same.
#[test]
fn a_call_that_fails_partway_leaves_nothing_without_a_kdm_state() {
    let (mut s, ids) = image(&["A", "B"]);
    s.execute("layer.setProps", json!({"layer": ids[1].0, "locks": {"position": true}})).unwrap();
    s.edit("Deep", |doc, _| {
        let mut layer = Layer::raster("Leaf", doc.pixel_format());
        for i in 0..=kition_photo_doc::MAX_GROUP_DEPTH + 1 {
            layer = Layer::group(format!("G{i}"), vec![layer]);
        }
        doc.layers.push(layer);
        Ok(())
    })
    .unwrap();
    assert!(s.active().unwrap().kdm().is_none(), "the control: it has none");
    fails_partway(&mut s, &ids);
}
