use std::collections::BTreeSet;

use serde_json::json;

use super::*;
use crate::trial::Trial;

/// A 600 x 400 picture as a file opens it: pixels, and no edit yet.
fn opened() -> Session {
    let mut s = Session::new();
    s.execute("file.new", json!({ "width": 600, "height": 400 })).unwrap();
    s.execute("filter.noise.addNoise", json!({ "amount": 0.3, "seed": 3 })).unwrap();
    s.execute("edit.fill", json!({ "color": {"rgb": "#335577"}, "opacity": 0.4 })).unwrap();
    let doc = s.active().unwrap().doc.clone();
    let mut fresh = Session::new();
    fresh.execute("file.new", json!({ "width": 600, "height": 400 })).unwrap();
    let state = fresh.active_mut().unwrap();
    state.doc = doc.clone();
    state.synced = doc;
    state.kdm = None;
    fresh
}

fn stored(s: &mut Session) -> BTreeSet<String> {
    s.blobs().unwrap().0.keys().cloned().collect()
}

#[test]
fn what_is_encoded_ahead_is_stored_as_it_would_have_been() {
    let blur = [("filter.blur.gaussianBlur".to_owned(), json!({ "radius": 6 }))];
    let mut plain = opened();
    plain.execute(&blur[0].0, blur[0].1.clone()).unwrap();
    let mut s = opened();
    let doc = s.active().unwrap().doc.clone();
    // The picture's six tiles, then the six the shown blur makes of them.
    let shown = s.try_out(&doc, Trial::EXACT, &blur).unwrap();
    let mut ahead = s.to_record(Some(&shown));
    assert_eq!(ahead.waiting.len(), 12);
    assert!(ahead.encode(5));
    assert!(ahead.encode(5));
    assert!(!ahead.encode(5), "none are left");
    s.execute(&blur[0].0, blur[0].1.clone()).unwrap();
    assert_eq!(stored(&mut s), stored(&mut plain));
    // The edit is recorded: nothing is left to do for it, nor for the document it leaves.
    assert_eq!(s.to_record(None).waiting.len(), 0);
}

#[test]
fn only_what_the_next_edit_changes_is_encoded_once_the_image_is_recorded() {
    let mut s = opened();
    s.execute("layer.new.layer", json!({})).unwrap();
    s.execute("select.rect", json!({ "x": 10, "y": 10, "width": 100, "height": 100 })).unwrap();
    let doc = s.active().unwrap().doc.clone();
    let shown = s.try_out(&doc, Trial::EXACT, &[("edit.fill".to_owned(), json!({ "color": {"rgb": "#ff0000"} }))]).unwrap();
    assert_eq!(s.to_record(Some(&shown)).waiting.len(), 1, "one tile of the new layer");
}

#[test]
fn a_document_that_is_never_recorded_has_nothing_to_encode() {
    let mut s = opened();
    s.active_mut().unwrap().kdm_blocked = true;
    assert_eq!(s.to_record(None).waiting.len(), 0);
}
