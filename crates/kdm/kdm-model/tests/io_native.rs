//! `kition-photo-io` with the `.kphoto` reader and writer passed in ([`kdm_model::kphoto::NATIVE`]):
//! what io imports (an SVG, a PNG with text, a document with XMP) survives a `.kphoto` save and
//! open. These steps were io's own tests; io sits below the document model and cannot open a
//! `.kphoto` alone.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing, clippy::unreachable)]

use kition_photo_codecs::{ChannelLayout, EncodeOptions, Format, Image, SampleType as CodecSample, decode, encode};
use kition_photo_color::{ColorMode, SampleType};
use kition_photo_doc::{Document, Layer, LayerContent, Size};
use kition_photo_io::{ExportOptions, ImportResult, XmpEmbed, export, import, import_native};
use kition_photo_raster::Surface;

fn options() -> ExportOptions {
    ExportOptions { native: Some(&kdm_model::kphoto::NATIVE), ..ExportOptions::default() }
}

fn open_native(name: &str, bytes: &[u8]) -> ImportResult {
    import_native(name, bytes, &kition_photo_raster::Interrupt::NONE, Some(&kdm_model::kphoto::NATIVE)).unwrap()
}

const NS: &str = "xmlns=\"http://www.w3.org/2000/svg\"";

#[test]
fn an_svg_round_trips_through_kition_photo_as_shapes() {
    let svg = format!(
        "<svg {NS} width=\"50\" height=\"50\"><rect id=\"a\" width=\"25\" height=\"25\" fill=\"#123456\"/><circle cx=\"37\" cy=\"37\" r=\"10\" fill=\"#abcdef\"/></svg>"
    );
    let r = import("drawing.svg", svg.as_bytes()).unwrap();
    let saved = export(&r.document, "x.kphoto", &options()).unwrap();
    let back = open_native("x.kphoto", &saved.bytes).document;
    assert_eq!(back.layers.len(), 2);
    assert!(back.layers.iter().all(|l| matches!(l.content, LayerContent::Shape(_))));
    // The shapes as drawn: their paths, fills and strokes (the KDM state holds no rendered
    // appearance, which the engine draws again on open).
    for (layer, original) in back.layers.iter().zip(&r.document.layers) {
        let (LayerContent::Shape(shape), LayerContent::Shape(before)) = (&layer.content, &original.content) else { unreachable!() };
        assert_eq!((&shape.path, &shape.fill, &shape.stroke), (&before.path, &before.fill, &before.stroke));
    }
}

const XMP: &str = "<x:xmpmeta xmlns:x=\"adobe:ns:meta/\"><rdf:RDF>\
<photoshop:DocumentAncestors><rdf:Bag><rdf:li>xmp.did:11111111-2222-3333-4444-555555555555</rdf:li></rdf:Bag></photoshop:DocumentAncestors>\
<photoshop:TextLayers><rdf:Bag><rdf:li>Secret campaign copy</rdf:li></rdf:Bag></photoshop:TextLayers>\
</rdf:RDF></x:xmpmeta>";

fn doc_with_xmp() -> Document {
    let mut d = Document::new("x", Size::new(8, 6), ColorMode::Rgb, SampleType::U8);
    let mut s = Surface::new(d.pixel_format());
    s.fill_rect(kition_photo_geom::Rect::new(0, 0, 8, 6), &[0.5, 0.4, 0.3, 1.0]);
    d.layers.push(Layer::new("flat", LayerContent::Raster(s)));
    d.metadata.xmp = Some(XMP.to_string());
    d
}

/// The image's XMP, a package's assets included (the XMP is an asset of the image).
fn keeps_xmp(bytes: &[u8]) -> bool {
    let file = kition_photo_format::read(bytes).unwrap();
    let mut all = file.content;
    for (_, data) in file.extra {
        all.extend(data);
    }
    let s = String::from_utf8_lossy(&all);
    s.contains("x:xmpmeta") || s.contains("DocumentAncestors") || s.contains("Secret campaign copy")
}

#[test]
fn layered_saves_keep_the_xmp_whatever_the_option() {
    for xmp in [XmpEmbed::All, XmpEmbed::None] {
        let kphoto = export(&doc_with_xmp(), "out.kphoto", &ExportOptions { xmp, ..options() }).expect("kphoto");
        assert!(keeps_xmp(&kphoto.bytes), ".kphoto always keeps the document XMP");
        assert_eq!(open_native("out.kphoto", &kphoto.bytes).document.metadata.xmp.as_deref(), Some(XMP));
    }
}

fn source(sample: CodecSample) -> Image {
    let mut image = Image::from_u8(1, 1, ChannelLayout::Rgb, vec![31, 127, 223]).unwrap().convert(ChannelLayout::Rgb, sample);
    image.meta.text = vec![
        ("Creation Time".into(), "Fri, 09 Oct 2026 07:00:00 GMT".into()),
        ("Author".into(), "Synthetic author".into()),
        ("Description".into(), "Synthetic description é".into()),
        ("Title".into(), "Unicode 雪".into()),
        ("Comment".into(), "first".into()),
        ("Comment".into(), "second".into()),
    ];
    image.meta.xmp = Some("<x:xmpmeta xmlns:x='adobe:ns:meta/'/>".into());
    image
}

#[test]
fn png_text_survives_native_and_png_saves_at_both_depths() {
    for sample in [CodecSample::U8, CodecSample::U16] {
        let image = source(sample);
        let png = encode(&image, Format::Png, &EncodeOptions::default()).unwrap();
        let original = decode(&png).unwrap();
        let opened = import("synthetic.png", &png).unwrap();
        assert!(opened.warnings.is_empty(), "{:?}", opened.warnings);
        let native = export(&opened.document, "kphoto", &options()).unwrap();
        let reopened = open_native("synthetic.kphoto", &native.bytes);
        let saved = export(&reopened.document, "png", &ExportOptions::default()).unwrap();
        assert!(saved.warnings.is_empty(), "{:?}", saved.warnings);
        let back = decode(&saved.bytes).unwrap();
        assert_eq!(back.meta.text, original.meta.text, "duplicates and Unicode must survive");
        assert_eq!(back.meta.xmp, original.meta.xmp);
        assert_eq!(back.sample_type(), sample);
        let back = back.convert(original.layout(), sample);
        assert_eq!(back.data(), original.data(), "pixels must not change");
    }
}
