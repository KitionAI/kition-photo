//! The wrong-write classes the independent reading of every write command found
//! (`bindings/wasm/tests/declarations_independent.rs` holds the readings). Each test
//! is an agent's write with the `basis` of its inspect after an independent writer (a colleague's
//! own engine instance) rewrote the file: one change the write rests on, which must refuse it,
//! and one it does not rest on, which must not.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use common::*;
use kition_kit::KitDocument;
use serde_json::{Value, json};

const FILE: &str = "Read.kphoto";
const LAYERS: usize = 3;

fn step(command: &str, params: Value) -> Value {
    json!({ "command": command, "params": params })
}

/// Runs `command` with `basis` after the colleague's `change`; `Ok` with the answer, or the error.
async fn after(
    change: &[(&str, Value)],
    command: &str,
    params: impl Fn(&std::collections::BTreeMap<String, u64>) -> Value,
) -> (Result<Value, Value>, Fixture, std::collections::BTreeMap<String, u64>) {
    let f = Fixture::new(FILE, LAYERS);
    let (details, basis) = f.inspect().await;
    let ids = ids_by_name(&details);
    f.colleague(change);
    let result = f.call("run", json!({ "basis": basis, "steps": [step(command, params(&ids))] })).await;
    (result, f, ids)
}

fn conflict(result: &Result<Value, Value>, what: &str) {
    match result {
        Err(error) if error["error"]["code"] == "conflict" => {}
        other => panic!("{what}: a change the write rests on must refuse it, got {other:?}"),
    }
}

fn applied(result: &Result<Value, Value>, what: &str) -> Value {
    match result {
        Ok(answer) => answer.clone(),
        Err(error) => panic!("{what}: a change the write does not rest on must not refuse it: {error}"),
    }
}

/// The ids of the image's layers in a fresh fixture (they are the same in every one).
fn names() -> std::collections::BTreeMap<String, u64> {
    ids_by_name(&image_doc(FILE, LAYERS).inspect().unwrap())
}

/// Class "a read that is not held" (a command acting on the active layer): closed to agents since
/// 2026-12-11, so an agent's call is refused (decision 2026-12-11).
#[tokio::test(flavor = "multi_thread")]
async fn a_style_on_the_active_layer_is_refused_to_an_agent_naming_the_kept_way() {
    // The active layer names no layer for an agent and `layer.layerStyle.dropShadow` is the
    // person's (agent.editorOnly): after the colleague's change the call is refused, naming
    // `layer.setStyle {id, effects: …}`, and the file is unchanged. What the command rests on, on the
    // editor's path: wasm tests/declarations_independent.rs every_write_rests_on_what_its_handler_reads.
    let ids = names();
    let top = ids["L2"];
    for change in [
        ("layer.layerStyle.colorOverlay", json!({ "layer": top, "color": {"rgb": "#ff0000"} })),
        ("layer.setProps", json!({ "layer": ids["L0"], "opacity": 0.5 })),
    ] {
        let f = Fixture::new(FILE, LAYERS);
        let (_, basis) = f.inspect().await;
        f.colleague(&[change]);
        refused_to_agent(&f, &basis, "layer.layerStyle.dropShadow", json!({})).await;
        f.shutdown().await;
    }
}

/// Class "a read that is not held": a crop by a rectangle rests on the canvas its coordinates are
/// in; it held nothing.
#[tokio::test(flavor = "multi_thread")]
async fn a_crop_rests_on_the_canvas() {
    let ids = names();
    let (result, f, _) = after(
        &[("image.canvasSize", json!({ "width": 400, "height": 256, "origin": "center" }))],
        "image.crop",
        |_| json!({ "frame": { "x": 0, "y": 0, "width": 200, "height": 200 } }),
    )
    .await;
    conflict(&result, "the canvas changed");
    f.shutdown().await;
    let (result, f, _) = after(
        &[("layer.setProps", json!({ "layer": ids["L0"], "opacity": 0.5 }))],
        "image.crop",
        |_| json!({ "frame": { "x": 0, "y": 0, "width": 200, "height": 200 } }),
    )
    .await;
    applied(&result, "a layer's opacity");
    f.shutdown().await;
}

/// Class "a read that is not held": a comment thread named by its id; another writer deleted it.
#[tokio::test(flavor = "multi_thread")]
async fn a_reply_rests_on_its_thread() {
    let mut doc = image_doc(FILE, LAYERS);
    let thread = doc.execute("comment.add", json!({ "anchor": { "point": { "x": 10, "y": 10 } }, "body": "first" })).unwrap()["id"].clone();
    let bytes = doc.save(Some(FILE)).unwrap();
    for relevant in [true, false] {
        let f = Fixture::from_bytes(FILE, &bytes, kition_kits::tools::CallOptions::default());
        let (details, basis) = f.inspect().await;
        let ids = ids_by_name(&details);
        if relevant {
            // Their delete of the thread: the reply has nothing to go into.
            f.colleague(&[("comment.delete", json!({ "id": thread }))]);
        } else {
            f.colleague(&[("layer.setProps", json!({ "layer": ids["L0"], "opacity": 0.5 }))]);
        }
        // The agent names the thread by its typed id, as comment.add answers it and comment.list reads it.
        let typed_thread = thread.as_str().unwrap();
        let result =
            f.call("run", json!({ "basis": basis, "steps": [step("comment.reply", json!({ "id": typed_thread, "body": "edited" }))] })).await;
        if relevant {
            conflict(&result, "the thread is deleted");
        } else {
            applied(&result, "a layer's opacity");
        }
        f.shutdown().await;
    }
}

/// Class "a read that is not held" (a command on the selected layers): closed to agents since
/// 2026-12-11, so an agent's call is refused (decision 2026-12-11).
#[tokio::test(flavor = "multi_thread")]
async fn a_duplicate_of_the_selected_layers_is_refused_to_an_agent_naming_the_kept_way() {
    // The selected layers name no layer for an agent and `layer.duplicate` is the person's
    // (agent.editorOnly): refused, naming `edit.duplicate {ids}`, the file unchanged. What it rests
    // on, on the editor's path: declarations_independent.rs every_write_rests_on_what_its_handler_reads.
    let ids = names();
    let top = ids["L2"];
    let paint = vec![
        ("layer.select", json!({ "layer": top })),
        ("select.rect", json!({ "x": 0, "y": 0, "width": 4, "height": 4 })),
        ("edit.fill", json!({ "color": {"rgb": "#000000"} })),
        ("edit.deselectAll", json!({})),
    ];
    for change in [paint, vec![("layer.setProps", json!({ "layer": ids["L0"], "opacity": 0.5 }))]] {
        let f = Fixture::new(FILE, LAYERS);
        let (_, basis) = f.inspect().await;
        f.colleague(&change);
        refused_to_agent(&f, &basis, "layer.duplicate", json!({})).await;
        f.shutdown().await;
    }
}
