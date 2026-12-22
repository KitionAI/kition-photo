//! What the readers of a `.kphoto` file refuse in the place of the file's content (kition-sdk data
//! model 7.4, C10): a host's snapshot, which is the content with the `version` of a line of changes
//! the file does not hold.
#![allow(clippy::unwrap_used, clippy::expect_used)]

use kition_photo_engine::Session;
use kition_photo_engine::kdm_model::{self, PhotoSession, kphoto};
use kition_photo_engine::kition_photo_bridge::{comment_count, embedded_bundle, embedded_kdm_state, replace_kdm_state};
use kition_photo_format::{Container, read, write};

#[test]
fn a_file_holding_a_hosts_snapshot_is_refused() {
    let file = std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"), "/../../../conformance/basic.kphoto")).unwrap();
    let parts = read(&file).unwrap();
    let holding = |content: Vec<u8>| write(&Container { content, ..parts.clone() }).unwrap();
    // The control: the same container with the file's own content opens.
    let own = holding(parts.content.clone());
    assert!(Session::new().open_file("Basic.kphoto", &own).is_ok());
    assert!(embedded_kdm_state(&own).is_ok() && embedded_bundle(&own).unwrap().is_some() && comment_count(&own).is_ok());

    let snapshot = kphoto::open(&file).unwrap().session.snapshot().unwrap();
    let mut keys: serde_json::Map<String, serde_json::Value> = serde_json::from_slice(&snapshot).unwrap();
    let version = keys.remove("version").expect("a snapshot holds its version");
    keys.insert("version".into(), version);
    for held in [snapshot.clone(), serde_json::to_vec(&keys).unwrap()] {
        assert!(PhotoSession::open_stored_with_file(&snapshot, &held, Default::default(), false).is_err(), "taken into a stored state");
        let bytes = holding(held);
        for refusal in [
            Session::new().open_file("Basic.kphoto", &bytes).err().map(|error| error.to_string()),
            embedded_kdm_state(&bytes).err().map(|error| error.to_string()),
        ] {
            let refusal = refusal.expect("a snapshot is not a file's content");
            // The engine names what it was reading before the code.
            assert!(refusal.contains("damaged: "), "{refusal}");
        }
        let refusal = kphoto::open(&bytes).err().expect("a snapshot is not a file's content").to_string();
        assert!(refusal.starts_with("damaged: "), "{refusal}");
        assert!(embedded_bundle(&bytes).unwrap().is_none());
        assert!(comment_count(&bytes).is_err());
    }
    // A stored state is a snapshot, and a fork writes the document of one.
    assert!(kdm_model::kdm_state_matches(&snapshot));
    let forked = replace_kdm_state(&file, &snapshot).unwrap();
    assert!(Session::new().open_file("Fork.kphoto", &forked).is_ok());
}
