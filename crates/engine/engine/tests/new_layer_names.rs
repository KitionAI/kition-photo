//! A command that makes a layer takes its `name`, which the editor sends in the person's language;
//! without one the engine names it in English and numbers it, as an agent's layers are named.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing, clippy::panic)]

use kition_photo_engine::Session;
use serde_json::{Value, json};

/// Each command, what it is given, and what its layer is called when it is given no name.
fn commands() -> Vec<(String, Value, String)> {
    let mut all: Vec<(String, Value, String)> = [
        ("layer.new.layer", json!({}), "Layer 1"),
        ("layer.new.group", json!({}), "Group 1"),
        ("layer.groupLayers", json!({}), "Group 1"),
        ("layer.new.groupFromLayers", json!({}), "Group 1"),
        ("layer.duplicate", json!({}), "Ink copy"),
        ("layer.new.layerViaCopy", json!({}), "Ink copy"),
        ("layer.new.layerViaCut", json!({}), "Layer 1"),
        ("layer.newFillLayer.solidColor", json!({}), "Color Fill 1"),
        ("layer.newFillLayer.gradient", json!({}), "Gradient Fill 1"),
        ("layer.newFillLayer.pattern", json!({}), "Pattern Fill 1"),
        ("gradient.fill.add", json!({"from": [0, 0], "to": [40, 30]}), "Gradient Fill 1"),
        ("gradient.presets.apply", json!({}), "Gradient Fill 1"),
        ("pattern.presets.apply", json!({}), "Pattern Fill 1"),
        ("layer.stampVisible", json!({}), "Layer 1"),
        ("edit.paste", json!({}), "Layer 1"),
        ("edit.pasteSpecial.pasteInPlace", json!({}), "Layer 1"),
        ("edit.pasteSpecial.pasteInto", json!({}), "Layer 1"),
        ("edit.pasteSpecial.pasteOutside", json!({}), "Layer 1"),
        ("shape.add", json!({"kind": "ellipse", "frame": {"x": 4, "y": 4, "width": 20, "height": 10}}), "Ellipse 1"),
    ]
    .into_iter()
    .map(|(command, params, name)| (command.to_owned(), params, name.to_owned()))
    .collect();
    for (kind, name) in [("levels", "Levels 1"), ("photoFilter", "Photo Filter 1"), ("invert", "Invert 1")] {
        all.push((format!("layer.newAdjustmentLayer.{kind}"), json!({}), name.to_owned()));
    }
    all
}

/// An image with a painted layer "Ink", part of it copied; a selection for the commands that need one.
fn image(selected: bool) -> Session {
    let mut s = Session::new();
    for (command, params) in [
        ("file.new", json!({"width": 64, "height": 48, "background": "white"})),
        ("layer.new.layer", json!({"name": "Ink"})),
        ("select.rect", json!({"x": 8, "y": 8, "width": 24, "height": 16})),
        ("edit.fill", json!({"contents": "black"})),
        ("edit.copy", json!({})),
    ] {
        s.execute(command, params).unwrap_or_else(|error| panic!("{command}: {error}"));
    }
    if !selected {
        s.execute("edit.deselectAll", json!({})).unwrap();
    }
    s
}

/// The name of the layer `command` made: the active one.
fn made(command: &str, params: &Value) -> String {
    let selected = command.starts_with("edit.pasteSpecial.") || command == "layer.new.layerViaCut";
    let mut s = image(selected);
    s.execute(command, params.clone()).unwrap_or_else(|error| panic!("{command} {params}: {error}"));
    let d = s.active().unwrap();
    d.doc.layer(d.active_layer.unwrap()).unwrap().name.clone()
}

#[test]
fn a_new_layer_takes_the_name_it_is_given() {
    for (command, mut params, _) in commands() {
        params["name"] = json!("\u{56fe}\u{5c42} 7");
        assert_eq!(made(&command, &params), "\u{56fe}\u{5c42} 7", "{command}");
    }
}

#[test]
fn a_new_layer_without_a_name_is_named_in_english() {
    for (command, params, name) in commands() {
        assert_eq!(made(&command, &params), name, "{command}");
    }
}
