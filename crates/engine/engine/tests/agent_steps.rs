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

/// A call that fails over two layers, the second one locked where it stands.
fn failing(s: &mut Session, ids: &[LayerId]) {
    let error = agent(s, "layer.transform", json!({"ids": typed(ids), "rotation": 90})).unwrap_err().to_string();
    assert!(error.contains("locked"), "{error}");
}

fn name(s: &Session, id: LayerId) -> String {
    s.active().unwrap().doc.layer(id).unwrap().name.clone()
}

/// The history is as long as it gets, so one more step drops the oldest: the edits of a call that
/// then fails would drop it from the KDM state, and the agent's first step could not be undone.
#[test]
fn a_call_that_fails_partway_drops_no_older_step() {
    let undone = |fails: bool| {
        let (mut s, ids) = image(&["A", "B"]);
        s.execute("layer.setProps", json!({"layer": ids[1].0, "locks": {"position": true}})).unwrap();
        for i in 0..60 {
            agent(&mut s, "layer.renameLayer", json!({"layer": ids[0].0, "name": format!("A {i}")})).unwrap();
        }
        if fails {
            failing(&mut s, &ids);
        }
        let previous = s.set_origin(Some(Origin::agent("agent:a")));
        let mut steps = 0;
        while s.undo() {
            steps += 1;
        }
        s.set_origin(previous);
        (steps, name(&s, ids[0]))
    };
    let without = undone(false);
    assert!(without.0 > 1 && without.0 < 60, "the control: the history let go of its oldest steps ({})", without.0);
    assert_eq!(undone(true), without, "every step the history holds is still undone, down to the same name");
}

/// The agent took a step back: a call that then fails leaves it to be redone.
#[test]
fn a_call_that_fails_partway_keeps_what_there_is_to_redo() {
    let (mut s, ids) = image(&["A", "B"]);
    s.execute("layer.setProps", json!({"layer": ids[1].0, "locks": {"position": true}})).unwrap();
    agent(&mut s, "layer.renameLayer", json!({"layer": ids[0].0, "name": "Renamed"})).unwrap();
    let previous = s.set_origin(Some(Origin::agent("agent:a")));
    assert!(s.undo());
    s.set_origin(previous);
    assert_eq!(name(&s, ids[0]), "A");
    failing(&mut s, &ids);
    let previous = s.set_origin(Some(Origin::agent("agent:a")));
    assert!(s.redo(), "the step that was undone is still one to redo");
    assert_eq!(name(&s, ids[0]), "Renamed");
    assert!(s.undo());
    s.set_origin(previous);
    assert_eq!(name(&s, ids[0]), "A");
}

/// The edits of a call that succeeds are one step, to undo and to redo.
#[test]
fn a_call_over_several_layers_is_one_step() {
    let (mut s, ids) = image(&["A", "B"]);
    let before = s.active().unwrap().doc.clone();
    agent(&mut s, "layer.transform", json!({"ids": typed(&ids), "rotation": 90})).unwrap();
    let after = s.active().unwrap().doc.clone();
    assert!(before != after);
    let previous = s.set_origin(Some(Origin::agent("agent:a")));
    assert!(s.undo());
    assert!(s.active().unwrap().doc == before, "one Undo takes back both layers");
    assert!(!s.undo(), "and there is no other of the agent's");
    assert!(s.redo());
    assert!(s.active().unwrap().doc == after);
    s.set_origin(previous);
}
