//! Notes (`Anno`, the document's comment threads) and the measurement scale (resource 1074)
//! through PSD: verbatim while unchanged, regenerated after edits.

#[cfg(feature = "corpus")]
use std::path::PathBuf;

use kition_photo_color::{ColorMode, SampleType};
use kition_photo_doc::{CommentThread, Document, MeasurementScale};
use kition_photo_geom::Size;
use kition_photo_io::annotations_map::{Annotation, MEASUREMENT_SCALE, threads_of_notes};
use kition_photo_io::{ExportOptions, export, import};
use kition_photo_psd::PsdFile;

#[cfg(feature = "corpus")]
fn corpus(rel: &str) -> Vec<u8> {
    let p = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../corpus/psd").join(rel);
    std::fs::read(&p).unwrap_or_else(|e| panic!("{}: {e}: run `cargo xtask corpus --all`", p.display()))
}

/// A thread of one comment, as a note with these fields opens.
fn note(note: Annotation) -> CommentThread {
    threads_of_notes(&[note]).remove(0)
}

/// The text of each thread's first comment.
#[cfg(feature = "corpus")]
fn bodies(doc: &Document) -> Vec<&str> {
    doc.comments.iter().map(|thread| thread.comments[0].body.as_str()).collect()
}

fn to_psd(doc: &Document) -> Vec<u8> {
    export(doc, "x.psd", &ExportOptions::default()).expect("export").bytes
}

#[cfg(feature = "corpus")]
#[test]
fn corpus_notes_import_and_verbatim_export() {
    let bytes = corpus("ag-psd/read-write/annotations/src.psd");
    let src = PsdFile::from_bytes(&bytes).unwrap();
    let mut doc = import("src.psd", &bytes).unwrap().document;
    assert_eq!(doc.comments.len(), 2);
    assert!(bodies(&doc).contains(&"open note"), "{:?}", bodies(&doc));
    let out = to_psd(&doc);
    let f = PsdFile::from_bytes(&out).unwrap();
    assert_eq!(f.global_block(b"Anno").unwrap().data, src.global_block(b"Anno").unwrap().data);
    // Saved and opened again, each thread keeps its id.
    let again = import("x.psd", &out).unwrap().document;
    assert_eq!(again.comments.iter().map(|t| &t.id).collect::<Vec<_>>(), doc.comments.iter().map(|t| &t.id).collect::<Vec<_>>());

    // Edit a comment: the block is regenerated and reads back with the change.
    let edited = doc.comments.iter().position(|t| t.comments[0].body != "open note").unwrap();
    doc.comments[edited].comments[0].body = "changed".into();
    doc.comments.push(note(Annotation { author: "agent".into(), text: "third".into(), position: [5.0, 6.0], ..Default::default() }));
    let back = import("x.psd", &to_psd(&doc)).unwrap().document;
    assert_eq!(back.comments.len(), 3);
    assert!(bodies(&back).contains(&"changed"), "{:?}", bodies(&back));
    let third = back.comments.iter().find(|t| t.comments[0].body == "third").unwrap();
    assert_eq!(third.anchor.point, [5.0, 6.0]);
    assert_eq!(third.id, doc.comments[2].id);
    // Deleting every thread drops the block.
    doc.comments.clear();
    let f = PsdFile::from_bytes(&to_psd(&doc)).unwrap();
    assert!(f.global_block(b"Anno").is_none());
}

#[test]
fn measurement_scale_roundtrips_through_psd() {
    for depth in [SampleType::U8, SampleType::U16, SampleType::F32] {
        let mut doc = Document::with_background("m", Size::new(16, 8), ColorMode::Rgb, depth, kition_photo_color::Color::rgb(1.0, 1.0, 1.0));
        let f = PsdFile::from_bytes(&to_psd(&doc)).unwrap();
        assert!(f.resource(MEASUREMENT_SCALE).is_none());
        doc.measurement.scale = MeasurementScale { pixel_length: 120.0, logical_length: 3.0, units: "cm".into() };
        doc.comments.push(note(Annotation { text: "n".into(), ..Default::default() }));
        let back = import("x.psd", &to_psd(&doc)).unwrap().document;
        assert_eq!(back.measurement.scale, doc.measurement.scale);
        assert_eq!(back.comments.len(), 1);
        assert_eq!((back.comments[0].comments[0].body.as_str(), back.comments[0].anchor.point), ("n", [0.0, 0.0]));
        // Unchanged → the preserved resource is written byte-exact (once).
        let again = PsdFile::from_bytes(&to_psd(&back)).unwrap();
        assert_eq!(again.resources.iter().filter(|r| r.id == MEASUREMENT_SCALE).count(), 1);
    }
}

/// A PSD `Anno` block with one text note whose icon rectangle is `[top, left, 0, 0]` and whose
/// popup is all zeros.
fn anno_with_icon(top: i32, left: i32) -> Vec<u8> {
    let mut entry = Vec::new();
    entry.extend_from_slice(b"txtA");
    entry.push(1); // open
    entry.push(0x1C); // flags
    entry.extend_from_slice(&1u16.to_be_bytes()); // optional blocks
    for v in [top, left, 0, 0] {
        entry.extend_from_slice(&v.to_be_bytes()); // icon: top, left, bottom, right
    }
    for v in [0i32; 4] {
        entry.extend_from_slice(&v.to_be_bytes()); // popup
    }
    entry.extend_from_slice(&0u16.to_be_bytes()); // colour space: RGB
    for _ in 0..4 {
        entry.extend_from_slice(&0u16.to_be_bytes());
    }
    entry.extend_from_slice(&[0u8, 0]); // author: empty Pascal string
    entry.extend_from_slice(&[0u8, 0]); // name
    entry.extend_from_slice(&[0u8, 0]); // modification date
    let text = [0xFEu8, 0xFF, 0x00, b'A']; // UTF-16BE "A"
    entry.extend_from_slice(&((text.len() + 12) as u32).to_be_bytes());
    entry.extend_from_slice(b"txtC");
    entry.extend_from_slice(&(text.len() as u32).to_be_bytes());
    entry.extend_from_slice(&text);
    let mut out = Vec::new();
    out.extend_from_slice(&2u16.to_be_bytes());
    out.extend_from_slice(&1u16.to_be_bytes());
    out.extend_from_slice(&1u32.to_be_bytes()); // one annotation
    out.extend_from_slice(&((entry.len() + 4) as u32).to_be_bytes());
    out.extend_from_slice(&entry);
    out
}

fn psd_with_anno(anno: Vec<u8>) -> Vec<u8> {
    let mut doc = Document::new("notes", Size::new(16, 16), ColorMode::Rgb, SampleType::U8);
    doc.layers.push(kition_photo_doc::Layer::raster("Background", doc.pixel_format()));
    let mut file = PsdFile::from_bytes(&to_psd(&doc)).unwrap();
    let mut tb = kition_photo_psd::TaggedBlock::new(*b"Anno", anno.clone());
    tb.padding = Some(vec![0; (4 - anno.len() % 4) % 4]);
    file.global_blocks.push(tb);
    file.to_bytes().unwrap()
}

/// Icon rectangle `[top, left, bottom, right]` of the first note in the exported `Anno` block.
fn exported_icon(doc: &Document) -> [i32; 4] {
    let f = PsdFile::from_bytes(&to_psd(doc)).unwrap();
    let d = &f.global_block(b"Anno").unwrap().data;
    // header (2 + 2 + 4), entry length (4), `txtA` (4), open (1), flags (1), optional (2).
    let mut out = [0i32; 4];
    for (i, v) in out.iter_mut().enumerate() {
        let at = 20 + i * 4;
        *v = i32::from_be_bytes(d[at..at + 4].try_into().unwrap());
    }
    out
}

/// A note whose stored icon top sits near `i32::MAX` imported fine and then
/// overflowed `y + 20` on every PSD save (a panic in debug, a wrapped coordinate in release). The
/// far edge saturates instead, so the note survives a round trip with representable geometry.
#[test]
fn a_note_icon_near_i32_max_saves_with_representable_geometry() {
    for (top, left) in [(i32::MAX - 5, 0), (0, i32::MAX - 3), (i32::MIN, i32::MIN)] {
        let imp = import("notes.psd", &psd_with_anno(anno_with_icon(top, left))).expect("import");
        assert_eq!(imp.document.comments[0].anchor.point, [f64::from(left), f64::from(top)]);
        let icon = exported_icon(&imp.document);
        assert_eq!(icon, [top, left, top.saturating_add(20), left.saturating_add(16)], "{top},{left}");
        let back = import("notes.psd", &to_psd(&imp.document)).unwrap().document;
        assert_eq!((back.comments[0].comments[0].body.as_str(), back.comments[0].anchor.point), ("A", [f64::from(left), f64::from(top)]));
    }
    // The same through the model: a position a command could set beyond i32 saturates, NaN is 0.
    let mut doc = Document::new("notes", Size::new(16, 16), ColorMode::Rgb, SampleType::U8);
    doc.comments.push(note(Annotation { text: "far".into(), position: [1e300, f64::INFINITY], ..Default::default() }));
    assert_eq!(exported_icon(&doc), [i32::MAX, i32::MAX, i32::MAX, i32::MAX]);
    doc.comments[0].anchor.point = [f64::NAN, -1e300];
    assert_eq!(exported_icon(&doc), [i32::MIN, 0, i32::MIN + 20, 16]);
    // Control: an ordinary note is unchanged.
    doc.comments[0].anchor.point = [42.0, 28.0];
    assert_eq!(exported_icon(&doc), [28, 42, 48, 58]);
    let back = import("x.psd", &to_psd(&doc)).unwrap().document;
    assert_eq!(back.comments[0].anchor.point, [42.0, 28.0]);
}

/// An `Anno` block the reader rejects opened as "no notes" without a word, and the
/// next save deleted it. It now opens with a warning and is written back byte for byte.
#[test]
fn an_unreadable_anno_block_warns_and_survives_a_save() {
    // The block declares two annotations but holds one.
    let mut broken = anno_with_icon(28, 42);
    broken[4..8].copy_from_slice(&2u32.to_be_bytes());
    let imp = import("notes.psd", &psd_with_anno(broken.clone())).expect("import");
    assert!(imp.document.comments.is_empty());
    assert!(imp.warnings.iter().any(|w| w.contains("Anno")), "{:?}", imp.warnings);
    let f = PsdFile::from_bytes(&to_psd(&imp.document)).unwrap();
    assert_eq!(f.global_block(b"Anno").expect("Anno block kept").data, broken);
    // Control: the intact block reads with no warning.
    let ok = import("notes.psd", &psd_with_anno(anno_with_icon(28, 42))).expect("import");
    assert_eq!(ok.document.comments.len(), 1);
    assert!(!ok.warnings.iter().any(|w| w.contains("Anno")));
}
