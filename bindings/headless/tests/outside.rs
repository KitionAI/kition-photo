//! The premise guard and receipts when the image file itself changes (task card C-photo): a
//! colleague's program, an engine of this kit that shares nothing with the server under test,
//! opens the image, edits it and writes it back, so the server sees only a changed file. The agent
//! works through the kits' MCP server's tools on the `kition-photo` executable, holding the ids and
//! the `revision` of an inspect made before the colleague's edit.
//!
//! An agent names a layer by its typed id only (`"layer:7"`, kition-plan
//! `standards/agent-interface.md`): `layer.set` and `edit.fill {id, region, fill}` by id. The
//! editor's places (`"#3"`, a whole name, a point `at`) are refused to an agent, naming the id
//! (their premises are asserted on the editor's path in the wasm crate's `places.rs`). Each write
//! holds what its command reads or replaces (`src/place.rs`): a property, the 256-pixel tiles of a
//! region and the image's size.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use common::*;
use kition_kit::KitDocument;
use kition_kits::tools::{CallOptions, Guard};
use kition_photo_kit::PhotoDocument;
use serde_json::{Value, json};

const FILE: &str = "Image.kphoto";
const LAYERS: usize = 8;

fn saved(bytes: &[u8]) -> Value {
    common::saved(bytes)
}

/// The agent sets layer `id`'s opacity: `layer.set` by its typed id.
fn opacity(id: u64, value: f64) -> Value {
    json!({ "command": "layer.set", "params": { "ids": [typed(id)], "opacity": value } })
}

/// The agent fills `rect` of layer `id` with one colour: `edit.fill {id, region: {frame}, fill: {color}}`.
fn fill(id: u64, rect: [i32; 4], color: &str) -> Value {
    let [x, y, width, height] = rect;
    json!({ "command": "edit.fill", "params": { "id": typed(id), "fill": { "color": {"rgb": color} }, "region": { "frame": { "x": x, "y": y, "width": width, "height": height } } } })
}

/// The editor's property write by a place (`"#n"`, a name, a point), which an agent no longer
/// makes: an agent names a layer by its typed id only.
fn opacity_by_place(place: (&str, Value), value: f64) -> Value {
    json!({ "command": "layer.setProps", "params": { place.0: place.1, "opacity": value } })
}

/// A call an agent no longer makes is refused before it runs, naming the kept way (`layer.set`),
/// and leaves the file as it was.
async fn refused_as_closed(f: &Fixture, basis: &str, step: Value, before: &[u8]) {
    let refused = f.refused("run", json!({ "basis": basis, "steps": [step] })).await;
    assert_ne!(refused["error"]["code"], "conflict", "{refused}");
    let message = refused["error"]["message"].as_str().unwrap_or_default();
    assert!(message.contains("layer.set {ids"), "names the kept way: {refused}");
    assert_eq!(std::fs::read(f.file()).unwrap(), before, "nothing written");
}

/// The colleague paints a small block on layer `id` at `rect`.
fn paint(id: u64, rect: [i32; 4], color: &str) -> Vec<(&'static str, Value)> {
    vec![
        ("layer.select", json!({ "layer": id })),
        ("select.rect", json!({ "x": rect[0], "y": rect[1], "width": rect[2], "height": rect[3] })),
        ("edit.fill", json!({ "color": {"rgb": color} })),
        ("edit.deselectAll", json!({})),
    ]
}

fn opacity_on_disk(f: &Fixture, id: u64) -> f64 {
    layer_on_disk(&f.file(), id).unwrap()["opacity"].as_f64().unwrap()
}

/// The `"#n"` of top-level layer `id` (from the top, as inspect lists the top level) in an inspect.
fn index_of(details: &Value, id: u64) -> String {
    let top: Vec<u64> = details["layers"].as_array().unwrap().iter().map(|layer| layer_number(&layer["id"])).collect();
    format!("#{}", top.iter().position(|layer| *layer == id).unwrap() + 1)
}

// ---- 1. An unrelated layer ----

#[tokio::test(flavor = "multi_thread")]
async fn s1_a_colleagues_change_of_another_layer_applies_and_others_names_it() {
    let f = Fixture::new(FILE, LAYERS);
    let (details, basis) = f.inspect().await;
    let names = ids_by_name(&details);
    let (mine, theirs, painted) = (names["L2"], names["L5"], names["L6"]);
    f.colleague(&[("layer.setProps", json!({ "layer": theirs, "opacity": 0.5 }))]);
    let ran = f.ok("run", json!({ "basis": basis, "steps": [opacity(mine, 0.25)] })).await;
    let others = &ran["others"];
    assert_eq!(ids(&others["changed"]), [theirs.to_string()], "{ran}");
    println!("s1: others for one unrelated opacity: {} bytes: {others}", others.to_string().len());
    f.colleague(&paint(painted, block(6), "#000000"));
    let ran = f.ok("run", json!({ "basis": revision(&ran), "steps": [fill(mine, region(2), "#00ff00")] })).await;
    assert_eq!(ids(&ran["others"]["changed"]), [painted.to_string()], "{ran}");
    println!("s1: others for one unrelated paint: {} bytes: {}", ran["others"].to_string().len(), ran["others"]);
    assert_eq!(opacity_on_disk(&f, mine), 0.25);
    f.shutdown().await;
}

// ---- 2. The same property of the target ----

#[tokio::test(flavor = "multi_thread")]
async fn s2_a_colleagues_change_of_the_same_property_is_refused_and_the_retry_applies() {
    let f = Fixture::new(FILE, LAYERS);
    let (details, basis) = f.inspect().await;
    let mine = ids_by_name(&details)["L2"];
    f.colleague(&[("layer.setProps", json!({ "layer": mine, "opacity": 0.5 }))]);
    let before = std::fs::read(f.file()).unwrap();
    let refused = f.refused("run", json!({ "basis": basis, "steps": [opacity(mine, 0.25)] })).await;
    assert_conflict(&refused, &mine.to_string(), "changed");
    assert_eq!(std::fs::read(f.file()).unwrap(), before, "nothing written");
    println!("s2: refused changed: {} bytes: {refused}", refused.to_string().len());
    let (_, basis) = f.inspect().await;
    f.ok("run", json!({ "basis": basis, "steps": [opacity(mine, 0.25)] })).await;
    assert_eq!(opacity_on_disk(&f, mine), 0.25);
    // Its name changed instead: outside an opacity write's premise.
    let (_, basis) = f.inspect().await;
    f.colleague(&[("layer.setProps", json!({ "layer": mine, "name": "Theirs" }))]);
    let ran = f.ok("run", json!({ "basis": basis, "steps": [opacity(mine, 0.75)] })).await;
    assert_eq!(ids(&ran["others"]["changed"]), [mine.to_string()], "{ran}");
    f.shutdown().await;
}

// ---- 3. The target deleted ----

#[tokio::test(flavor = "multi_thread")]
async fn s3_a_colleague_deleting_the_target_is_refused_as_deleted() {
    let f = Fixture::new(FILE, LAYERS);
    let (details, basis) = f.inspect().await;
    let mine = ids_by_name(&details)["L2"];
    f.colleague(&[("layer.delete", json!({ "layer": mine }))]);
    let before = std::fs::read(f.file()).unwrap();
    for step in [opacity(mine, 0.25), fill(mine, region(2), "#00ff00")] {
        let refused = f.refused("run", json!({ "basis": basis, "steps": [step] })).await;
        assert_conflict(&refused, &mine.to_string(), "deleted");
        println!("s3: refused deleted: {}", refused["conflicts"]);
    }
    assert_eq!(std::fs::read(f.file()).unwrap(), before, "nothing written");
    f.shutdown().await;
}

// ---- 4. A layer inserted in the stack ----
//
// `"#n"` counts the top level from the top, as inspect and the Layers panel list it
// (`index_reversed`); kition-kits reads the window among the image's top-level nodes in the
// KDM state's tree and follows the index from that end.

/// A layer inserted above the target: a write by id applies.
#[tokio::test(flavor = "multi_thread")]
async fn s4a_a_write_by_id_after_a_layer_inserted_above_applies() {
    let f = Fixture::new(FILE, LAYERS);
    let (details, basis) = f.inspect().await;
    let mine = ids_by_name(&details)["L2"];
    f.colleague(&[("layer.select", json!({ "layer": mine })), ("layer.new.layer", json!({ "name": "Above" }))]);
    let ran = f.ok("run", json!({ "basis": basis, "steps": [opacity(mine, 0.25)] })).await;
    assert_eq!(opacity_on_disk(&f, mine), 0.25);
    println!("s4a: by id after an insert above: applied; others {}", ran["others"]);
    f.shutdown().await;
}

/// A layer inserted below the target: the agent's write by the target's `"#n"` (from the top) is
/// refused as an address an agent no longer writes, naming `layer.set {ids}`, and nothing is
/// written; the write by id applies. (The index's premise on the editor's path:
/// wasm `places.rs` `an_index_names_the_top_level_from_the_top`.)
#[tokio::test(flavor = "multi_thread")]
async fn s4b_a_write_by_index_after_a_layer_inserted_below_is_refused_naming_the_id() {
    let f = Fixture::new(FILE, LAYERS);
    let (details, basis) = f.inspect().await;
    let names = ids_by_name(&details);
    let mine = names["L2"];
    let index = index_of(&details, mine);
    f.colleague(&[("layer.select", json!({ "layer": names["L1"] })), ("layer.new.layer", json!({ "name": "Below" }))]);
    let before = std::fs::read(f.file()).unwrap();
    refused_as_closed(&f, &basis, opacity_by_place(("layer", json!(index)), 0.375), &before).await;
    f.ok("run", json!({ "basis": basis, "steps": [opacity(mine, 0.375)] })).await;
    assert_eq!(opacity_on_disk(&f, mine), 0.375);
    println!("s4b: by {index} after an insert below: refused as closed; by id: applied to the target");
    f.shutdown().await;
}

/// A layer inserted above the target moves it down one from the top: the agent's write by its old
/// `"#n"` is refused as an address an agent no longer writes, naming `layer.set {ids}`, and
/// nothing is written; the write by id applies. (The index's `relocated` premise on the editor's
/// path: wasm `places.rs` `an_index_names_the_top_level_from_the_top`.)
#[tokio::test(flavor = "multi_thread")]
async fn s4c_a_write_by_index_after_a_layer_inserted_above_is_refused_naming_the_id() {
    let f = Fixture::new(FILE, LAYERS);
    let (details, basis) = f.inspect().await;
    let mine = ids_by_name(&details)["L2"];
    let index = index_of(&details, mine);
    f.colleague(&[("layer.select", json!({ "layer": mine })), ("layer.new.layer", json!({ "name": "Above" }))]);
    let before = std::fs::read(f.file()).unwrap();
    refused_as_closed(&f, &basis, opacity_by_place(("layer", json!(index)), 0.625), &before).await;
    println!("s4c: by {index} after an insert above: refused as closed");
    let ran = f.ok("run", json!({ "basis": basis, "steps": [opacity(mine, 0.875)] })).await;
    assert_eq!(opacity_on_disk(&f, mine), 0.875);
    println!("s4c: by id after an insert above: applied; others {}", ran["others"]);
    f.shutdown().await;
}

// ---- 5. Paint on the target ----

/// The colleague paints on the target inside the region the agent fills: refused. Outside it in
/// another tile or the same tile: applies and preserves the complete saved merge.
#[tokio::test(flavor = "multi_thread")]
async fn s5_paint_on_the_target_inside_and_outside_the_region() {
    let f = Fixture::new(FILE, LAYERS);
    let (details, basis) = f.inspect().await;
    let mine = ids_by_name(&details)["L2"];
    let [x, y, ..] = region(2);
    f.colleague(&paint(mine, [x + 5, y + 5, 10, 10], "#000000"));
    let refused = f.refused("run", json!({ "basis": basis, "steps": [fill(mine, region(2), "#00ff00")] })).await;
    assert_conflict(&refused, &mine.to_string(), "changed");
    println!("s5: inside: refused {}", refused["conflicts"]);
    let (_, basis) = f.inspect().await;
    let far = block(7);
    f.colleague(&paint(mine, [far[0], far[1], 10, 10], "#000000"));
    let ran = f.ok("run", json!({ "basis": basis, "steps": [fill(mine, region(2), "#00ff00")] })).await;
    println!("s5: outside, another tile: applied; others {}", ran["others"]);
    let (_, basis) = f.inspect().await;
    let [bx, by, bw, bh] = block(2);
    f.colleague(&paint(mine, [bx + bw - 15, by + bh - 15, 10, 10], "#000000"));
    let before = std::fs::read(f.file()).unwrap();
    let ran = f.ok("run", json!({ "basis": basis, "steps": [fill(mine, region(2), "#00ff00")] })).await;
    let mut reference = PhotoDocument::open(FILE, &before).unwrap();
    let [x, y, width, height] = region(2);
    reference.execute("select.rect", json!({"x":x,"y":y,"width":width,"height":height})).unwrap();
    // The person's fill of the same region, for the reference.
    reference.execute("edit.fill", json!({"layer":mine,"color":{"rgb": "#00ff00"}})).unwrap();
    assert_eq!(saved(&std::fs::read(f.file()).unwrap()), saved(&reference.save(None).unwrap()));
    println!("s5: outside, the same tile: applied; others {}", ran["others"]);
    f.shutdown().await;
}

// ---- 6. The target moved ----

/// The colleague moves the target's pixels 70 pixels right: a property write by id applies; a fill
/// by coordinates on it is refused (its pixels in the region changed); a pick at the point where
/// it was is refused (what was there moved).
#[tokio::test(flavor = "multi_thread")]
async fn s6_the_target_moved() {
    let f = Fixture::new(FILE, LAYERS);
    let (details, basis) = f.inspect().await;
    let mine = ids_by_name(&details)["L2"];
    f.colleague(&[("layer.translate", json!({ "layer": mine, "dx": 70, "dy": 0 }))]);
    let before = std::fs::read(f.file()).unwrap();
    let refused = f.refused("run", json!({ "basis": basis, "steps": [fill(mine, region(2), "#00ff00")] })).await;
    assert_conflict(&refused, &mine.to_string(), "changed");
    println!("s6: fill by coordinates on the moved layer: refused {}", refused["conflicts"]);
    let [x, y, ..] = block(2);
    // A pick by point is an address an agent no longer writes (its premise on the editor's path:
    // wasm `places.rs` `covered_says_what_a_point_named_then`).
    refused_as_closed(&f, &basis, opacity_by_place(("at", json!([x + 20, y + 60])), 0.3), &before).await;
    println!("s6: pick where it was: refused as closed");
    let ran = f.ok("run", json!({ "basis": basis, "steps": [opacity(mine, 0.25)] })).await;
    println!("s6: opacity by id: applied; others {}", ran["others"]);
    f.shutdown().await;
}

// ---- 7. The canvas cropped ----

#[tokio::test(flavor = "multi_thread")]
async fn s7_the_canvas_resized() {
    let f = Fixture::new(FILE, LAYERS);
    let (details, basis) = f.inspect().await;
    let mine = ids_by_name(&details)["L2"];
    let width = details["width"].as_i64().unwrap();
    f.colleague(&[("image.canvasSize", json!({ "width": width - 100, "height": details["height"], "origin": "center" }))]);
    let before = std::fs::read(f.file()).unwrap();
    let refused = f.refused("run", json!({ "basis": basis, "steps": [fill(mine, region(2), "#00ff00")] })).await;
    assert_eq!(refused["error"]["code"], "conflict", "{refused}");
    assert_eq!(std::fs::read(f.file()).unwrap(), before, "nothing written");
    // The image keeps its object id on every read, so its own fields' change names it (kition-sdk), not a count in `unnamed`.
    assert_conflict(&refused, "image", "changed");
    let image = refused["others"]["changed"].as_array().unwrap().iter().find(|change| change["id"] == "image").cloned();
    assert!(image.is_some_and(|change| change["fields"].as_array().unwrap().contains(&json!("width"))), "{refused}");
    println!("s7: fill by coordinates after a canvas resize: refused {}", refused["conflicts"]);
    let ran = f.ok("run", json!({ "basis": basis, "steps": [opacity(mine, 0.25)] })).await;
    println!("s7: opacity by id: applied; others {} bytes", ran["others"].to_string().len());
    f.shutdown().await;
}

// ---- 8. Names swapped ----

#[tokio::test(flavor = "multi_thread")]
async fn s8_a_name_that_now_names_another_layer_is_refused_naming_the_id() {
    let f = Fixture::new(FILE, LAYERS);
    let (details, basis) = f.inspect().await;
    let names = ids_by_name(&details);
    let (mine, other) = (names["L2"], names["L3"]);
    f.colleague(&[
        ("layer.setProps", json!({ "layer": mine, "name": "Swap" })),
        ("layer.setProps", json!({ "layer": other, "name": "L2" })),
        ("layer.setProps", json!({ "layer": mine, "name": "L3" })),
    ]);
    let before = std::fs::read(f.file()).unwrap();
    // A name is an address an agent no longer writes (its premise on the editor's path: wasm
    // `places.rs` `a_name_names_one_layer_and_holds_that_it_still_does`).
    refused_as_closed(&f, &basis, opacity_by_place(("layer", json!("L2")), 0.25), &before).await;
    println!("s8: by name after a swap: refused as closed");
    let ran = f.ok("run", json!({ "basis": basis, "steps": [opacity(mine, 0.25)] })).await;
    println!("s8: by id after a swap: applied; others {}", ran["others"]);
    f.shutdown().await;
}

// ---- 9. Other guards ----

#[tokio::test(flavor = "multi_thread")]
async fn s9_the_epoch_guard_refuses_an_unrelated_change_and_off_overwrites() {
    let f = Fixture::with(FILE, LAYERS, CallOptions { guard: Guard::Epoch, ..CallOptions::default() });
    let (details, basis) = f.inspect().await;
    let names = ids_by_name(&details);
    f.colleague(&[("layer.setProps", json!({ "layer": names["L5"], "opacity": 0.5 }))]);
    let refused = f.refused("run", json!({ "basis": basis, "steps": [opacity(names["L2"], 0.25)] })).await;
    assert_eq!(refused["error"]["code"], "conflict", "{refused}");
    println!("s9: epoch: refused {}", refused["error"]);
    f.shutdown().await;
    let f = Fixture::with(FILE, LAYERS, CallOptions { guard: Guard::Off, ..CallOptions::default() });
    let (details, basis) = f.inspect().await;
    let mine = ids_by_name(&details)["L2"];
    f.colleague(&[("layer.setProps", json!({ "layer": mine, "opacity": 0.5 }))]);
    let ran = f.ok("run", json!({ "basis": basis, "steps": [opacity(mine, 0.25)] })).await;
    assert_eq!(opacity_on_disk(&f, mine), 0.25, "overwritten");
    println!("s9: off: applied; others {}", ran["others"]);
    f.shutdown().await;
}

// ---- 10. Saved again unchanged ----

#[tokio::test(flavor = "multi_thread")]
async fn s10_a_file_saved_again_unchanged_is_no_change() {
    let f = Fixture::new(FILE, LAYERS);
    let (details, basis) = f.inspect().await;
    let mine = ids_by_name(&details)["L2"];
    let before = std::fs::read(f.file()).unwrap();
    f.colleague(&[]);
    println!("s10: the bytes {}", if std::fs::read(f.file()).unwrap() == before { "are the same" } else { "differ" });
    let ran = f.ok("run", json!({ "basis": basis, "steps": [opacity(mine, 0.25)] })).await;
    assert!(ran.get("others").is_none_or(Value::is_null), "no notice: {ran}");
    f.shutdown().await;
}

// ---- 11. A PSD: what the kit holds is what the file stores ----

/// The agent sets an opacity a PSD stores in 8 bits (0.37 is 94/255), then a colleague changes
/// another layer of the `.psd`. The agent's next write on its own layer applies, and `others` names
/// only the colleague's layer: the kit held the opacity as the file stores it, so reading the file
/// again shows no change of it.
#[tokio::test(flavor = "multi_thread")]
async fn s11_a_psd_holds_an_opacity_as_the_file_stores_it() {
    let f = Fixture::new("Image.psd", LAYERS);
    let (details, basis) = f.inspect().await;
    let names = ids_by_name(&details);
    let mine = names["L2"];
    let ran = f.ok("run", json!({ "basis": basis, "steps": [opacity(mine, 0.37)] })).await;
    let stored = 94.0 / 255.0;
    assert!((opacity_on_disk(&f, mine) - stored).abs() < 1e-6);
    let receipt = &ran["changes"]["changed"][0]["edits"][0];
    // The receipt tells the value the file stores as the shortest decimal stored as it (the
    // schema's `agentPrecision`, SDK round 5): 0.37, which a PSD keeps as 94/255.
    let after = receipt["after"].as_f64().unwrap();
    assert_eq!(after, 0.37, "the receipt tells the value the file stores: {ran}");
    assert_eq!(f32::from(((after as f32) * 255.0).round() as u8) / 255.0, stored as f32, "the receipt's value is the stored byte: {ran}");
    let basis = revision(&ran);
    f.colleague(&[("layer.setProps", json!({ "layer": names["L5"], "opacity": 0.5 }))]);
    let ran = f.ok("run", json!({ "basis": basis, "steps": [opacity(mine, 0.25)] })).await;
    assert_eq!(ids(&ran["others"]["changed"]), [names["L5"].to_string()], "{ran}");
    println!("s11: psd: own opacity then a colleague's: applied; others {}", ran["others"]);
    f.shutdown().await;
}

// ---- 12. The agent's own commands hold what they read ----

/// What a colleague does to the file between the agent's inspect and its write.
/// A colleague's edit: the engine's commands it runs.
type Steps = Vec<(&'static str, Value)>;

#[derive(Clone, Copy)]
enum Change {
    /// The opacity of a layer.
    Opacity(usize),
    /// Paint inside block `n` of layer `n`.
    Paint(usize),
    /// A drop shadow on a layer.
    Shadow(usize),
    /// A mask on a layer.
    Mask(usize),
    /// A layer moved above another.
    Move(usize, usize),
    /// The canvas made 100 pixels narrower.
    Canvas,
}

fn colleague_steps(change: Change, names: &std::collections::BTreeMap<String, u64>, width: i64, height: i64) -> Vec<(&'static str, Value)> {
    let id = |n: usize| names[&format!("L{n}")];
    match change {
        Change::Opacity(n) => vec![("layer.setProps", json!({ "layer": id(n), "opacity": 0.5 }))],
        Change::Paint(n) => {
            let [x, y, ..] = region(n);
            paint(id(n), [x + 5, y + 5, 10, 10], "#000000")
        }
        Change::Shadow(n) => vec![("layer.layerStyle.dropShadow", json!({ "layer": id(n), "distance": 9 }))],
        Change::Mask(n) => vec![("layer.layerMask.hideAll", json!({ "layer": id(n) }))],
        Change::Move(n, above) => vec![("layer.moveTo", json!({ "layer": id(n), "referenceLayer": id(above), "position": "above" }))],
        Change::Canvas => vec![("image.canvasSize", json!({ "width": width - 100, "height": height, "origin": "center" }))],
    }
}

/// Each command an agent writes (kition-plan `standards/agent-interface.md`), with `basis`: a
/// colleague's change of what it reads is refused as a conflict naming the layer by its typed id
/// (`layer:<n>`) and nothing is written; a change it does not read applies and the file holds both.
#[tokio::test(flavor = "multi_thread")]
async fn s12_each_agent_command_is_refused_after_a_change_of_what_it_reads_and_not_after_another() {
    type Step = fn(&std::collections::BTreeMap<String, u64>) -> Value;
    let cases: Vec<(&str, Step, Change, Change)> = vec![
        (
            "layer.set",
            |n| json!({ "command": "layer.set", "params": { "ids": [typed(n["L2"])], "opacity": 0.25 } }),
            Change::Opacity(2),
            Change::Opacity(5),
        ),
        (
            "layer.setStyle",
            |n| json!({ "command": "layer.setStyle", "params": { "id": typed(n["L2"]), "effects": [{ "kind": "outerGlow", "size": 4 }] } }),
            Change::Shadow(2),
            Change::Paint(2),
        ),
        (
            "layer.setMask",
            |n| json!({ "command": "layer.setMask", "params": { "id": typed(n["L2"]), "mask": { "density": 0.5 } } }),
            Change::Mask(2),
            Change::Opacity(2),
        ),
        (
            "layer.transform",
            |n| json!({ "command": "layer.transform", "params": { "ids": [typed(n["L2"])], "dx": 5 } }),
            Change::Paint(2),
            Change::Opacity(5),
        ),
        (
            "layer.move",
            |n| json!({ "command": "layer.move", "params": { "ids": [typed(n["L2"])], "before": typed(n["L6"]) } }),
            Change::Move(2, 4),
            Change::Paint(2),
        ),
        (
            "layer.merge",
            |n| json!({ "command": "layer.merge", "params": { "ids": [typed(n["L2"]), typed(n["L3"])] } }),
            Change::Paint(3),
            Change::Opacity(5),
        ),
        (
            "layer.clear",
            |n| {
                let [x, y, w, h] = region(2);
                json!({ "command": "layer.clear", "params": { "id": typed(n["L2"]), "region": { "frame": { "x": x, "y": y, "width": w, "height": h } } } })
            },
            Change::Paint(2),
            Change::Opacity(2),
        ),
        ("edit.duplicate", |n| json!({ "command": "edit.duplicate", "params": { "ids": [typed(n["L2"])] } }), Change::Paint(2), Change::Opacity(5)),
        ("arrange.group", |n| json!({ "command": "arrange.group", "params": { "ids": [typed(n["L2"])] } }), Change::Move(2, 4), Change::Paint(2)),
        // Layers in two rows of blocks, so the line-up moves one of them.
        (
            "arrange.align",
            |n| json!({ "command": "arrange.align", "params": { "ids": [typed(n["L2"]), typed(n["L7"])], "vertical": "top" } }),
            Change::Paint(7),
            Change::Opacity(5),
        ),
        // Three blocks not evenly spaced across, so the spacing moves the middle one.
        (
            "arrange.distribute",
            |n| json!({ "command": "arrange.distribute", "params": { "ids": [typed(n["L0"]), typed(n["L1"]), typed(n["L4"])], "axis": "horizontal" } }),
            Change::Paint(1),
            Change::Opacity(5),
        ),
        (
            "filter.apply",
            |n| json!({ "command": "filter.apply", "params": { "id": typed(n["L2"]), "filter": { "kind": "gaussianBlur", "radius": 2 } } }),
            Change::Paint(2),
            Change::Opacity(5),
        ),
        ("image.rotate", |_| json!({ "command": "image.rotate", "params": { "angle": 90 } }), Change::Canvas, Change::Opacity(5)),
        (
            "layer.add",
            |n| json!({ "command": "layer.add", "params": { "kind": "raster", "before": typed(n["L2"]) } }),
            Change::Move(2, 4),
            Change::Paint(2),
        ),
        (
            "edit.fill",
            |n| {
                let [x, y, w, h] = region(2);
                json!({ "command": "edit.fill", "params": { "id": typed(n["L2"]), "region": { "frame": { "x": x, "y": y, "width": w, "height": h } }, "fill": { "color": { "rgb": "#00ff00" } } } })
            },
            Change::Paint(2),
            Change::Opacity(2),
        ),
        (
            "arrange.bringForward",
            |n| json!({ "command": "arrange.bringForward", "params": { "ids": [typed(n["L2"])] } }),
            Change::Move(2, 4),
            Change::Paint(2),
        ),
    ];
    let mut wrong = Vec::new();
    for (command, step, related, unrelated) in cases {
        for (change, refused) in [(related, true), (unrelated, false)] {
            let f = Fixture::new(FILE, LAYERS);
            let (details, basis) = f.inspect().await;
            let names = ids_by_name(&details);
            let (width, height) = (details["width"].as_i64().unwrap(), details["height"].as_i64().unwrap());
            f.colleague(&colleague_steps(change, &names, width, height));
            let before = std::fs::read(f.file()).unwrap();
            let outcome = f.call("run", json!({ "basis": basis, "steps": [step(&names)] })).await;
            // The layer the colleague changed, as an agent names it (`layer:<n>`): the conflict names it so.
            let changed = match change {
                Change::Opacity(n) | Change::Paint(n) | Change::Shadow(n) | Change::Mask(n) | Change::Move(n, _) => {
                    Some(typed(names[&format!("L{n}")]))
                }
                Change::Canvas => None,
            };
            match (&outcome, refused) {
                (Err(error), true) if error["error"]["code"] == "conflict" => {
                    if std::fs::read(f.file()).unwrap() != before {
                        wrong.push(format!("{command}: refused but the file changed"));
                    }
                    if let Some(changed) = &changed
                        && !error.to_string().contains(&format!("\"{changed}\""))
                    {
                        wrong.push(format!("{command}: the conflict does not name {changed}: {error}"));
                    }
                }
                (Ok(_), false) => {
                    // Both changes are in the file: the agent's write and the colleague's change.
                    if std::fs::read(f.file()).unwrap() == before {
                        wrong.push(format!("{command}: applied but nothing written"));
                    }
                    if let Change::Opacity(n) = change
                        && opacity_on_disk(&f, names[&format!("L{n}")]) != 0.5
                    {
                        wrong.push(format!("{command}: the colleague's change is lost"));
                    }
                }
                _ => wrong.push(format!("{command} after {}: {outcome:?}", if refused { "a change of what it reads" } else { "another change" })),
            }
            f.shutdown().await;
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// The comment commands an agent writes, with `basis`, named by their typed ids: a colleague's
/// change of what a write reads (the agent's own comment deleted for an edit, the thread deleted for
/// a reply, its `resolved` for a resolve) is refused as a conflict naming the comment or the thread
/// by its typed id (`comment:…`, `thread:…`), nothing written; a change of a layer applies, and the
/// file holds both.
#[tokio::test(flavor = "multi_thread")]
async fn s13_each_agent_comment_command_is_refused_after_a_change_of_what_it_reads_and_not_after_another() {
    let mut doc = image_doc(FILE, LAYERS);
    let added = doc.execute("comment.add", json!({ "anchor": { "point": [10, 10] }, "body": "first" })).unwrap();
    let thread = added["thread"].as_str().unwrap().to_owned();
    let bytes = doc.save(Some(FILE)).unwrap();
    let other = ids_by_name(&doc.inspect().unwrap())["L5"];
    let layer = vec![("layer.setProps", json!({ "layer": other, "opacity": 0.5 }))];
    for command in ["comment.edit", "comment.reply", "comment.resolve"] {
        for refused in [true, false] {
            let f = Fixture::from_bytes(FILE, &bytes, CallOptions::default());
            // The agent's own comment, which only it may change.
            let mine = f
                .ok("run", json!({ "steps": [{ "command": "comment.reply", "params": { "id": format!("thread:{thread}"), "body": "mine" } }] }))
                .await;
            let mine = mine["completed"][0]["result"]["id"].as_str().unwrap_or_else(|| panic!("an id: {mine}")).to_owned();
            let (_, basis) = f.inspect().await;
            let (params, related) = match command {
                "comment.edit" => (
                    json!({ "id": mine, "body": "changed" }),
                    vec![("comment.delete", json!({ "id": thread, "comment": mine.trim_start_matches("comment:") }))],
                ),
                "comment.reply" => (json!({ "id": format!("thread:{thread}"), "body": "again" }), vec![("comment.delete", json!({ "id": thread }))]),
                _ => (json!({ "id": format!("thread:{thread}") }), vec![("comment.resolve", json!({ "id": thread, "resolved": true }))]),
            };
            f.colleague(if refused { &related } else { &layer });
            let before = std::fs::read(f.file()).unwrap();
            let outcome = f.call("run", json!({ "basis": basis, "steps": [{ "command": command, "params": params }] })).await;
            match (&outcome, refused) {
                (Err(error), true) if error["error"]["code"] == "conflict" => {
                    assert_eq!(std::fs::read(f.file()).unwrap(), before, "{command}: refused, nothing written");
                    // Named as the agent names it: the comment for an edit, else the thread.
                    let named = if command == "comment.edit" { mine.clone() } else { format!("thread:{thread}") };
                    assert!(error.to_string().contains(&format!("\"{named}\"")), "{command}: the conflict names {named}: {error}");
                }
                (Ok(_), false) => {
                    assert_eq!(opacity_on_disk(&f, other), 0.5, "{command}: the colleague's change is kept");
                    assert_ne!(std::fs::read(f.file()).unwrap(), before, "{command}: the agent's write is saved");
                }
                _ => panic!("{command} after {}: {outcome:?}", if refused { "a change of what it reads" } else { "another change" }),
            }
            f.shutdown().await;
        }
    }
}

/// The kept commands `s12` does not reach on its plain layers, on an image with a text layer, a
/// group and a layer mask: each with `basis`, refused as a conflict naming the layer by its typed id after a
/// colleague's change of what it reads, nothing written; applied after a change of another layer,
/// the colleague's change kept.
#[tokio::test(flavor = "multi_thread")]
async fn s14_text_group_mask_stack_and_canvas_commands_are_refused_after_a_change_of_what_they_read_and_not_after_another() {
    let mut doc = image_doc(FILE, LAYERS);
    let names = ids_by_name(&doc.inspect().unwrap());
    doc.execute("layer.add", json!({ "kind": "text", "text": "Hello", "point": [20, 480], "name": "T" })).unwrap();
    let text = ids_by_name(&doc.inspect().unwrap())["T"];
    let before_group: std::collections::BTreeSet<u64> = ids_by_name(&doc.inspect().unwrap()).into_values().collect();
    doc.execute("arrange.group", json!({ "ids": [typed(names["L6"]), typed(names["L7"])] })).unwrap();
    let group = *ids_by_name(&doc.inspect().unwrap()).values().find(|id| !before_group.contains(id)).unwrap();
    doc.execute("layer.layerMask.revealAll", json!({ "layer": names["L4"] })).unwrap();
    let (width, height) = (i64::from(doc.width()), i64::from(doc.height()));
    let bytes = doc.save(Some(FILE)).unwrap();
    let (l0, l2, l3, l4, l5) = (names["L0"], names["L2"], names["L3"], names["L4"], names["L5"]);
    let opacity = |id: u64| vec![("layer.setProps", json!({ "layer": id, "opacity": 0.5 }))];
    let canvas = vec![("image.canvasSize", json!({ "width": width - 100, "height": height, "origin": "center" }))];
    let cases: Vec<(&str, Value, Steps, Option<u64>)> = vec![
        ("text.edit", json!({ "id": typed(text), "text": "Bye" }), vec![("text.edit", json!({ "layer": text, "text": "Theirs" }))], Some(text)),
        (
            "text.setStyle",
            json!({ "id": typed(text), "fontSize": 30 }),
            vec![("text.setStyle", json!({ "layer": text, "fontSize": 20 }))],
            Some(text),
        ),
        (
            "arrange.ungroup",
            json!({ "ids": [typed(group)] }),
            vec![("layer.moveTo", json!({ "layer": l0, "referenceLayer": group, "position": "into" }))],
            Some(group),
        ),
        // A delete rests on the layer being there: another's delete of it.
        ("edit.delete", json!({ "ids": [typed(l2)] }), vec![("layer.delete", json!({ "layer": l2 }))], Some(l2)),
        // A member of a mask the layer has: the same member changed by another.
        (
            "layer.setMask",
            json!({ "id": typed(l4), "mask": { "density": 0.5 } }),
            vec![("layer.setProps", json!({ "layer": l4, "maskDensity": 0.3 }))],
            Some(l4),
        ),
        (
            "arrange.sendToBack",
            json!({ "ids": [typed(l2)] }),
            vec![("layer.moveTo", json!({ "layer": l3, "referenceLayer": l0, "position": "below" }))],
            Some(l3),
        ),
        ("image.crop", json!({ "frame": { "x": 0, "y": 0, "width": 600, "height": 400 } }), canvas.clone(), None),
        ("image.canvasSize", json!({ "width": width + 50, "height": height }), canvas.clone(), None),
    ];
    let mut wrong = Vec::new();
    for (command, params, related, named) in cases {
        for (change, refused) in [(related, true), (opacity(l5), false)] {
            let f = Fixture::from_bytes(FILE, &bytes, CallOptions::default());
            let (_, basis) = f.inspect().await;
            f.colleague(&change);
            let before = std::fs::read(f.file()).unwrap();
            let outcome = f.call("run", json!({ "basis": basis, "steps": [{ "command": command, "params": params }] })).await;
            match (&outcome, refused) {
                (Err(error), true) if error["error"]["code"] == "conflict" => {
                    if std::fs::read(f.file()).unwrap() != before {
                        wrong.push(format!("{command}: refused but the file changed"));
                    }
                    if let Some(named) = named
                        && !error.to_string().contains(&format!("\"{}\"", typed(named)))
                    {
                        wrong.push(format!("{command}: the conflict does not name {}: {error}", typed(named)));
                    }
                }
                (Ok(_), false) => {
                    if opacity_on_disk(&f, l5) != 0.5 {
                        wrong.push(format!("{command}: the colleague's change is lost"));
                    }
                    if std::fs::read(f.file()).unwrap() == before {
                        wrong.push(format!("{command}: applied but nothing written"));
                    }
                }
                _ => wrong.push(format!("{command} after {}: {outcome:?}", if refused { "a change of what it reads" } else { "another change" })),
            }
            f.shutdown().await;
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// One step up or down inside a group holds the layer it passes there, as at the top level: the
/// group's children. With `basis`, a colleague's layer put between the agent's layer and the one it
/// passes is refused as a conflict naming a layer by its typed id, nothing written; a change of
/// another layer applies, and the file holds both.
#[tokio::test(flavor = "multi_thread")]
async fn s15_a_one_step_restack_inside_a_group_holds_the_layer_it_passes() {
    let mut doc = image_doc(FILE, LAYERS);
    let names = ids_by_name(&doc.inspect().unwrap());
    doc.execute("arrange.group", json!({ "ids": [typed(names["L2"]), typed(names["L3"]), typed(names["L4"])] })).unwrap();
    let read = doc.inspect().unwrap();
    let group = read["layers"]
        .as_array()
        .unwrap()
        .iter()
        .find(|layer| !names.contains_key(layer["name"].as_str().unwrap_or_default()))
        .unwrap_or_else(|| panic!("the group: {read}"))
        .clone();
    // The group's children, top first, by their stored numbers.
    let children: Vec<u64> =
        group["children"].as_array().unwrap_or_else(|| panic!("{group}")).iter().map(|child| layer_number(&child["id"])).collect();
    assert_eq!(children.len(), 3, "{group}");
    let (top, bottom) = (children[0], children[2]);
    let bytes = doc.save(Some(FILE)).unwrap();
    let (l0, l5) = (names["L0"], names["L5"]);
    let mut wrong = Vec::new();
    // Each restack, the layer it moves, and where the colleague's layer goes: between them.
    for (command, moved, position) in [("arrange.bringForward", bottom, "above"), ("arrange.sendBackward", top, "below")] {
        for refused in [true, false] {
            let f = Fixture::from_bytes(FILE, &bytes, CallOptions::default());
            let (_, basis) = f.inspect().await;
            let change = if refused {
                vec![("layer.moveTo", json!({ "layer": l0, "referenceLayer": moved, "position": position }))]
            } else {
                vec![("layer.setProps", json!({ "layer": l5, "opacity": 0.5 }))]
            };
            f.colleague(&change);
            let before = std::fs::read(f.file()).unwrap();
            let outcome = f.call("run", json!({ "basis": basis, "steps": [{ "command": command, "params": { "ids": [typed(moved)] } }] })).await;
            match (&outcome, refused) {
                (Err(error), true) if error["error"]["code"] == "conflict" => {
                    if std::fs::read(f.file()).unwrap() != before {
                        wrong.push(format!("{command}: refused but the file changed"));
                    }
                    if !error.to_string().contains("\"layer:") {
                        wrong.push(format!("{command}: the conflict names no layer by its typed id: {error}"));
                    }
                }
                (Ok(_), false) => {
                    if opacity_on_disk(&f, l5) != 0.5 {
                        wrong.push(format!("{command}: the colleague's change is lost"));
                    }
                    if std::fs::read(f.file()).unwrap() == before {
                        wrong.push(format!("{command}: applied but nothing written"));
                    }
                }
                _ => wrong.push(format!("{command} after {}: {outcome:?}", if refused { "a layer put between" } else { "another change" })),
            }
            f.shutdown().await;
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}
