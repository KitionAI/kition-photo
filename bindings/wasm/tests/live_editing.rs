use kition_kit::KitDocument;
use kition_kit::kdm::live_port::LiveRequest;
use kition_photo_kit::PhotoDocument;
use serde_json::{Value, json};

const FILE: &str = "live.kphoto";

fn apply(doc: &mut PhotoDocument, request: LiveRequest) {
    request.through(|key| doc.import_changes(key), str::to_owned).unwrap();
}

fn export(doc: &mut PhotoDocument) -> Vec<u8> {
    LiveRequest::Export.through(|key| doc.export_changes(key), str::to_owned).unwrap()
}

fn reopen(doc: &mut PhotoDocument, seq: u64) -> PhotoDocument {
    let file = doc.save(Some(FILE)).unwrap();
    let snapshot = doc.snapshot().unwrap();
    let version = doc.version().unwrap();
    let mut cold = PhotoDocument::open_with_kdm_state(FILE, &file, &snapshot, &doc.blobs().unwrap()).unwrap();
    assert_eq!(cold.version().unwrap(), version, "opening a checkpoint wrote a transaction");
    assert_eq!(cold.snapshot().unwrap(), snapshot);
    apply(&mut cold, LiveRequest::Start(seq));
    assert!(export(&mut cold).is_empty());
    assert_eq!(cold.save(Some(FILE)).unwrap(), file);
    cold
}

fn submit(docs: &mut [PhotoDocument], author: usize, seq: &mut u64) {
    let bytes = export(&mut docs[author]);
    assert!(!bytes.is_empty());
    assert!(docs[author].blobs().unwrap().is_empty(), "a batch carries no bytes");
    *seq += 1;
    for (i, doc) in docs.iter_mut().enumerate() {
        if i == author {
            apply(doc, LiveRequest::Accept(*seq, bytes.clone()));
        } else {
            apply(doc, LiveRequest::Receive(*seq, bytes.clone(), None));
        }
    }
    // The host's asset store: each peer reads the tiles it lacks (the author kept them there).
    for i in 0..docs.len() {
        for reference in docs[i].wanted_assets() {
            let held = (0..docs.len()).map(|j| docs[j].asset_bytes(&reference)).find(|bytes| !bytes.is_empty());
            if let Some(bytes) = held {
                docs[i].add_asset(&reference, &bytes).unwrap();
            }
        }
    }
}

fn active(doc: &PhotoDocument) -> u64 {
    doc.inspect().unwrap()["activeLayer"].as_u64().unwrap()
}

fn command(doc: &mut PhotoDocument, id: &str, params: Value) -> Value {
    doc.execute(id, params).unwrap()
}

#[test]
fn live_editing_writers_undo_checkpoint_and_soak() {
    let mut seed = PhotoDocument::create(FILE, 64, 48).unwrap();
    command(&mut seed, "layer.new.layer", json!({"name":"Ink"}));
    let ink = active(&seed);
    command(&mut seed, "text.add", json!({"text":"ab","x":4,"y":20,"fontSize":12}));
    let label = active(&seed);
    let mut docs = vec![reopen(&mut seed, 0), reopen(&mut seed, 0)];
    let mut seq = 0;
    command(&mut docs[0], "layer.setProps", json!({"layer":ink,"name":"Blue"}));
    command(&mut docs[1], "layer.setProps", json!({"layer":label,"opacity":0.5}));
    let batch = export(&mut docs[0]);
    let touched = LiveRequest::TouchedObjects(vec![batch]).through(|key| seed.export_changes(key), str::to_owned).unwrap();
    let objects: Vec<Vec<String>> = serde_json::from_slice(&touched).unwrap();
    assert!(objects[0].contains(&seed.layer_object_ids()[ink.to_string()].as_str().unwrap().to_owned()));
    submit(&mut docs, 0, &mut seq);
    submit(&mut docs, 1, &mut seq);
    let layers = docs[0].inspect().unwrap()["layers"].as_array().unwrap().clone();
    assert!(layers.iter().any(|l| l["name"] == "Blue"));
    assert!(layers.iter().any(|l| l["id"] == label && l["opacity"] == 0.5));
    let late = reopen(&mut docs[0], seq);
    docs.push(late);
    command(&mut docs[0], "text.edit", json!({"layer":label,"text":"a猫b"}));
    command(&mut docs[1], "text.edit", json!({"layer":label,"text":"a🌿b"}));
    submit(&mut docs, 0, &mut seq);
    submit(&mut docs, 1, &mut seq);
    for doc in &mut docs {
        assert_eq!(command(doc, "text.info", json!({"layer":label}))["text"], "a猫🌿b");
    }
    assert!(docs[0].undo().unwrap().0);
    submit(&mut docs, 0, &mut seq);
    assert_eq!(command(&mut docs[2], "text.info", json!({"layer":label}))["text"], "a🌿b");

    let mut random = 427u32;
    for round in 0..48 {
        random = random.wrapping_mul(1664525).wrapping_add(1013904223);
        let first = random as usize % 3;
        let second = (first + 1) % 3;
        command(&mut docs[first], "layer.setProps", json!({"layer":ink,"name":format!("ink-{round}")}));
        command(&mut docs[second], "layer.setProps", json!({"layer":label,"opacity":(1 + round % 20) as f64 / 21.0}));
        submit(&mut docs, first, &mut seq);
        submit(&mut docs, second, &mut seq);
    }
    let snapshot = docs[0].snapshot().unwrap();
    for doc in &mut docs {
        assert_eq!(doc.snapshot().unwrap(), snapshot);
        assert_eq!(reopen(doc, seq).snapshot().unwrap(), snapshot);
    }
}

#[test]
fn live_editing_acknowledgement_preserves_view_and_group_undo_keeps_peer_pixels() {
    let mut seed = PhotoDocument::create(FILE, 64, 48).unwrap();
    command(&mut seed, "layer.new.layer", json!({"name":"Ink"}));
    let ink = active(&seed);
    command(&mut seed, "layer.new.layer", json!({"name":"Sky"}));
    let sky = active(&seed);
    let mut docs = vec![reopen(&mut seed, 0), reopen(&mut seed, 0)];
    let mut seq = 0;
    command(&mut docs[0], "select.rect", json!({"x":2,"y":3,"width":16,"height":19}));
    command(&mut docs[0], "layer.groupLayers", json!({"layer":ink,"name":"Group"}));
    command(&mut docs[1], "paint.stroke", json!({"layer":sky,"size":4,"points":[[10,10,1],[20,20,1]],"color":{"rgb": "#ff0033"}}));
    let revision = docs[1].revision();
    submit(&mut docs, 1, &mut seq);
    assert_eq!(docs[1].revision(), revision, "an acknowledgement is not an edit");
    assert_eq!(docs[0].inspect().unwrap()["selectionArea"], json!({"x": 2, "y": 3, "width": 16, "height": 19}));
    submit(&mut docs, 0, &mut seq);
    assert!(docs[0].undo().unwrap().0);
    submit(&mut docs, 0, &mut seq);
    for doc in &mut docs {
        let state = doc.inspect().unwrap();
        assert!(state["layers"].as_array().unwrap().iter().any(|layer| layer["id"] == ink));
        assert!(!state["layers"].as_array().unwrap().iter().any(|layer| layer["name"] == "Group"));
        assert_eq!(&doc.render_area(15, 15, 16, 16, 1, 1).unwrap()[..3], &[255, 0, 51]);
    }
}

#[test]
fn live_editing_preview_survives_receive_and_prints_the_same_pdf() {
    let mut seed = PhotoDocument::create(FILE, 64, 48).unwrap();
    command(&mut seed, "layer.new.layer", json!({"name":"Ink"}));
    let ink = active(&seed);
    command(&mut seed, "layer.new.layer", json!({"name":"Sky"}));
    let sky = active(&seed);
    let mut docs = vec![reopen(&mut seed, 0), reopen(&mut seed, 0)];
    command(&mut docs[0], "layer.select", json!({"layer":ink}));
    let stroke =
        docs[0].stroke_begin("paint.stroke", json!({"layer":ink,"points":[[10,10,1]],"size":5,"color":{"rgb": "#ff0033"}})).unwrap()["stroke"]
            .as_u64()
            .unwrap() as u32;
    command(&mut docs[1], "layer.setProps", json!({"layer":sky,"name":"Cloud"}));
    let mut seq = 0;
    submit(&mut docs, 1, &mut seq);
    docs[0].stroke_push(stroke, &[20., 20., 1.]).expect("remote properties leave the same preview drawing");
    docs[0].stroke_end(stroke).unwrap();
    submit(&mut docs, 0, &mut seq);
    let mut solo = PhotoDocument::open(FILE, &docs[0].save(Some(FILE)).unwrap()).unwrap();
    let pdf = |doc: &mut PhotoDocument, suffix: &str| {
        let path = std::env::temp_dir().join(format!("photo-live-{}-{suffix}.pdf", std::process::id()));
        doc.execute("file.print", json!({"output":path,"send":false})).unwrap();
        let bytes = std::fs::read(&path).unwrap();
        std::fs::remove_file(path).unwrap();
        assert!(bytes.starts_with(b"%PDF-"));
        bytes
    };
    assert_eq!(pdf(&mut docs[1], "live"), pdf(&mut solo, "solo"));
}

#[test]
fn live_editing_two_people_type_in_one_type_layer() {
    let mut seed = PhotoDocument::create(FILE, 120, 60).unwrap();
    command(&mut seed, "text.add", json!({"text":"[seed]","x":4,"y":30,"fontSize":12}));
    let label = active(&seed);
    let mut docs = vec![reopen(&mut seed, 0), reopen(&mut seed, 0)];
    let mut seq = 0;
    let text = |doc: &mut PhotoDocument| command(doc, "text.info", json!({"layer":label}))["text"].as_str().unwrap().to_owned();
    let replace = |at: u64, text: &str| json!({"layer":label,"range":[at,at],"replace":{"start":at,"end":at,"text":text}});

    // Both type at the same caret before either hears of the other.
    command(&mut docs[0], "text.edit", replace(6, "AB"));
    command(&mut docs[1], "text.edit", replace(6, "猫"));
    submit(&mut docs, 1, &mut seq);
    submit(&mut docs, 0, &mut seq);
    let same = text(&mut docs[0]);
    assert!(same.starts_with("[seed]") && same.contains("AB") && same.contains('猫') && same.chars().count() == 9, "{same}");
    assert_eq!(text(&mut docs[1]), same);

    // Different places: a replace at the start, a glyph inserted in the middle, a deletion at the end.
    command(&mut docs[0], "text.edit", json!({"layer":label,"replace":{"start":0,"end":1,"text":"("}}));
    command(&mut docs[1], "text.insertText", json!({"layer":label,"at":3,"text":"🌿"}));
    submit(&mut docs, 0, &mut seq);
    submit(&mut docs, 1, &mut seq);
    let apart = text(&mut docs[0]);
    assert!(apart.starts_with('(') && apart.contains('🌿') && apart.contains("AB") && apart.contains('猫'), "{apart}");
    assert_eq!(text(&mut docs[1]), apart);

    // One moves the layer's frame while the other types in it: both kept.
    let before = command(&mut docs[0], "text.info", json!({"layer":label}))["transform"].clone();
    command(&mut docs[0], "text.edit", json!({"layer":label,"move":[5,0]}));
    command(&mut docs[1], "text.edit", json!({"layer":label,"replace":{"start":2,"end":2,"text":"z"}}));
    submit(&mut docs, 1, &mut seq);
    submit(&mut docs, 0, &mut seq);
    for doc in &mut docs {
        let info = command(doc, "text.info", json!({"layer":label}));
        assert!(info["text"].as_str().unwrap().contains('z'));
        assert_eq!(info["transform"][4].as_f64().unwrap(), before[4].as_f64().unwrap() + 5.0);
    }

    // A `replace` that is not `{start, end, text}` is refused and changes nothing.
    let kept = text(&mut docs[0]);
    let version = docs[0].version().unwrap();
    assert!(docs[0].execute("text.edit", json!({"layer":label,"range":[6,6],"replace":"x"})).is_err());
    assert!(docs[0].execute("text.edit", json!({"layer":label,"replace":{"start":1,"end":1}})).is_err());
    assert_eq!(text(&mut docs[0]), kept);
    assert_eq!(docs[0].version().unwrap(), version);
    assert!(export(&mut docs[0]).is_empty());

    let snapshot = docs[0].snapshot().unwrap();
    for doc in &mut docs {
        assert_eq!(doc.snapshot().unwrap(), snapshot);
        assert_eq!(reopen(doc, seq).snapshot().unwrap(), snapshot);
    }
}

/// An auto-named type layer's name is its text's (H12): two people typing in it at once both see
/// the name of the merged text, not the one the later writer typed; a name someone gives it stays.
#[test]
fn live_editing_two_people_typing_see_the_merged_texts_name() {
    let mut seed = PhotoDocument::create(FILE, 120, 60).unwrap();
    command(&mut seed, "text.add", json!({"text":"seed","x":4,"y":30,"fontSize":12}));
    let label = active(&seed);
    let mut docs = vec![reopen(&mut seed, 0), reopen(&mut seed, 0)];
    let mut seq = 0;
    let name = |doc: &PhotoDocument| {
        doc.inspect().unwrap()["layers"].as_array().unwrap().iter().find(|layer| layer["id"].as_u64() == Some(label)).unwrap()["name"]
            .as_str()
            .unwrap()
            .to_owned()
    };
    let text = |doc: &mut PhotoDocument| command(doc, "text.info", json!({"layer":label}))["text"].as_str().unwrap().to_owned();
    let at_end = |text: &str| json!({"layer":label,"range":[4,4],"replace":{"start":4,"end":4,"text":text}});
    command(&mut docs[0], "text.edit", at_end("A"));
    command(&mut docs[1], "text.edit", at_end("B"));
    submit(&mut docs, 1, &mut seq);
    submit(&mut docs, 0, &mut seq);
    let merged = text(&mut docs[0]);
    assert!(merged.contains('A') && merged.contains('B'), "{merged}");
    for doc in &docs {
        assert_eq!(name(doc), merged, "the name follows the merged text");
    }

    command(&mut docs[0], "layer.setProps", json!({"layer":label,"name":"Headline"}));
    submit(&mut docs, 0, &mut seq);
    command(&mut docs[1], "text.edit", json!({"layer":label,"replace":{"start":0,"end":0,"text":"x"}}));
    submit(&mut docs, 1, &mut seq);
    for doc in &docs {
        assert_eq!(name(doc), "Headline", "a given name stays");
    }
}
