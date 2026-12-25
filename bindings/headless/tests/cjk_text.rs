//! Chinese, Japanese and Korean type an agent sets comes out as itself (regressions/
//! issue-headless-cjk-text): the `kition-photo` executable carries the fonts the editor gives its
//! engine for them (`bindings/headless/build.rs`). Through the kits' MCP server's tools on the
//! executable, as an agent calls them. Needs the kition-fonts checkout the executable was built with.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use std::path::PathBuf;

use kition_kits::tools::{self, CallOptions};
use kition_kits::{KitDefinition, KitManager};
use serde_json::{Value, json};

/// Simplified and traditional Chinese, Japanese and Korean.
const TYPE: [&str; 8] = ["们", "发", "門", "體", "図", "あ", "안", "녕"];
/// Characters no font has: each is the same missing-glyph box.
const NOTHING: [&str; 2] = ["\u{F8F0}", "\u{F8F1}"];

struct Desk {
    kits: KitManager,
    dir: PathBuf,
}

impl Desk {
    fn new() -> Self {
        let dir = std::env::temp_dir().join(format!("kition-photo-cjk-text-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let dir = std::fs::canonicalize(dir).unwrap();
        let kit = KitDefinition::from_manifest_text(include_str!("../../../kit.json")).unwrap();
        let kits = KitManager::new(Some(dir.clone()), vec![(kit, Some(PathBuf::from(env!("CARGO_BIN_EXE_kition-photo"))))]);
        Self { kits, dir }
    }

    async fn ok(&self, tool: &str, input: Value) -> Value {
        match tools::call_as(&self.kits, tool, &input, CallOptions::default(), "agent-cjk").await {
            Some(Ok(output)) => output.output,
            Some(Err(error)) => panic!("{tool} {input}: {}", error.structured()),
            None => panic!("{tool} is no tool"),
        }
    }

    /// A new image that says `text`: its exported picture, and what the check says of characters
    /// drawn as boxes (its severity).
    async fn drawn(&self, text: &str) -> (Vec<u8>, Option<Value>) {
        let name = text.chars().map(|c| format!("{:x}", u32::from(c))).collect::<String>();
        let (file, picture) = (format!("{name}.psd"), format!("{name}.png"));
        self.ok("photo_create", json!({ "path": file, "size": { "width": 320, "height": 320 } })).await;
        let params = json!({ "kind": "text", "name": "Type", "text": text, "point": [60, 230], "fontSize": 160, "color": { "rgb": "#000000" } });
        self.ok("photo_run", json!({ "path": file, "steps": [{ "command": "layer.add", "params": params }] })).await;
        self.ok("photo_export", json!({ "path": file, "to": picture })).await;
        let found = self.ok("photo_check", json!({ "path": file })).await;
        let missing = found["diagnostics"]
            .as_array()
            .unwrap()
            .iter()
            .find(|one| one["code"] == "photo.font-substituted" && one["message"].as_str().unwrap().contains("missing-glyph"));
        (std::fs::read(self.dir.join(picture)).unwrap(), missing.map(|one| one["severity"].clone()))
    }
}

impl Drop for Desk {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn an_agent_sets_chinese_japanese_and_korean_type() {
    let desk = Desk::new();
    let [nothing, other] = [desk.drawn(NOTHING[0]).await, desk.drawn(NOTHING[1]).await];
    assert!(nothing.0 == other.0, "the control: one box for what no font has");
    let mut seen = vec![nothing.0];
    for text in TYPE {
        let (picture, missing) = desk.drawn(text).await;
        assert_eq!(missing, None, "{text}: the check finds it missing");
        assert!(!seen.contains(&picture), "{text} is drawn as itself, not as the box or another character");
        seen.push(picture);
    }

    let warning = Some(json!("warning"));
    assert_eq!((nothing.1, other.1), (warning.clone(), warning), "the control: the check warns of what no font has");
    desk.kits.shutdown().await;
}
