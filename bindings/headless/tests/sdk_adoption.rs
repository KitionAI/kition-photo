#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]
mod common;
use common::*;
use kition_kit::KitDocument;
use kition_kits::tools::CallOptions;
use kition_photo_kit::PhotoDocument;
use serde_json::json;

#[tokio::test(flavor = "multi_thread")]
async fn raw_field_contracts_keep_same_field_decisions_and_merge_other_fields() {
    for related in [true, false] {
        let f = Fixture::new("Raw.kphoto", 2);
        let (view, basis) = f.inspect().await;
        let id = ids_by_name(&view)["L0"];
        f.colleague(&[("layer.setProps", if related { json!({"layer":id,"opacity":0.5}) } else { json!({"layer":id,"name":"Outside"}) })]);
        let before = std::fs::read(f.file()).unwrap();
        let result = f.call("batch", json!({"basis":basis,"ops":[{"op":"set","target":typed(id),"field":"opacity","value":0.5}]})).await;
        if related {
            let error = result.expect_err("same-field raw assignment");
            assert_eq!(error["error"]["code"], "conflict", "{error}");
            assert!(error["conflicts"].as_array().unwrap().iter().any(|c| c["reason"] == "changed"), "{error}");
            assert_eq!(std::fs::read(f.file()).unwrap(), before);
        } else {
            result.unwrap_or_else(|e| panic!("unrelated raw write: {e}"));
            let layer = layer_on_disk(&f.file(), id).unwrap();
            assert_eq!(layer["name"], "Outside");
            assert_eq!(layer["opacity"], 0.5);
        }
        f.shutdown().await;
    }
}
#[tokio::test(flavor = "multi_thread")]
async fn calculations_from_channel_sources_are_refused_to_an_agent() {
    for pixels in [false, true] {
        for source in ["First", "Second", "Unrelated"] {
            let mut doc = PhotoDocument::create("Sources.kphoto", 32, 32).unwrap();
            for (name, x) in [("First", 1), ("Second", 10), ("Unrelated", 20)] {
                doc.execute("select.rect", json!({"x":x,"y":1,"width":5,"height":5})).unwrap();
                doc.execute("select.saveSelection", json!({"name":name})).unwrap();
            }
            doc.execute("edit.deselectAll", json!({})).unwrap();
            let f = Fixture::from_bytes("Sources.kphoto", &doc.save(None).unwrap(), CallOptions::default());
            let (_, basis) = f.inspect().await;
            if pixels {
                f.colleague(&[
                    ("select.rect", json!({"x":2,"y":2,"width":8,"height":8})),
                    ("select.saveSelection", json!({"channel":source,"operation":"replace"})),
                    ("edit.deselectAll", json!({})),
                ]);
            } else {
                f.colleague(&[("channel.rename", json!({"channel":source,"name":format!("Changed {source}")}))]);
            }
            // Channels are the person's (agent.editorOnly, decision 2026-12-11).
            refused_to_agent(&f, &basis, "image.calculations", json!({"source1":{"channel":"First"},"source2":{"channel":"Second"},"name":"Result"}))
                .await;
            f.shutdown().await;
        }
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn public_receipts_omit_private_derived_premises() {
    let f = Fixture::new("Receipt.kphoto", 2);
    let (view, basis) = f.inspect().await;
    let id = ids_by_name(&view)["L0"];
    let result =
        f.call("run", json!({"basis":basis,"steps":[{"command":"layer.transform","params":{"ids":[typed(id)],"dx":8,"dy":0}}]})).await.unwrap();
    let changes = result["changes"].to_string();
    assert!(changes.contains("~area"), "proven public area change: {result}");
    for private in ["~pickState", "~canvasCoordinates", "~subtreeLabels", "~channelContents", "~inheritedLocks", "~linkGroups"] {
        assert!(!changes.contains(private), "private premise leaked: {result}");
    }
    let model = f.kits.described(kit().id).unwrap();
    assert_eq!(model["types"]["Layer"]["derived"]["pickState"]["premiseOnly"], true, "{}", model["types"]["Layer"]["derived"]);
    f.colleague(&[("layer.new.layer", json!({"name":"Outside"}))]);
    let created = f
        .ok(
            "run",
            json!({"basis":result["revision"],"steps":[{
                "command":"layer.set","params":{"ids":[typed(id)],"opacity":0.5}
            }]}),
        )
        .await;
    for private in ["~pickState", "~canvasCoordinates", "~subtreeLabels", "~channelContents", "~inheritedLocks", "~linkGroups"] {
        assert!(!created["others"].to_string().contains(private), "private creation premise leaked: {created}");
    }
    f.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_layer_by_a_point_is_refused_to_an_agent_whatever_its_mask() {
    for change in ["create", "update", "delete"] {
        for related in [true, false] {
            let mut doc = image_doc("PointMasks.kphoto", 4);
            let ids = ids_by_name(&doc.inspect().unwrap());
            let target = ids["L3"];
            let changed = if related { target } else { ids["L2"] };
            match change {
                "update" => {
                    doc.execute("layer.layerMask.revealAll", json!({"layer":changed})).unwrap();
                }
                "delete" => {
                    doc.execute("layer.layerMask.hideAll", json!({"layer":changed})).unwrap();
                }
                _ => {}
            }
            let f = Fixture::from_bytes("PointMasks.kphoto", &doc.save(None).unwrap(), CallOptions::default());
            let (_, basis) = f.inspect().await;
            f.colleague(&[match change {
                "delete" => ("layer.layerMask.delete", json!({"layer":changed})),
                "update" => (
                    "edit.fill",
                    json!({"layer":changed,"target":"mask","color":{"rgb": "#000000"},"region":{"rect":block(if related {3} else {2})}}),
                ),
                _ => ("layer.layerMask.hideAll", json!({"layer":changed})),
            }]);
            // A point names no layer for an agent (decision 2026-12-11): refused, naming `layer.set {ids}`.
            refused_to_agent(&f, &basis, "layer.setProps", json!({"at":middle(3),"opacity":0.625})).await;
            let _ = target;
            f.shutdown().await;
        }
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn closing_is_refused_to_an_agent_naming_the_tools() {
    let f = Fixture::new("Close.kphoto", 1);
    let (_, basis) = f.inspect().await;
    // `file.close` is the person's (agent.editorOnly, decision 2026-12-11): the tools open and save.
    refused_to_agent(&f, &basis, "file.close", json!({})).await;
    f.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn centered_canvas_resize_changes_the_region_coordinate_frame() {
    let f = Fixture::new("Coordinates.kphoto", 20);
    let (view, basis) = f.inspect().await;
    let target = ids_by_name(&view)["L11"];
    f.colleague(&[("image.canvasSize", json!({"width":1152,"height":1024,"origin":"center"}))]);
    let before = std::fs::read(f.file()).unwrap();
    let [x, y, width, height] = region(11);
    let error = f
        .call(
            "run",
            json!({"basis":basis,"steps":[{"command":"edit.fill","params":{
        "id":typed(target),"fill":{"color":{"rgb": "#00ff00"}},"region":{"frame":{"x":x,"y":y,"width":width,"height":height}}}}]}),
        )
        .await
        .expect_err("shifted canvas coordinates must refuse");
    assert!(error["conflicts"].as_array().unwrap().iter().any(|c| c["reason"] == "changed"), "{error}");
    assert_eq!(std::fs::read(f.file()).unwrap(), before);
    f.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_point_after_an_agent_fill_is_refused_to_an_agent() {
    let f = Fixture::new("PointSteps.kphoto", 20);
    let (view, basis) = f.inspect().await;
    let target = ids_by_name(&view)["L10"];
    f.colleague(&[("layer.select", json!({"layer":target})), ("layer.new.layer", json!({"name":"Inserted"}))]);
    let [x, y, width, height] = region(10);
    f.ok(
        "run",
        json!({"basis":basis,"steps":[{"command":"edit.fill","params":{
        "id":typed(target),"fill":{"color":{"rgb": "#00ff00"}},"region":{"frame":{"x":x,"y":y,"width":width,"height":height}}}}]}),
    )
    .await;
    // A point names no layer for an agent (decision 2026-12-11).
    refused_to_agent(&f, &basis, "layer.setProps", json!({"at":middle(10),"opacity":0.625})).await;
    assert_eq!(layer_on_disk(&f.file(), target).unwrap()["opacity"], 1.0);
    f.shutdown().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_point_after_an_agent_fill_outside_is_refused_to_an_agent() {
    for moved in [false, true] {
        let f = Fixture::new("OutsidePointSteps.kphoto", 20);
        let (view, basis) = f.inspect().await;
        let target = ids_by_name(&view)["L15"];
        f.colleague(&if moved {
            vec![("layer.translate", json!({"layer":target,"dx":16,"dy":0}))]
        } else {
            vec![
                ("select.rect", json!({"x":828,"y":60,"width":12,"height":12})),
                ("edit.fill", json!({"layer":target,"color":{"rgb": "#202020"}})),
                ("edit.deselectAll", json!({})),
            ]
        });
        f.ok(
            "run",
            json!({"basis":basis,"steps":[{"command":"edit.fill","params":{
            "id":typed(target),"fill":{"color":{"rgb": "#00ff00"}},"region":{"frame":{"x":90,"y":850,"width":8,"height":8}}}}]}),
        )
        .await;
        // A point names no layer for an agent (decision 2026-12-11).
        refused_to_agent(&f, &basis, "layer.setProps", json!({"at":middle(15),"opacity":0.625})).await;
        assert_eq!(layer_on_disk(&f.file(), target).unwrap()["opacity"], 1.0);
        f.shutdown().await;
    }
}
