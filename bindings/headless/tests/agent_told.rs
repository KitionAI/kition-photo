//! What an agent is told is so, through the kits' MCP server's tools on the `kition-photo`
//! executable:
//!
//! - A refused command or parameter names what the agent runs instead, in words that read after
//!   "use", and only commands it is offered.
//! - A command the agent names its layers in is not listed as disabled, nor as acting on the
//!   active layer, when no layer is selected; what a command answers is a whole phrase.
//! - A run whose second step fails puts the image back and says no more: the editor state taken
//!   before the run is put back on the image opened again.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use std::path::PathBuf;

use kition_kits::tools::{self, CallOptions, KitToolError, KitToolOutput};
use kition_kits::{KitDefinition, KitManager};
use serde_json::{Value, json};

const MANIFEST: &str = include_str!("../../../kit.json");

/// A folder with a new image, `Plan.psd`, served by the tools.
struct Workspace {
    kits: KitManager,
    dir: PathBuf,
}

impl Workspace {
    async fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("kition-photo-told-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let dir = std::fs::canonicalize(dir).unwrap();
        let kit = KitDefinition::from_manifest_text(MANIFEST).unwrap();
        let kits = KitManager::new(Some(dir.clone()), vec![(kit, Some(PathBuf::from(env!("CARGO_BIN_EXE_kition-photo"))))]);
        let ws = Self { kits, dir };
        ws.ok("photo_create", json!({ "path": "Plan.psd", "size": { "width": 64, "height": 48 } })).await;
        ws
    }

    async fn call(&self, tool: &str, input: &Value) -> Result<KitToolOutput, KitToolError> {
        tools::call_as(&self.kits, tool, input, CallOptions::default(), "agent-told").await.unwrap_or_else(|| panic!("{tool} is no tool"))
    }

    async fn ok(&self, tool: &str, input: Value) -> Value {
        self.call(tool, &input).await.map(|output| output.output).unwrap_or_else(|error| panic!("{tool} {input}: {}", error.structured()))
    }

    /// Every command the tools list, in detail.
    async fn commands(&self) -> Vec<Value> {
        let listed = self.ok("photo_commands", json!({ "path": "Plan.psd" })).await;
        let mut commands = Vec::new();
        for id in listed["commands"].as_array().unwrap().iter().map(|command| command["id"].as_str().unwrap()) {
            let found = self.ok("photo_commands", json!({ "path": "Plan.psd", "query": id, "detail": true })).await;
            commands.push(found["commands"].as_array().unwrap().iter().find(|command| command["id"] == id).unwrap_or_else(|| panic!("{id}")).clone());
        }
        commands
    }

    async fn close(self) {
        self.kits.shutdown().await;
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// The command ids a text names (`layer.add`, not `layer:3` or a sentence's end).
fn named(text: &str) -> Vec<&str> {
    text.split(|c: char| !(c.is_ascii_alphanumeric() || c == '.' || c == '*'))
        .map(|word| word.trim_end_matches('.'))
        .filter(|word| word.split_once('.').is_some_and(|(space, name)| space.starts_with(|c: char| c.is_ascii_lowercase()) && !name.is_empty()))
        .collect()
}

#[tokio::test(flavor = "multi_thread")]
async fn a_refusal_names_what_an_agent_runs_in_words_that_read_after_use() {
    let ws = Workspace::new("refusals").await;
    let offered: Vec<String> = ws.commands().await.iter().map(|command| command["id"].as_str().unwrap().to_owned()).collect();
    let manifest: Value = serde_json::from_str(MANIFEST).unwrap();
    let mut wrong = Vec::new();
    for (key, text) in manifest["agent"]["editorOnly"].as_object().unwrap().iter().filter_map(|(key, text)| Some((key, text.as_str()?))) {
        // "use {text}": a thing to use, or "nothing: <why>"; never a sentence of its own.
        let first = text.split([' ', ':']).next().unwrap();
        if ["give", "leave", "name", "write", "an"].contains(&first) || (first == "nothing" && !text.starts_with("nothing: ")) {
            wrong.push(format!("{key}: \"use {text}\" is no phrase"));
        }
        for command in named(text).into_iter().filter(|command| !offered.iter().any(|id| id == command)) {
            wrong.push(format!("{key}: names {command}, which an agent is not offered"));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    let refused =
        ws.call("photo_run", &json!({ "path": "Plan.psd", "steps": [{ "command": "edit.delete", "params": { "layer": 1 } }] })).await.unwrap_err();
    assert!(refused.message.contains("use `ids`, such as [\"layer:3\"]"), "{}", refused.message);
    ws.close().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_command_that_names_its_layers_is_listed_as_it_runs() {
    let ws = Workspace::new("listed").await;
    let commands = ws.commands().await;
    let find = |id: &str| commands.iter().find(|command| command["id"] == id).unwrap_or_else(|| panic!("{id} is offered"));
    for id in ["arrange.bringToFront", "edit.delete", "image.splitLayers", "layer.removeBackground", "text.edit", "text.setStyle"] {
        let command = find(id);
        assert!(command.get("enabled").is_none(), "{id} runs on the layers it names: {command}");
        assert!(command.get("dependsOn").is_none(), "{id} acts on no active layer: {command}");
    }
    let fill = find("edit.fill");
    assert!(fill.get("enabled").is_none(), "{fill}");
    assert!(!fill["dependsOn"].as_str().unwrap_or_default().contains("active layer"), "{fill}");
    // What a call cannot do without is listed as required.
    for (id, needed) in [
        ("arrange.sendToBack", &["ids"][..]),
        ("edit.delete", &["ids"]),
        ("edit.fill", &["fill", "id"]),
        ("image.crop", &["frame"]),
        ("image.splitLayers", &["id"]),
        ("layer.removeBackground", &["id"]),
        ("text.edit", &["id", "text"]),
        ("text.setStyle", &["id"]),
    ] {
        let mut required: Vec<&str> = find(id)["params"]["required"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
        required.sort_unstable();
        assert_eq!(required, needed, "{id}");
    }
    // Nothing to take back, nothing to write on: still said.
    assert_eq!((&find("edit.undo")["enabled"], &find("comment.reply")["enabled"]), (&json!(false), &json!(false)));
    // What a command answers starts at its start and closes what it opens.
    for command in &commands {
        let Some(answers) = command["params"]["returns"].as_str() else { continue };
        let count = |open: char, close: char| (answers.matches(open).count(), answers.matches(close).count());
        for (open, close) in [count('{', '}'), count('(', ')'), count('[', ']')] {
            assert_eq!(open, close, "{}: {answers}", command["id"]);
        }
        assert!(answers.starts_with(|c: char| c.is_alphanumeric() || "{[\"`".contains(c)), "{}: {answers}", command["id"]);
    }
    assert!(find("text.edit")["params"].get("returns").is_none(), "{}", find("text.edit"));
    // The canvas's colour as the command takes it.
    let canvas = find("image.canvasSize").to_string();
    assert!(canvas.contains("colour object") && !canvas.contains("relative") && !canvas.contains("foreground"), "{canvas}");
    ws.close().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_failed_run_puts_the_image_and_its_editor_state_back_without_a_word() {
    let ws = Workspace::new("rollback").await;
    let before = std::fs::read(ws.dir.join("Plan.psd")).unwrap();
    let steps = |last: &str| {
        json!({ "path": "Plan.psd", "steps": [
            { "command": "layer.set", "params": { "ids": ["layer:1"], "opacity": 0.5 } },
            { "command": "layer.set", "params": { "ids": [last], "opacity": 0.5 } }
        ] })
    };
    for _ in 0..2 {
        let failed = ws.call("photo_run", &steps("layer:99")).await.unwrap_err();
        assert!(failed.message.contains("rolled back"), "{}", failed.message);
        for said in ["could not be put back", "editor state", "is no longer kept"] {
            assert!(!failed.message.contains(said), "`{said}`: {}", failed.message);
        }
    }
    assert_eq!(std::fs::read(ws.dir.join("Plan.psd")).unwrap(), before, "nothing was saved");
    ws.ok("photo_run", steps("layer:1")).await;
    ws.close().await;
}
