//! The `.kphoto` file's parts as `kition-container` writes them for Photo's format: the content
//! entry (`content.json`, the image's KDM state content) is DEFLATE at a fixed level, so the same
//! content saves the same bytes and a large content stays small.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]

use kition_photo_format::{Container, Meta, read, write};

fn file(content: &[u8]) -> Container {
    Container { meta: Meta { kdm: 1, schema_version: 1, doc_id: "doc".into(), ..Meta::default() }, content: content.to_vec(), extra: Vec::new() }
}

#[test]
fn the_content_entry_is_deflated_at_a_fixed_level() {
    let content = br#"{"kdm":1,"kit":"kit.photo","objects":{}}"#.repeat(64);
    let bytes = write(&file(&content)).unwrap();
    assert_eq!(bytes, write(&file(&content)).unwrap(), "the same content, the same bytes");
    assert_eq!(read(&bytes).unwrap().content, content);
    let empty = write(&file(b"")).unwrap().len();
    assert!(bytes.len() - empty < content.len() / 4, "the entry is compressed: {} bytes for {}", bytes.len() - empty, content.len());
}
