//! A PSD holds its comments but not their authors' user ids. Through the real `kition-photo` process with a workspace, as `kition mcp`
//! runs it, a thread written in one session is kept in the workspace's document data when the
//! file is saved: the comments part, a `mirror` (the file holds the comments and wins; the part
//! gives back what the file cannot hold, the authors' user ids). The next session brings the part
//! in (`model.reconcileComments`, served by `with_comment_members`): the thread is back once, with
//! its author's id. Before, the headless kit served neither member: nothing was brought in.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use std::path::{Path, PathBuf};

use kition_kits::{Caller, DocumentView, KitDefinition, KitManager};
use serde_json::{Map, Value, json};

const FILE: &str = "Plan.psd";

fn kits(dir: &Path) -> KitManager {
    let kit = KitDefinition::from_manifest_text(include_str!("../../../kit.json")).unwrap();
    KitManager::new(Some(dir.to_path_buf()), vec![(kit, Some(PathBuf::from(env!("CARGO_BIN_EXE_kition-photo"))))])
}

fn params(value: Value) -> Map<String, Value> {
    value.as_object().cloned().unwrap_or_default()
}

/// The comments parts stored under `dir`.
fn parts(dir: &Path) -> Vec<PathBuf> {
    let mut found = Vec::new();
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let path = entry.path();
        if path.is_dir() {
            found.extend(parts(&path));
        } else if path.file_name().is_some_and(|name| name == "comments.json") {
            found.push(path);
        }
    }
    found
}

/// Each comment the document lists: its body and its author.
async fn comments(kits: &KitManager, view: &DocumentView) -> Vec<(String, String)> {
    let listed = kits.execute(Caller::User, view.kit_id, &view.document_id, "comment.list", Map::new()).await.unwrap().result.unwrap();
    listed["threads"]
        .as_array()
        .into_iter()
        .flatten()
        .flat_map(|thread| thread["comments"].as_array().cloned().unwrap_or_default())
        .map(|comment| (comment["body"].as_str().unwrap_or_default().to_owned(), comment["author"].as_str().unwrap_or_default().to_owned()))
        .collect()
}

#[tokio::test(flavor = "multi_thread")]
async fn a_thread_keeps_its_author_through_the_mirror_part() {
    let dir = std::env::temp_dir().join(format!("kition-photo-document-data-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let dir = std::fs::canonicalize(dir).unwrap();

    let first = kits(&dir);
    let view = first.create_at(Caller::User, FILE, Map::new()).await.unwrap();
    let thread = json!({"anchor": {"point": [10, 10]}, "body": "Check this before it ships."});
    let file = view.path.clone().unwrap();
    first.execute(Caller::User, view.kit_id, &view.document_id, "comment.add", params(thread)).await.unwrap();
    let written = comments(&first, &view).await;
    assert_eq!(written.len(), 1, "{written:?}");
    assert!(!written[0].1.is_empty(), "the comment has an author: {written:?}");
    let saved = first.save(Caller::User, view.kit_id, &view.document_id).await.unwrap();
    assert!(saved.warnings.is_empty(), "the comments are kept with the save: {:?}", saved.warnings);
    first.shutdown().await;
    let stored = parts(&dir.join(".kition"));
    assert_eq!(stored.len(), 1, "the save keeps the comments part beside the file: {stored:?}");
    let part: Value = serde_json::from_slice(&std::fs::read(&stored[0]).unwrap()).unwrap();
    assert_eq!(part["role"], "mirror", "{part}");
    assert_eq!(part["threads"][0]["comments"][0]["author"], written[0].1.as_str(), "the part keeps the author's id: {part}");

    let second = kits(&dir);
    let view = second.open(Caller::User, &file).await.unwrap();
    assert_eq!(comments(&second, &view).await, written, "the next session has the thread once, with its author's id");
    second.shutdown().await;
    let _ = std::fs::remove_dir_all(dir);
}

/// A new, empty workspace folder of this test run.
fn workspace(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("kition-photo-document-data-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::canonicalize(dir).unwrap()
}

/// An agent's run of `steps` on `file`, by the tool an agent calls: each step's result.
async fn run(kits: &KitManager, file: &str, steps: Value) -> Vec<Value> {
    let answer = kition_kits::tools::call(kits, "photo_run", &json!({ "path": file, "steps": steps }))
        .await
        .unwrap()
        .unwrap_or_else(|error| panic!("{steps}: {error:?}"))
        .output;
    assert_eq!(answer["saved"], true, "{answer}");
    answer["completed"].as_array().unwrap().iter().map(|step| step["result"].clone()).collect()
}

/// The threads an agent lists on `file` in a session of its own, which it ends.
async fn listed(dir: &Path, file: &str) -> Vec<Value> {
    let kits = kits(dir);
    let answer = run(&kits, file, json!([{ "command": "comment.list" }])).await;
    kits.shutdown().await;
    answer[0]["threads"].as_array().cloned().unwrap()
}

/// A PSD's note holds one text at a point: what it has no place for (the layers a thread is about,
/// its label, that it is resolved, its replies apart) is in the comments part beside the file, and
/// the next session gives it back. Before, a thread on a layer came back on the whole image, its
/// replies as paragraphs of one comment, open again.
#[tokio::test(flavor = "multi_thread")]
async fn a_thread_on_a_layer_of_a_psd_is_still_on_it_in_the_next_session() {
    for file in ["Plan.psd", "Plan.kphoto"] {
        let dir = workspace(&file.replace('.', "-"));
        let first = kits(&dir);
        first.create_at(Caller::Agent, file, Map::new()).await.unwrap();
        let made = run(
            &first,
            file,
            json!([{ "command": "layer.add", "params": { "kind": "raster", "name": "Spot" } }, { "command": "layer.add", "params": { "kind": "raster", "name": "Glow" } }]),
        )
        .await;
        let layers = json!([made[0]["id"], made[1]["id"]]);
        first.shutdown().await;

        let second = kits(&dir);
        let anchor = json!({ "ids": layers, "point": { "x": 5.5, "y": 6.5 }, "label": "Here" });
        let thread = run(&second, file, json!([{ "command": "comment.add", "params": { "anchor": anchor, "body": "Look" } }])).await[0]["id"].clone();
        second.shutdown().await;
        let threads = listed(&dir, file).await;
        assert_eq!(threads.len(), 1, "{file}: {threads:?}");
        assert_eq!(threads[0]["anchor"], anchor, "{file}: the thread is where it was made: {threads:?}");

        // Each in a session of its own: a reply, and that it is resolved.
        for step in [
            json!({ "command": "comment.reply", "params": { "id": thread, "body": "Done" } }),
            json!({ "command": "comment.resolve", "params": { "id": thread } }),
            json!({ "command": "layer.set", "params": { "ids": [layers[0]], "opacity": 0.5 } }),
        ] {
            let kits = kits(&dir);
            run(&kits, file, json!([step])).await;
            kits.shutdown().await;
        }
        let threads = listed(&dir, file).await;
        assert_eq!(threads.len(), 1, "{file}: {threads:?}");
        assert_eq!((&threads[0]["id"], &threads[0]["anchor"], &threads[0]["resolved"]), (&thread, &anchor, &json!(true)), "{file}: {threads:?}");
        let bodies: Vec<&Value> = threads[0]["comments"].as_array().unwrap().iter().map(|comment| &comment["body"]).collect();
        assert_eq!(bodies, [&json!("Look"), &json!("Done")], "{file}");

        // Reading wrote nothing.
        let bytes = std::fs::read(dir.join(file)).unwrap();
        listed(&dir, file).await;
        assert!(std::fs::read(dir.join(file)).unwrap() == bytes, "{file}: listing the comments writes nothing");

        // A layer deleted: the thread stays on the other; both gone, it says it lost its place.
        for (gone, orphaned) in [(0, false), (1, true)] {
            let kits = kits(&dir);
            run(&kits, file, json!([{ "command": "edit.delete", "params": { "ids": [layers[gone]] } }])).await;
            kits.shutdown().await;
            let threads = listed(&dir, file).await;
            assert_eq!(threads.len(), 1, "{file}: {threads:?}");
            assert_eq!(threads[0]["orphaned"] == json!(true), orphaned, "{file}: {threads:?}");
            if !orphaned {
                assert!(threads[0]["anchor"]["ids"].as_array().unwrap().contains(&layers[1]), "{file}: {threads:?}");
            }
        }
        let _ = std::fs::remove_dir_all(dir);
    }
}

/// The file decides what its threads say: a note another program changed since the part was
/// written is read as the file has it.
#[tokio::test(flavor = "multi_thread")]
async fn a_psd_whose_note_changed_outside_is_read_as_the_file_has_it() {
    use kition_kit::KitDocument;
    use kition_photo_kit::PhotoDocument;
    let dir = workspace("outside");
    let first = kits(&dir);
    first.create_at(Caller::Agent, FILE, Map::new()).await.unwrap();
    let layer = run(&first, FILE, json!([{ "command": "layer.add", "params": { "kind": "raster", "name": "Spot" } }])).await[0]["id"].clone();
    let anchor = json!({ "ids": [layer], "point": { "x": 5, "y": 5 } });
    run(&first, FILE, json!([{ "command": "comment.add", "params": { "anchor": anchor, "body": "Look" } }])).await;
    first.shutdown().await;

    // Another program of the person's: its own session, without the part beside the file.
    let mut elsewhere = PhotoDocument::open(FILE, &std::fs::read(dir.join(FILE)).unwrap()).unwrap();
    let thread = elsewhere.execute("comment.list", json!({})).unwrap()["threads"][0].clone();
    let author = thread["comments"][0]["author"].clone();
    let edit = json!({ "id": thread["id"], "comment": thread["comments"][0]["id"], "body": "Look again", "author": author });
    elsewhere.execute("comment.edit", edit).unwrap();
    std::fs::write(dir.join(FILE), elsewhere.save(Some(FILE)).unwrap()).unwrap();

    // The agent is told once that the file changed outside its calls; its next run reads it.
    let second = kits(&dir);
    let list = json!([{ "command": "comment.list" }]);
    let told = kition_kits::tools::call(&second, "photo_run", &json!({ "path": FILE, "steps": list })).await.unwrap();
    assert!(told.is_err_and(|error| error.output.is_some_and(|output| output["changedOutside"].is_object())), "the change is said");
    let threads = run(&second, FILE, list).await[0]["threads"].as_array().cloned().unwrap();
    second.shutdown().await;
    assert_eq!(threads.len(), 1, "{threads:?}");
    assert_eq!(threads[0]["comments"][0]["body"], "Look again", "{threads:?}");
    assert_eq!(threads[0]["anchor"]["ids"], json!(["image"]), "the changed note says only its point: {threads:?}");
    let _ = std::fs::remove_dir_all(dir);
}
