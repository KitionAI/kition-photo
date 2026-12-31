//! Closing a background tab must preserve the active document, not its old index.
use kition_photo_doc::{DocId, LayerContent, LayerId, SmartSource};
use kition_photo_engine::{Origin, Session};
use serde_json::{Value, json};

fn session_with_documents(count: usize) -> (Session, Vec<DocId>) {
    let mut session = Session::new();
    let mut ids = Vec::new();
    for i in 0..count {
        session.execute("file.new", json!({"name": format!("Document {i}"), "width": 8, "height": 8})).unwrap();
        ids.push(session.active().unwrap().doc.id);
    }
    (session, ids)
}

fn document_ids(session: &Session) -> Vec<DocId> {
    session.documents().iter().map(|state| state.doc.id).collect()
}

#[test]
fn closing_a_background_document_keeps_the_active_document() {
    for (active, closing) in [(0, 1), (0, 2), (1, 0), (1, 2), (2, 0), (2, 1)] {
        let (mut session, mut ids) = session_with_documents(3);
        assert!(session.set_active(active));
        let active_id = ids[active];
        ids.remove(closing);

        session.execute("file.close", json!({"document": closing})).unwrap();

        assert_eq!(session.active().unwrap().doc.id, active_id, "active {active}, closing {closing}");
        assert_eq!(session.active_index(), ids.iter().position(|id| *id == active_id));
        assert_eq!(document_ids(&session), ids);
    }
}

#[test]
fn closing_the_active_document_selects_the_next_or_previous_document() {
    for (closing, next) in [(0, 1), (1, 2), (2, 1)] {
        let (mut session, mut ids) = session_with_documents(3);
        assert!(session.set_active(closing));
        let next_id = ids[next];
        ids.remove(closing);

        session.execute("file.close", json!({})).unwrap();

        assert_eq!(session.active().unwrap().doc.id, next_id);
        assert_eq!(session.active_index(), ids.iter().position(|id| *id == next_id));
        assert_eq!(document_ids(&session), ids);
    }
}

#[test]
fn closing_the_last_document_clears_the_active_document() {
    let (mut session, _) = session_with_documents(1);
    session.execute("file.close", json!({})).unwrap();
    assert!(session.documents().is_empty());
    assert_eq!(session.active_index(), None);
    assert!(session.active().is_none());
    assert!(session.close(0).is_none());
    assert!(session.execute("file.close", json!({})).is_err());
}

#[test]
fn closing_an_invalid_document_preserves_the_session() {
    let (mut session, ids) = session_with_documents(3);
    assert!(session.set_active(1));
    for index in [3, usize::MAX] {
        assert!(session.close(index).is_none());
        assert!(session.execute("file.close", json!({"document": index})).is_err());
        assert_eq!(session.active_index(), Some(1));
        assert_eq!(session.active().unwrap().doc.id, ids[1]);
        assert_eq!(document_ids(&session), ids);
    }
}

#[test]
fn closing_other_documents_keeps_the_requested_document() {
    let (mut session, ids) = session_with_documents(3);
    session.execute("file.closeOthers", json!({"document": 1})).unwrap();
    assert_eq!(document_ids(&session), vec![ids[1]]);
    assert_eq!(session.active_index(), Some(0));
    session.execute("file.closeAll", json!({})).unwrap();
    assert!(session.documents().is_empty());
    assert_eq!(session.active_index(), None);
}

/// "Sheet" with the object layer Card, whose contents hold the object layer Badge, a red picture;
/// the contents of each opened from the one outside it.
fn sheet_card_badge() -> Session {
    sheet_card_badge_from(None)
}

/// [`sheet_card_badge`], or with Card linked to a file at `link`, and its picture in a group.
fn sheet_card_badge_from(link: Option<&str>) -> Session {
    let mut s = Session::new();
    s.execute("file.new", json!({"name": "Sheet", "width": 8, "height": 8, "background": "white"})).unwrap();
    s.execute("layer.new.layer", json!({"name": "Badge"})).unwrap();
    s.execute("edit.fill", json!({"color": {"rgb": "#ff0000"}})).unwrap();
    if link.is_some() {
        s.execute("layer.groupLayers", json!({"name": "Badge"})).unwrap();
    }
    s.execute("layer.objectLayers.convertToObjectLayer", json!({})).unwrap();
    s.execute("layer.setProps", json!({"name": "Card"})).unwrap();
    s.execute("layer.objectLayers.convertToObjectLayer", json!({})).unwrap();
    if let Some(path) = link {
        s.execute("layer.objectLayers.convertToLinked", json!({"path": path})).unwrap();
    }
    s.execute("layer.objectLayers.editContents", json!({})).unwrap();
    let badge = first_layer(&s);
    s.execute("layer.objectLayers.editContents", json!({"layer": badge})).unwrap();
    assert_eq!(names(&s), ["Sheet", "Card.kphoto", "Badge.kphoto"]);
    s
}

fn names(session: &Session) -> Vec<String> {
    session.documents().iter().map(|state| state.doc.name.clone()).collect()
}

/// The bottom layer of the active document.
fn first_layer(s: &Session) -> u64 {
    s.active().unwrap().doc.layers[0].id.0
}

fn activate(s: &mut Session, index: usize) {
    s.execute("file.activate", json!({"document": index})).unwrap();
}

/// A layer of `color` over everything in the document at `index`.
fn cover(s: &mut Session, index: usize, color: &str) {
    activate(s, index);
    s.execute("layer.new.layer", json!({})).unwrap();
    s.execute("edit.fill", json!({"color": {"rgb": color}})).unwrap();
}

/// The colour at (x, y) of the document at `index`, 8 px wide.
fn pixel(s: &Session, index: usize, x: usize, y: usize) -> [f32; 3] {
    let px = kition_photo_compose::flatten(&s.documents()[index].doc).px[y * 8 + x];
    [px[0].round(), px[1].round(), px[2].round()]
}

/// The colour in the middle of the document at `index`.
fn middle(s: &Session, index: usize) -> [f32; 3] {
    pixel(s, index, 4, 4)
}

const RED: [f32; 3] = [1.0, 0.0, 0.0];
const GREEN: [f32; 3] = [0.0, 1.0, 0.0];
const BLUE: [f32; 3] = [0.0, 0.0, 1.0];

/// What the object layer `layer` of the document at `index` shows in its middle.
fn object(s: &Session, index: usize, layer: u64) -> [f32; 3] {
    let LayerContent::Smart(object) = &s.documents()[index].doc.layer(LayerId(layer)).unwrap().content else { panic!("an object layer") };
    let [r, g, b, _] = object.cache.as_ref().unwrap().rgba(4, 4);
    [r.round(), g.round(), b.round()]
}

/// `command` is an error that names `document` first and says `why`, and leaves every document as it is, with
/// its history.
fn refused(s: &mut Session, command: &str, params: Value, document: usize, why: &str) {
    let state = |s: &Session| -> Vec<_> {
        s.documents()
            .iter()
            .map(|st| {
                (st.doc.clone(), st.revision, st.is_dirty(), st.history.entries(), st.history.can_undo(), st.floating.as_ref().map(|f| f.offset))
            })
            .collect()
    };
    let (before, active) = (state(s), s.active_index());
    let error = s.execute(command, params).unwrap_err().to_string();
    let names = format!("nothing was closed: the changes of document {document} (\"{}\")", before[document].0.name);
    assert!(error.contains(&names) && error.contains(why), "{command}: {error}");
    assert!(state(s) == before && s.active_index() == active, "{command} changed a document");
}

/// [`refused`] for the two commands that close `document` and keep the first.
fn stays_open(s: &mut Session, document: usize, why: &str) {
    refused(s, "file.closeOthers", json!({"document": 0}), document, why);
    refused(s, "file.close", json!({"document": document}), document, why);
}

/// An empty folder of the test `name`.
fn folder(name: &str) -> std::path::PathBuf {
    let dir = std::env::temp_dir().join(format!("kition-photo-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// Moves the right half of the active document's active layer over its left half, still afloat.
fn float_right_half(s: &mut Session) {
    s.execute("select.rect", json!({"x": 4, "y": 0, "width": 4, "height": 8})).unwrap();
    s.execute("select.float", json!({"dx": -4})).unwrap();
}

/// Puts the documents of [`sheet_card_badge`] in the order of `tabs`, and answers where "Sheet" is then.
fn arrange(s: &mut Session, tabs: [&str; 3]) -> usize {
    for (to, tab) in tabs.iter().enumerate() {
        let from = names(s).iter().position(|name| name == tab).unwrap();
        s.execute("file.move", json!({"document": from, "to": to})).unwrap();
    }
    assert_eq!(names(s), tabs);
    tabs.iter().position(|tab| *tab == "Sheet").unwrap()
}

/// Of the documents Sheet, Card in it and Badge in Card, only Badge has changes. They reach Sheet whatever the
/// order of the tabs is.
#[test]
fn close_others_saves_changed_contents_through_every_object_they_are_in() {
    for tabs in [["Sheet", "Card.kphoto", "Badge.kphoto"], ["Sheet", "Badge.kphoto", "Card.kphoto"], ["Card.kphoto", "Badge.kphoto", "Sheet"]] {
        let mut s = sheet_card_badge();
        cover(&mut s, 2, "#0000ff");
        let sheet = arrange(&mut s, tabs);
        assert_eq!(middle(&s, sheet), RED);
        assert_eq!(s.execute("file.closeOthers", json!({"document": sheet})).unwrap()["closed"], 2);
        assert_eq!((names(&s), middle(&s, 0)), (vec!["Sheet".to_string()], BLUE), "{tabs:?}");
        assert_eq!(s.documents()[0].history.entries().last().map(String::as_str), Some("Edit Contents"));
        // One step in Sheet.
        assert!(s.undo());
        assert_eq!(middle(&s, 0), RED);
    }
}

/// The document that would take the changes closes too, and is not saved itself: it is named, to be saved first.
#[test]
fn changed_contents_do_not_close_with_the_document_of_their_layer() {
    let mut s = sheet_card_badge();
    cover(&mut s, 2, "#0000ff");
    s.execute("file.new", json!({"name": "Other", "width": 8, "height": 8})).unwrap();
    let why = "document 0 (\"Sheet\"), which has the layer, closes too. \
               Close the contents first, the inner ones before the outer ones, and save document 0 (\"Sheet\") then";
    refused(&mut s, "file.closeOthers", json!({"document": 3}), 2, why);
    s.execute("file.close", json!({"document": 2})).unwrap();
    refused(&mut s, "file.closeOthers", json!({"document": 2}), 1, why);
    s.execute("file.close", json!({"document": 1})).unwrap();
    assert_eq!((names(&s), middle(&s, 0)), (vec!["Sheet".to_string(), "Other".to_string()], BLUE));
    assert!(s.documents()[0].is_dirty());
}

/// Contents linked into each other in a circle have no way out.
#[test]
fn contents_in_a_circle_stay_open() {
    let mut s = sheet_card_badge();
    cover(&mut s, 2, "#0000ff");
    let layer = s.execute("layer.objectLayers.convertToObjectLayer", json!({})).unwrap()["layer"].as_u64().unwrap();
    // An object layer in Badge gets the contents that Card has in Sheet.
    let dir = folder("close-circle");
    let card = json!(dir.join("Card.kphoto"));
    activate(&mut s, 0);
    s.execute("layer.objectLayers.exportContents", json!({"path": card})).unwrap();
    activate(&mut s, 2);
    s.execute("layer.objectLayers.replaceContents", json!({"layer": layer, "path": card})).unwrap();
    s.smart_links[0].parent = Some(s.documents()[2].doc.id);
    s.smart_links[0].layer = LayerId(layer);
    refused(&mut s, "file.closeOthers", json!({"document": 0}), 2, "it is among its own contents");
    std::fs::remove_dir_all(dir).unwrap();
}

/// What the object layer Card of the document at `index`, "Sheet", has as its source.
fn card_source(s: &Session, index: usize) -> SmartSource {
    let LayerContent::Smart(card) = &s.documents()[index].doc.layers[1].content else { panic!("an object layer") };
    card.source.clone()
}

/// A selection, a group that is closed and a ruler line in Badge and in Card are no change of them: Card in Sheet
/// stays linked to its file, and Sheet gets no step.
#[test]
fn contents_with_nothing_to_save_leave_the_layers_outside_them_alone() {
    let dir = folder("close-unchanged");
    let file = dir.join("Card.kphoto").to_str().unwrap().to_string();
    for tabs in [["Sheet", "Card.kphoto", "Badge.kphoto"], ["Sheet", "Badge.kphoto", "Card.kphoto"], ["Card.kphoto", "Badge.kphoto", "Sheet"]] {
        let mut s = sheet_card_badge_from(Some(&file));
        let bytes = std::fs::read(&file).unwrap();
        for index in [1, 2] {
            activate(&mut s, index);
            s.execute("select.rect", json!({"x": 0, "y": 0, "width": 4, "height": 4})).unwrap();
            s.execute("image.analysis.rulerTool", json!({"start": [0, 0], "end": [4, 4]})).unwrap();
            assert!(s.active().unwrap().is_dirty());
        }
        let group = first_layer(&s);
        s.execute("layer.setExpanded", json!({"layer": group, "expanded": false})).unwrap();
        let sheet = arrange(&mut s, tabs);
        let state = |s: &Session, index: usize| (s.documents()[index].doc.clone(), s.documents()[index].history.entries());
        let before = state(&s, sheet);
        assert_eq!(s.execute("file.closeOthers", json!({"document": sheet})).unwrap()["closed"], 2);
        assert!(state(&s, 0) == before, "{tabs:?}");
        assert_eq!((card_source(&s, 0), std::fs::read(&file).unwrap()), (SmartSource::Linked { path: file.clone() }, bytes));
    }
    std::fs::remove_dir_all(dir).unwrap();
}

/// Badge changed and was saved as a PSD, as automation's `doc.save` does it, and Card in Sheet is linked. Badge counts
/// as saved, so closing it with Card does not embed Card: nothing closes until a .kphoto file has all of Badge.
#[test]
fn contents_saved_as_a_psd_do_not_embed_the_linked_layer_outside_them() {
    let dir = folder("close-saved-psd");
    let path = |name: &str| dir.join(name).to_str().unwrap().to_string();
    let file = path("Card.kphoto");
    let linked = SmartSource::Linked { path: file.clone() };
    let why = format!("closes too and cannot be saved into its own: the layer is linked to {file}, and they were saved, but not as a .kphoto file");
    for (tabs, badge) in [(["Sheet", "Card.kphoto", "Badge.kphoto"], 2), (["Sheet", "Badge.kphoto", "Card.kphoto"], 1)] {
        let mut s = sheet_card_badge_from(Some(&file));
        cover(&mut s, 2, "#0000ff");
        arrange(&mut s, tabs);
        activate(&mut s, badge);
        s.active_mut().unwrap().saved_to(path("Badge.psd"));
        assert!(!s.active().unwrap().is_dirty());
        refused(&mut s, "file.closeOthers", json!({"document": 0}), badge, &why);
        assert_eq!(card_source(&s, 0), linked, "{tabs:?}");
        s.execute("file.saveCopy", json!({"path": path("Badge.kphoto")})).unwrap();
        s.execute("file.closeOthers", json!({"document": 0})).unwrap();
        assert_eq!((names(&s), card_source(&s, 0)), (vec!["Sheet".to_string()], linked.clone()), "{tabs:?}");
    }
    // An unsaved change of Card itself is saved into Sheet, with Badge.
    let mut s = sheet_card_badge_from(Some(&file));
    cover(&mut s, 2, "#0000ff");
    s.active_mut().unwrap().saved_to(path("Badge.psd"));
    cover(&mut s, 1, "#00ff00");
    s.execute("file.closeOthers", json!({"document": 0})).unwrap();
    assert_eq!((names(&s), middle(&s, 0)), (vec!["Sheet".to_string()], GREEN));
    assert_ne!(card_source(&s, 0), linked);
    let card = s.documents()[0].doc.layers[1].id.0;
    s.execute("layer.objectLayers.editContents", json!({"layer": card})).unwrap();
    let badge = first_layer(&s);
    assert_eq!(object(&s, 1, badge), BLUE);
    std::fs::remove_dir_all(dir).unwrap();
}

/// Badge, saved as a PSD, was closed into Card, which is linked in Sheet. Then an agent changed Card, the person cleared
/// the history, and the agent took its change back: Card has nothing unsaved again, does not close and stays linked.
#[test]
fn contents_that_an_agent_changed_back_have_nothing_unsaved() {
    let dir = folder("close-changed-back");
    let file = dir.join("Card.kphoto").to_str().unwrap().to_string();
    let mut s = sheet_card_badge_from(Some(&file));
    cover(&mut s, 2, "#0000ff");
    s.active_mut().unwrap().saved_to(dir.join("Badge.psd").to_str().unwrap().to_string());
    s.execute("file.close", json!({"document": 2})).unwrap();
    activate(&mut s, 1);
    let agent = Origin::agent("agent:a");
    s.execute_as("layer.new.layer", json!({}), &agent).unwrap();
    s.execute_as("edit.fill", json!({"color": {"rgb": "#ffff00"}}), &agent).unwrap();
    s.execute("edit.purge.histories", json!({})).unwrap();
    for _ in 0..2 {
        s.execute_as("edit.undo", json!({}), &agent).unwrap();
    }
    assert_eq!((names(&s), middle(&s, 1)), (vec!["Sheet".to_string(), "Card.kphoto".to_string()], BLUE));
    let why = format!("the layer is linked to {file}, and they were saved, but not as a .kphoto file");
    refused(&mut s, "file.close", json!({"document": 1}), 1, &why);
    assert_eq!(card_source(&s, 0), SmartSource::Linked { path: file });
    std::fs::remove_dir_all(dir).unwrap();
}

/// While Card and Badge are open, Card in Sheet is linked, linked to another file, or embedded, with the same bytes:
/// it keeps that, and what changed in Badge stays open.
#[test]
fn contents_of_a_layer_with_another_source_stay_open() {
    let dir = folder("close-other-source");
    let path = |name: &str| dir.join(name).to_str().unwrap().to_string();
    let (linked, now) = (path("Card.kphoto"), path("Now.kphoto"));
    for (link, command, mut params) in [
        (None, "layer.objectLayers.convertToLinked", json!({"path": now})),
        (Some(linked.as_str()), "layer.objectLayers.relinkToFile", json!({"path": now})),
        (Some(linked.as_str()), "layer.objectLayers.convertToEmbedded", json!({})),
    ] {
        let mut s = sheet_card_badge_from(link);
        cover(&mut s, 2, "#0000ff");
        activate(&mut s, 0);
        let (card, before) = (s.active().unwrap().doc.layers[1].id.0, card_source(&s, 0));
        s.execute("layer.objectLayers.exportContents", json!({"layer": card, "path": now})).unwrap();
        params["layer"] = json!(card);
        s.execute(command, params).unwrap();
        let (source, bytes) = (card_source(&s, 0), std::fs::read(&now).unwrap());
        assert_ne!(source, before, "{command}");
        arrange(&mut s, ["Sheet", "Badge.kphoto", "Card.kphoto"]);
        activate(&mut s, 0);
        let why = "they go into document 2 (\"Card.kphoto\"), which closes too and cannot be saved into its own: the layer has other contents now";
        refused(&mut s, "file.closeOthers", json!({"document": 0}), 1, why);
        assert_eq!((card_source(&s, 0), std::fs::read(&now).unwrap()), (source, bytes), "{command}");
        // With the source it had, Card takes them.
        assert!(s.undo());
        s.execute("file.closeOthers", json!({"document": 0})).unwrap();
        assert_eq!((names(&s), middle(&s, 0)), (vec!["Sheet".to_string()], BLUE), "{command}");
    }
    std::fs::remove_dir_all(dir).unwrap();
}

/// Badge becomes smaller in Card, and so does Card in Sheet: a comment on the corner of each moves with it, once,
/// and the contents saved into Sheet have the comment where it went. It always was so: this guards it.
#[test]
fn comments_move_with_the_layers_that_take_contents() {
    let mut s = sheet_card_badge();
    let object = |s: &Session, layer: u64| {
        let kdm = s.active().unwrap().kdm().unwrap();
        kdm.model().ids().object(LayerId(layer)).unwrap().as_str().to_string()
    };
    let comment = |s: &mut Session, index: usize, layer: u64| {
        activate(s, index);
        // The first one makes the state in which the layer has its object.
        s.execute("comment.add", json!({"anchor": {"point": {"x": 1, "y": 1}}, "body": "Here"})).unwrap();
        let object = object(s, layer);
        s.execute("comment.add", json!({"anchor": {"ids": [object], "point": {"x": 8, "y": 8}}, "body": "The corner"})).unwrap();
    };
    let points = |s: &Session, index: usize| {
        let mut points: Vec<[f64; 2]> = s.documents()[index].doc.comments.iter().map(|thread| thread.anchor.point).collect();
        points.sort_by(|a, b| a[0].total_cmp(&b[0]));
        points
    };
    let card = s.documents()[0].doc.layers[1].id.0;
    comment(&mut s, 0, card);
    activate(&mut s, 1);
    let badge = first_layer(&s);
    comment(&mut s, 1, badge);
    activate(&mut s, 2);
    s.execute("image.canvasSize", json!({"width": 4, "height": 4, "origin": "topLeft"})).unwrap();
    assert_eq!((points(&s, 0), points(&s, 1)), (vec![[1.0, 1.0], [8.0, 8.0]], vec![[1.0, 1.0], [8.0, 8.0]]));

    s.execute("file.closeOthers", json!({"document": 0})).unwrap();
    assert_eq!(points(&s, 0), [[1.0, 1.0], [4.0, 4.0]]);
    s.execute("layer.objectLayers.editContents", json!({"layer": card})).unwrap();
    assert_eq!((names(&s), points(&s, 1)), (vec!["Sheet".to_string(), "Card.kphoto".to_string()], vec![[1.0, 1.0], [4.0, 4.0]]));
}

/// Closing is refused before the floating selection of the active document is dropped, and a piece that floats is
/// a change of the contents it is in.
#[test]
fn a_refused_close_leaves_a_floating_selection_afloat() {
    let mut s = sheet_card_badge();
    s.execute("file.close", json!({"document": 2})).unwrap();
    cover(&mut s, 1, "#0000ff");
    s.execute("file.close", json!({"document": 0})).unwrap();
    let float = |s: &mut Session| {
        s.execute("select.rect", json!({"x": 0, "y": 0, "width": 4, "height": 4})).unwrap();
        s.execute("select.float", json!({"dx": 1})).unwrap();
    };
    s.execute("file.new", json!({"name": "Other", "width": 8, "height": 8, "background": "white"})).unwrap();
    float(&mut s);
    refused(&mut s, "file.close", json!({"document": 0}), 0, "the document of the layer was closed");
    refused(&mut s, "file.closeOthers", json!({"document": 1}), 0, "the document of the layer was closed");
    assert_eq!(s.documents()[1].floating.as_ref().map(|f| f.offset), Some((1, 0)));

    // With Card, the layer of Badge is gone.
    let mut s = sheet_card_badge();
    s.execute("file.close", json!({"document": 1})).unwrap();
    s.execute("file.close", json!({"document": 0})).unwrap();
    float(&mut s);
    refused(&mut s, "file.close", json!({}), 0, "the document of the layer was closed");
    s.execute("edit.undo", json!({})).unwrap();
    s.execute("file.close", json!({})).unwrap();
    assert!(s.documents().is_empty());
}

/// Contents whose layer is gone close once they were saved as a .kphoto copy with their layers, as they are then,
/// while that file is as it was written.
#[test]
fn contents_saved_as_a_copy_close_without_their_layer() {
    let dir = folder("close-copy");
    let path = dir.join("Card.kphoto").to_str().unwrap().to_string();
    let copy = |s: &mut Session, layers: bool| {
        activate(s, 0);
        s.execute("file.saveCopy", json!({"path": path, "layers": layers})).unwrap();
    };
    let mut s = sheet_card_badge();
    s.execute("file.close", json!({"document": 2})).unwrap();
    cover(&mut s, 1, "#0000ff");
    s.execute("file.close", json!({"document": 0})).unwrap();
    s.execute("edit.purge.histories", json!({})).unwrap();
    let why = "the document of the layer was closed. Undo them, or save a copy of the document as a .kphoto file \
               (file.saveCopy, or doc.save in automation), and close it then";
    refused(&mut s, "file.close", json!({}), 0, why);
    copy(&mut s, false);
    refused(&mut s, "file.close", json!({}), 0, why);
    // A PSD does not keep everything, such as the second of two outer glows.
    s.execute("file.saveCopy", json!({"path": dir.join("Card.psd")})).unwrap();
    refused(&mut s, "file.close", json!({}), 0, why);
    copy(&mut s, true);
    cover(&mut s, 0, "#00ff00");
    refused(&mut s, "file.close", json!({}), 0, why);
    // The file is written again without the layers, then it is gone.
    copy(&mut s, true);
    copy(&mut s, false);
    refused(&mut s, "file.close", json!({}), 0, why);
    copy(&mut s, true);
    std::fs::remove_file(&path).unwrap();
    refused(&mut s, "file.close", json!({}), 0, why);
    copy(&mut s, true);
    s.execute("file.close", json!({})).unwrap();
    assert!(s.documents().is_empty());
    kition_photo_engine::file_cmds::open_bytes_as(&mut s, "Card.kphoto", &std::fs::read(&path).unwrap(), None, None).unwrap();
    assert_eq!(middle(&s, 0), GREEN);

    // A copy is not what a layer that is only locked waits for.
    let mut s = sheet_card_badge();
    s.execute("file.close", json!({"document": 2})).unwrap();
    s.execute("file.move", json!({"document": 1, "to": 0})).unwrap();
    cover(&mut s, 0, "#0000ff");
    activate(&mut s, 1);
    let card = s.active().unwrap().doc.layers[1].id.0;
    s.execute("layer.setProps", json!({"layer": card, "locks": {"all": true}})).unwrap();
    copy(&mut s, true);
    refused(&mut s, "file.close", json!({"document": 0}), 0, "is locked. Unlock it first");
    std::fs::remove_dir_all(dir).unwrap();
}

/// Card in Sheet, or Badge in Card, was given other contents while the earlier ones were open: these do not go into
/// it. They stay open until they were saved as a copy or the layer has its contents back.
#[test]
fn contents_of_a_layer_that_has_others_now_stay_open() {
    let dir = folder("close-other-contents");
    let green = json!(dir.join("Green.kphoto"));
    let mut s = Session::new();
    s.execute("file.new", json!({"name": "Green", "width": 8, "height": 8})).unwrap();
    cover(&mut s, 0, "#00ff00");
    s.execute("file.saveCopy", json!({"path": green})).unwrap();
    for (index, copied) in [(0, false), (0, true), (1, false), (1, true)] {
        let mut s = sheet_card_badge();
        cover(&mut s, 2, "#0000ff");
        activate(&mut s, index);
        let layer = s.active().unwrap().doc.layers.last().unwrap().id.0;
        s.execute("layer.objectLayers.replaceContents", json!({"layer": layer, "path": green})).unwrap();
        assert_eq!(object(&s, index, layer), GREEN);
        activate(&mut s, 0);
        refused(&mut s, "file.closeOthers", json!({"document": 0}), 2, "the layer has other contents now. Undo them, or save a copy");
        if copied {
            activate(&mut s, 2);
            s.execute("file.saveCopy", json!({"path": dir.join("Badge.kphoto")})).unwrap();
        } else {
            activate(&mut s, index);
            assert!(s.undo());
        }
        s.execute("file.closeOthers", json!({"document": 0})).unwrap();
        assert_eq!((names(&s), middle(&s, 0)), (vec!["Sheet".to_string()], if copied { GREEN } else { BLUE }), "in document {index}");
    }
    std::fs::remove_dir_all(dir).unwrap();
}

/// "Sheet" with a red object layer linked to `file`, whose contents are open, and the layer. A green picture is beside
/// the file, as Green.kphoto.
fn linked_contents(file: &std::path::Path) -> (Session, u64) {
    let mut s = Session::new();
    s.execute("file.new", json!({"name": "Sheet", "width": 8, "height": 8})).unwrap();
    cover(&mut s, 0, "#00ff00");
    s.execute("file.saveCopy", json!({"path": file.with_file_name("Green.kphoto")})).unwrap();
    cover(&mut s, 0, "#ff0000");
    let layer = s.execute("layer.objectLayers.convertToObjectLayer", json!({})).unwrap()["layer"].as_u64().unwrap();
    s.execute("layer.objectLayers.convertToLinked", json!({"path": file})).unwrap();
    s.execute("layer.objectLayers.editContents", json!({})).unwrap();
    (s, layer)
}

/// Whether the object layer `layer` of the first document is linked to `file`.
fn is_linked(s: &Session, layer: u64, file: &std::path::Path) -> bool {
    let LayerContent::Smart(object) = &s.documents()[0].doc.layer(LayerId(layer)).unwrap().content else { panic!("an object layer") };
    object.source == SmartSource::Linked { path: file.to_str().unwrap().into() }
}

/// The contents of a linked file go into the layer while the file has what they were opened from. When it has others,
/// or cannot be read, they stay open and the layer stays linked. The file itself stays as it is.
#[test]
fn contents_of_a_linked_file_stay_open_when_the_file_changed() {
    let dir = folder("close-linked");
    let file = dir.join("Card.kphoto");
    let missing = format!(
        "the layer is linked to {}, which cannot be read now. Put the file back, or save a copy of the document as a .kphoto file",
        file.display()
    );
    for (now, why) in [("same", None), ("other", Some("the layer has other contents now")), ("missing", Some(missing.as_str()))] {
        let (mut s, layer) = linked_contents(&file);
        cover(&mut s, 1, "#0000ff");
        let opened = std::fs::read(&file).unwrap();
        match now {
            "other" => std::fs::copy(dir.join("Green.kphoto"), &file).map(|_| ()).unwrap(),
            "missing" => std::fs::remove_file(&file).unwrap(),
            _ => {}
        }
        if let Some(why) = why {
            let bytes = std::fs::read(&file).ok();
            stays_open(&mut s, 1, why);
            assert_eq!((is_linked(&s, layer, &file), std::fs::read(&file).ok()), (true, bytes), "{now}");
            std::fs::write(&file, &opened).unwrap();
        }
        // With the file they were opened from, changes that were saved nowhere go into the layer, which embeds them.
        assert!(is_linked(&s, layer, &file), "{now}");
        s.execute("file.close", json!({"document": 1})).unwrap();
        assert_eq!((names(&s), object(&s, 0, layer)), (vec!["Sheet".to_string()], BLUE), "{now}");
        assert!(!is_linked(&s, layer, &file), "{now}");
        assert_eq!(std::fs::read(&file).unwrap(), opened, "{now}");
    }
    std::fs::remove_dir_all(dir).unwrap();
}

/// While the file of the layer cannot be read, its contents close when nothing changed in them, or with a copy that
/// has all of them. The layer stays linked.
#[test]
fn contents_of_a_file_that_cannot_be_read_close_unchanged_or_with_a_copy() {
    let dir = folder("close-missing");
    let file = dir.join("Card.kphoto");
    for changed in [false, true] {
        let (mut s, layer) = linked_contents(&file);
        if changed {
            cover(&mut s, 1, "#0000ff");
        }
        std::fs::remove_file(&file).unwrap();
        if changed {
            s.execute("file.saveCopy", json!({"path": dir.join("Copy.psd")})).unwrap();
            stays_open(&mut s, 1, "which cannot be read now");
            s.execute("file.saveCopy", json!({"path": dir.join("Copy.kphoto")})).unwrap();
        }
        s.execute("file.close", json!({"document": 1})).unwrap();
        assert_eq!((names(&s), object(&s, 0, layer)), (vec!["Sheet".to_string()], RED), "changed {changed}");
        assert!(is_linked(&s, layer, &file), "changed {changed}");
    }
    std::fs::remove_dir_all(dir).unwrap();
}

/// What cannot be drawn from the contents is known before anything is dropped or saved.
#[test]
fn contents_that_the_layer_cannot_draw_stay_open() {
    let mut s = sheet_card_badge();
    s.execute("file.close", json!({"document": 2})).unwrap();
    activate(&mut s, 0);
    let card = s.active().unwrap().doc.layers[1].id.0;
    s.execute("layer.stackMode.median", json!({"layer": card})).unwrap();
    activate(&mut s, 1);
    let badge = first_layer(&s);
    s.execute("layer.setProps", json!({"layer": badge, "hidden": true})).unwrap();
    s.execute("file.new", json!({"name": "Other", "width": 8, "height": 8, "background": "white"})).unwrap();
    float_right_half(&mut s);
    refused(&mut s, "file.close", json!({"document": 1}), 1, "the object layer's contents have no visible layers");
    assert_eq!(s.documents()[2].floating.as_ref().map(|f| f.offset), Some((-4, 0)));
    // With something to draw, Card closes, and the piece is dropped.
    assert!(s.set_active(1) && s.undo() && s.set_active(2));
    s.execute("file.close", json!({"document": 1})).unwrap();
    assert_eq!(names(&s), ["Sheet", "Other"]);
    let other = &s.documents()[1];
    assert_eq!((other.floating.is_none(), other.history.entries().last().map(String::as_str)), (true, Some("Move")));
}

/// A piece that floats in contents is a change of them, and is where it was moved to in the layer and in the
/// channels. One in the document of the layer lands too.
#[test]
fn a_floating_selection_lands_when_contents_close() {
    for (command, params) in [("file.close", json!({"document": 1})), ("file.closeOthers", json!({"document": 0})), ("channel.split", json!({}))] {
        let mut s = sheet_card_badge();
        s.execute("file.close", json!({"document": 2})).unwrap();
        cover(&mut s, 1, "#0000ff");
        s.execute("layer.objectLayers.saveContents", json!({})).unwrap();
        assert_eq!(middle(&s, 0), BLUE);
        activate(&mut s, 0);
        s.execute("layer.new.layer", json!({})).unwrap();
        s.execute("select.rect", json!({"x": 1, "y": 0, "width": 1, "height": 1})).unwrap();
        s.execute("edit.fill", json!({"color": {"rgb": "#00ff00"}})).unwrap();
        s.execute("select.float", json!({"dx": -1})).unwrap();
        assert!(s.set_active(1));
        float_right_half(&mut s);
        assert_eq!((middle(&s, 0), pixel(&s, 0, 0, 0)), (BLUE, BLUE));
        s.execute(command, params).unwrap();
        // The piece left the right half to what is below it.
        assert_eq!((middle(&s, 0), pixel(&s, 0, 0, 0)), (RED, GREEN), "{command}");
        if command == "channel.split" {
            assert_eq!(names(&s), ["Sheet", "Card.kphoto_R", "Card.kphoto_G", "Card.kphoto_B"]);
            assert_eq!((middle(&s, 1), middle(&s, 3)), ([1.0; 3], [0.0; 3]));
        }
    }
}

/// Of two objects' changed contents, one has lost its layer: the other is not saved into its own either.
#[test]
fn contents_are_saved_all_or_none() {
    for gone in [0, 1] {
        let mut s = Session::new();
        s.execute("file.new", json!({"name": "Sheet", "width": 8, "height": 8})).unwrap();
        let mut objects = Vec::new();
        for name in ["Star", "Moon"] {
            activate(&mut s, 0);
            s.execute("layer.new.layer", json!({"name": name})).unwrap();
            s.execute("edit.fill", json!({"color": {"rgb": "#ff0000"}})).unwrap();
            objects.push(s.execute("layer.objectLayers.convertToObjectLayer", json!({})).unwrap()["layer"].as_u64().unwrap());
        }
        for (i, layer) in objects.iter().enumerate() {
            activate(&mut s, 0);
            s.execute("layer.objectLayers.editContents", json!({"layer": layer})).unwrap();
            cover(&mut s, i + 1, "#0000ff");
        }
        assert_eq!(names(&s), ["Sheet", "Star.kphoto", "Moon.kphoto"]);
        activate(&mut s, 0);
        s.execute("layer.delete", json!({"layer": objects[gone]})).unwrap();
        stays_open(&mut s, gone + 1, "the layer was deleted");
        assert_eq!(object(&s, 0, objects[1 - gone]), RED);
        assert!(s.undo());
        s.execute("file.closeOthers", json!({"document": 0})).unwrap();
        assert_eq!((names(&s), objects.iter().map(|layer| object(&s, 0, *layer)).collect::<Vec<_>>()), (vec!["Sheet".to_string()], vec![BLUE; 2]));
    }
}

#[test]
fn changed_contents_whose_layer_is_gone_stay_open() {
    let mut s = sheet_card_badge();
    cover(&mut s, 2, "#0000ff");
    activate(&mut s, 0);
    let card = s.active().unwrap().doc.layers[1].id.0;
    s.execute("layer.delete", json!({"layer": card})).unwrap();
    // Those of Badge would go into Card, which has lost its layer.
    let why = "they go into document 1 (\"Card.kphoto\"), which closes too and cannot be saved into its own: the layer was deleted";
    refused(&mut s, "file.closeOthers", json!({"document": 0}), 2, why);
    s.execute("file.close", json!({"document": 2})).unwrap();
    stays_open(&mut s, 1, "the layer was deleted");
    // With its layer back, the contents go into it and the document closes.
    activate(&mut s, 0);
    assert!(s.undo());
    s.execute("file.close", json!({"document": 1})).unwrap();
    assert_eq!((names(&s), middle(&s, 0)), (vec!["Sheet".to_string()], BLUE));
}

#[test]
fn changed_contents_of_a_locked_layer_stay_open() {
    for group in [false, true] {
        let mut s = sheet_card_badge();
        s.execute("file.close", json!({"document": 2})).unwrap();
        cover(&mut s, 1, "#0000ff");
        activate(&mut s, 0);
        let mut layer = s.active().unwrap().doc.layers[1].id.0;
        if group {
            layer = s.execute("layer.new.groupFromLayers", json!({"layer": layer})).unwrap()["layer"].as_u64().unwrap();
        }
        for lock in ["pixels", "all"] {
            s.execute("layer.setProps", json!({"layer": layer, "locks": {lock: true}})).unwrap();
            stays_open(&mut s, 1, "the layer \"Card\" of document 0 (\"Sheet\"), or a group it is in, is locked");
            s.execute("layer.setProps", json!({"layer": layer, "locks": {lock: false}})).unwrap();
        }
        // One locked in its place takes other contents.
        s.execute("layer.setProps", json!({"layer": layer, "locks": {"position": true}})).unwrap();
        s.execute("file.close", json!({"document": 1})).unwrap();
        assert_eq!((names(&s), middle(&s, 0)), (vec!["Sheet".to_string()], BLUE), "group {group}");
    }
}

#[test]
fn changed_contents_whose_document_is_closed_stay_open_until_the_changes_are_undone() {
    let mut s = sheet_card_badge();
    s.execute("file.close", json!({"document": 2})).unwrap();
    cover(&mut s, 1, "#0000ff");
    let sheet = (*s.documents()[0].doc).clone();
    s.execute("file.close", json!({"document": 0})).unwrap();
    refused(&mut s, "file.close", json!({}), 0, "the document of the layer was closed");
    assert!(s.close(0).is_none());
    assert!(!s.is_enabled("layer.objectLayers.saveContents"));
    assert_eq!((names(&s), middle(&s, 0)), (vec!["Card.kphoto".to_string()], BLUE));
    // One opened under the id of the closed one is not taken for it.
    let id = sheet.id;
    s.add_document(sheet, None);
    assert_eq!(s.documents()[1].doc.id, id);
    refused(&mut s, "file.close", json!({"document": 0}), 0, "the document of the layer was closed");
    activate(&mut s, 0);
    while s.active().unwrap().is_dirty() {
        assert!(s.undo());
    }
    assert!(s.close(0).is_some());
    assert_eq!((names(&s), middle(&s, 0)), (vec!["Sheet".to_string()], RED));
}

/// A selection is no change of the contents: with their layer gone, they close, whether or not it is undone. They
/// always did: this guards it.
#[test]
fn contents_that_only_had_a_selection_close_without_their_layer() {
    for undone in [false, true] {
        let mut s = sheet_card_badge();
        s.execute("file.close", json!({"document": 0})).unwrap();
        assert_eq!(names(&s), ["Card.kphoto", "Badge.kphoto"]);
        activate(&mut s, 0);
        s.execute("select.rect", json!({"x": 0, "y": 0, "width": 4, "height": 4})).unwrap();
        assert!(s.active().unwrap().is_dirty());
        if undone {
            assert!(s.undo());
        }
        s.execute("file.close", json!({"document": 0})).unwrap();
        assert_eq!(names(&s), ["Badge.kphoto"], "undone {undone}");
    }
}

#[test]
fn close_documents_takes_each_document_once() {
    let (mut s, ids) = session_with_documents(3);
    assert!(s.close_documents(&[1, 0, 1]).unwrap_err().to_string().contains("document 1 is listed more than once"));
    assert!(s.close_documents(&[0, 3]).is_err());
    assert_eq!(document_ids(&s), ids);
    s.close_documents(&[0, 2]).unwrap();
    assert_eq!(document_ids(&s), [ids[1]]);
}

/// The document of their layer closes with them, unasked. It always did: this guards it.
#[test]
fn close_all_closes_changed_contents_too() {
    let mut s = sheet_card_badge();
    cover(&mut s, 2, "#0000ff");
    activate(&mut s, 1);
    let badge = first_layer(&s);
    s.execute("layer.new.layer", json!({})).unwrap();
    s.execute("layer.delete", json!({"layer": badge})).unwrap();
    s.execute("file.closeAll", json!({})).unwrap();
    assert!(s.documents().is_empty());
}

/// Split Channels and Merge Channels save the changed contents they close into their layer. Those whose layer is
/// gone stay open, and nothing is split or merged.
#[test]
fn contents_whose_channels_are_split_or_merged_are_saved_or_stay_open() {
    let delete_card = |s: &mut Session| {
        activate(s, 0);
        let card = s.active().unwrap().doc.layers[1].id.0;
        s.execute("layer.delete", json!({"layer": card})).unwrap();
        activate(s, 1);
    };
    for gone in [false, true] {
        let mut s = sheet_card_badge();
        s.execute("file.close", json!({"document": 2})).unwrap();
        cover(&mut s, 1, "#0000ff");
        if gone {
            delete_card(&mut s);
            refused(&mut s, "channel.split", json!({}), 1, "the layer was deleted");
            assert_eq!(names(&s), ["Sheet", "Card.kphoto"]);
            // It splits without closing.
            s.execute("channel.split", json!({"closeOriginal": false})).unwrap();
            assert_eq!(names(&s), ["Sheet", "Card.kphoto", "Card.kphoto_R", "Card.kphoto_G", "Card.kphoto_B"]);
        } else {
            s.execute("channel.split", json!({})).unwrap();
            assert_eq!(names(&s), ["Sheet", "Card.kphoto_R", "Card.kphoto_G", "Card.kphoto_B"]);
            assert_eq!(middle(&s, 0), BLUE);
        }

        let gray = |s: &mut Session, name: &str| {
            let page = json!({"name": name, "width": 8, "height": 8, "background": "white", "mode": "grayscale"});
            s.execute("file.new", page).unwrap();
        };
        let mut s = Session::new();
        gray(&mut s, "Sheet");
        s.execute("layer.new.layer", json!({"name": "Card"})).unwrap();
        s.execute("edit.fill", json!({"color": {"rgb": "#ffffff"}})).unwrap();
        s.execute("layer.objectLayers.convertToObjectLayer", json!({})).unwrap();
        s.execute("layer.objectLayers.editContents", json!({})).unwrap();
        cover(&mut s, 1, "#000000");
        gray(&mut s, "Green");
        gray(&mut s, "Blue");
        // The document of the layer is one of those merged.
        let with_sheet = json!({"mode": "rgb", "documents": [0, 1, 2], "name": "Merged"});
        refused(&mut s, "channel.merge", with_sheet, 1, "document 0 (\"Sheet\"), which has the layer, closes too");
        let merge = json!({"mode": "rgb", "documents": [1, 2, 3], "name": "Merged"});
        if gone {
            delete_card(&mut s);
            refused(&mut s, "channel.merge", merge, 1, "the layer was deleted");
        } else {
            s.execute("channel.merge", merge).unwrap();
            assert_eq!(names(&s), ["Sheet", "Merged"]);
            assert_eq!(middle(&s, 0), [0.0; 3]);
        }
    }
}
