//! One way per thing: what an agent is offered is exactly what the kit takes, through the kits'
//! MCP server's tools on the `kition-photo` executable, as an agent calls them
//! (the agent interface standard, kition-sdk `docs/standards/agent-interface.md`, tests T1-T8).
//!
//! - The guide's start section stays within 3,500 characters, and every example in the guide runs
//!   as written.
//! - Written forms: each command offered lists exactly the members it takes; each listed member is
//!   taken, an unlisted one is refused, and a value out of its range or in another spelling is
//!   refused naming the one form.
//! - Each command and parameter `kit.json` keeps for a person (`agent.editorOnly`) is refused,
//!   naming the kept way, and is not listed.
//! - Read and write use one name: a layer `photo_inspect` reads, written back with the kept
//!   commands, reads the same; threads, comments and the layers of an anchor are named by the typed
//!   ids `comment.list` reads (`thread:…`, `comment:…`, `layer:<n>`).
//! - On the conformance images: two runs of two steps each with `basis` are not refused, and an
//!   image saved by an agent's run keeps every layer and its id.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use std::collections::BTreeSet;
use std::path::PathBuf;

use kition_kit::KitDocument;
use kition_kits::tools::{self, CallOptions, KitToolError, KitToolOutput};
use kition_kits::{KitDefinition, KitManager};
use kition_photo_kit::PhotoDocument;
use serde_json::{Value, json};

const GUIDE: &str = include_str!("../../../agent/guide.md");
const MANIFEST: &str = include_str!("../../../kit.json");
const AGENT: &str = "agent-one-way";

/// The images of the conformance suite another run of the kit made, each with layers.
const CORPUS: &[&str] = &[
    "basic.psd",
    "check-empty-layer.psd",
    "check-hidden-layer.psd",
    "check-off-canvas.psd",
    "check-text-low-contrast.psd",
    "check-text-over-subject.psd",
    "check-split-fill-seam.psd",
];

fn corpus(name: &str) -> Vec<u8> {
    std::fs::read(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../conformance").join(name)).unwrap()
}

/// The commands an agent is offered.
const OFFERED: &[&str] = &[
    "arrange.align",
    "arrange.bringForward",
    "arrange.bringToFront",
    "arrange.distribute",
    "arrange.group",
    "arrange.sendBackward",
    "arrange.sendToBack",
    "arrange.ungroup",
    "comment.add",
    "comment.delete",
    "comment.edit",
    "comment.list",
    "comment.move",
    "comment.reply",
    "comment.resolve",
    "edit.delete",
    "edit.duplicate",
    "edit.fill",
    "edit.redo",
    "edit.undo",
    "file.properties",
    "filter.apply",
    "image.applyLook",
    "image.canvasSize",
    "image.crop",
    "image.imageSize",
    "image.reframe",
    "image.rotate",
    "image.splitLayers",
    "image.trim",
    "layer.add",
    "layer.clear",
    "layer.merge",
    "layer.move",
    "layer.removeBackground",
    "layer.set",
    "layer.setMask",
    "layer.setStyle",
    "layer.transform",
    "text.edit",
    "text.posterLayout",
    "text.setStyle",
];

/// Read commands the tools run for an agent; the SDK closes them by default.
const SDK_CLOSED: &[&str] = &["file.inspect", "file.render", "file.export"];

fn kit() -> &'static KitDefinition {
    KitDefinition::from_manifest_text(MANIFEST).unwrap()
}

/// `agent.editorOnly`: each key (a command, `<command>#<parameter>` or a family `<namespace>.*`)
/// with what an agent uses instead (`None`: a key `false`, open to agents).
fn closed() -> Vec<(String, Option<String>)> {
    let manifest: Value = serde_json::from_str(MANIFEST).unwrap();
    manifest["agent"]["editorOnly"].as_object().unwrap().iter().map(|(key, instead)| (key.clone(), instead.as_str().map(str::to_owned))).collect()
}

/// What `agent.editorOnly` says an agent uses instead of `key`, as Kition reads it (an exact key,
/// else the longest family covering a command); `None` when it is open to agents.
fn closed_text(key: &str) -> Option<String> {
    let closed = closed();
    kition_kit::schema::editor_only_text(closed.iter().map(|(key, text)| (key.as_str(), text.as_deref())), key).map(str::to_owned)
}

/// Every command of the kit and every parameter `agent.editorOnly` keeps for a person, with what
/// an agent uses instead: the families expanded to the commands they close.
fn closed_commands_and_members() -> Vec<(String, String)> {
    let doc = PhotoDocument::create("Closed.psd", 16, 16).unwrap();
    let mut out: Vec<(String, String)> =
        doc.commands().into_iter().filter_map(|command| Some((command.id.clone(), closed_text(&command.id)?))).collect();
    out.extend(closed().into_iter().filter(|(key, _)| key.contains('#')).filter_map(|(key, text)| Some((key, text?))));
    out
}

/// A workspace served by the kits' MCP server's tools, with the `kition-photo` executable.
struct Workspace {
    kits: KitManager,
    dir: PathBuf,
}

impl Workspace {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("kition-photo-one-way-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let dir = std::fs::canonicalize(dir).unwrap();
        let kits = KitManager::new(Some(dir.clone()), vec![(kit(), Some(PathBuf::from(env!("CARGO_BIN_EXE_kition-photo"))))]);
        Self { kits, dir }
    }

    fn write(&self, name: &str, bytes: &[u8]) {
        std::fs::write(self.dir.join(name), bytes).unwrap();
    }

    fn read(&self, name: &str) -> Vec<u8> {
        std::fs::read(self.dir.join(name)).unwrap()
    }

    async fn call(&self, tool: &str, input: &Value) -> Result<KitToolOutput, KitToolError> {
        tools::call_as(&self.kits, tool, input, CallOptions::default(), AGENT).await.unwrap_or_else(|| panic!("{tool} is no tool"))
    }

    async fn ok(&self, tool: &str, input: Value) -> Value {
        self.call(tool, &input).await.map(|output| output.output).unwrap_or_else(|error| panic!("{tool} {input}: {}", error.structured()))
    }

    /// The refusal's message: the call must not run.
    async fn refused(&self, tool: &str, input: Value) -> String {
        match self.call(tool, &input).await {
            Ok(output) => panic!("{tool} {input} ran: {}", output.output),
            Err(error) => error.message,
        }
    }

    /// One `photo_run` of one step as an agent: the step's answer.
    async fn step(&self, path: &str, command: &str, params: Value) -> Value {
        let ran = self.ok("photo_run", json!({ "path": path, "steps": [{ "command": command, "params": params }] })).await;
        ran["completed"][0]["result"].clone()
    }

    /// One step that must be refused: its message.
    async fn step_refused(&self, path: &str, command: &str, params: Value) -> String {
        self.refused("photo_run", json!({ "path": path, "steps": [{ "command": command, "params": params }] })).await
    }

    /// The members `photo_commands` lists for `command`, or `None` when it does not list it.
    async fn listed(&self, path: &str, command: &str) -> Option<Value> {
        let answer = self.ok("photo_commands", json!({ "path": path, "query": command })).await;
        answer["commands"].as_array().unwrap().iter().find(|listed| listed["id"] == command).map(|listed| listed["params"].clone())
    }

    /// The image's layers as `photo_inspect` reads them, top first.
    async fn layers(&self, path: &str) -> Vec<Value> {
        let read = self.ok("photo_inspect", json!({ "path": path })).await;
        read["details"]["layers"].as_array().unwrap_or_else(|| panic!("layers: {read}")).clone()
    }

    async fn close(self) {
        self.kits.shutdown().await;
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn members(schema: &Value) -> BTreeSet<String> {
    schema["properties"].as_object().map(|properties| properties.keys().cloned().collect()).unwrap_or_default()
}

fn names(list: &[&str]) -> BTreeSet<String> {
    list.iter().map(|name| (*name).to_owned()).collect()
}

/// Every layer read, depth first.
fn walk(layers: &[Value], out: &mut Vec<Value>) {
    for layer in layers {
        out.push(layer.clone());
        if let Some(children) = layer["children"].as_array() {
            walk(children, out);
        }
    }
}

fn find(layers: &[Value], id: &str) -> Value {
    let mut all = Vec::new();
    walk(layers, &mut all);
    all.into_iter().find(|layer| layer["id"] == id).unwrap_or_else(|| panic!("no layer {id} in {layers:?}"))
}

// The guide.

/// The start section, trimmed.
fn start() -> &'static str {
    let from = GUIDE.find("<!-- agent-start -->").unwrap() + "<!-- agent-start -->".len();
    let to = GUIDE.find("<!-- /agent-start -->").unwrap();
    GUIDE[from..to].trim()
}

/// Each `json` block of the guide: its calls (`photo_<tool> <input>`), in order.
fn examples() -> Vec<Vec<(String, Value)>> {
    fn finish(text: &mut String, calls: &mut Vec<(String, Value)>) {
        let call = std::mem::take(text);
        if call.trim().is_empty() {
            return;
        }
        let (tool, input) = call.trim().split_once(' ').unwrap_or_else(|| panic!("a call is `<tool> <input>`: {call}"));
        let input = serde_json::from_str(input).unwrap_or_else(|error| panic!("{tool}'s input is JSON ({error}): {input}"));
        calls.push((tool.to_owned(), input));
    }
    let mut blocks = Vec::new();
    for block in GUIDE.split("```json").skip(1) {
        let block = block.split("```").next().unwrap();
        let (mut calls, mut text) = (Vec::new(), String::new());
        for line in block.lines() {
            if line.starts_with("photo_") {
                finish(&mut text, &mut calls);
                text = line.to_owned();
            } else {
                text.push('\n');
                text.push_str(line);
            }
        }
        finish(&mut text, &mut calls);
        blocks.push(calls);
    }
    blocks
}

#[test]
fn the_start_section_stays_within_its_budget() {
    let length = start().chars().count();
    assert!(length <= 3_500, "the start section is {length} characters");
    for said in ["layer:", "region", "layer.add", "filter.apply", "basis", "photo_export"] {
        assert!(start().contains(said), "the start section says `{said}`");
    }
    for gone in ["photo_batch", "select.", "layer.setProps", "layer.new.layer"] {
        assert!(!GUIDE.contains(gone), "the guide does not teach `{gone}`");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn every_example_in_the_guide_runs_as_written() {
    let blocks = examples();
    assert!(!blocks.is_empty(), "the start section has an example");
    assert!(blocks[0].iter().any(|(tool, _)| tool == "photo_create"), "the start section's example starts from a new image");
    for (n, calls) in blocks.iter().enumerate() {
        let ws = Workspace::new(&format!("example-{n}"));
        for (tool, input) in calls {
            let got = ws.ok(tool, input.clone()).await;
            if tool == "photo_run" {
                let steps = input["steps"].as_array().unwrap();
                assert_eq!(got["completed"].as_array().map(Vec::len), Some(steps.len()), "example {n}: every step ran: {got}");
            }
            if tool == "photo_export" {
                let to = input["to"].as_str().unwrap();
                assert!(ws.read(to).starts_with(b"\x89PNG"), "example {n}: {to} is a PNG");
            }
        }
        if n == 0 {
            // What the example made, read back.
            let layers = ws.layers("Card.psd").await;
            let kinds: Vec<&str> = layers.iter().map(|layer| layer["kind"].as_str().unwrap()).collect();
            assert_eq!(kinds, ["adjustment", "text", "shape", "fill", "raster"], "{layers:?}");
            // Read as the example wrote it (R1), though a PSD keeps 0.8 as 204/255.
            assert_eq!(layers[0]["opacity"], json!(0.8), "{}", layers[0]);
            assert_eq!(layers[2]["effects"][0]["kind"], "outerGlow", "{}", layers[2]);
            assert_eq!(layers[3]["mask"]["feather"], json!(30.0), "{}", layers[3]);
            assert_eq!(layers[4]["id"], "layer:1", "a new image's Background");
        }
        ws.close().await;
    }
}

// Written forms.

/// What each command offered lists, and calls that write every member of it.
fn written(id: &str, bottom: &str, top: &str, text: &str, adjustment: &str, fill: &str, group: &str) -> (Vec<&'static str>, Vec<Value>) {
    let frame = json!({ "x": 4, "y": 4, "width": 20, "height": 16 });
    let red = json!({ "rgb": "#cc2200" });
    match id {
        "layer.add" => (
            vec![
                "kind",
                "before",
                "parent",
                "name",
                "hidden",
                "opacity",
                "fillOpacity",
                "blend",
                "clipped",
                "path",
                "text",
                "point",
                "frame",
                "fontFamily",
                "fontSize",
                "weight",
                "italic",
                "color",
                "tracking",
                "leading",
                "align",
                "shape",
                "from",
                "to",
                "radius",
                "sides",
                "starRatio",
                "fill",
                "stroke",
                "adjustment",
            ],
            vec![
                json!({ "kind": "raster", "before": top, "name": "P", "hidden": false, "opacity": 0.5, "fillOpacity": 0.9, "blend": "multiply", "clipped": false }),
                json!({ "kind": "raster", "path": "dot.png", "parent": group }),
                json!({ "kind": "text", "text": "Hi", "point": [4, 20], "fontFamily": "Inter", "fontSize": 12, "weight": 700, "italic": true, "color": red, "tracking": 10, "leading": 14, "align": "center" }),
                json!({ "kind": "text", "text": "Box", "frame": frame }),
                json!({ "kind": "shape", "shape": "roundedRectangle", "frame": frame, "radius": 3, "fill": { "color": red }, "stroke": { "width": 2, "color": red, "align": "inside" } }),
                json!({ "kind": "shape", "shape": "star", "frame": frame, "sides": 5, "starRatio": 0.5 }),
                json!({ "kind": "shape", "shape": "line", "from": [0, 0], "to": [10, 10], "stroke": { "width": 1, "color": red } }),
                json!({ "kind": "fill", "fill": { "color": red } }),
                json!({ "kind": "adjustment", "adjustment": { "kind": "levels", "master": { "inBlack": 0.05 } } }),
            ],
        ),
        "layer.set" => (
            vec!["ids", "name", "hidden", "opacity", "fillOpacity", "blend", "clipped", "locks", "adjustment", "fill"],
            vec![
                json!({ "ids": [top], "name": "T", "hidden": false, "opacity": 0.7, "fillOpacity": 1, "blend": "screen", "clipped": false, "locks": { "pixels": false } }),
                json!({ "ids": [adjustment], "adjustment": { "kind": "exposure", "exposure": 0.5 } }),
                json!({ "ids": [fill], "fill": { "gradient": { "stops": [{ "position": 0, "color": red }, { "position": 1, "color": { "rgb": "#0000ff" } }] } } }),
            ],
        ),
        "layer.setStyle" => (vec!["id", "effects"], vec![json!({ "id": top, "effects": [{ "kind": "dropShadow", "distance": 4, "opacity": 0.5 }] })]),
        "layer.setMask" => (
            vec!["id", "mask"],
            vec![json!({ "id": top, "mask": { "region": { "ellipse": frame }, "density": 1, "feather": 2, "enabled": true, "linked": true } })],
        ),
        "layer.transform" => (
            vec!["ids", "dx", "dy", "rotation", "scale", "flip", "frame", "quad"],
            vec![
                json!({ "ids": [top], "dx": 2, "dy": 1, "rotation": 10, "scale": 1.1, "flip": "horizontal" }),
                json!({ "ids": [top], "frame": frame }),
                json!({ "ids": [top], "quad": [[4, 4], [24, 4], [24, 20], [4, 20]] }),
            ],
        ),
        "layer.move" => (vec!["ids", "before", "parent"], vec![json!({ "ids": [text], "before": top }), json!({ "ids": [text], "parent": group })]),
        "layer.merge" => (vec!["ids"], vec![]),
        "layer.clear" => (vec!["id", "region"], vec![json!({ "id": top, "region": { "frame": frame } })]),
        "edit.duplicate" => (vec!["ids"], vec![json!({ "ids": [top] })]),
        "arrange.group" => (vec!["ids"], vec![]),
        "arrange.ungroup" => (vec!["ids"], vec![]),
        // The text lines up across only, so the next steps find the stack as they expect it.
        "arrange.align" => (
            vec!["ids", "horizontal", "vertical"],
            vec![json!({ "ids": [top, text], "horizontal": "left" }), json!({ "ids": [top, fill], "vertical": "top" })],
        ),
        "arrange.distribute" => (vec!["ids", "axis"], vec![json!({ "ids": [top, text, bottom], "axis": "vertical" })]),
        "arrange.bringForward" | "arrange.bringToFront" | "arrange.sendBackward" | "arrange.sendToBack" => {
            (vec!["ids"], vec![json!({ "ids": [text] })])
        }
        "filter.apply" => (
            vec!["id", "region", "filter"],
            vec![
                json!({ "id": bottom, "region": { "frame": frame }, "filter": { "kind": "gaussianBlur", "radius": 2 } }),
                json!({ "id": bottom, "filter": { "kind": "levels", "master": { "gamma": 1.2 } } }),
            ],
        ),
        "edit.fill" => (
            vec!["id", "region", "fill", "blend", "opacity"],
            vec![json!({ "id": top, "region": "all", "fill": { "color": red }, "blend": "normal", "opacity": 0.5 })],
        ),
        "edit.delete" => (vec!["ids"], vec![]),
        "image.rotate" => (vec!["angle", "flip"], vec![json!({ "angle": 180, "flip": "vertical" })]),
        "image.crop" => (vec!["frame", "angle"], vec![]),
        "image.canvasSize" => (vec!["width", "height", "origin", "extensionColor"], vec![]),
        "image.imageSize" => (vec!["width", "height", "resolution", "resample"], vec![]),
        "image.trim" => (vec!["basedOn", "top", "bottom", "left", "right"], vec![]),
        "text.edit" => (
            vec!["id", "text", "start", "end"],
            vec![json!({ "id": text, "text": "Hello" }), json!({ "id": text, "start": 0, "end": 1, "text": "J" })],
        ),
        "text.setStyle" => (
            vec![
                "id",
                "start",
                "end",
                "align",
                "alignLast",
                "autoLeading",
                "baselineShift",
                "caps",
                "color",
                "direction",
                "discretionaryLigatures",
                "endIndent",
                "fauxBold",
                "fauxItalic",
                "features",
                "firstLineIndent",
                "fontFamily",
                "fontSize",
                "fontStyle",
                "horizontalScale",
                "hyphenate",
                "italic",
                "kerning",
                "language",
                "leading",
                "ligatures",
                "spaceAfter",
                "spaceBefore",
                "startIndent",
                "strikethrough",
                "tracking",
                "underline",
                "variations",
                "verticalScale",
                "weight",
            ],
            vec![
                json!({ "id": text, "start": 0, "end": 1, "fontFamily": "Inter", "fontStyle": "Bold", "weight": 700, "italic": true,
                    "fontSize": 14, "color": { "rgb": "#112233" }, "tracking": 20, "leading": 16, "baselineShift": 1,
                    "horizontalScale": 1.1, "verticalScale": 0.9, "underline": true, "strikethrough": false, "fauxBold": true,
                    "fauxItalic": false, "kerning": "metrics", "caps": "small", "ligatures": true, "discretionaryLigatures": false,
                    "features": { "ss01": 1 }, "variations": { "wght": 650 }, "language": "en" }),
                json!({ "id": text, "align": "center", "alignLast": "left", "firstLineIndent": 2, "startIndent": 1, "endIndent": 1,
                    "spaceBefore": 2, "spaceAfter": 2, "autoLeading": 1.2, "direction": "ltr", "hyphenate": true }),
            ],
        ),
        "image.reframe" => (vec!["id", "aspect", "layout"], vec![]),
        "image.splitLayers" => (vec!["id", "subjects", "autoSubjects", "overlays", "strata", "fill", "keepOriginal", "names"], vec![]),
        "layer.removeBackground" => (vec!["id", "sampleAllLayers", "refine"], vec![]),
        "image.applyLook" => (vec!["style", "amount"], vec![]),
        "text.posterLayout" => (vec!["title", "subtitle", "tagline", "credits", "date", "style", "emphasis", "layout", "position"], vec![]),
        "edit.undo" | "edit.redo" => (vec![], vec![]),
        "file.properties" => (vec!["set"], vec![]),
        _ => (vec![], vec![]),
    }
}

/// A 2 × 2 PNG, a workspace file `layer.add {kind: "raster", path}` places.
fn dot_png() -> Vec<u8> {
    let doc = PhotoDocument::create("dot.psd", 2, 2).unwrap();
    doc.export("png", &json!({})).unwrap()
}

/// The kit's own check of an agent's call is an allow-list (standard section 4): every command the
/// kit has is in exactly one of the agent's set (the engine's agent commands and the editor's
/// commands kept in the agent's form), the shared commands listed by name, and `agent.editorOnly`;
/// a command in none of them is refused to an agent.
#[test]
fn every_command_is_in_exactly_one_of_the_three_sets() {
    use kition_photo_kit::agent::{AGENT_SHARED, KEPT_EDITOR, refuse_outside};
    let doc = PhotoDocument::create("Sets.psd", 64, 48).unwrap();
    let mut wrong = Vec::new();
    // A family key closes at least one of the kit's commands (check-manifest).
    let ids: Vec<String> = doc.commands().into_iter().map(|command| command.id).collect();
    for (key, _) in closed() {
        if let Some(namespace) = key.strip_suffix(".*")
            && !ids.iter().any(|id| id.strip_prefix(namespace).is_some_and(|rest| rest.len() > 1 && rest.starts_with('.')))
        {
            wrong.push(format!("{key}: names no command of the kit"));
        }
    }
    for command in doc.commands() {
        let id = command.id.as_str();
        let agents = kition_photo_engine::agent_cmds::COMMANDS.contains(&id) || KEPT_EDITOR.contains(&id);
        let sets = [agents, AGENT_SHARED.contains(&id), closed_text(id).is_some()];
        if sets.iter().filter(|in_set| **in_set).count() != 1 {
            wrong.push(format!("{id}: in the agent's set {}, shared {}, editorOnly {}", sets[0], sets[1], sets[2]));
        }
        if sets[2] {
            let refused = refuse_outside(id, &json!({})).expect_err(id);
            assert!(refused.contains("agent.editorOnly"), "{id}: {refused}");
        } else {
            assert!(refuse_outside(id, &json!({})).is_ok(), "{id} is the agent's");
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    let refused = refuse_outside("layer.notACommand", &json!({})).unwrap_err();
    assert!(refused.contains("unknown command"), "{refused}");
}

#[tokio::test(flavor = "multi_thread")]
async fn each_command_offered_lists_exactly_the_members_it_takes() {
    // The commands the kit has, less those it keeps for a person, are the ones offered.
    let doc = PhotoDocument::create("Plan.psd", 64, 48).unwrap();
    let offered: BTreeSet<String> =
        doc.commands().into_iter().map(|command| command.id).filter(|id| closed_text(id).is_none() && !SDK_CLOSED.contains(&id.as_str())).collect();
    assert_eq!(offered, names(OFFERED));

    let ws = Workspace::new("written-forms");
    ws.ok("photo_create", json!({ "path": "Plan.psd", "size": { "width": 64, "height": 48 } })).await;
    ws.write("dot.png", &dot_png());
    let bottom = ws.layers("Plan.psd").await[0]["id"].as_str().unwrap().to_owned();
    let made = |answer: &Value| answer["id"].as_str().unwrap_or_else(|| panic!("an id: {answer}")).to_owned();
    let group = made(&ws.step("Plan.psd", "layer.add", json!({ "kind": "group" })).await);
    let fill = made(&ws.step("Plan.psd", "layer.add", json!({ "kind": "fill", "fill": { "color": { "rgb": "#336699" } } })).await);
    let adjustment = made(&ws.step("Plan.psd", "layer.add", json!({ "kind": "adjustment", "adjustment": { "kind": "invert" } })).await);
    let text = made(&ws.step("Plan.psd", "layer.add", json!({ "kind": "text", "text": "Hi", "point": [4, 30] })).await);
    let top = made(&ws.step("Plan.psd", "layer.add", json!({ "kind": "raster" })).await);
    ws.step("Plan.psd", "edit.fill", json!({ "id": top, "fill": { "color": { "rgb": "#ffcc00" } } })).await;

    for id in OFFERED {
        let listed = ws.listed("Plan.psd", id).await.unwrap_or_else(|| panic!("{id} is listed"));
        if id.starts_with("comment.") {
            continue;
        }
        let (takes, calls) = written(id, &bottom, &top, &text, &adjustment, &fill, &group);
        assert_eq!(members(&listed), names(&takes), "{id} lists what it takes");
        let mut used = BTreeSet::new();
        for params in calls {
            if matches!(*id, "arrange.bringForward" | "arrange.bringToFront" | "arrange.sendBackward" | "arrange.sendToBack") {
                // Between two other layers, so every step of the stack is a move.
                ws.step("Plan.psd", "layer.move", json!({ "ids": [text], "before": fill })).await;
            }
            used.extend(params.as_object().unwrap().keys().cloned());
            ws.step("Plan.psd", id, params.clone()).await;
        }
        if !used.is_empty() {
            assert_eq!(used, names(&takes), "{id}: every member it lists is written here");
        }
        // A member no command lists: refused, by name.
        let mut extra = json!({ "colour": "red" });
        if takes.contains(&"ids") {
            extra["ids"] = json!([top]);
        }
        let refused = ws.step_refused("Plan.psd", id, extra).await;
        assert!(refused.contains("colour"), "{id}: {refused}");
    }
    ws.close().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn other_spellings_and_values_out_of_range_are_refused_with_the_one_form() {
    let ws = Workspace::new("refusals");
    ws.ok("photo_create", json!({ "path": "Plan.psd", "size": { "width": 64, "height": 48 } })).await;
    let layers = ws.layers("Plan.psd").await;
    let id = layers[0]["id"].as_str().unwrap().to_owned();
    let number = id.trim_start_matches("layer:").parse::<u64>().unwrap();
    let before = ws.read("Plan.psd");
    for (command, params, says) in [
        ("layer.set", json!({ "ids": [id], "opacity": 80 }), "from 0 to 1"),
        ("layer.set", json!({ "ids": [id], "opacity": "50%" }), "opacity"),
        ("layer.set", json!({ "ids": [id], "blend": "Multiply" }), "blend"),
        ("layer.set", json!({ "ids": [number], "hidden": true }), "string"),
        ("layer.set", json!({ "ids": ["#1"], "hidden": true }), "layer:"),
        ("layer.set", json!({ "ids": ["Background"], "hidden": true }), "layer:"),
        ("layer.add", json!({ "kind": "adjustment", "adjustment": { "kind": "levels", "master": { "inBlack": 10 } } }), "from 0 to 1"),
        ("layer.add", json!({ "kind": "adjustment", "adjustment": { "kind": "levels", "inBlack": 0.1 } }), "inBlack"),
        ("layer.add", json!({ "kind": "fill", "fill": { "rgb": "#ff0000" } }), "exactly one of"),
        ("layer.add", json!({ "kind": "text", "text": "x", "x": 1, "y": 2 }), "point"),
        ("filter.apply", json!({ "id": id, "region": { "rect": [0, 0, 4, 4] }, "filter": { "kind": "gaussianBlur", "radius": 2 } }), "frame"),
        ("filter.apply", json!({ "id": id, "filter": { "kind": "Gaussian Blur", "radius": 2 } }), "kind"),
        ("layer.transform", json!({ "ids": [id], "dx": 1, "frame": { "x": 0, "y": 0, "width": 4, "height": 4 } }), "one layer alone"),
        ("edit.fill", json!({ "id": id, "fill": { "rgb": "#ff0000" } }), "{\"color\": colour}"),
    ] {
        let refused = ws.step_refused("Plan.psd", command, params.clone()).await;
        assert!(refused.contains(says), "{command} {params}: {refused}");
    }
    let refused =
        ws.refused("photo_run", json!({ "path": "Plan.psd", "steps": [{ "command": "layer.set", "on": [id], "params": { "hidden": true } }] })).await;
    // kit.json `agent.on: "none"`: Kition refuses a step's `on`, naming the command's own parameters.
    assert!(refused.contains("`on` is not taken") && refused.contains("params"), "{refused}");
    assert_eq!(ws.read("Plan.psd"), before, "nothing ran");
    ws.close().await;
}

// Closed commands.

#[tokio::test(flavor = "multi_thread")]
async fn each_command_kept_for_a_person_is_refused_naming_the_kept_way() {
    let ws = Workspace::new("closed");
    ws.ok("photo_create", json!({ "path": "Plan.psd", "size": { "width": 32, "height": 32 } })).await;
    let before = ws.read("Plan.psd");
    let closed = closed_commands_and_members();
    assert!(closed.len() > 800, "{}", closed.len());
    for (key, instead) in &closed {
        let (command, params) = match key.split_once('#') {
            Some((command, param)) => (command.to_owned(), json!({ param: 1 })),
            None => (key.clone(), json!({})),
        };
        let refused = ws.step_refused("Plan.psd", &command, params).await;
        assert!(refused.contains("is the editor's, not an agent's"), "{key}: {refused}");
        assert!(refused.contains(instead.as_str()), "{key}: the refusal names `{instead}`: {refused}");
    }
    // Not listed: a closed command, or a closed parameter of a command an agent is offered.
    for key in
        ["layer.setProps", "select.rect", "filter.blur.gaussianBlur", "layer.newAdjustmentLayer.levels", "edit.fill#contents", "text.edit#layer"]
    {
        let command = key.split('#').next().unwrap();
        let listed = ws.listed("Plan.psd", command).await;
        match key.split_once('#') {
            None => assert!(listed.is_none(), "{key} is not listed: {listed:?}"),
            Some((_, param)) => assert!(!members(&listed.unwrap()).contains(param), "{key} is not listed"),
        }
    }
    assert_eq!(ws.read("Plan.psd"), before, "nothing ran");
    ws.close().await;
}

// Read and write.

#[tokio::test(flavor = "multi_thread")]
async fn a_layer_read_and_written_back_reads_the_same() {
    let ws = Workspace::new("read-write");
    ws.ok("photo_create", json!({ "path": "Plan.psd", "size": { "width": 64, "height": 48 } })).await;
    let red = json!({ "rgb": "#cc2200" });
    let ran = ws
        .ok(
            "photo_run",
            json!({ "path": "Plan.psd", "steps": [
                { "command": "layer.add", "params": { "kind": "adjustment", "adjustment": { "kind": "curves", "master": [{ "input": 0, "output": 0.1 }, { "input": 1, "output": 0.9 }] }, "blend": "softLight", "opacity": 0.6 }, "as": "adj" },
                { "command": "layer.add", "params": { "kind": "fill", "fill": { "gradient": { "angle": 45, "stops": [{ "position": 0, "color": red }, { "position": 1, "color": { "rgb": "#0055ff" } }] } } }, "as": "fill" },
                { "command": "layer.add", "params": { "kind": "raster", "name": "Paint", "fillOpacity": 0.4 }, "as": "px" },
                { "command": "layer.setStyle", "params": { "id": "$px", "effects": [{ "kind": "dropShadow", "distance": 6, "size": 3 }, { "kind": "stroke", "width": 2 }] } },
                { "command": "layer.setMask", "params": { "id": "$fill", "mask": { "region": { "frame": { "x": 0, "y": 0, "width": 32, "height": 48 } }, "density": 0.5 } } }
            ] }),
        )
        .await;
    assert_eq!(ran["completed"].as_array().map(Vec::len), Some(5), "{ran}");
    let hue = ws
        .step(
            "Plan.psd",
            "layer.add",
            json!({ "kind": "adjustment", "adjustment": { "kind": "hueSaturation", "saturation": 0.2, "lightness": -0.35 }, "opacity": 0.85 }),
        )
        .await;
    let first = ws.layers("Plan.psd").await;
    // Each value reads as it was written (R1), though the image keeps it as its file stores it: a
    // PSD's opacities and mask density in one byte (0.85 is kept as 217/255), the rest as `f32`.
    let made = |answer: &Value| answer["id"].as_str().unwrap_or_else(|| panic!("an id: {answer}")).to_owned();
    let read = |id: String| first.iter().find(|layer| layer["id"] == id.as_str()).cloned().unwrap_or_else(|| panic!("{id} in {first:?}"));
    let number = |layer: &Value, path: &[&str]| path.iter().fold(layer, |at, key| &at[*key]).as_f64();
    let results: Vec<Value> = ran["completed"].as_array().unwrap().iter().map(|step| step["result"].clone()).collect();
    let (adj, fill, px, hue) = (read(made(&results[0])), read(made(&results[1])), read(made(&results[2])), read(made(&hue)));
    for (layer, path, written) in [
        (&adj, &["opacity"][..], 0.6),
        (&px, &["fillOpacity"][..], 0.4),
        (&fill, &["mask", "density"][..], 0.5),
        (&hue, &["opacity"][..], 0.85),
        (&hue, &["adjustment", "saturation"][..], 0.2),
        (&hue, &["adjustment", "lightness"][..], -0.35),
    ] {
        assert_eq!(number(layer, path), Some(written), "{path:?} reads as written: {layer}");
    }
    let curve = &adj["adjustment"]["master"];
    let outputs: Vec<Option<f64>> = curve.as_array().unwrap_or_else(|| panic!("{adj}")).iter().map(|point| point["output"].as_f64()).collect();
    assert_eq!(outputs, [Some(0.1), Some(0.9)], "the curve reads as written: {curve}");
    // The object model reads the same (`agentPrecision` in the schema): `photo_query` shows each
    // stored number as the shortest decimal stored alike, and that value written back is kept.
    let query = |id: String| {
        let ws = &ws;
        async move {
            let read = ws.ok("photo_query", json!({ "path": "Plan.psd", "objects": [id], "fields": ["opacity", "fillOpacity", "data"] })).await;
            read["objects"][0]["fields"].clone()
        }
    };
    let (hue_id, adj_id, px_id) = (made(&hue), made(&results[0]), made(&results[2]));
    let queried = query(hue_id.clone()).await;
    for (path, written) in [(&["opacity"][..], 0.85), (&["data", "saturation"][..], 0.2), (&["data", "lightness"][..], -0.35)] {
        assert_eq!(number(&queried, path), Some(written), "photo_query reads {path:?} as written: {queried}");
    }
    assert_eq!(number(&query(adj_id.clone()).await, &["opacity"]), Some(0.6), "photo_query reads the opacity as written");
    assert_eq!(number(&query(px_id).await, &["fillOpacity"]), Some(0.4), "photo_query reads the fill opacity as written");
    let points = query(adj_id).await["data"]["master"].clone();
    let outputs: Vec<Option<f64>> = points.as_array().unwrap_or_else(|| panic!("{points}")).iter().map(|point| point["output"].as_f64()).collect();
    assert_eq!(outputs, [Some(0.1), Some(0.9)], "photo_query reads the curve as written: {points}");
    ws.step("Plan.psd", "layer.set", json!({ "ids": [hue_id.clone()], "opacity": queried["opacity"] })).await;
    assert_eq!(query(hue_id).await, queried, "what photo_query reads, written back, reads the same");
    for layer in &first {
        let id = layer["id"].as_str().unwrap();
        let mut set = json!({ "ids": [id] });
        for key in ["name", "hidden", "opacity", "fillOpacity", "blend", "clipped", "locks", "adjustment", "fill"] {
            if let Some(value) = layer.get(key) {
                set[key] = value.clone();
            }
        }
        ws.step("Plan.psd", "layer.set", set).await;
        if let Some(effects) = layer.get("effects") {
            ws.step("Plan.psd", "layer.setStyle", json!({ "id": id, "effects": effects })).await;
        }
        if let Some(mask) = layer.get("mask") {
            ws.step("Plan.psd", "layer.setMask", json!({ "id": id, "mask": mask })).await;
        }
    }
    assert_eq!(ws.layers("Plan.psd").await, first, "what is read, written back, reads the same");
    ws.close().await;
}

// The corpus.

#[tokio::test(flavor = "multi_thread")]
async fn two_runs_of_two_steps_with_basis_are_not_refused_on_the_corpus() {
    let ws = Workspace::new("basis");
    for name in CORPUS {
        ws.write(name, &corpus(name));
        let read = ws.ok("photo_inspect", json!({ "path": name })).await;
        let top = read["details"]["layers"][0]["id"].as_str().unwrap_or_else(|| panic!("{name}: {read}")).to_owned();
        let revision = read["revision"].as_str().unwrap_or_else(|| panic!("{name}: a revision: {read}")).to_owned();
        let ran = ws
            .ok(
                "photo_run",
                json!({ "path": name, "basis": revision, "steps": [
                    { "command": "layer.add", "params": { "kind": "raster", "name": "Notes", "before": top }, "as": "notes" },
                    { "command": "edit.fill", "params": { "id": "$notes", "region": { "frame": { "x": 2, "y": 2, "width": 8, "height": 6 } }, "fill": { "color": { "rgb": "#22aa44" } }, "opacity": 0.5 } }
                ] }),
            )
            .await;
        let revision = ran["revision"].as_str().unwrap_or_else(|| panic!("{name}: a revision: {ran}")).to_owned();
        let made = ran["completed"][0]["result"]["id"].as_str().unwrap().to_owned();
        ws.ok(
            "photo_run",
            json!({ "path": name, "basis": revision, "steps": [
                { "command": "layer.move", "params": { "ids": [made], "before": top } },
                { "command": "layer.transform", "params": { "ids": [made], "dx": 1, "dy": 0 } }
            ] }),
        )
        .await;
    }
    ws.close().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn an_image_saved_by_an_agents_run_keeps_every_layer_and_its_id() {
    let ws = Workspace::new("save-unchanged");
    for name in CORPUS {
        let bytes = corpus(name);
        // Opened and saved with no change: the same bytes.
        let doc = PhotoDocument::open(name, &bytes).unwrap();
        assert_eq!(doc.save(Some(name)).unwrap(), bytes, "{name}: saved unchanged");
        ws.write(name, &bytes);
        let mut before = Vec::new();
        walk(&ws.layers(name).await, &mut before);
        let ids: Vec<Value> = before.iter().map(|layer| layer["id"].clone()).collect();
        let first = ids[0].as_str().unwrap().to_owned();
        ws.step(name, "layer.set", json!({ "ids": [first], "name": "Renamed" })).await;
        let mut after = Vec::new();
        walk(&ws.layers(name).await, &mut after);
        assert_eq!(after.iter().map(|layer| layer["id"].clone()).collect::<Vec<_>>(), ids, "{name}: every layer and its id");
        assert_eq!(find(&after, &first)["name"], "Renamed");
    }
    ws.close().await;
}

/// Comments as an agent writes them (KitCommon CM-C, the shared contract): each command lists
/// exactly its members; threads, comments and an anchor's layers are written by the typed ids
/// `comment.list` reads; a new thread or comment answers `{id}`; an anchor read back is written
/// again as it reads; a thread is moved, a comment and a thread are deleted by the one `id`; other
/// spellings, and what a person alone gives, are refused naming the one way.
#[tokio::test(flavor = "multi_thread")]
async fn comments_are_written_and_read_by_their_typed_ids() {
    let ws = Workspace::new("comments");
    ws.ok("photo_create", json!({ "path": "Plan.psd", "size": { "width": 64, "height": 48 } })).await;
    for (command, takes) in [
        ("comment.list", &["resolved", "author"][..]),
        ("comment.add", &["anchor", "body", "mentions"][..]),
        ("comment.reply", &["id", "body", "mentions"][..]),
        ("comment.edit", &["id", "body", "mentions"][..]),
        ("comment.resolve", &["id", "resolved"][..]),
        ("comment.move", &["id", "anchor"][..]),
        ("comment.delete", &["id"][..]),
    ] {
        let listed = ws.listed("Plan.psd", command).await.unwrap_or_else(|| panic!("{command} is listed"));
        assert_eq!(members(&listed), names(takes), "{command} lists what it takes");
    }
    let layer = ws.step("Plan.psd", "layer.add", json!({ "kind": "raster", "name": "Spot" })).await["id"].as_str().unwrap().to_owned();
    let anchor = json!({ "point": { "x": 4.5, "y": 6.5 }, "ids": [layer], "label": "Here" });
    let thread = ws.step("Plan.psd", "comment.add", json!({ "anchor": anchor, "body": "Look" })).await;
    let thread = thread["id"].as_str().unwrap_or_else(|| panic!("an id: {thread}")).to_owned();
    assert!(thread.starts_with("thread:"), "{thread}");
    let reply = ws.step("Plan.psd", "comment.reply", json!({ "id": thread, "body": "Again" })).await;
    let reply = reply["id"].as_str().unwrap_or_else(|| panic!("an id: {reply}")).to_owned();
    assert!(reply.starts_with("comment:"), "{reply}");
    assert_eq!(ws.step("Plan.psd", "comment.edit", json!({ "id": reply, "body": "Changed" })).await, json!({}));
    assert_eq!(ws.step("Plan.psd", "comment.resolve", json!({ "id": thread })).await, json!({}));
    let listed = ws.step("Plan.psd", "comment.list", json!({})).await;
    let read = &listed["threads"][0];
    assert_eq!(read["id"], json!(thread), "{listed}");
    assert_eq!(read["anchor"], anchor, "the anchor reads as it was written");
    assert_eq!(read["resolved"], json!(true));
    let bodies: Vec<&str> = read["comments"].as_array().unwrap().iter().map(|c| c["body"].as_str().unwrap()).collect();
    assert_eq!(bodies, ["Look", "Changed"]);
    assert_eq!(read["comments"][1]["id"], json!(reply));
    assert!(read["comments"][0]["id"].as_str().unwrap().starts_with("comment:"), "{listed}");
    // An agent's comment is the agent's (the SDK's shared comment contract): the agent of the
    // person it acts for, whatever display name it gives.
    let authors: Vec<&Value> = read["comments"].as_array().unwrap().iter().map(|c| &c["author"]).collect();
    assert_eq!(authors, [&json!("agent:local"), &json!("agent:local")], "{listed}");
    // The anchor read is written back as it reads.
    let again = ws.step("Plan.psd", "comment.add", json!({ "anchor": read["anchor"], "body": "Same place" })).await;
    assert!(again["id"].as_str().unwrap().starts_with("thread:"), "{again}");

    let before = ws.read("Plan.psd");
    let bare_thread = thread.trim_start_matches("thread:").to_owned();
    let bare_comment = reply.trim_start_matches("comment:").to_owned();
    let number = layer.trim_start_matches("layer:").parse::<u64>().unwrap();
    for (command, params, says) in [
        ("comment.reply", json!({ "id": bare_thread, "body": "x" }), "thread:"),
        ("comment.resolve", json!({ "id": reply, "resolved": false }), "thread:"),
        ("comment.edit", json!({ "id": thread, "body": "x" }), "comment:"),
        ("comment.edit", json!({ "id": bare_comment, "body": "x" }), "comment:"),
        ("comment.add", json!({ "anchor": { "point": { "x": 1, "y": 1 }, "ids": [number] }, "body": "x" }), "layer:3"),
        ("comment.add", json!({ "anchor": { "point": [1, 1] }, "body": "x" }), "{\"x\", \"y\"}"),
        ("comment.add", json!({ "anchor": { "point": { "x": 1, "y": 1 } }, "body": "x", "name": "Helper" }), "`name`"),
        ("comment.delete", json!({ "id": thread, "comment": reply }), "`comment`"),
        ("comment.move", json!({ "id": bare_thread, "anchor": { "point": { "x": 2, "y": 2 } } }), "thread:"),
    ] {
        let refused = ws.step_refused("Plan.psd", command, params.clone()).await;
        assert!(refused.contains(says), "{command} {params}: {refused}");
    }
    assert_eq!(ws.read("Plan.psd"), before, "nothing refused was written");

    // The thread goes to another place, a comment by its own id, then the thread whole.
    let there = json!({ "point": { "x": 20.0, "y": 30.0 }, "ids": ["image"] });
    assert_eq!(ws.step("Plan.psd", "comment.move", json!({ "id": thread, "anchor": there })).await, json!({}));
    assert_eq!(ws.step("Plan.psd", "comment.delete", json!({ "id": reply })).await, json!({}));
    let listed = ws.step("Plan.psd", "comment.list", json!({})).await;
    let moved = listed["threads"].as_array().unwrap().iter().find(|read| read["id"] == json!(thread)).unwrap_or_else(|| panic!("{listed}"));
    assert_eq!((&moved["anchor"], moved["comments"].as_array().unwrap().len()), (&there, 1), "{listed}");
    assert_eq!(ws.step("Plan.psd", "comment.delete", json!({ "id": thread })).await, json!({}));
    let listed = ws.step("Plan.psd", "comment.list", json!({})).await;
    assert!(listed["threads"].as_array().unwrap().iter().all(|read| read["id"] != json!(thread)), "{listed}");
    ws.close().await;
}

/// A check's `fix` is a step an agent runs as it is (the guide's "Checks"): on the conformance
/// images whose diagnostics offer one, each fix runs through `photo_run` without a refusal.
#[tokio::test(flavor = "multi_thread")]
async fn every_fix_a_check_offers_runs_as_it_is() {
    let ws = Workspace::new("fixes");
    let mut ran = 0;
    for name in [
        "check-empty-layer.psd",
        "check-hidden-layer.psd",
        "check-text-low-contrast.psd",
        "check-text-outside-safe-area.psd",
        "check-text-clipped.psd",
        "check-text-over-subject.psd",
        "check-hard-edged-scrim.psd",
    ] {
        ws.write(name, &corpus(name));
        let checked = ws.ok("photo_check", json!({ "path": name })).await;
        for diagnostic in checked["diagnostics"].as_array().unwrap() {
            let Some(fix) = diagnostic.get("fix") else { continue };
            let command = fix["command"].as_str().unwrap();
            let params = fix.get("params").cloned().unwrap_or_else(|| json!({}));
            match ws.call("photo_run", &json!({ "path": name, "steps": [{ "command": command, "params": params }] })).await {
                Ok(_) => ran += 1,
                Err(error) => panic!("{name} {}: the fix {fix} is refused: {}", diagnostic["code"], error.structured()),
            }
            break;
        }
    }
    assert!(ran >= 4, "fixes ran: {ran}");
    ws.close().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn place_and_export_movie() {
    use kition_media_assembly::{MovieWriter, RawFrames, SampleOptions, samples};
    let ws = Workspace::new("timeline-movie");
    let path = "Edit.kphoto";
    let mut source = std::io::Cursor::new(Vec::new());
    let spec = RawFrames { size: [64, 32], fps: 24, count: 2, rgba: false, quality: 16 };
    let mut writer = MovieWriter::new(&mut source, &spec, None).unwrap();
    for c in [32, 224] {
        writer.push(&vec![c; 64 * 32 * 3]).unwrap();
    }
    writer.finish().unwrap();
    ws.write("source.mp4", &source.into_inner());
    ws.ok("photo_create", json!({"path":path,"size":{"width":64,"height":32}})).await;
    ws.step(path, "layer.add", json!({"kind":"raster","path":"source.mp4"})).await;
    let saved = ws.read(path);
    ws.ok("photo_export", json!({"path":path,"to":"Result.mp4"})).await;
    let result = samples(ws.read("Result.mp4"), SampleOptions::default(), std::io::sink()).unwrap();
    assert_eq!((result.size, result.frames), (Some([64, 32]), 2));
    assert_eq!(saved, ws.read(path));
    ws.close().await;
}

/// A movie longer in base64 than one message of the Kit Process Protocol (64 MiB): the answer comes in parts (the
/// feature `answer.parts`). The host skipped such an answer, and the export never ended.
// regressions/issue-large-movie-in-one-message
#[tokio::test(flavor = "multi_thread")]
async fn a_movie_larger_than_a_message_arrives_whole() {
    use kition_media_assembly::{MovieWriter, RawFrames, SampleOptions, samples};
    /// In base64 this is more than a message holds.
    const MORE_THAN_A_MESSAGE: usize = 48 << 20;
    const SIZE: u32 = 1024;
    // Points of black, white and the six colours between, in no order: what a movie holds least well. No picture is
    // like the one before it.
    let mut source = std::io::Cursor::new(Vec::new());
    let spec = RawFrames { size: [SIZE; 2], fps: 24, count: 48, rgba: false, quality: 16 };
    let mut writer = MovieWriter::new(&mut source, &spec, None).unwrap();
    let mut state = 0x9e37_79b9_7f4a_7c15_u64;
    let mut picture = vec![0; 3 * (SIZE * SIZE) as usize];
    for _ in 0..spec.count {
        for point in picture.as_chunks_mut::<3>().0 {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            for (bit, value) in point.iter_mut().enumerate() {
                *value = if state >> (40 + bit) & 1 == 1 { 255 } else { 0 };
            }
        }
        writer.push(&picture).unwrap();
    }
    writer.finish().unwrap();

    let ws = Workspace::new("large-movie");
    ws.write("noise.mp4", &source.into_inner());
    ws.ok("photo_create", json!({"path":"Noise.kphoto","size":{"width":SIZE,"height":SIZE}})).await;
    ws.step("Noise.kphoto", "layer.add", json!({"kind":"raster","path":"noise.mp4"})).await;
    ws.ok("photo_export", json!({"path":"Noise.kphoto","to":"Noise.mp4"})).await;
    let movie = ws.read("Noise.mp4");
    assert!(movie.len() > MORE_THAN_A_MESSAGE, "{} bytes are one message", movie.len());
    let result = samples(movie, SampleOptions::default(), std::io::sink()).unwrap();
    assert_eq!((result.size, result.frames), (Some([SIZE; 2]), 48));
    ws.close().await;
}

fn tone() -> Vec<u8> {
    use kition_media_assembly::{Wave, wave};
    let pcm: Vec<u8> = (0..12000).flat_map(|i| (0.36 * (i as f64 * 0.12).sin()).to_le_bytes()).collect();
    let mut out = Vec::new();
    wave(pcm.as_slice(), &mut out, Wave { channels: 1, sample_rate: 48000, bits: 16 }).unwrap();
    out
}

#[tokio::test(flavor = "multi_thread")]
async fn exported_movie_music_uses_workspace_files() {
    use kition_media_assembly::{Format, MovieWriter, RawFrames, SampleOptions, samples};
    let ws = Workspace::new("timeline-music");
    let path = "Edit.kphoto";
    let mut source = std::io::Cursor::new(Vec::new());
    let spec = RawFrames { size: [64, 32], fps: 12, count: 3, rgba: false, quality: 16 };
    let mut writer = MovieWriter::new(&mut source, &spec, None).unwrap();
    for c in [32, 128, 224] {
        writer.push(&[c; 64 * 32 * 3]).unwrap();
    }
    writer.finish().unwrap();
    ws.write("source.mp4", &source.into_inner());
    ws.write("music.wav", &tone());
    ws.ok("photo_create", json!({"path":path,"size":{"width":64,"height":32}})).await;
    ws.step(path, "layer.add", json!({"kind":"raster","path":"source.mp4"})).await;
    let saved = ws.read(path);
    ws.ok("photo_export", json!({"path":path,"to":"Sound.mp4","options":{"audio":[{"path":"music.wav","at":0.05}]}})).await;
    let result = samples(ws.read("Sound.mp4"), SampleOptions { format: Format::F32le, ..Default::default() }, std::io::sink()).unwrap();
    assert_eq!((result.track_count, result.frames), (2, 12000));
    assert!(result.true_peak_dbtp.unwrap() > -20.);
    assert_eq!(saved, ws.read(path));
    ws.close().await;
}
