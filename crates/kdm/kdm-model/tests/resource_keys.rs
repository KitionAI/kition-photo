//! A document's resource keys (a channel's, a saved path's, a comment thread's, a guide's) survive
//! a `.kphoto` save, and a guide is stored at its scalar position.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]

use kition_photo_color::{ColorMode, PixelFormat, SampleType};
use kition_photo_doc::{AlphaChannel, Document, Guide, NamedPath, Size};
use kition_photo_raster::Surface;

#[test]
fn resource_keys_survive_native_saves() {
    let mut doc = Document::with_background("keys", Size::new(16, 16), ColorMode::Rgb, SampleType::U8, kition_photo_color::Color::WHITE);
    doc.channels.push(AlphaChannel::new("Alpha", Surface::new(PixelFormat::GRAY8)));
    doc.paths.push(NamedPath { name: "Path".to_owned(), ..Default::default() });
    let note = kition_photo_io::annotations_map::Annotation { text: "Note".to_owned(), ..Default::default() };
    doc.comments = kition_photo_io::annotations_map::threads_of_notes(&[note]);
    doc.guides.vertical.push(Guide::new(5.0));
    let keys = |doc: &Document| {
        vec![doc.channels[0].key.clone(), doc.paths[0].key.clone(), Some(doc.comments[0].id.clone()), doc.guides.vertical[0].key.clone()]
    };
    assert!(keys(&doc).iter().all(Option::is_some));
    let native = kdm_model::kphoto::save(&doc, None).unwrap();
    let content: serde_json::Value = serde_json::from_slice(&kition_photo_format::read(&native).unwrap().content).unwrap();
    let guides = &content["objects"]["image"]["guides"];
    assert!(guides.as_object().unwrap().values().any(|guide| guide["position"] == 5.0), "native guide coordinates remain scalar values: {guides}");
    assert_eq!(keys(&kdm_model::kphoto::open_document(&native).unwrap()), keys(&doc));
}
