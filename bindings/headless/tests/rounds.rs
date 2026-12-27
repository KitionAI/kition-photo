//! Rounds of a colleague's change and the agent's writes with `basis` (task card C-photo), for the
//! numbers in the report: each round opens a fresh image of 20 blocks (`common::image`), the agent
//! inspects it, a colleague's program (this kit's engine, its own instance) changes the file, and
//! the agent writes four ways on a target layer with the `basis` of its inspect:
//!
//! - A: the target's opacity by id (`layer.set {ids: ["layer:7"], opacity}`);
//! - B: the target one step up the stack by id (`arrange.bringForward {ids}`; the top layer, which
//!   has no step up, one step down, `arrange.sendBackward`): a write that rests on where the target
//!   is among its neighbours, the class the closed write by stack place (`layer: "#9"`) exercised;
//! - C: a fill of a 40 x 40 region of the target, by id and image coordinates
//!   (`edit.fill {id, region: {frame}, fill: {color}}`);
//! - D: the target moved by 3 pixels by id (`layer.transform {ids, dx}`): a write that rests on the
//!   target's pixels, wherever they are, the derived class the closed pick by point (`at: [x, y]`)
//!   exercised.
//!
//! A write is *needed refused* when running it now would not do what it did at `basis`:
//! A when the target is gone or others changed its opacity; B when the target is gone or the layer
//! directly above it (below it, for the top layer: the one it moves past) is another one now; C when the target is gone, the
//! image's size changed (its coordinates name other pixels), or the target's stored pixels inside
//! the region differ (compared byte for byte); D when the target is gone or any of its stored
//! pixels differ, or where they are. Otherwise a refusal is *not needed* (false). Each outcome:
//! applied, refused (`conflict`), or failed at the kit (any other error).
//!
//! The rounds print their tables (`--nocapture`); the assertions hold what the report states.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use std::collections::BTreeMap;

use common::*;
use kition_kit::KitDocument;
use kition_kits::tools::{CallOptions, Guard};
use kition_photo_kit::PhotoDocument;
use serde_json::{Value, json};

const FILE: &str = "Image.kphoto";
const LAYERS: usize = 20;
const ROUNDS: usize = 50;
const SEED: u64 = 0x9e37_79b9_7f4a_7c15;

const CHANGES: [&str; 9] = [
    "property of another layer",
    "paint on another layer",
    "paint on the target outside the region",
    "paint on the target inside the region",
    "insert a layer above the target",
    "delete another layer",
    "move the target",
    "crop the canvas",
    "rename swap",
];

const WRITES: [&str; 4] = ["A by id", "B one step up by id", "C region by id", "D move by id"];

fn paint(id: u64, rect: [i32; 4], color: &str) -> Vec<(&'static str, Value)> {
    vec![
        ("layer.select", json!({ "layer": id })),
        ("select.rect", json!({ "x": rect[0], "y": rect[1], "width": rect[2], "height": rect[3] })),
        ("edit.fill", json!({ "color": {"rgb": color} })),
        ("edit.deselectAll", json!({})),
    ]
}

/// The colleague's change `kind` with target `t` and another layer `o` (by block number), ids by
/// name in `names`.
fn change(kind: usize, t: usize, o: usize, names: &BTreeMap<String, u64>, rng: &mut Rng, width: i64, height: i64) -> Vec<(&'static str, Value)> {
    let (target, other) = (names[&format!("L{t}")], names[&format!("L{o}")]);
    match kind {
        0 => vec![("layer.setProps", json!({ "layer": other, "opacity": 0.5 }))],
        1 => {
            let [x, y, ..] = block(o);
            paint(other, [x + 30, y + 30, 20, 20], "#101010")
        }
        2 => {
            let [x, y, ..] = block((t + 1 + rng.below(LAYERS - 1)) % LAYERS);
            paint(target, [x, y, 12, 12], "#202020")
        }
        3 => {
            let [x, y, ..] = region(t);
            paint(target, [x + 5 + i32::try_from(rng.below(20)).unwrap(), y + 5 + i32::try_from(rng.below(20)).unwrap(), 8, 8], "#303030")
        }
        4 => vec![("layer.select", json!({ "layer": target })), ("layer.new.layer", json!({ "name": "Inserted" }))],
        5 => vec![("layer.delete", json!({ "layer": other }))],
        6 => {
            let step = |rng: &mut Rng| i64::try_from(rng.below(201)).unwrap() - 100;
            let (mut dx, dy) = (step(rng), step(rng));
            if dx == 0 && dy == 0 {
                dx = 1;
            }
            vec![("layer.translate", json!({ "layer": target, "dx": dx, "dy": dy }))]
        }
        7 => vec![("image.canvasSize", json!({ "width": width - 128, "height": height, "origin": "center" }))],
        8 => vec![
            ("layer.setProps", json!({ "layer": target, "name": "Swap" })),
            ("layer.setProps", json!({ "layer": other, "name": format!("L{t}") })),
            ("layer.setProps", json!({ "layer": target, "name": format!("L{o}") })),
        ],
        _ => unreachable!(),
    }
}

/// The layer directly above `id` (below it when `up` is false) in the top level of `doc` (`None`
/// at the end of the stack, or when `id` is gone).
fn neighbour(doc: &PhotoDocument, id: u64, up: bool) -> Option<Option<u64>> {
    let top: Vec<u64> = doc.inspect().unwrap()["layers"].as_array().unwrap().iter().map(|layer| layer["id"].as_u64().unwrap()).collect();
    let at = top.iter().position(|layer| *layer == id)?;
    Some(if up { at.checked_sub(1).map(|i| top[i]) } else { top.get(at + 1).copied() })
}

/// All of `id`'s stored pixels and where they are, before display opacity, masks or blending.
fn all_pixels(doc: &mut PhotoDocument, id: u64) -> Option<Value> {
    let raw = kition_photo_engine::kdm_model::kphoto::open_document(&doc.save(Some(FILE)).unwrap()).unwrap();
    let surface = raw.layer(kition_photo_engine::doc::LayerId(id))?.surface()?;
    let area = surface.content_bounds();
    Some(json!({ "format": surface.format(), "area": [area.x0, area.y0, area.x1, area.y1], "pixels": surface.to_interleaved(area) }))
}

fn layer(doc: &PhotoDocument, id: u64) -> Option<Value> {
    layers_of(&doc.inspect().unwrap()).into_iter().find(|layer| layer["id"] == id)
}

/// The stored pixels the fill replaces, before display opacity, masks or blending.
fn pixels(doc: &mut PhotoDocument, id: u64, rect: [i32; 4]) -> Option<Value> {
    let raw = kition_photo_engine::kdm_model::kphoto::open_document(&doc.save(Some(FILE)).unwrap()).unwrap();
    let surface = raw.layer(kition_photo_engine::doc::LayerId(id))?.surface()?;
    let area = kition_photo_engine::doc::Rect::from_xywh(rect[0], rect[1], rect[2] as u32, rect[3] as u32);
    Some(json!({ "format": surface.format(), "pixels": surface.to_interleaved(area) }))
}

/// Which of the four writes is needed refused after the change from `before` to `after`.
fn needed(before: &mut PhotoDocument, after: &mut PhotoDocument, target: u64, rect: [i32; 4], up: bool) -> [bool; 4] {
    let gone = layer(after, target).is_none();
    let a = gone || layer(before, target).map(|l| l["opacity"].clone()) != layer(after, target).map(|l| l["opacity"].clone());
    let b = gone || neighbour(before, target, up) != neighbour(after, target, up);
    let size = |doc: &PhotoDocument| (doc.width(), doc.height());
    let c = gone || size(before) != size(after) || pixels(before, target, rect) != pixels(after, target, rect);
    let d = gone || all_pixels(before, target) != all_pixels(after, target);
    [a, b, c, d]
}

#[test]
fn review_needed_counts_the_written_property_but_not_raw_pixel_appearance() {
    let bytes = image(FILE, LAYERS);
    let mut before = PhotoDocument::open(FILE, &bytes).unwrap();
    let target = ids_by_name(&before.inspect().unwrap())["L0"];
    let mut after = PhotoDocument::open(FILE, &bytes).unwrap();
    after.execute("layer.setProps", json!({ "layer": target, "opacity": 0.5 })).unwrap();
    assert_eq!(needed(&mut before, &mut after, target, region(0), true), [true, false, false, false]);
}

#[derive(Default, Clone, Copy)]
struct Tally {
    rounds: usize,
    applied: usize,
    refused_needed: usize,
    refused_false: usize,
    applied_wrongly: usize,
    failed: usize,
}

impl Tally {
    fn add(&mut self, outcome: &Result<Value, Value>, needed: bool) {
        self.rounds += 1;
        match outcome {
            Ok(_) => {
                self.applied += 1;
                if needed {
                    self.applied_wrongly += 1;
                }
            }
            Err(error) if error["error"]["code"] == "conflict" => {
                if needed {
                    self.refused_needed += 1;
                } else {
                    self.refused_false += 1;
                }
            }
            Err(_) => self.failed += 1,
        }
    }
}

fn steps(target: u64, rect: [i32; 4], up: bool) -> [Value; 4] {
    let id = typed(target);
    let frame = json!({ "x": rect[0], "y": rect[1], "width": rect[2], "height": rect[3] });
    [
        json!({ "command": "layer.set", "params": { "ids": [id], "opacity": 0.25 } }),
        json!({ "command": if up { "arrange.bringForward" } else { "arrange.sendBackward" }, "params": { "ids": [id] } }),
        json!({ "command": "edit.fill", "params": { "id": id, "fill": { "color": {"rgb": "#00ff00"} }, "region": { "frame": frame } } }),
        json!({ "command": "layer.transform", "params": { "ids": [id], "dx": 3 } }),
    ]
}

/// One round: a fresh image, the agent's inspect, the colleague's change `kind`, the four writes. Each write has
/// a file and a connection of its own, with the same change in it: on one connection the second write to the target
/// would rest on a `basis` from before the first, and be refused for that.
async fn round(bytes: &[u8], options: CallOptions, kind: usize, rng: &mut Rng) -> ([Result<Value, Value>; 4], [bool; 4], String) {
    let t = rng.below(LAYERS);
    let o = (t + 1 + rng.below(LAYERS - 1)) % LAYERS;
    let f = Fixture::from_bytes(FILE, bytes, options);
    let (details, basis) = f.inspect().await;
    let names = ids_by_name(&details);
    let target = names[&format!("L{t}")];
    let rect = region(t);
    // The top layer has no step up: it takes its step down.
    let up = layer_number(&details["layers"][0]["id"]) != target;
    let mut before = on_disk(&f.file());
    let (width, height) = (details["width"].as_i64().unwrap(), details["height"].as_i64().unwrap());
    let theirs = change(kind, t, o, &names, rng, width, height);
    f.colleague(&theirs);
    let mut after = on_disk(&f.file());
    let needed = needed(&mut before, &mut after, target, rect, up);
    let mut outcomes = Vec::new();
    let mut first = Some((f, basis));
    for step in steps(target, rect, up) {
        let (f, basis) = match first.take() {
            Some(first) => first,
            None => {
                let f = Fixture::from_bytes(FILE, bytes, options);
                let (_, basis) = f.inspect().await;
                f.colleague(&theirs);
                (f, basis)
            }
        };
        outcomes.push(f.call("run", json!({ "basis": basis, "steps": [step] })).await);
        f.shutdown().await;
    }
    (outcomes.try_into().unwrap(), needed, format!("L{t} other L{o}"))
}

fn print_table(title: &str, rows: &BTreeMap<(usize, usize), Tally>, labels: &[&str]) {
    println!(
        "\n{title}\n| change | write | rounds | applied | refused needed | refused false | applied wrongly | failed at kit |\n|---|---|---|---|---|---|---|---|"
    );
    for ((change, write), tally) in rows {
        println!(
            "| {} | {} | {} | {} | {} | {} | {} | {} |",
            labels[*change],
            WRITES[*write],
            tally.rounds,
            tally.applied,
            tally.refused_needed,
            tally.refused_false,
            tally.applied_wrongly,
            tally.failed
        );
    }
}

/// (11) 50 rounds on 20 layers, a random unrelated change (another layer's property or paint):
/// with the premise guard every write applies; with `--guard epoch` every write is refused.
#[tokio::test(flavor = "multi_thread")]
async fn unrelated_rounds_premise_against_epoch() {
    let bytes = image(FILE, LAYERS);
    for (guard, name) in [(Guard::Premise, "premise"), (Guard::Epoch, "epoch")] {
        let mut rng = Rng(SEED);
        let mut rows: BTreeMap<(usize, usize), Tally> = BTreeMap::new();
        for _ in 0..ROUNDS {
            let kind = rng.below(2);
            let (outcomes, needed, _) = round(&bytes, CallOptions { guard, ..CallOptions::default() }, kind, &mut rng).await;
            for (write, outcome) in outcomes.iter().enumerate() {
                rows.entry((0, write)).or_default().add(outcome, needed[write]);
            }
        }
        print_table(&format!("(11) unrelated change, guard {name}, seed {SEED:#x}, {ROUNDS} rounds, {LAYERS} layers"), &rows, &["unrelated"]);
        for write in 0..4 {
            let tally = rows[&(0, write)];
            assert_eq!(tally.failed, 0, "{name} {}", WRITES[write]);
            match guard {
                Guard::Premise => assert_eq!(tally.applied, ROUNDS, "premise {}: every write applies", WRITES[write]),
                _ => assert_eq!(tally.refused_false, ROUNDS, "epoch {}: every write is refused", WRITES[write]),
            }
        }
    }
}

/// (12) 50 mixed rounds, seed 0x9e3779b97f4a7c15: the colleague does one of nine changes; the
/// agent writes A, B, C and D with `basis`. Nothing applies wrongly; the totals are pinned (the
/// refusals not needed are the report's).
#[tokio::test(flavor = "multi_thread")]
async fn mixed_rounds_where_nothing_applies_wrongly() {
    let bytes = image(FILE, LAYERS);
    let mut rng = Rng(SEED);
    let mut rows: BTreeMap<(usize, usize), Tally> = BTreeMap::new();
    let mut wrong = Vec::new();
    for number in 0..ROUNDS {
        let kind = rng.below(CHANGES.len());
        let (outcomes, needed, what) = round(&bytes, CallOptions::default(), kind, &mut rng).await;
        for (write, outcome) in outcomes.iter().enumerate() {
            rows.entry((kind, write)).or_default().add(outcome, needed[write]);
            let note = match outcome {
                Ok(_) if needed[write] => Some("applied wrongly".to_owned()),
                Err(error) if error["error"]["code"] != "conflict" => Some(format!("failed: {error}")),
                Err(error) if !needed[write] => Some(format!("refused, not needed: {}", error["conflicts"])),
                _ => None,
            };
            if let Some(note) = note {
                wrong.push(format!("round {number} {} ({what}) {}: {note}", CHANGES[kind], WRITES[write]));
            }
        }
    }
    print_table(&format!("(12) mixed, seed {SEED:#x}, {ROUNDS} rounds, {LAYERS} layers"), &rows, &CHANGES);
    let mut total = Tally::default();
    for tally in rows.values() {
        total.rounds += tally.rounds;
        total.applied += tally.applied;
        total.refused_needed += tally.refused_needed;
        total.refused_false += tally.refused_false;
        total.applied_wrongly += tally.applied_wrongly;
        total.failed += tally.failed;
    }
    println!(
        "| all | all | {} | {} | {} | {} | {} | {} |",
        total.rounds, total.applied, total.refused_needed, total.refused_false, total.applied_wrongly, total.failed
    );
    for line in &wrong {
        println!("{line}");
    }
    assert_eq!(total.failed, 0, "no write fails at the kit");
    assert_eq!(total.applied_wrongly, 0, "nothing applies wrongly");
    assert_eq!(
        (total.rounds, total.applied, total.refused_needed, total.refused_false, total.applied_wrongly),
        (200, 148, 45, 7, 0),
        "the pinned totals (applied, refused needed, refused not needed, applied wrongly)"
    );
}
