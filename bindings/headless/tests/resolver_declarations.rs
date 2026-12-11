//! The SDK's resolver declarations and retained premises exercised through the real MCP guard and file reread.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]
mod common;
use common::*;
use kition_kit::KitDocument;
use kition_photo_kit::PhotoDocument;
use serde_json::json;

#[tokio::test(flavor = "multi_thread")]
async fn a_measure_by_layer_names_is_refused_to_an_agent() {
    // `image.measure` and names as layer addresses are the person's (agent.editorOnly, decision
    // 2026-12-11): refused naming the kept way, the file unchanged, whatever the colleague did.
    for deleted in [false, true] {
        let f = Fixture::new("art.kphoto", 2);
        let (details, basis) = f.inspect().await;
        let id = ids_by_name(&details)["L0"];
        f.colleague(&[if deleted { ("layer.delete", json!({"layer":id})) } else { ("layer.setProps", json!({"layer":id,"name":"Away"})) }]);
        refused_to_agent(&f, &basis, "image.measure", json!({"layer":1,"with":"L0"})).await;
        f.shutdown().await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn batch_group_delete_matches_command_and_receipt() {
    for name in ["art.kphoto", "art.psd"] {
        let mut doc = PhotoDocument::create(name, 32, 24).unwrap();
        let group = doc.execute("layer.new.group", json!({"name":"Group"})).unwrap()["layer"].as_u64().unwrap();
        let child = doc.execute("layer.new.layer", json!({"name":"Child"})).unwrap()["layer"].as_u64().unwrap();
        doc.execute("layer.layerMask.revealAll", json!({"layer":child})).unwrap();
        let bytes = doc.save(None).unwrap();
        let f = Fixture::from_bytes(name, &bytes, Default::default());
        let refused = f.refused("batch", json!({"ops":[{"op":"delete","target":typed(group)}]})).await;
        assert_eq!(refused["error"]["code"], "invalid-value", "{refused}");
        assert!(refused["error"]["message"].as_str().unwrap().contains("has children"), "{refused}");
        assert!(layer_on_disk(&f.file(), group).is_some());
        let receipt = f
            .ok(
                "batch",
                json!({"ops":[
                    {"op":"delete","target":typed(child)},
                    {"op":"delete","target":typed(group)}
                ]}),
            )
            .await;
        assert!(ids(&receipt["changes"]["deleted"]).contains(&group.to_string()), "{receipt}");
        assert!(ids(&receipt["changes"]["deleted"]).contains(&child.to_string()), "{receipt}");
        assert!(receipt["changes"]["changed"].as_array().unwrap().is_empty(), "{receipt}");
        let mut command = PhotoDocument::open(name, &bytes).unwrap();
        command.execute("layer.delete", json!({"layer":group})).unwrap();
        assert_eq!(layers_of(&on_disk(&f.file()).inspect().unwrap()), layers_of(&command.inspect().unwrap()));
        let queried = f.ok("query", json!({"follow":"layers"})).await;
        assert_eq!(ids(&queried["objects"]), vec!["1"], "deleted tree nodes must be hidden: {queried}");
        println!("GROUP DELETE {name}: {receipt}; reread {queried}");
        f.shutdown().await;
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_stored_path_rename_is_refused_to_an_agent() {
    let mut doc = PhotoDocument::create("art.kphoto", 32, 24).unwrap();
    doc.execute(
        "path.set",
        json!({"name":"Clip","path":{"subpaths":[{"closed":true,"knots":[{"anchor":[1,1]},{"anchor":[10,1]},{"anchor":[10,10]}]}]}}),
    )
    .unwrap();
    let f = Fixture::from_bytes("art.kphoto", &doc.save(None).unwrap(), Default::default());
    let (_, basis) = f.inspect().await;
    f.colleague(&[("path.rename", json!({"name":"Clip","to":"Away"}))]);
    // Paths are the person's (agent.editorOnly, decision 2026-12-11).
    refused_to_agent(&f, &basis, "path.rename", json!({"name":"Clip","to":"Final"})).await;
    f.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_layer_by_a_point_is_refused_to_an_agent() {
    let f = Fixture::new("art.kphoto", 2);
    let (_, basis) = f.inspect().await;
    f.colleague(&[("layer.setProps", json!({"layer":2,"name":"Away"}))]);
    // A point names no layer for an agent (decision 2026-12-11): refused, naming `layer.set {ids}`.
    refused_to_agent(&f, &basis, "layer.setProps", json!({"at":[2,2],"opacity":0.5})).await;
    f.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_channel_rename_is_refused_to_an_agent() {
    // Channels are the person's (agent.editorOnly, decision 2026-12-11).
    for deleted in [false, true] {
        let mut doc = PhotoDocument::create("art.kphoto", 32, 24).unwrap();
        doc.execute("layer.setProps", json!({"layer":1,"name":"Shared"})).unwrap();
        doc.execute("channel.new", json!({"name":"Shared"})).unwrap();
        let f = Fixture::from_bytes("art.kphoto", &doc.save(None).unwrap(), Default::default());
        let (_, basis) = f.inspect().await;
        f.colleague(&[if deleted {
            ("channel.delete", json!({"channel":"Shared"}))
        } else {
            ("channel.rename", json!({"channel":"Shared","name":"Away"}))
        }]);
        refused_to_agent(&f, &basis, "channel.rename", json!({"channel":"Shared","name":"Final"})).await;
        f.shutdown().await;
    }
}
