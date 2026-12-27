//! Necessities are fixed before running these independent-writer pairs.
//!
//! Since 2026-12-11 every command of these pairs is the person's (`agent.editorOnly`), or is
//! written on the layers of `on` (an agent names layers in the command's own `id`/`ids`): each
//! cell's agent call is refused, naming the kept way, with the file unchanged (decision 2026-12-11).
//! The pairs' setup and the colleague's changes stay.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use common::*;
use kition_kit::dispatch::{Gate, Refusal, Role};
use kition_kit::{CallContext, KitDocument};
use kition_kits::tools::CallOptions;
use kition_photo_kit::PhotoDocument;
use serde_json::{Value, json};

const FILE: &str = "Inputs.kphoto";
type Steps = Vec<(&'static str, Value)>;

struct Agent;
impl Gate for Agent {
    fn role(&self) -> Role {
        Role::Agent
    }
    fn check(&self, _: &str, _: &Value) -> Result<(), Refusal> {
        Ok(())
    }
}

fn saved(bytes: &[u8]) -> Value {
    common::saved(bytes)
}

fn same_saved_merge(before: &[u8], actual: &[u8], reference: &[u8]) -> bool {
    let actual = saved(actual);
    let mut reference = saved(reference);
    // The content leaves an empty list out: no channels, no `channels`.
    let channels = |saved: &Value| saved["objects"]["image"]["channels"].as_array().cloned().unwrap_or_default();
    let retained = channels(&saved(before)).len();
    let (actual_channels, reference_channels) = (channels(&actual), channels(&reference));
    if actual_channels.len() != reference_channels.len() {
        return false;
    }
    // A channel is its own object, named in the compared content by where it sits (`saved`), not
    // by the id each session minted for it.
    let keys: std::collections::BTreeSet<_> = actual_channels.iter().filter_map(Value::as_str).collect();
    assert_eq!(keys.len(), actual_channels.len(), "channel identities must stay unique and present");
    for channel in reference_channels.iter().skip(retained) {
        assert!(channel.as_str().is_some_and(|id| reference["objects"].get(id).is_some()), "a new channel is an object of the image");
        let surface = reference["objects"][channel.as_str().unwrap_or_default()]["surface"].as_str().unwrap_or_default();
        assert!(reference["objects"][surface]["props"]["key"].as_str().is_some_and(|key| !key.is_empty()), "a new channel has a key");
    }
    // A calculation allocates a fresh opaque resource key for each channel it makes (its surface's
    // `key`): bind only the newly created channels' keys; retained identities and every other
    // saved field still compare.
    fn bind_keys(from: &Value, to: &mut Value) {
        match (from, to) {
            (Value::Object(from), Value::Object(to)) => {
                for (name, value) in from {
                    match to.get_mut(name) {
                        Some(slot) if name == "key" => *slot = value.clone(),
                        Some(slot) => bind_keys(value, slot),
                        None => {}
                    }
                }
            }
            (Value::Array(from), Value::Array(to)) => from.iter().zip(to.iter_mut()).for_each(|(from, to)| bind_keys(from, to)),
            _ => {}
        }
    }
    for (made, wanted) in actual_channels.iter().zip(reference_channels.iter()).skip(retained) {
        let (Some(made), Some(wanted)) = (made.as_str(), wanted.as_str()) else { continue };
        let pairs = [
            (made.to_owned(), wanted.to_owned()),
            (
                actual["objects"][made]["surface"].as_str().unwrap_or_default().to_owned(),
                reference["objects"][wanted]["surface"].as_str().unwrap_or_default().to_owned(),
            ),
        ];
        for (from, to) in pairs {
            let source = actual["objects"][&from].clone();
            if let Some(slot) = reference["objects"].get_mut(&to) {
                bind_keys(&source, slot);
            }
        }
    }
    if actual != reference {
        // Which objects differ, for the failure's report.
        let (from, to) = (actual["objects"].as_object().cloned().unwrap_or_default(), reference["objects"].as_object().cloned().unwrap_or_default());
        for id in from.keys().chain(to.keys()).collect::<std::collections::BTreeSet<_>>() {
            if from.get(id) != to.get(id) {
                let show = |value: Option<&Value>| value.map(|value| value.to_string().chars().take(600).collect::<String>());
                eprintln!("differs {id}: actual {:?}\n  reference {:?}", show(from.get(id)), show(to.get(id)));
            }
        }
    }
    actual == reference
}

fn run(doc: &mut PhotoDocument, steps: &Steps) {
    for (command, params) in steps {
        doc.execute(command, params.clone()).unwrap_or_else(|e| panic!("setup {command}: {e}"));
    }
}

struct Pair {
    name: &'static str,
    bytes: Vec<u8>,
    command: &'static str,
    params: Value,
    on: Vec<Value>,
    change: Steps,
    // Live clipping/adjustment references do not bake the pixels below them. Their saved
    // result merges a colleague's pixels; a computed snapshot must refuse changed inputs.
    refuse: bool,
}

fn pair(name: &'static str) -> Pair {
    let mut doc = PhotoDocument::create(FILE, 128, 96).unwrap();
    for i in 0..4 {
        run(
            &mut doc,
            &vec![
                ("layer.new.layer", json!({"name":format!("L{i}")})),
                ("select.rect", json!({"x":8+i*24,"y":12+i*8,"width":16,"height":24})),
                ("edit.fill", json!({"color":{"rgb": "#dd3344"}})),
                ("edit.deselectAll", json!({})),
            ],
        );
    }
    let ids = ids_by_name(&doc.inspect().unwrap());
    let (target, source) = (ids["L3"], ids["L2"]);
    let mut out = Pair {
        name,
        bytes: vec![],
        command: name,
        params: json!({"layer":target}),
        on: vec![],
        change: vec![("layer.translate", json!({"layer":source,"dx":4,"dy":2}))],
        refuse: true,
    };
    match name {
        "layer.mergeVisible" | "layer.flattenImage" | "layer.stampVisible" => out.params = json!({}),
        "layer.addClippingMask" | "layer.releaseClippingMask" => {
            if name == "layer.releaseClippingMask" {
                doc.execute("layer.addClippingMask", json!({"layer":target})).unwrap();
            }
            out.refuse = false;
        }
        "layer.newAdjustmentLayer.invert" => {
            out.params = json!({});
            out.refuse = false;
        }
        "selection.fill" | "selection.stroke" | "selection.filter" => {
            out.command = match name {
                "selection.fill" => "edit.fill",
                "selection.stroke" => "edit.stroke",
                _ => "filter.blur.gaussianBlur",
            };
            out.params = match name {
                "selection.fill" => json!({"layer":target,"region":{"layer":source},"color":{"rgb": "#00dd55"}}),
                "selection.stroke" => json!({"layer":target,"region":{"layer":source},"color":{"rgb": "#00dd55"},"width":3}),
                _ => json!({"layer":target,"region":{"layer":source},"radius":2}),
            };
        }
        "smart fill surroundings" => {
            out.command = "edit.smartFill";
            out.params = json!({"layer":target,"region":{"rect":[82,38,6,6]}});
            out.change = vec![
                ("layer.select", json!({"layer":target})),
                ("select.rect", json!({"x":96,"y":36,"width":3,"height":3})),
                ("edit.fill", json!({"color":{"rgb": "#0000ff"}})),
                ("edit.deselectAll", json!({})),
            ];
        }
        "layer.align.leftEdges" | "layer.distribute.horizontally" => {
            out.params = json!({});
            out.on = vec![json!(ids["L1"]), json!(source), json!(target)];
        }
        "linked transform" => {
            doc.set_context(&CallContext { on: vec![json!(target), json!(source)], ..Default::default() }).unwrap();
            doc.execute("layer.linkLayers", json!({})).unwrap();
            out.command = "layer.translate";
            out.params = json!({"layer":target,"dx":8,"dy":0});
        }
        "apply layer" | "calculate layer" | "apply channel" | "calculate channel" => {
            let channel = name.ends_with("channel");
            if channel {
                doc.execute("select.rect", json!({"x":20,"y":10,"width":24,"height":24})).unwrap();
                doc.execute("select.saveSelection", json!({"name":"Source"})).unwrap();
                doc.execute("edit.deselectAll", json!({})).unwrap();
                out.change = vec![("channel.rename", json!({"channel":"Source","name":"Changed"}))];
            }
            let source = if channel { json!({"channel":"Source"}) } else { json!({"layer":source,"channel":"red"}) };
            if name.starts_with("apply") {
                out.command = "image.applyImage";
                out.params = json!({"layer":target,"source":source});
            } else {
                out.command = "image.calculations";
                out.params = json!({"source1":source,"source2":{"layer":target,"channel":"red"},"name":"Result"});
            }
        }
        "character style" | "paragraph style" => {
            let layer = doc.execute("text.add", json!({"text":"C8","x":10,"y":40,"fontSize":12})).unwrap()["layer"].clone();
            let paragraph = name == "paragraph style";
            let new = if paragraph { "text.paragraphStyle.new" } else { "text.characterStyle.new" };
            let id = doc.execute(new, json!({"name":"Named","fromSelection":false,"attrs":{"fontSize":24}})).unwrap()["id"].clone();
            out.command = if paragraph { "text.paragraphStyle.apply" } else { "text.characterStyle.apply" };
            out.params = json!({"layer":layer,"id":id});
            out.change =
                vec![(if paragraph { "text.paragraphStyle.set" } else { "text.characterStyle.set" }, json!({"id":id,"attrs":{"fontSize":32}}))];
        }
        "stored pattern" => {
            doc.execute("layer.newFillLayer.pattern", json!({"pattern":"Checkerboard"})).unwrap();
            doc.execute("layer.delete", json!({})).unwrap();
            out.command = "edit.fill";
            out.params = json!({"layer":target,"contents":"pattern","pattern":"Checkerboard"});
            out.change = vec![("pattern.rename", json!({"pattern":"Checkerboard","name":"Changed"}))];
        }
        "smart contents" => {
            let target = doc.execute("layer.objectLayers.convertToObjectLayer", json!({"layer":target})).unwrap()["layer"].clone();
            out.command = "layer.rasterize.objectLayer";
            out.params = json!({"layer":target});
            out.change = vec![
                ("layer.objectLayers.editContents", json!({"layer":target})),
                ("edit.fill", json!({"color":{"rgb": "#0000ff"}})),
                ("layer.objectLayers.saveContents", json!({})),
                ("file.close", json!({})),
            ];
        }
        _ => panic!("unknown pair {name}"),
    }
    out.bytes = doc.save(Some(FILE)).unwrap();
    out
}

/// cells, applied, necessary, wrong, false refusals, wrong reasons, failures, bad merges, and cells
/// refused to an agent as a closed command or form.
type Counts = (usize, usize, usize, usize, usize, usize, usize, usize, usize);

async fn matrix(waiting: bool) -> Counts {
    let mut wrong = vec![];
    let mut false_refusals = vec![];
    let mut reasons = vec![];
    let mut failures = vec![];
    let mut merges = vec![];
    let (mut cells, mut applied, mut necessary, mut refused_closed) = (0, 0, 0, 0);
    for family in [
        "layer.mergeVisible",
        "layer.flattenImage",
        "layer.stampVisible",
        "layer.addClippingMask",
        "layer.releaseClippingMask",
        "layer.newAdjustmentLayer.invert",
        "selection.fill",
        "selection.stroke",
        "selection.filter",
        "smart fill surroundings",
        "layer.align.leftEdges",
        "layer.distribute.horizontally",
        "linked transform",
        "apply layer",
        "calculate layer",
        "apply channel",
        "calculate channel",
        "character style",
        "paragraph style",
        "stored pattern",
        "smart contents",
    ] {
        let pair = pair(family);
        for related in [true, false] {
            let relocated = related
                && matches!(
                    pair.name,
                    "apply channel" | "calculate channel" | "stored pattern" | "selection.fill" | "selection.stroke" | "selection.filter"
                );
            if relocated != waiting {
                continue;
            }
            let f = Fixture::from_bytes(FILE, &pair.bytes, CallOptions::default());
            let (_, basis) = f.inspect().await;
            let label = format!("{}/{related}", pair.name);
            let unrelated = vec![("comment.add", json!({"anchor":{"point":{ "x": 1, "y": 1 }},"body":"Colleague"}))];
            f.colleague(if related { &pair.change } else { &unrelated });
            let before = std::fs::read(f.file()).unwrap();
            let expected = if related && pair.refuse {
                Some(match pair.name {
                    // The source name or sourced region no longer denotes what was observed.
                    "apply channel" | "calculate channel" | "stored pattern" | "selection.fill" | "selection.stroke" | "selection.filter" => {
                        "relocated"
                    }
                    _ => "changed",
                })
            } else {
                None
            };
            let mut step = json!({"command":pair.command,"params":pair.params});
            if !pair.on.is_empty() {
                step["on"] = json!(pair.on);
            }
            cells += 1;
            if kept_way(pair.command, &pair.params).is_some() {
                refused_to_agent(&f, &basis, pair.command, pair.params.clone()).await;
                refused_closed += 1;
                f.shutdown().await;
                continue;
            }
            let result = f.call("run", json!({"basis":basis,"steps":[step]})).await;
            if !pair.on.is_empty() {
                // Layers named in `on`: refused, naming the command's own `id`/`ids`.
                let error = result.expect_err("`on` is refused to an agent");
                assert!(error.to_string().contains("`on`"), "{label}: {error}");
                assert_eq!(std::fs::read(f.file()).unwrap(), before, "{label}: a refused call writes nothing");
                refused_closed += 1;
                f.shutdown().await;
                continue;
            }
            match (&result, expected) {
                (Ok(_), Some(_)) => wrong.push(label),
                (Err(e), Some(reason)) if e["error"]["code"] == "conflict" => {
                    necessary += 1;
                    if !e["conflicts"].as_array().unwrap().iter().any(|c| c["reason"] == reason) {
                        reasons.push(format!("{label} expected {reason}: {e}"));
                    }
                    assert_eq!(std::fs::read(f.file()).unwrap(), before);
                }
                (Err(e), None) if e["error"]["code"] == "conflict" => false_refusals.push(format!("{label}: {e}")),
                (Err(e), _) => failures.push(format!("{label}: {e}")),
                (Ok(_), None) => {
                    let mut reference = PhotoDocument::open(FILE, &before).unwrap();
                    let state = reference.editor_state();
                    reference.set_context(&CallContext { on: pair.on.clone(), ..Default::default() }).unwrap();
                    kition_kit::dispatch::with_gate(std::sync::Arc::new(Agent), || reference.execute(pair.command, pair.params.clone())).unwrap();
                    reference.restore_editor_state(&state).unwrap();
                    if !same_saved_merge(&before, &std::fs::read(f.file()).unwrap(), &reference.save(Some(FILE)).unwrap()) {
                        merges.push(label);
                    }
                    applied += 1;
                }
            }
            f.shutdown().await;
        }
    }
    println!(
        "DATA waiting={waiting} cells={cells} applied={applied} necessary={necessary} refused_closed={refused_closed} wrong={} false={} reason={} failed={} merge={}\nwrong={wrong:?}\nfalse={false_refusals:?}\nreason={reasons:?}\nfailed={failures:?}\nmerge={merges:?}",
        wrong.len(),
        false_refusals.len(),
        reasons.len(),
        failures.len(),
        merges.len()
    );
    (cells, applied, necessary, wrong.len(), false_refusals.len(), reasons.len(), failures.len(), merges.len(), refused_closed)
}

#[tokio::test(flavor = "multi_thread")]
async fn derived_data_matrix_is_refused_to_an_agent() {
    // 21 pairs x 2 changes = 42 cells, less the 6 of the waiting partition: 36, each refused.
    assert_eq!(matrix(false).await, (36, 0, 0, 0, 0, 0, 0, 0, 36));
}

#[tokio::test(flavor = "multi_thread")]
async fn derived_address_reasons_are_refused_to_an_agent() {
    // The 6 related cells of the six pairs whose source is named (channels, a pattern, a selection).
    assert_eq!(matrix(true).await, (6, 0, 0, 0, 0, 0, 0, 0, 6));
}
