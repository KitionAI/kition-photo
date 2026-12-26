//! An agent's transform of several layers moves each once: a layer linked to another of the call, or
//! inside a group of it, is not moved again for itself.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing, clippy::panic)]

use kition_photo_doc::LayerId;
use kition_photo_engine::{Origin, Session, UndoScope, mask_view_cmds};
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

/// A layer linked to one inside a group of the call moves too: links are followed from every layer
/// the call names, before those a group carries are left out.
#[test]
fn a_layer_linked_to_one_its_group_carries_moves_too() {
    let (mut s, ids) = image(&["A", "B"]);
    s.execute("layer.select", json!({"layer": ids[0].0})).unwrap();
    let group = LayerId(s.execute("layer.groupLayers", json!({})).unwrap()["layer"].as_u64().unwrap());
    s.execute("layer.select", json!({"layer": ids[0].0})).unwrap();
    s.execute("layer.select", json!({"layer": ids[1].0, "mode": "toggle"})).unwrap();
    s.execute("layer.linkLayers", json!({})).unwrap();
    agent(&mut s, "layer.transform", json!({"ids": typed(&[group, ids[0]]), "dx": 5})).unwrap();
    assert_eq!((bounds(&s, ids[0]), bounds(&s, ids[1])), (Rect::new(5, 10, 25, 30), Rect::new(45, 10, 65, 30)));
}

/// Each layer a call names is one it may move, or none of them moves: a hidden one, wherever it is
/// among them, and a locked one, also when its group would carry it.
#[test]
fn a_hidden_or_locked_layer_of_the_call_stops_it_all() {
    let (mut s, ids) = image(&["A", "B"]);
    let was = (bounds(&s, ids[0]), bounds(&s, ids[1]));
    s.execute("layer.setProps", json!({"layer": ids[1].0, "hidden": true})).unwrap();
    for named in [[ids[0], ids[1]], [ids[1], ids[0]]] {
        let refused = agent(&mut s, "layer.transform", json!({"ids": typed(&named), "dx": 7})).unwrap_err().to_string();
        assert!(refused.contains("hidden"), "{refused}");
        assert_eq!((bounds(&s, ids[0]), bounds(&s, ids[1])), was);
    }
    s.execute("layer.select", json!({"layer": ids[0].0})).unwrap();
    let group = LayerId(s.execute("layer.groupLayers", json!({})).unwrap()["layer"].as_u64().unwrap());
    s.execute("layer.setProps", json!({"layer": ids[0].0, "locks": {"position": true}})).unwrap();
    for how in [json!({"dx": 7}), json!({"rotation": 90})] {
        let mut call = json!({"ids": typed(&[group, ids[0]])});
        call.as_object_mut().unwrap().extend(how.as_object().unwrap().clone());
        let refused = agent(&mut s, "layer.transform", call).unwrap_err().to_string();
        assert!(refused.contains("locked"), "{refused}");
        assert_eq!(bounds(&s, ids[0]), was.0);
    }
}

/// A hidden layer is refused when it is the one to move. Carried by one that shows, it comes along:
/// a link, like a group, keeps layers where they are to each other, and nothing on the image tells
/// that one stayed behind.
#[test]
fn a_hidden_layer_comes_along_with_what_carries_it() {
    let (mut s, ids) = image(&["A", "B", "C"]);
    s.execute("layer.select", json!({"layer": ids[0].0})).unwrap();
    s.execute("layer.select", json!({"layer": ids[1].0, "mode": "toggle"})).unwrap();
    s.execute("layer.linkLayers", json!({})).unwrap();
    s.execute("layer.select", json!({"layer": ids[2].0})).unwrap();
    let group = LayerId(s.execute("layer.groupLayers", json!({})).unwrap()["layer"].as_u64().unwrap());
    for hidden in [ids[1], ids[2]] {
        s.execute("layer.setProps", json!({"layer": hidden.0, "hidden": true})).unwrap();
    }
    agent(&mut s, "layer.transform", json!({"ids": typed(&[ids[0], group]), "dx": 7})).unwrap();
    s.execute("layer.translate", json!({"layer": ids[0].0, "dy": 5})).unwrap();
    assert_eq!((bounds(&s, ids[0]), bounds(&s, ids[1])), (Rect::new(7, 15, 27, 35), Rect::new(47, 15, 67, 35)), "linked");
    assert_eq!(bounds(&s, ids[2]), Rect::new(87, 10, 107, 30), "in a group");
}

/// What the person is on while an agent moves another layer stays: the active layer, the mask that
/// is shown (so the next stroke still paints it) and the selection, after its Undo too.
#[test]
fn an_agents_move_leaves_what_the_person_is_on() {
    let (mut s, ids) = image(&["A", "B"]);
    s.execute("layer.select", json!({"layer": ids[0].0})).unwrap();
    s.execute("layer.layerMask.revealAll", json!({})).unwrap();
    s.execute("view.layerMask", json!({"mode": "gray"})).unwrap();
    s.execute("select.rect", json!({"x": 2, "y": 3, "width": 30, "height": 20})).unwrap();
    let on = |s: &Session| {
        let st = s.active().unwrap();
        (st.active_layer, st.selected_layers(), mask_view_cmds::current(st), st.doc.selection.as_ref().map(|area| area.content_bounds()))
    };
    let was = on(&s);
    assert!(was.2.is_some() && was.3.is_some(), "the control: a mask is shown and an area selected");
    agent(&mut s, "layer.transform", json!({"ids": typed(&ids[1..]), "dx": 7})).unwrap();
    assert_eq!(bounds(&s, ids[1]), Rect::new(47, 10, 67, 30));
    assert_eq!(on(&s), was);
    assert!(s.undo_in(Some(UndoScope::Agent)));
    assert_eq!(bounds(&s, ids[1]), Rect::new(40, 10, 60, 30));
    assert_eq!(on(&s), was, "after its Undo");
    // A step of the editor's commands puts the shown mask back too.
    agent(&mut s, "layer.transform", json!({"ids": typed(&ids[1..]), "scale": 2})).unwrap();
    assert_eq!(on(&s), was);
}
