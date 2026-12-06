use kition_photo_color::{ColorMode, PixelFormat, SampleType};
use kition_photo_doc::{AlphaChannel, Document, Guide, NamedPath, Size};
use kition_photo_io::{ExportOptions, export, import};
use kition_photo_psd::PsdFile;
use kition_photo_raster::Surface;

#[test]
fn resource_keys_survive_psd_saves_and_foreign_edits_invalidate_them() {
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
    // Through `.kphoto`, which the kit's document model reads and writes:
    // `crates/kdm/kdm-model/tests/resource_keys.rs`.
    let bytes = export(&doc, "keys.psd", &ExportOptions::default()).unwrap().bytes;
    let back = import("keys.psd", &bytes).unwrap().document;
    assert_eq!(keys(&back), keys(&doc));
    let mut foreign = PsdFile::from_bytes(&bytes).unwrap();
    foreign.resources.iter_mut().find(|r| r.id == 1032).unwrap().data[19] ^= 32;
    let changed = import("foreign.psd", &foreign.to_bytes().unwrap()).unwrap().document;
    // A thread always has an id: the foreign file's note opens as a thread under a new one.
    assert_eq!(keys(&changed)[..2], [None, None]);
    assert_eq!(keys(&changed)[3], None);
    assert!(keys(&changed)[2].is_some() && keys(&changed)[2] != keys(&doc)[2]);
}
