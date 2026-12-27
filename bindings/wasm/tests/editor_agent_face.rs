//! An agent working through the person's open editor meets the same face as through the headless
//! kit (one way per thing, 2026-12-11; kition-sdk 8dfc553): the page's engine never turns the
//! process-wide agent face on (`kition_photo_kit::agent::serve_agents`), so each call says whose it
//! is. `agent_inspect` and `agent_commands` (the editor's `ai/inspect` and `ai/commands`) answer
//! the agent's read and the agent's set in its forms; a step with an agent origin (`executeAs`, on
//! the document and on a draft alike) runs in the agent's form and is refused a person's command;
//! a premise read (`ai/premise`), only ever asked for an agent's write, names layers by their tool
//! ids. The person's own reads and commands stay the editor's. A test binary of its own: the agent
//! face is the process's.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use std::collections::BTreeSet;

use kition_kit::KitDocument;
use kition_photo_engine::Origin;
use kition_photo_kit::PhotoDocument;
use serde_json::{Value, json};

/// Every layer id a read names (`layers[].id`, nested in groups), as written.
fn layer_ids(value: &Value, out: &mut Vec<Value>) {
    for layer in value["layers"].as_array().into_iter().flatten() {
        out.push(layer["id"].clone());
        layer_ids(layer, out);
    }
}

#[test]
fn an_agent_through_the_editor_reads_and_runs_the_agents_face_and_the_person_keeps_the_editors() {
    assert!(!kition_photo_kit::agent::serves_agents(), "the page's engine serves the person");
    let mut doc = PhotoDocument::create("Editor.kphoto", 120, 80).unwrap();
    let agent = Origin::agent("agent:editor");

    // The person's layer; the agent names it by its typed id. (`layer.add` takes a `path`, which
    // only the page's wasm engine or a host that owns the files lends an agent: not this native
    // test, so the agent's create here is `edit.duplicate`.)
    let mine = doc.execute("layer.new.layer", json!({ "name": "Wash" })).unwrap()["layer"].as_u64().unwrap();
    // An agent's step in the agent's form, its answer typed ids.
    let made = doc
        .execute_as("edit.duplicate", json!({ "ids": [format!("layer:{mine}")] }), &agent)
        .unwrap_or_else(|error| panic!("the agent's form runs through the editor: {error}"));
    let id = made["ids"][0].as_str().or_else(|| made["id"].as_str()).unwrap_or_else(|| panic!("a typed id: {made}")).to_owned();
    assert!(id.starts_with("layer:"), "{made}");
    doc.execute_as("layer.set", json!({ "ids": [id], "opacity": 0.5 }), &agent).unwrap_or_else(|error| panic!("layer.set by its typed id: {error}"));

    // A person's command is not run for the agent, naming the kept way or where the agent's
    // commands are.
    let closed = doc.execute_as("layer.new.layer", json!({}), &agent).unwrap_err();
    assert!(closed.contains("agent.editorOnly") && closed.contains("layer.add"), "{closed}");
    let unknown = doc.execute_as("layer.nothingLikeThis", json!({}), &agent).unwrap_err();
    assert!(unknown.contains("photo_commands"), "{unknown}");

    // The agent's read: typed ids, the layer as the agent wrote it.
    let read = doc.agent_inspect().unwrap();
    let mut named = Vec::new();
    layer_ids(&read, &mut named);
    assert!(!named.is_empty(), "{read}");
    assert!(named.iter().all(|id| id.as_str().is_some_and(|id| id.starts_with("layer:"))), "every id typed: {named:?}");
    assert!(named.contains(&json!(id)), "{read}");

    // The person's read stays the editor's: the engine's numbers.
    let mut person = Vec::new();
    layer_ids(&doc.inspect().unwrap(), &mut person);
    assert!(!person.is_empty() && person.iter().all(Value::is_u64), "{person:?}");

    // The agent's set, an allow-list, in the agent's forms; the person's list is the editor's.
    let offered: BTreeSet<String> = doc.agent_commands().into_iter().map(|command| command.id).collect();
    for kept in kition_photo_kit::agent::offered() {
        assert!(offered.contains(kept), "{kept} offered");
    }
    assert!(offered.iter().all(|id| kition_photo_kit::agent::allowed(id)), "only the agent's set: {offered:?}");
    assert!(!offered.contains("layer.new.layer") && offered.contains("comment.delete"), "{offered:?}");
    // A place on layers: the agent's names them by their typed ids alone, the editor's by their object ids too.
    let add = doc.agent_commands().into_iter().find(|command| command.id == "comment.add").unwrap();
    let schema = add.schema.unwrap();
    assert!(schema["anchor"]["properties"].get("layers").is_none(), "the comment commands in the agent's form: {schema}");
    // A reply names its thread by its typed id, on either side.
    for listed in [doc.agent_commands(), doc.commands()] {
        let reply = listed.into_iter().find(|command| command.id == "comment.reply").unwrap();
        let schema = serde_json::to_string(&reply.schema).unwrap();
        assert!(schema.contains("thread:"), "{schema}");
    }
    let person_add = doc.commands().into_iter().find(|command| command.id == "comment.add").unwrap();
    assert!(person_add.schema.unwrap()["anchor"]["properties"].get("layers").is_some(), "the person's comment form stays the editor's");
    let editor = doc.commands();
    assert!(editor.iter().any(|command| command.id == "layer.new.layer"), "the person's commands stay listed for the editor");

    // A premise read is the agent's: its write's premises name the layer by its typed id.
    let step = kition_kit::PremiseStep::default();
    let under = doc.under_step("layer.set", &json!({ "ids": [id], "opacity": 0.25 }), &step).unwrap().expect("premises of a kept write");
    let text = serde_json::to_string(&under).unwrap();
    assert!(text.contains(&format!("\"{id}\"")), "{text}");

    // The person's own edit, with no origin, runs in the editor's form as before.
    let person_made = doc.execute("layer.new.layer", json!({ "name": "Mine" })).unwrap();
    assert!(person_made["layer"].is_u64(), "{person_made}");
}

/// The page runs a call's edits one by one for the agent. Going back to the person between two of
/// them made each a step of its own, so one Undo brought back only the last layer.
#[test]
fn an_agents_call_over_several_layers_through_the_editor_is_one_step() {
    let mut doc = PhotoDocument::create("Editor.kphoto", 120, 80).unwrap();
    let agent = Origin::agent("agent:editor");
    let ids: Vec<String> = ["One", "Two"]
        .into_iter()
        .map(|name| format!("layer:{}", doc.execute("layer.new.layer", json!({ "name": name })).unwrap()["layer"]))
        .collect();
    let layers = |doc: &PhotoDocument| {
        let mut ids = Vec::new();
        layer_ids(&doc.inspect().unwrap(), &mut ids);
        ids
    };
    let before = layers(&doc);
    doc.execute_as("edit.delete", json!({ "ids": ids }), &agent).unwrap();
    let after = layers(&doc);
    assert_eq!(after.len() + 2, before.len());
    doc.execute_as("edit.undo", json!({}), &agent).unwrap();
    assert_eq!(layers(&doc), before, "one Undo brings both layers back");
    doc.execute_as("edit.redo", json!({}), &agent).unwrap();
    assert_eq!(layers(&doc), after, "one Redo deletes both again");
}
