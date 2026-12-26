//! A file whose first bytes are good and whose rest is damaged or missing is not read whole.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing, clippy::panic)]

mod common;

use common::raster;
use kition_photo_color::{ColorMode, SampleType};
use kition_photo_doc::Document;
use kition_photo_geom::Size;
use kition_photo_io::{export, import, reads_whole};
use kition_photo_psd::{Compression, LayerSpec, PixelData, PsdBuilder};

fn picture() -> Document {
    let mut doc = Document::new("mark", Size::new(96, 64), ColorMode::Rgb, SampleType::U8);
    doc.layers.push(raster("Background", doc.pixel_format(), doc.bounds(), 3, false));
    doc
}

#[test]
fn a_picture_that_ends_early_is_not_read_whole() {
    for name in ["mark.png", "mark.jpg", "mark.tif", "mark.psd"] {
        let bytes = export(&picture(), name, &Default::default()).unwrap().bytes;
        assert!(reads_whole(name, &bytes, None), "the control: {name} is good");
        // A PSD ends with its picture as one, which nobody needs who has its layers.
        let end = if name == "mark.psd" { bytes.len() / 3 } else { bytes.len() * 2 / 3 };
        assert!(!reads_whole(name, &bytes[..end], None), "{end} of {} bytes of {name}", bytes.len());
    }
    // Such a JPEG opens, the rest of it grey: opening it is not the same as having read it.
    let bytes = export(&picture(), "mark.jpg", &Default::default()).unwrap().bytes;
    assert!(import("mark.jpg", &bytes[..bytes.len() * 2 / 3]).unwrap().damaged);
}

#[test]
fn a_file_with_a_damaged_layer_is_not_read_whole() {
    let file = |damaged: bool| {
        let mut b = PsdBuilder::new(4, 4).compression(Compression::Rle);
        b.push_layer(LayerSpec::new("Mark", 0, 0, 4, 4, PixelData::Rgba8(vec![200; 64])));
        let mut file = b.build().unwrap();
        if damaged {
            file.layers_mut()[0].channels.iter_mut().find(|channel| channel.id == 0).unwrap().data.truncate(1);
        }
        file.to_bytes().unwrap()
    };
    assert!(reads_whole("mark.psd", &file(false), None), "the control");
    assert!(import("mark.psd", &file(true)).is_ok(), "the control: it opens, with the layer empty");
    assert!(!reads_whole("mark.psd", &file(true), None));
}

#[test]
fn a_file_of_no_known_kind_is_not_read_whole() {
    assert!(!reads_whole("mark.xyz", b"a drawing of another program", None));
}
