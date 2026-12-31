//! An object layer whose source file is not on this computer: the PSD holds the picture it had, and
//! the image keeps showing it. A `.kphoto` keeps an object's source and draws it on opening, so it
//! cannot hold that picture: it is not written with the layer empty in its place.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing, clippy::panic)]

use kition_kit::KitDocument;
use kition_photo_engine::Session;
use kition_photo_engine::doc::{Affine, Document, Layer, LayerContent, Rect, SmartSource};
use kition_photo_engine::object_layer_cmds;
use kition_photo_kit::PhotoDocument;
use serde_json::json;

const FILE: &str = "poster.psd";

/// A PSD with the object layer "Logo", a red square whose source is a file outside the PSD that is
/// not here.
fn psd() -> Vec<u8> {
    let mut bytes = embedded();
    // Its source is written as embedded data (`liFD`): made a file outside the PSD (`liFE`).
    let embedded: Vec<usize> = bytes.windows(4).enumerate().filter(|(_, word)| *word == b"liFD").map(|(at, _)| at).collect();
    assert_eq!(embedded.len(), 1);
    bytes[embedded[0]..][..4].copy_from_slice(b"liFE");
    bytes
}

/// The same PSD with the source in it.
fn embedded() -> Vec<u8> {
    kition_photo_io::export(&image(), FILE, &Default::default()).unwrap().bytes
}

/// The image of that PSD.
fn image() -> Document {
    let mut s = Session::new();
    s.execute("file.new", json!({"width": 96, "height": 64, "background": "white"})).unwrap();
    s.execute("layer.new.layer", json!({"name": "Logo"})).unwrap();
    s.execute("select.rect", json!({"x": 8, "y": 8, "width": 32, "height": 24})).unwrap();
    s.execute("edit.fill", json!({"color": {"rgb": "#cc0000"}})).unwrap();
    s.execute("edit.deselectAll", json!({})).unwrap();
    s.execute("layer.objectLayers.convertToObjectLayer", json!({})).unwrap();
    Document::clone(&s.active().unwrap().doc)
}

/// Whether the red square shows, in the bytes of a PSD or in `doc`.
fn shows(bytes: &[u8]) -> bool {
    let doc = kition_photo_io::import(FILE, bytes).unwrap().document;
    let logo = doc.walk().into_iter().find(|(_, _, layer)| layer.name == "Logo").unwrap().2.clone();
    let LayerContent::Smart(object) = &logo.content else { panic!("still an object: {}", logo.content.kind_name()) };
    object.cache.as_ref().is_some_and(|picture| picture.content_bounds() == Rect::new(8, 8, 40, 32))
}

#[test]
fn an_object_whose_file_is_gone_is_not_saved_away_in_a_kition_image() {
    let bytes = psd();
    assert!(shows(&bytes), "the control: the PSD holds the picture");
    let mut doc = PhotoDocument::open(FILE, &bytes).unwrap();
    let refused = doc.bytes_as("poster.kphoto").unwrap_err();
    assert!(refused.contains("\"Logo\""), "{refused}");
    assert!(doc.save(Some("poster.kphoto")).is_err());
    assert!(shows(&doc.save(None).unwrap()), "its own format keeps the picture");
    // Rasterized, the picture is the layer's own pixels.
    let logo = doc.inspect().unwrap()["layers"].as_array().unwrap().iter().find(|layer| layer["name"] == "Logo").unwrap()["id"].clone();
    doc.execute("layer.objectLayers.rasterize", json!({"layer": logo})).unwrap();
    let native = doc.save(Some("poster.kphoto")).unwrap();
    PhotoDocument::open("poster.kphoto", &native).unwrap();
}

/// The host hands back the KDM state it stored for the PSD, which has no picture for the object:
/// the file has it, and the next save writes it again.
#[test]
fn the_picture_stays_when_the_psd_opens_on_its_stored_state() {
    let mut first = PhotoDocument::open(FILE, &psd()).unwrap();
    first.execute("layer.new.layer", json!({"name": "Notes"})).unwrap();
    let bytes = first.save(None).unwrap();
    first.mark_saved();
    let (stored, blobs) = (first.snapshot().unwrap(), first.blobs().unwrap());
    for unchanged in [true, false] {
        let mut opened = PhotoDocument::open_with_kdm_state_keeping(FILE, &bytes, &stored, &blobs, unchanged).unwrap();
        assert!(!opened.dirty(), "nothing to save");
        opened.execute("layer.new.layer", json!({"name": "More"})).unwrap();
        assert!(shows(&opened.save(None).unwrap()), "saved with the picture (file unchanged: {unchanged})");
    }
}

/// The pictures are found in one pass over the layers. Each layer was looked up by a walk of its own
/// over the whole image, so one of some thousand layers took seconds to open on its stored state,
/// and to plan for an agent, with no object in it at all.
#[test]
fn an_image_of_many_layers_is_gone_over_once_for_its_pictures() {
    let mut file = kition_photo_io::import(FILE, &psd()).unwrap().document;
    let format = file.pixel_format();
    let logo = file.layers.pop().unwrap();
    file.layers.push(Layer::group("Marks", vec![logo]));
    file.layers.extend((0..4_000).map(|n| Layer::raster(format!("Layer {n}"), format)));
    let mut s = Session::new();
    s.add_document(file, None);
    let state = s.active_mut().unwrap();
    let file = Document::clone(&state.doc);
    let picture = |doc: &Document| match &doc.layers.iter().find(|layer| layer.name == "Marks").unwrap().children().unwrap()[0] {
        Layer { id, content: LayerContent::Smart(object), .. } => (*id, object.cache.clone()),
        other => panic!("an object: {}", other.name),
    };
    let (logo, drawn) = picture(&file);
    assert!(drawn.is_some(), "the control: the file has the picture");
    let start = std::time::Instant::now();
    assert_eq!(file.walk().len(), file.layers.len() + 1);
    let one_walk = start.elapsed();

    let start = std::time::Instant::now();
    state.keep_rendered(&file);
    assert!(start.elapsed() < one_walk * 400, "nothing to take: {:?}, one walk {one_walk:?}", start.elapsed());

    let LayerContent::Smart(object) = &mut std::sync::Arc::make_mut(&mut state.doc).layer_mut(logo).unwrap().content else { panic!("an object") };
    object.cache = None;
    let start = std::time::Instant::now();
    state.keep_rendered(&file);
    assert!(start.elapsed() < one_walk * 400, "one to take: {:?}, one walk {one_walk:?}", start.elapsed());
    assert!(picture(&state.doc) == (logo, drawn), "in a group too");
}

/// Whether a source is here is known without drawing it: a small PSD can hold one of 12,000 x
/// 12,000 px, and drawing that took a block of 2.3 GB, which stopped a browser's engine in the save.
#[test]
fn a_kition_image_is_saved_without_drawing_the_sources() {
    // A source of this test alone: the count is the process's, and the conversion to an object layer
    // counts its own source as drawn.
    let mut mark = Session::new();
    mark.execute("file.new", json!({"width": 37, "height": 23, "background": "white"})).unwrap();
    let mark = kition_photo_io::export(&mark.active().unwrap().doc, "mark.png", &Default::default()).unwrap().bytes;
    let mut file = image();
    let logo = file.walk().into_iter().find(|(_, _, layer)| layer.name == "Logo").unwrap().2.id;
    let LayerContent::Smart(object) = &mut file.layer_mut(logo).unwrap().content else { panic!("an object") };
    object.source = SmartSource::Embedded { file_name: "mark.png".into(), bytes: mark.into() };
    let bytes = kition_photo_io::export(&file, FILE, &Default::default()).unwrap().bytes;

    let file = kition_photo_io::import(FILE, &bytes).unwrap().document;
    let LayerContent::Smart(object) = &file.walk().into_iter().find(|(_, _, layer)| layer.name == "Logo").unwrap().2.content else {
        panic!("an object")
    };
    let (name, source) = object_layer_cmds::source_bytes(&file.metadata, &object.source).expect("the source is in the PSD");
    let drawn = || object_layer_cmds::source_decode_count(&source, file.pixel_format());
    let doc = PhotoDocument::open(FILE, &bytes).unwrap();
    assert_eq!(drawn(), 0, "the control: the PSD's own picture shows");
    doc.bytes_as("poster.kphoto").unwrap();
    assert_eq!(drawn(), 0, "the save looked for the source and drew nothing");
    object_layer_cmds::source_image(&name, &source, file.pixel_format()).unwrap();
    assert_eq!(drawn(), 1, "the control: one that is drawn is counted");
}

/// An embedded file of a kind nothing here reads is as good as gone: its layer would open empty too.
#[test]
fn an_object_of_an_unknown_kind_is_not_saved_away_either() {
    let mut s = Session::new();
    s.add_document(kition_photo_io::import(FILE, &embedded()).unwrap().document, None);
    let state = |s: &Session| s.active().unwrap().draws_its_objects().map_err(|error| error.to_string());
    state(&s).unwrap();
    s.edit("Source", |doc, _| {
        let logo = doc.walk().into_iter().find(|(_, _, layer)| layer.name == "Logo").unwrap().2.id;
        let LayerContent::Smart(object) = &mut doc.layer_mut(logo).unwrap().content else { panic!("an object") };
        object.source = SmartSource::Embedded { file_name: "logo.xyz".into(), bytes: b"a drawing of another program".to_vec().into() };
        Ok(())
    })
    .unwrap();
    assert!(state(&s).unwrap_err().contains("\"Logo\""));
}

/// An embedded file whose first bytes are good and whose rest is missing is not there either: its layer
/// would open empty, or as half a picture.
#[test]
fn an_object_of_a_damaged_file_is_not_saved_away_either() {
    let picture = image();
    for name in ["mark.png", "mark.jpg"] {
        let whole = kition_photo_io::export(&picture, name, &Default::default()).unwrap().bytes;
        for (source, kept) in [(whole.clone(), true), (whole[..whole.len() * 2 / 3].to_vec(), false)] {
            let mut file = image();
            let logo = file.walk().into_iter().find(|(_, _, layer)| layer.name == "Logo").unwrap().2.id;
            let LayerContent::Smart(object) = &mut file.layer_mut(logo).unwrap().content else { panic!("an object") };
            object.source = SmartSource::Embedded { file_name: name.into(), bytes: source.into() };
            let bytes = kition_photo_io::export(&file, FILE, &Default::default()).unwrap().bytes;
            let doc = PhotoDocument::open(FILE, &bytes).unwrap();
            match doc.save(Some("poster.kphoto")) {
                Ok(_) => assert!(kept, "{name}: half a file was taken for its source"),
                Err(refused) => assert!(!kept && refused.contains("\"Logo\""), "{name}: {refused}"),
            }
        }
    }
}

/// An object in an object: the outer one's contents are a `.kphoto`, which keeps no picture of the inner
/// one, so with the inner one's file gone it would open without it.
#[test]
fn an_object_in_an_object_is_not_saved_away_either() {
    for (bytes, kept) in [(embedded(), true), (psd(), false)] {
        let mut file = kition_photo_io::import(FILE, &bytes).unwrap().document;
        let logo = file.layers.pop().unwrap();
        file.layers.push(Layer::group("Marks", vec![logo]));
        let mut s = Session::new();
        s.add_document(file, None);
        let id = s.active().unwrap().doc.layers.last().unwrap().id;
        s.execute("layer.objectLayers.convertToObjectLayer", json!({"layer": id.0})).unwrap();
        let state = s.active().unwrap();
        assert!(matches!(&state.doc.layers.last().unwrap().content, LayerContent::Smart(_)), "the control: it is an object now");
        match state.draws_its_objects() {
            Ok(()) => assert!(kept, "the picture in it was lost without a word"),
            Err(refused) => assert!(!kept && refused.to_string().contains("\"Marks\""), "{refused}"),
        }
    }
}

/// The PSD with another object: a yellow disc, 384 px wide in a transparent PNG and reduced to 48 px, by a program that
/// mixes the white of the transparent pixels into its edge. It is drawn here without the white.
fn reduced() -> Vec<u8> {
    let mut s = Session::new();
    s.execute("file.new", json!({"width": 512, "height": 512, "background": "transparent"})).unwrap();
    let around = |n: i32| (f64::from(n) * std::f64::consts::TAU / 256.0).sin_cos();
    let disc: Vec<[f64; 2]> = (0..256).map(around).map(|(sin, cos)| [256.0 + 192.0 * cos, 256.0 + 192.0 * sin]).collect();
    s.execute("select.lasso", json!({"points": disc})).unwrap();
    s.execute("edit.fill", json!({"color": {"rgb": "#ffff00"}})).unwrap();
    s.execute("edit.deselectAll", json!({})).unwrap();
    let png = kition_photo_io::export(&s.active().unwrap().doc, "Logo.png", &Default::default()).unwrap().bytes;

    let mut doc = image();
    let LayerContent::Smart(object) = &mut doc.layers.last_mut().unwrap().content else { panic!("an object") };
    object.source = SmartSource::Embedded { file_name: "Logo.png".into(), bytes: png.into() };
    object.transform = Affine { m: [0.125, 0.0, 0.0, 0.125, 0.0, 0.0] };
    // How much of the 8 x 8 px that make one is in the disc.
    let covered = |x: i32, y: i32| {
        let inside = |n: &i32| f64::from(x * 8 + n % 8 - 256).hypot(f64::from(y * 8 + n / 8 - 256)) < 192.0;
        (0..64).filter(inside).count() as f32 / 64.0
    };
    let picture = (0..64).flat_map(|y| (0..96).map(move |x| (x, y))).flat_map(|(x, y)| match covered(x, y) {
        0.0 => [0.0; 4],
        alpha => [1.0, 1.0, 1.0 - alpha, alpha],
    });
    object.cache.as_mut().unwrap().write_region(Rect::new(0, 0, 96, 64), &picture.collect::<Vec<f32>>());
    kition_photo_io::export(&doc, FILE, &Default::default()).unwrap().bytes
}

/// The PSD with the filter `command` on its object, whose picture is filtered.
fn filtered(command: &str, params: serde_json::Value) -> Vec<u8> {
    let mut s = Session::new();
    s.add_document(image(), None);
    s.execute(command, params).unwrap();
    kition_photo_io::export(&s.active().unwrap().doc, FILE, &Default::default()).unwrap().bytes
}

/// The PSD with a filter on its object that the editor does not know: the blur, under the name of a twirl.
fn with_an_unknown_filter() -> Vec<u8> {
    let mut bytes = filtered("filter.blur.gaussianBlur", json!({"radius": 10}));
    let blur: Vec<usize> = bytes.windows(4).enumerate().filter(|(_, word)| *word == b"GsnB").map(|(at, _)| at).collect();
    assert_eq!(blur.len(), 2, "its class and its number");
    for at in blur {
        bytes[at..][..4].copy_from_slice(b"Twrl");
    }
    bytes
}

/// Contents go into their object layer as a `.kphoto` too. While an object in them shows a picture that is not drawn
/// again, because its file is gone or for a filter that the PSD does not have or the editor does not know, neither closing
/// nor Save Contents puts them there, also when they are a file in a PSD and saved as a copy. Rasterized, the picture goes
/// in, and is there when the image is opened and drawn again. One that another program reduced goes in as an object.
#[test]
fn contents_do_not_take_the_picture_of_an_object_that_is_not_drawn_again() {
    let twirled = filtered("filter.distort.twirl", json!({"angle": 300}));
    for (card, lost) in [(embedded(), false), (reduced(), false), (psd(), true), (twirled, true), (with_an_unknown_filter(), true)] {
        for in_a_psd in [true, false] {
            // An image with the object "Card", whose contents are the PSD with "Logo" in it.
            let mut sheet = image();
            let layer = sheet.layers.last_mut().unwrap();
            let id = layer.id;
            layer.name = "Card".into();
            let LayerContent::Smart(object) = &mut layer.content else { panic!("an object") };
            object.source = SmartSource::Embedded { file_name: "Card.psd".into(), bytes: card.clone().into() };
            object.transform = Affine::IDENTITY;
            assert!(object_layer_cmds::refresh(&mut sheet, id).unwrap());
            let shown = |doc: &Document| {
                let LayerContent::Smart(object) = &doc.layers.last().unwrap().content else { panic!("an object") };
                [(8, 8), (20, 20), (39, 31), (45, 20), (60, 50)].map(|(x, y)| object.cache.as_ref().unwrap().rgba(x, y))
            };
            let before = shown(&sheet);
            if in_a_psd {
                let bytes = kition_photo_io::export(&sheet, "sheet.psd", &Default::default()).unwrap().bytes;
                sheet = kition_photo_io::import("sheet.psd", &bytes).unwrap().document;
            }
            let id = sheet.layers.last().unwrap().id;
            let mut s = Session::new();
            s.add_document(sheet, None);
            s.execute("layer.objectLayers.editContents", json!({"layer": id.0})).unwrap();
            s.execute("layer.new.layer", json!({"name": "Notes"})).unwrap();
            if in_a_psd {
                // As a save by automation leaves it.
                s.active_mut().unwrap().saved_to("copy.psd".into());
            }
            if lost {
                let sheet = s.documents()[0].doc.clone();
                for command in ["file.close", "layer.objectLayers.saveContents"] {
                    let refused = s.execute(command, json!({})).unwrap_err().to_string();
                    assert!(refused.contains("the picture of \"Logo\" in the contents would be lost"), "{command}: {refused}");
                    assert!(s.documents().len() == 2 && s.documents()[0].doc == sheet, "{command}");
                }
                let logo = s.active().unwrap().doc.walk().into_iter().find(|(_, _, layer)| layer.name == "Logo").unwrap().2.id;
                s.execute("layer.objectLayers.rasterize", json!({"layer": logo.0})).unwrap();
            }
            s.execute("file.close", json!({})).unwrap();
            assert_eq!(s.documents().len(), 1);

            let options = kition_photo_engine::kition_photo_bridge::export_options();
            let bytes = kition_photo_io::export(&s.documents()[0].doc, "sheet.psd", &options).unwrap().bytes;
            let mut back = kition_photo_io::import("sheet.psd", &bytes).unwrap().document;
            let id = back.layers.last().unwrap().id;
            assert!(object_layer_cmds::refresh(&mut back, id).unwrap());
            assert_eq!(shown(&back), before, "lost {lost}, in a PSD {in_a_psd}");
        }
    }
}
