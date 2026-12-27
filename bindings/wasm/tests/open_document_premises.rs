//! What an agent's step depends on, asked of an image open in the person's editor (`ai/premise`,
//! `kition_kit::premise::read` on the page's engine), is what the headless `kition-photo` answers for
//! the same image: every layer by its tool id (`layer:3`), as the guard reads others' changes. The
//! page named the layers of derived values by the editor's bare numbers, and held a comment's
//! premises in the editor's form.
//!
//! One test in a file of its own: it turns on what this whole process serves.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use kition_kit::KitDocument;
use kition_photo_engine::Origin;
use kition_photo_kit::PhotoDocument;
use serde_json::{Value, json};

/// An image with a layer of each kind an agent names, and a call of every command it is offered.
fn photo() -> (PhotoDocument, Vec<(&'static str, Value)>) {
    let mut doc = PhotoDocument::create("Card.kphoto", 120, 80).unwrap();
    let mut new = |command: &str, params: Value| {
        let made = doc.execute(command, params).unwrap_or_else(|error| panic!("{command}: {error}"));
        match &made["layer"] {
            Value::Number(id) => json!(format!("layer:{id}")),
            _ => made["id"].clone(),
        }
    };
    let ink = new("layer.new.layer", json!({ "name": "Ink" }));
    let wash = new("layer.new.layer", json!({ "name": "Wash" }));
    let text = new("layer.add", json!({ "kind": "text", "text": "Hello", "point": [10, 40] }));
    let below = new("layer.new.layer", json!({ "name": "Below" }));
    let above = new("layer.new.layer", json!({ "name": "Above" }));
    let group = new("arrange.group", json!({ "ids": [below, above] }));
    assert!([&ink, &wash, &text, &below, &above, &group].iter().all(|id| id.as_str().is_some_and(|id| id.starts_with("layer:"))), "{group}");
    let agent = Origin::agent("agent:test");
    let thread = doc.execute_as("comment.add", json!({ "anchor": { "ids": [ink], "point": { "x": 10, "y": 10 } }, "body": "Look" }), &agent).unwrap()
        ["id"]
        .clone();
    let comment = doc.execute("comment.list", json!({})).unwrap()["threads"][0]["comments"][0]["id"].clone();
    let frame = json!({ "x": 0, "y": 0, "width": 60, "height": 40 });
    let red = json!({ "color": { "rgb": "#FF0000" } });
    let calls = vec![
        ("layer.add", json!({ "kind": "raster", "before": ink })),
        ("layer.add", json!({ "kind": "shape", "shape": "rectangle", "frame": frame, "fill": red, "parent": group })),
        ("layer.set", json!({ "ids": [ink, wash], "opacity": 0.5 })),
        ("layer.setStyle", json!({ "id": ink, "effects": [{ "kind": "outerGlow", "size": 4 }] })),
        ("layer.setMask", json!({ "id": ink, "mask": { "region": { "frame": frame } } })),
        ("layer.transform", json!({ "ids": [ink], "dx": 5 })),
        ("layer.move", json!({ "ids": [ink], "before": text })),
        ("layer.merge", json!({ "ids": [ink, wash] })),
        ("layer.clear", json!({ "id": ink, "region": { "frame": frame } })),
        ("edit.duplicate", json!({ "ids": [ink] })),
        ("arrange.group", json!({ "ids": [ink, wash] })),
        ("arrange.ungroup", json!({ "ids": [group] })),
        ("arrange.align", json!({ "ids": [ink, wash], "vertical": "top" })),
        ("arrange.distribute", json!({ "ids": [ink, wash, text], "axis": "horizontal" })),
        ("filter.apply", json!({ "id": ink, "filter": { "kind": "gaussianBlur", "radius": 2 } })),
        ("image.rotate", json!({ "angle": 90 })),
        ("arrange.bringForward", json!({ "ids": [ink] })),
        ("arrange.bringToFront", json!({ "ids": [ink] })),
        ("arrange.sendBackward", json!({ "ids": [wash] })),
        ("arrange.sendToBack", json!({ "ids": [wash] })),
        ("edit.delete", json!({ "ids": [wash, group] })),
        ("edit.fill", json!({ "id": ink, "fill": red, "region": { "frame": frame } })),
        ("image.applyLook", json!({ "style": "cinematic", "amount": 0.8 })),
        ("image.canvasSize", json!({ "width": 160, "height": 90 })),
        ("image.crop", json!({ "frame": frame })),
        ("image.imageSize", json!({ "width": 60, "height": 40 })),
        ("image.reframe", json!({ "id": ink, "aspect": "16:9" })),
        ("image.splitLayers", json!({ "id": ink, "subjects": [{ "frame": frame }] })),
        ("image.trim", json!({})),
        ("layer.removeBackground", json!({ "id": ink })),
        ("text.edit", json!({ "id": text, "text": "Bye" })),
        ("text.posterLayout", json!({ "title": "The Crossing" })),
        ("text.setStyle", json!({ "id": text, "fontSize": 30 })),
        ("edit.undo", json!({})),
        ("edit.redo", json!({})),
        ("file.properties", json!({})),
        ("file.inspect", json!({})),
        ("file.export", json!({ "format": "png" })),
        ("file.render", json!({})),
        ("comment.list", json!({})),
        ("comment.add", json!({ "anchor": { "ids": [wash], "point": { "x": 20, "y": 20 } }, "body": "And this" })),
        ("comment.reply", json!({ "id": thread, "body": "Yes" })),
        ("comment.edit", json!({ "id": comment, "body": "See" })),
        ("comment.resolve", json!({ "id": thread })),
        ("comment.move", json!({ "id": thread, "anchor": { "ids": [wash], "point": { "x": 5, "y": 5 } } })),
        ("comment.delete", json!({ "id": comment })),
        ("comment.delete", json!({ "id": thread })),
    ];
    (doc, calls)
}

/// The ids a premise answer names its objects by.
fn named(under: &Value) -> Vec<Value> {
    let list = |member: &str| under[member].as_array().cloned().unwrap_or_default();
    let mut ids = list("objects");
    ids.extend(["premises", "content"].into_iter().flat_map(list).map(|held| held["id"].clone()));
    ids.extend(["within", "orders"].into_iter().flat_map(list).map(|held| held["parent"].clone()).filter(|parent| !parent.is_null()));
    ids.extend(list("orders").iter().flat_map(|order| order["objects"].as_array().cloned().unwrap_or_default()));
    ids
}

/// Everything the guard asks for the calls: what each depends on, what lies where it names a place, and
/// the values derived for the layers.
fn answers(doc: &PhotoDocument, calls: &[(&'static str, Value)]) -> Vec<(String, Value)> {
    let read = |method: &str, ask: Value| kition_kit::premise::read(doc, method, &ask).unwrap_or_else(|error| json!({ "refused": error }));
    let mut objects = Vec::new();
    let mut lists = vec![doc.agent_inspect().unwrap()];
    while let Some(list) = lists.pop() {
        for layer in ["layers", "children"].iter().filter_map(|key| list[*key].as_array()).flatten() {
            objects.push(layer["id"].clone());
            lists.push(layer.clone());
        }
    }
    let asked: Vec<Value> = objects.iter().map(|id| json!({ "id": id })).collect();
    let mut out = Vec::new();
    for (command, params) in calls {
        let under = read("under", json!({ "command": command, "params": params }));
        for held in under["content"].as_array().into_iter().flatten() {
            let mut ask = held.clone();
            ask["before"] = Value::Null;
            out.push((format!("content of {command}"), read("content", ask)));
        }
        out.push((format!("{command} {params}"), under));
        out.push((format!("covered by {command}"), read("covered", json!({ "command": command, "params": params, "objects": asked }))));
    }
    out.push(("derived".to_owned(), read("derived", json!({ "ids": objects, "names": ["area", "pickState", "subtreeLabels"] }))));
    out
}

#[test]
fn an_image_open_in_the_editor_answers_an_agents_premises_as_the_headless_kit_does() {
    assert!(!kition_photo_kit::agent::serves_agents(), "the page's engine serves the person");
    let (doc, calls) = photo();
    let offered: Vec<String> = doc.agent_commands().into_iter().map(|command| command.id).collect();
    let missing: Vec<&String> = offered.iter().filter(|id| !calls.iter().any(|(command, _)| command == id)).collect();
    assert!(missing.is_empty(), "a call of every command an agent is offered: {missing:?}");

    let page = answers(&doc, &calls);
    let of = |what: &str| page.iter().find(|(name, _)| name == what).unwrap().1.clone();
    let mut wrong = Vec::new();
    for (command, params) in &calls {
        let under = of(&format!("{command} {params}"));
        let ids = named(&under);
        if !ids.iter().all(|id| id.as_str().is_some_and(|id| !id.bytes().all(|byte| byte.is_ascii_digit()))) {
            wrong.push(format!("{command} {params}: a bare id in {ids:?}"));
        }
        // A step on layers names what it depends on.
        if ids.is_empty() && params.to_string().contains("layer:") {
            wrong.push(format!("{command} {params}: names nothing: {under}"));
        }
    }
    let derived = of("derived");
    let layers = derived["objects"].as_array().unwrap();
    if layers.len() < 6 || !layers.iter().all(|layer| layer["id"].as_str().is_some_and(|id| id.starts_with("layer:"))) {
        wrong.push(format!("derived: {derived}"));
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    // The person's own steps keep the editor's numbers.
    assert!(!kition_photo_kit::agent::serves_agents(), "the editor's own face is on again");
    let editors = serde_json::to_string(&doc.under("layer.setProps", &json!({ "opacity": 0.5 })).unwrap()).unwrap();
    assert!(!editors.contains("layer:"), "{editors}");

    kition_photo_kit::agent::serve_agents();
    for ((what, page), (_, headless)) in page.iter().zip(answers(&doc, &calls)) {
        assert_eq!(*page, headless, "{what}");
    }
}
