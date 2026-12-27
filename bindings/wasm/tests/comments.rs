//! Comment threads on an image (KitModel M23, KitCommon CM-C; cases `photo.review.comments/*`):
//! a thread at a point of the image or about a layer, replies, edits by the author only, resolve,
//! move, delete; a thread about a deleted layer is `orphaned` until an undo brings the layer back;
//! a comment is written as its caller; the threads are kept in the saved `.kphoto`, and a PSD keeps
//! them as its notes (`Anno`) and opens them as threads again; the frame learns the commands'
//! parameters from their schemas.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing, clippy::panic)]

use kition_kit::KitDocument;
use kition_photo_engine::Origin;
use kition_photo_kit::PhotoDocument;
use serde_json::{Value, json};

fn image() -> PhotoDocument {
    PhotoDocument::create("Review.kphoto", 200, 120).unwrap()
}

fn run(doc: &mut PhotoDocument, command: &str, params: Value) -> Value {
    doc.execute(command, params.clone()).unwrap_or_else(|error| panic!("{command} {params}: {error}"))
}

fn threads(doc: &mut PhotoDocument) -> Vec<Value> {
    run(doc, "comment.list", json!({}))["threads"].as_array().unwrap().clone()
}

/// The id a new thread or comment answers.
fn id(answer: &Value) -> String {
    answer["id"].as_str().unwrap_or_else(|| panic!("no id in {answer}")).to_owned()
}

/// The id of the first comment of the first thread.
fn first_comment(doc: &mut PhotoDocument) -> String {
    id(&threads(doc)[0]["comments"][0])
}

fn bodies(thread: &Value) -> Vec<String> {
    thread["comments"].as_array().unwrap().iter().map(|comment| comment["body"].as_str().unwrap().to_owned()).collect()
}

/// A new layer and its object id.
fn layer(doc: &mut PhotoDocument, name: &str) -> (u64, String) {
    let id = run(doc, "layer.new.layer", json!({ "name": name }))["layer"].as_u64().unwrap();
    let object = doc.layer_object_ids()[id.to_string()].as_str().unwrap().to_owned();
    (id, object)
}

#[test]
fn a_thread_on_the_image_takes_replies_edits_resolve_move_and_delete() {
    let mut doc = image();
    let layers = doc.inspect().unwrap()["layers"].clone();
    let added = run(
        &mut doc,
        "comment.add",
        json!({ "anchor": { "point": { "x": 40, "y": 30 }, "label": "Sky" }, "body": "Too bright?", "author": "person:ann", "name": "Ann", "created": "2026-12-03T09:00:00Z" }),
    );
    let (thread, first) = (id(&added), first_comment(&mut doc));
    let listed = threads(&mut doc);
    assert_eq!(listed.len(), 1);
    assert_eq!(listed[0]["id"], json!(thread));
    assert_eq!(listed[0]["anchor"], json!({ "ids": ["image"], "point": { "x": 40.0, "y": 30.0 }, "label": "Sky" }));
    assert_eq!(listed[0]["resolved"], false);
    assert_eq!(
        listed[0]["comments"][0],
        json!({ "id": first, "author": "person:ann", "name": "Ann", "body": "Too bright?", "created": "2026-12-03T09:00:00Z" })
    );

    let second = id(&run(&mut doc, "comment.reply", json!({ "id": thread, "body": "A little.", "author": "person:bob" })));
    assert_eq!(bodies(&threads(&mut doc)[0]), ["Too bright?", "A little."]);
    run(&mut doc, "comment.edit", json!({ "id": first, "body": "Is the sky too bright?", "author": "person:ann" }));
    assert_eq!(bodies(&threads(&mut doc)[0]), ["Is the sky too bright?", "A little."]);
    run(&mut doc, "comment.resolve", json!({ "id": thread }));
    assert_eq!(threads(&mut doc)[0]["resolved"], true);
    assert_eq!(run(&mut doc, "comment.list", json!({ "resolved": false }))["threads"], json!([]));
    run(&mut doc, "comment.resolve", json!({ "id": thread, "resolved": false }));
    run(&mut doc, "comment.move", json!({ "id": thread, "anchor": { "point": { "x": 150, "y": 90 } } }));
    assert_eq!(threads(&mut doc)[0]["anchor"]["point"], json!({ "x": 150.0, "y": 90.0 }));

    run(&mut doc, "comment.delete", json!({ "id": second }));
    assert_eq!(bodies(&threads(&mut doc)[0]), ["Is the sky too bright?"]);
    run(&mut doc, "comment.delete", json!({ "id": thread }));
    assert!(threads(&mut doc).is_empty());
    assert!(doc.execute("comment.reply", json!({ "id": thread, "body": "Late" })).is_err());
    // The image was never touched.
    assert_eq!(doc.inspect().unwrap()["layers"], layers);
}

#[test]
fn a_thread_about_a_layer_is_orphaned_when_the_layer_goes() {
    let mut doc = image();
    let (sky, object) = layer(&mut doc, "Sky");
    let thread = id(&run(&mut doc, "comment.add", json!({ "anchor": { "ids": [object], "point": { "x": 10, "y": 10 } }, "body": "Warmer" })));
    assert!(threads(&mut doc)[0].get("orphaned").is_none());
    run(&mut doc, "layer.delete", json!({ "layer": sky }));
    let gone = threads(&mut doc);
    assert_eq!(gone[0]["id"], json!(thread));
    assert_eq!(gone[0]["orphaned"], true, "{gone:?}");
    // Undo brings the layer back, and the thread is about it again.
    assert!(doc.undo().unwrap().0);
    assert!(threads(&mut doc)[0].get("orphaned").is_none());
    // A layer that is not there, or another place than the image, is refused.
    assert!(doc.execute("comment.add", json!({ "anchor": { "ids": ["missing"], "point": { "x": 1, "y": 1 } }, "body": "?" })).is_err());
    assert!(doc.execute("comment.add", json!({ "anchor": { "page": "p", "point": { "x": 1, "y": 1 } }, "body": "?" })).is_err());
    assert!(doc.execute("comment.add", json!({ "anchor": { "point": { "x": 1, "y": 1 } }, "body": "  " })).is_err());
    assert_eq!(threads(&mut doc).len(), 1, "the refused calls wrote nothing");
}

#[test]
fn a_comment_is_written_as_its_caller_and_changed_by_its_author_only() {
    let mut doc = image();
    let carol = Origin::person("person:carol");
    let added = doc.execute_as("comment.add", json!({ "anchor": { "point": { "x": 5, "y": 5 } }, "body": "From Carol" }), &carol).unwrap();
    let (thread, first) = (id(&added), first_comment(&mut doc));
    assert_eq!(threads(&mut doc)[0]["comments"][0]["author"], "person:carol");
    let error = doc.execute_as("comment.reply", json!({ "id": thread, "body": "As Dave", "author": "person:dave" }), &carol).unwrap_err();
    assert!(error.contains("`author` is not yours to give"), "{error}");
    let dave = Origin::person("person:dave");
    let error = doc.execute_as("comment.edit", json!({ "id": first, "body": "Dave's words" }), &dave).unwrap_err();
    assert!(error.contains("only its author"), "{error}");
    doc.execute_as("comment.edit", json!({ "id": first, "body": "Carol's words" }), &carol).unwrap();
    assert_eq!(bodies(&threads(&mut doc)[0]), ["Carol's words"]);
    // An agent names the thread by the same id, as comment.list reads it for everyone.
    let agent = Origin::agent("agent:helper");
    doc.execute_as("comment.reply", json!({ "id": thread, "body": "Noted" }), &agent).unwrap();
    assert_eq!(threads(&mut doc)[0]["comments"][1]["author"], "agent:helper");
}

#[test]
fn an_agent_acting_for_a_person_writes_as_that_persons_agent() {
    let mut doc = image();
    // The agent writes in the agent's form: a point is {x, y}, a thread and a comment are named by
    // their typed ids (`comment.edit`'s `id` is the comment itself).
    let for_local = Origin::new(kition_kit::kdm::OriginKind::Agent, "person:local");
    let added = doc.execute_as("comment.add", json!({ "anchor": { "point": { "x": 5, "y": 5 } }, "body": "Seen" }), &for_local).unwrap();
    let thread = added["id"].as_str().unwrap().to_owned();
    assert!(thread.starts_with("thread:"), "{added}");
    let first = threads(&mut doc)[0]["comments"][0]["id"].as_str().unwrap().to_owned();
    assert_eq!(threads(&mut doc)[0]["comments"][0]["author"], "agent:local");
    // The agent changes its own comment; the person it acts for writes as themselves.
    doc.execute_as("comment.edit", json!({ "id": first, "body": "Seen twice" }), &for_local).unwrap();
    doc.execute_as("comment.reply", json!({ "id": thread, "body": "Thanks" }), &Origin::person("person:local")).unwrap();
    let authors: Vec<Value> = threads(&mut doc)[0]["comments"].as_array().unwrap().iter().map(|c| c["author"].clone()).collect();
    assert_eq!(authors, [json!("agent:local"), json!("person:local")]);
}

#[test]
fn threads_are_saved_with_the_image_and_undone_as_one_step() {
    let mut doc = image();
    run(&mut doc, "comment.add", json!({ "anchor": { "point": { "x": 20, "y": 20 } }, "body": "Keep me", "created": "2026-12-03T10:00:00Z" }));
    let listed = threads(&mut doc);
    let mut reopened = PhotoDocument::open("Review.kphoto", &doc.save(None).unwrap()).unwrap();
    assert_eq!(threads(&mut reopened), listed, "the saved image keeps its threads, ids and all");
    assert!(doc.undo().unwrap().0);
    assert!(threads(&mut doc).is_empty());
    assert!(doc.redo().unwrap().0);
    assert_eq!(bodies(&threads(&mut doc)[0]), ["Keep me"]);
}

/// The data of a PSD's `Anno` block.
fn anno_of(bytes: &[u8]) -> Vec<u8> {
    let at = bytes.windows(8).position(|w| w == b"8BIMAnno").expect("an Anno block");
    let len = u32::from_be_bytes(bytes[at + 8..at + 12].try_into().unwrap()) as usize;
    bytes[at + 12..at + 12 + len].to_vec()
}

/// A PSD keeps each thread as a note at its point (its first comment, the replies as paragraphs
/// naming their authors) and opens it as a thread again, under the same id.
#[test]
fn a_psd_keeps_threads_as_notes_and_opens_them_as_threads() {
    let mut doc = PhotoDocument::create("Review.psd", 200, 120).unwrap();
    let added = run(
        &mut doc,
        "comment.add",
        json!({ "anchor": { "point": { "x": 12, "y": 34 } }, "body": "Crop tighter", "author": "person:ann", "name": "Ann", "created": "2026-12-03T09:00:00Z" }),
    );
    let thread = id(&added);
    run(&mut doc, "comment.reply", json!({ "id": thread, "body": "Done", "author": "person:bob", "name": "Bob", "created": "2026-12-03T09:30:00Z" }));
    run(
        &mut doc,
        "comment.add",
        json!({ "anchor": { "point": { "x": 100, "y": 60 } }, "body": "Second", "author": "person:bob", "name": "Bob", "created": "2026-12-03T11:00:00Z" }),
    );
    let bytes = doc.save(Some("Review.psd")).unwrap();
    let notes = kition_photo_io::annotations_map::parse_anno(&anno_of(&bytes)).unwrap();
    assert_eq!(notes.len(), 2);
    assert_eq!((notes[0].author.as_str(), notes[0].text.as_str(), notes[0].position), ("Ann", "Crop tighter\n\nBob: Done", [12.0, 34.0]));
    assert_eq!(notes[0].modified, "D:20261203090000Z");

    let mut back = PhotoDocument::open("Review.psd", &bytes).unwrap();
    let read = threads(&mut back);
    assert_eq!(read.len(), 2);
    assert_eq!(read[0]["id"], json!(thread), "the thread keeps its id");
    assert_eq!(read[0]["anchor"]["point"], json!({ "x": 12.0, "y": 34.0 }));
    assert_eq!(bodies(&read[0]), ["Crop tighter\n\nBob: Done"]);
    assert_eq!(read[0]["comments"][0]["name"], "Ann");
    assert_eq!(read[0]["comments"][0]["author"], "person:ann", "the comment is still its author's");
    assert_eq!(read[0]["comments"][0]["created"], "2026-12-03T09:00:00Z");
    assert_eq!(bodies(&read[1]), ["Second"]);
    // Saved again unchanged, the notes are the same bytes.
    let again = back.save(Some("Review.psd")).unwrap();
    assert_eq!(anno_of(&again), anno_of(&bytes));
}

/// The frame passes the host's identity where a comment command's schema takes it (`author`,
/// `name`), and needs a place for a new thread (`anchor`, required).
#[test]
fn the_comment_commands_declare_their_parameters() {
    let doc = image();
    let commands = doc.commands();
    let find = |id: &str| commands.iter().find(|command| command.id == id).unwrap_or_else(|| panic!("{id} is not listed"));
    for id in ["comment.add", "comment.reply", "comment.edit", "comment.resolve", "comment.move", "comment.delete"] {
        assert!(find(id).mutates, "{id} changes the document");
    }
    assert!(!find("comment.list").mutates);
    let add = find("comment.add").schema.clone().unwrap();
    assert_eq!(add["anchor"]["required"], true);
    assert_eq!(add["body"]["required"], true);
    assert!(add.get("author").is_some() && add.get("name").is_some());
    assert!(find("comment.reply").schema.clone().unwrap().get("author").is_some());
    // The one id they name is a thread's or a comment's, which every kit's shared contract holds, and no layer's.
    assert!(find("comment.reply").objects.is_empty() && find("comment.edit").objects.is_empty());
    assert!(find("comment.list").output_schema.is_some());
    assert!(commands.iter().all(|command| !command.id.starts_with("note.")), "no note commands are left");
}

/// A thread's anchor as comment.list reads it goes back to comment.move as it is: the declared
/// parameters take it (Kition's gate checks a call with them) and the command moves the thread.
/// A point with a member a point does not have is refused by its path.
#[test]
fn a_listed_anchor_goes_back_to_comment_move_as_it_is() {
    let mut doc = image();
    let thread = id(&run(&mut doc, "comment.add", json!({ "anchor": { "point": { "x": 10, "y": 12 } }, "body": "here" })));
    let mut anchor = threads(&mut doc)[0]["anchor"].clone();
    anchor["point"] = json!({ "x": 30.0, "y": 40.0 });
    let call = json!({ "id": thread, "anchor": anchor });
    let commands = doc.commands();
    let schema = commands.iter().find(|command| command.id == "comment.move").unwrap().schema.clone().unwrap();
    assert_eq!(kition_kit::schema::param_errors(&schema, call.as_object().unwrap()), Vec::new(), "{schema}");
    run(&mut doc, "comment.move", call);
    assert_eq!(threads(&mut doc)[0]["anchor"]["point"], json!({ "x": 30.0, "y": 40.0 }));
    let error = doc.execute("comment.move", json!({ "id": thread, "anchor": { "point": { "x": 1, "y": 2, "z": 3 } } })).unwrap_err();
    assert!(error.contains("`anchor.point.z`"), "{error}");
    assert_eq!(threads(&mut doc)[0]["anchor"]["point"], json!({ "x": 30.0, "y": 40.0 }));
}

#[test]
fn comment_navigation_uses_the_listed_anchors_without_writing() -> Result<(), String> {
    let mut doc = image();
    for x in [1, 2] {
        doc.execute("comment.add", json!({"body":format!("Review {x}"), "anchor":{"point":{ "x": x, "y": 24 }}}))?;
    }
    let commands = doc.commands();
    for id in ["comment.goto", "comment.next", "comment.previous"] {
        assert!(commands.iter().any(|c| c.id == id && !c.mutates && c.enabled), "{id}");
        assert!(!doc.agent_commands().iter().any(|c| c.id == id), "{id} is for the editor");
    }
    let before = doc.execute("comment.list", json!({}))?;
    let first = &before["threads"][0];
    let second = &before["threads"][1];
    assert_ne!(first["id"], second["id"]);
    let visit = doc.execute("comment.goto", json!({"id":first["id"]}))?;
    assert_eq!(visit, json!({"id":first["id"],"anchor":first["anchor"]}));
    assert_eq!(doc.execute("comment.previous", json!({"id":first["id"]}))?["anchor"], second["anchor"]);
    assert_eq!(doc.execute("comment.next", json!({"id":second["id"]}))?["id"], first["id"]);
    assert!(doc.execute("comment.goto", json!({"id":"missing"})).is_err());
    assert_eq!(doc.execute("comment.list", json!({}))?, before);
    Ok(())
}

/// A thread on a layer, its pin at the layer's top-right corner, keeps that place as the layer is
/// moved (in the same undo step as the move) and as it grows; the point read back is the one
/// saved (case `photo.review.comments/by-hand`).
#[test]
fn a_thread_on_a_layer_follows_the_layer() {
    let mut doc = image();
    let (patch, object) = layer(&mut doc, "Patch");
    run(&mut doc, "select.rect", json!({ "x": 20, "y": 10, "width": 30, "height": 20 }));
    run(&mut doc, "edit.fill", json!({ "color": { "rgb": "#ff0000" } }));
    run(&mut doc, "edit.deselectAll", json!({}));
    let thread = id(&run(
        &mut doc,
        "comment.add",
        json!({ "anchor": { "ids": [object], "point": { "x": 50, "y": 10 }, "label": "Patch" }, "body": "Redder" }),
    ));
    let point = |doc: &mut PhotoDocument| threads(doc).into_iter().find(|t| t["id"] == json!(thread)).unwrap()["anchor"]["point"].clone();
    assert_eq!(point(&mut doc), json!({ "x": 50.0, "y": 10.0 }));
    run(&mut doc, "layer.translate", json!({ "layer": patch, "dx": 15, "dy": 25 }));
    assert_eq!(point(&mut doc), json!({ "x": 65.0, "y": 35.0 }), "the pin moved with the layer");
    // One undo takes the move and the pin's move back together.
    assert!(doc.undo().unwrap().0);
    assert_eq!(point(&mut doc), json!({ "x": 50.0, "y": 10.0 }));
    assert!(doc.redo().unwrap().0);
    assert_eq!(point(&mut doc), json!({ "x": 65.0, "y": 35.0 }));
    // The layer grows to the right: the pin stays on its top-right corner.
    run(&mut doc, "select.rect", json!({ "x": 60, "y": 40, "width": 40, "height": 10 }));
    run(&mut doc, "edit.fill", json!({ "color": { "rgb": "#ff0000" } }));
    assert_eq!(point(&mut doc), json!({ "x": 100.0, "y": 35.0 }));
    // Saved and opened again, the thread is where it was last.
    let listed = threads(&mut doc);
    let mut reopened = PhotoDocument::open("Review.kphoto", &doc.save(None).unwrap()).unwrap();
    assert_eq!(threads(&mut reopened), listed);
    // A thread on the image stays where it is.
    let still = id(&run(&mut doc, "comment.add", json!({ "anchor": { "point": { "x": 5, "y": 5 } }, "body": "Here" })));
    run(&mut doc, "layer.translate", json!({ "layer": patch, "dx": -5, "dy": 0 }));
    let on_image = threads(&mut doc).into_iter().find(|t| t["id"] == json!(still)).unwrap();
    assert_eq!(on_image["anchor"]["point"], json!({ "x": 5.0, "y": 5.0 }));
}

/// A thread on a part of the image keeps that `area`, and one on a type layer's words keeps them
/// as its `quote`; both are read back as written and kept in the saved image; a malformed area is
/// refused (case `photo.review.comments/by-hand`).
#[test]
fn a_thread_keeps_its_area_and_quote() {
    let mut doc = image();
    let (_, object) = layer(&mut doc, "Title");
    let area = json!({ "x": 10.0, "y": 20.0, "width": 60.0, "height": 30.0 });
    run(
        &mut doc,
        "comment.add",
        json!({ "anchor": { "ids": ["image"], "point": { "x": 70, "y": 20 }, "area": area, "label": "Selection" }, "body": "Crop here" }),
    );
    run(
        &mut doc,
        "comment.add",
        json!({ "anchor": { "ids": [object], "point": { "x": 0, "y": 0 }, "quote": "Lights", "label": "Title" }, "body": "Brighter" }),
    );
    let listed = threads(&mut doc);
    let on_area = listed.iter().find(|t| bodies(t) == ["Crop here"]).unwrap();
    assert_eq!(on_area["anchor"], json!({ "ids": ["image"], "point": { "x": 70.0, "y": 20.0 }, "area": area, "label": "Selection" }));
    let on_words = listed.iter().find(|t| bodies(t) == ["Brighter"]).unwrap();
    assert_eq!(on_words["anchor"]["quote"], "Lights");
    assert_eq!(on_words["anchor"]["ids"], json!([object]));
    let mut reopened = PhotoDocument::open("Review.kphoto", &doc.save(None).unwrap()).unwrap();
    assert_eq!(threads(&mut reopened), listed);
    for bad in [json!({ "x": 1, "y": 2 }), json!({ "x": 1, "y": 2, "width": -3, "height": 4 }), json!([1, 2, 3, 4])] {
        assert!(doc.execute("comment.add", json!({ "anchor": { "point": { "x": 1, "y": 1 }, "area": bad }, "body": "?" })).is_err(), "{bad}");
    }
    assert!(doc.execute("comment.add", json!({ "anchor": { "point": { "x": 1, "y": 1 }, "quote": 3 }, "body": "?" })).is_err());
    assert_eq!(threads(&mut doc).len(), 2, "the refused calls wrote nothing");
}

/// A thread on a type layer's words, saved as a PSD and opened again on the KDM state the host
/// stored with it, is the same thread: on the layer, its point, quote and label (case
/// `photo.review.comments/by-hand`). The PSD's note keeps what the format holds (the text at the
/// point).
#[test]
fn a_psd_opened_on_its_stored_kdm_state_keeps_a_thread_on_a_layer() {
    let mut doc = PhotoDocument::create("Review.psd", 200, 120).unwrap();
    let (_, object) = layer(&mut doc, "Title");
    run(&mut doc, "select.rect", json!({ "x": 20, "y": 10, "width": 30, "height": 20 }));
    run(&mut doc, "edit.fill", json!({ "color": { "rgb": "#ff0000" } }));
    run(&mut doc, "edit.deselectAll", json!({}));
    run(
        &mut doc,
        "comment.add",
        json!({ "anchor": { "ids": [object], "point": { "x": 50, "y": 10 }, "quote": "Lights", "label": "Title" }, "body": "Brighter", "created": "2026-12-16T09:00:00Z" }),
    );
    let listed = threads(&mut doc);
    let bytes = doc.save(Some("Review.psd")).unwrap();
    doc.mark_saved();
    let (stored, blobs) = (doc.snapshot().unwrap(), doc.blobs().unwrap());
    let mut opened = PhotoDocument::open_with_kdm_state("Review.psd", &bytes, &stored, &blobs).unwrap();
    assert_eq!(threads(&mut opened), listed);
    let notes = kition_photo_io::annotations_map::parse_anno(&anno_of(&bytes)).unwrap();
    assert_eq!((notes[0].text.as_str(), notes[0].position), ("Brighter", [50.0, 10.0]));
}

/// A PSD with type, which reads back not quite as its KDM state holds it, opened on its stored
/// KDM state: the threads the file still holds as the KDM state has them keep what their notes cannot
/// hold (their layer, quote and label), and their layer is still theirs (case
/// `photo.review.comments/by-hand`).
#[test]
fn a_psd_with_type_read_again_keeps_what_its_notes_cannot_hold() {
    let mut doc = PhotoDocument::create("Review.psd", 200, 120).unwrap();
    let made = run(&mut doc, "text.add", json!({ "x": 10, "y": 60, "text": "Northern Lights", "fontSize": 24 }));
    let text = made["layer"].as_u64().unwrap_or_else(|| panic!("text.add answers its layer: {made}"));
    doc.version().unwrap();
    let object = doc.layer_object_ids()[text.to_string()].as_str().unwrap().to_owned();
    run(
        &mut doc,
        "comment.add",
        json!({ "anchor": { "ids": [object], "point": { "x": 120, "y": 40 }, "quote": "Lights", "label": "Northern Lights" }, "body": "Brighter" }),
    );
    run(&mut doc, "layer.translate", json!({ "layer": text, "dx": 20, "dy": -10 }));
    let listed = threads(&mut doc);
    let bytes = doc.save(Some("Review.psd")).unwrap();
    doc.mark_saved();
    let (stored, blobs) = (doc.snapshot().unwrap(), doc.blobs().unwrap());
    let mut opened = PhotoDocument::open_with_kdm_state("Review.psd", &bytes, &stored, &blobs).unwrap();
    assert_eq!(threads(&mut opened), listed);
    assert!(threads(&mut opened)[0].get("orphaned").is_none(), "the thread's layer is still there");
    // A plain open has only the note: the thread at its point, on the image.
    let mut plain = PhotoDocument::open("Review.psd", &bytes).unwrap();
    let read = threads(&mut plain);
    assert_eq!((read[0]["anchor"]["ids"].clone(), read[0]["anchor"]["point"].clone()), (json!(["image"]), listed[0]["anchor"]["point"].clone()));
}

/// A PSD's note holds one text at a point, so a thread with a reply reads back as one comment. The file someone else
/// saved is read again: a thread it still holds as it is here keeps its reply, its writers and its layers, and one they
/// changed is theirs.
#[test]
fn a_psd_read_again_keeps_the_replies_its_notes_join() {
    let mut doc = PhotoDocument::create("Review.psd", 200, 120).unwrap();
    let point = json!({ "point": { "x": 20, "y": 20 } });
    let question = json!({ "anchor": point, "body": "Too dark?", "author": "person:ann", "name": "Ann", "created": "2026-12-17T09:00:00Z" });
    let thread = run(&mut doc, "comment.add", question)["id"].clone();
    run(
        &mut doc,
        "comment.reply",
        json!({ "id": thread, "body": "A little", "author": "person:bob", "name": "Bob", "created": "2026-12-17T10:00:00Z" }),
    );
    let file = doc.save(Some("Review.psd")).unwrap();
    doc.mark_saved();
    let before = threads(&mut doc);

    let mut other = PhotoDocument::open("Review.psd", &file).unwrap();
    run(&mut other, "layer.new.layer", json!({ "name": "Theirs" }));
    let fresh = PhotoDocument::open("Review.psd", &other.save(Some("Review.psd")).unwrap()).unwrap();
    assert!(doc.reconcile_reread(&fresh).unwrap());
    assert_eq!(threads(&mut doc), before);
    assert_eq!(bodies(&threads(&mut doc)[0]), ["Too dark?", "A little"]);

    let mut other = PhotoDocument::open("Review.psd", &file).unwrap();
    let theirs = threads(&mut other)[0]["comments"][0]["id"].clone();
    run(&mut other, "comment.edit", json!({ "id": theirs, "body": "Much too dark", "author": "person:ann" }));
    let fresh = PhotoDocument::open("Review.psd", &other.save(Some("Review.psd")).unwrap()).unwrap();
    assert!(doc.reconcile_reread(&fresh).unwrap());
    assert_eq!(bodies(&threads(&mut doc)[0]), ["Much too dark"]);
}

/// A commenter's thread lives in the stored KDM state alone (a read-only document's file is never
/// written, Kit UI protocol UI-R7): opened again with the file unchanged since (`fileUnchanged`),
/// the KDM state's threads stay, for a `.kphoto` and for a PSD; with a file changed since, the file
/// wins, its comments with it.
#[test]
fn a_commenters_thread_in_the_stored_kdm_state_stays_while_the_file_is_unchanged() {
    for name in ["Review.kphoto", "Review.psd"] {
        let mut doc = PhotoDocument::create(name, 200, 120).unwrap();
        run(
            &mut doc,
            "comment.add",
            json!({ "anchor": { "point": { "x": 20, "y": 20 } }, "body": "In the file", "created": "2026-12-17T09:00:00Z" }),
        );
        let file = doc.save(Some(name)).unwrap();
        let mut commenter = PhotoDocument::open(name, &file).unwrap();
        let theirs = run(
            &mut commenter,
            "comment.add",
            json!({ "anchor": { "point": { "x": 60, "y": 40 } }, "body": "Can it wait?", "created": "2026-12-17T10:00:00Z" }),
        );
        let (snapshot, blobs) = (commenter.snapshot().unwrap(), commenter.blobs().unwrap());
        let firsts = |doc: &mut PhotoDocument| threads(doc).iter().map(|thread| bodies(thread)[0].clone()).collect::<Vec<_>>();

        let mut kept = PhotoDocument::open_with_kdm_state_keeping(name, &file, &snapshot, &blobs, true).unwrap();
        assert_eq!(firsts(&mut kept), ["In the file", "Can it wait?"], "{name}");
        assert!(threads(&mut kept).iter().any(|thread| thread["id"] == theirs["id"]), "{name}");

        let mut file_wins = PhotoDocument::open_with_kdm_state_keeping(name, &file, &snapshot, &blobs, false).unwrap();
        assert_eq!(firsts(&mut file_wins), ["In the file"], "{name}");
    }
}

/// A step the editor runs for its person (an agent origin labelled `ai/run`) writes the person's
/// display name, never `ai/run`; any other agent writes its own name (document-data-1218 R6).
#[test]
fn a_step_the_editor_runs_writes_the_persons_name_and_an_agent_its_own() {
    use kition_kit::comments::CommentMembers;
    let mut doc = image();
    doc.set_comment_name("Robin");
    let anchor = json!({ "point": { "x": 5, "y": 5 } });
    let run_step = Origin::agent("person:local").with_label(kition_kit::comments::RUN_LABEL);
    doc.execute_as("comment.add", json!({ "anchor": anchor, "body": "From the page" }), &run_step).unwrap();
    let named = Origin::agent("person:local").with_label("claude-code-x3k9");
    doc.execute_as("comment.add", json!({ "anchor": anchor, "body": "From the agent" }), &named).unwrap();
    let names: Vec<(String, Value)> = threads(&mut doc)
        .iter()
        .map(|thread| (thread["comments"][0]["body"].as_str().unwrap().to_owned(), thread["comments"][0]["name"].clone()))
        .collect();
    assert!(names.contains(&("From the page".to_owned(), json!("Robin"))), "{names:?}");
    assert!(names.contains(&("From the agent".to_owned(), json!("claude-code-x3k9"))), "{names:?}");
}

#[test]
fn ids_are_thread_and_comment_kdm_object_ids_and_only_those_forms_are_taken() {
    let mut doc = image();
    let added = run(&mut doc, "comment.add", json!({ "anchor": { "point": { "x": 5, "y": 5 } }, "body": "Here", "author": "person:ann" }));
    let (thread, comment) = (id(&added), first_comment(&mut doc));
    assert_eq!(added, json!({ "id": thread }), "a new thread answers its id and nothing else");
    assert!(thread.starts_with("thread:") && comment.starts_with("comment:"), "{thread} {comment}");
    assert_eq!(id(&threads(&mut doc)[0]), thread);
    // The bare KDM object id, or a comment's id where the thread's is asked, is refused.
    let (bare, bare_comment) = (thread.trim_start_matches("thread:"), comment.trim_start_matches("comment:"));
    assert!(doc.execute("comment.reply", json!({ "id": bare, "body": "x" })).is_err(), "a bare id is no thread's id");
    assert!(doc.execute("comment.reply", json!({ "id": comment, "body": "x" })).is_err(), "a comment's id is no thread's id");
    assert!(doc.execute("comment.edit", json!({ "id": bare_comment, "body": "x", "author": "person:ann" })).is_err(), "a bare id is no comment's id");
    assert!(
        doc.execute("comment.edit", json!({ "id": thread, "comment": comment, "body": "x", "author": "person:ann" })).is_err(),
        "a comment is named by its own id alone"
    );
    assert_eq!(run(&mut doc, "comment.edit", json!({ "id": comment, "body": "There", "author": "person:ann" })), json!({}));
    assert_eq!(bodies(&threads(&mut doc)[0]), ["There"]);
    // What the person's edit rests on is the comment, by the id it is named by, and nothing of the image.
    let edit = json!({ "id": comment, "body": "x" });
    let under = kition_kit::comments::with_premise("comment.edit", &edit, doc.under("comment.edit", &edit).unwrap()).unwrap();
    let named: Vec<Value> = under.premises.iter().map(|premise| premise.id.clone()).collect();
    assert_eq!(named, vec![json!(comment)]);
}
