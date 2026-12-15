//! Every slice assignment an agent tries is refused: slices are the person's (agent.editorOnly,
//! decision 2026-12-11).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

mod common;

use common::*;
use kition_kit::KitDocument;
use kition_kits::tools::CallOptions;
use kition_photo_kit::PhotoDocument;
use serde_json::json;

const FILE: &str = "SliceExpectations.kphoto";

#[tokio::test(flavor = "multi_thread")]
async fn slice_assignments_are_refused_to_an_agent() {
    let mut doc = PhotoDocument::create(FILE, 96, 64).unwrap();
    doc.execute("slice.new", json!({"frame":{"x": 8, "y": 8, "width": 16, "height": 16},"name":"Observed"})).unwrap();
    let bytes = doc.save(Some(FILE)).unwrap();
    let mut refused = 0;
    for (field, mine, other) in [
        ("name", json!("Mine"), json!("Colleague")),
        ("kind", json!("noImage"), json!("table")),
        ("url", json!("Mine"), json!("Colleague")),
        ("target", json!("Mine"), json!("Colleague")),
        ("message", json!("Mine"), json!("Colleague")),
        ("altText", json!("Mine"), json!("Colleague")),
        ("cellText", json!("Mine"), json!("Colleague")),
        ("cellTextIsHtml", json!(true), json!(true)),
        ("horizontalAlign", json!(1), json!(2)),
        ("verticalAlign", json!(1), json!(2)),
        ("background", json!({"rgb": "#00ff00"}), json!({"rgb": "#ff0000"})),
        ("outsets", json!({"top": 1, "left": 0, "bottom": 0, "right": 0}), json!({"top": 2, "left": 0, "bottom": 0, "right": 0})),
        ("frame", json!({"x": 12, "y": 8, "width": 16, "height": 16}), json!({"x": 16, "y": 8, "width": 16, "height": 16})),
    ] {
        for edit in ["different value", "same final value", "other field"] {
            let value = if field == "cellTextIsHtml" && edit == "different value" { json!(false) } else { mine.clone() };
            let params = json!({"slice":1, (field):value});
            let change = match edit {
                "other field" if field == "url" => json!({"slice":1,"name":"Colleague"}),
                "other field" => json!({"slice":1,"url":"Colleague"}),
                "same final value" => params.clone(),
                _ => json!({"slice":1, (field):other}),
            };
            let f = Fixture::from_bytes(FILE, &bytes, CallOptions::default());
            let (_, basis) = f.inspect().await;
            f.colleague(&[("slice.set", change)]);
            // `slice.set` is the person's (agent.editorOnly, decision 2026-12-11): every cell's
            // agent call is refused, naming the kept way, and writes nothing.
            refused_to_agent(&f, &basis, "slice.set", params).await;
            refused += 1;
            f.shutdown().await;
        }
    }
    // 13 fields x 3 colleague edits: every one of the 39 cells is refused to an agent.
    println!("SLICE cells=39 refused={refused}");
    assert_eq!(refused, 39);
}
