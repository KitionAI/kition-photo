//! Objects in objects: files that link each other, and objects many deep.

use super::*;
use kition_photo_color::{ColorMode, SampleType};

/// An image of 60 x 20 px with a square of `color` in its column `at` and over it `object`.
fn with_a_square(at: i32, color: [f32; 4], object: Option<SmartSource>) -> Document {
    let mut doc = Document::new("square", Size::new(60, 20), ColorMode::Rgb, SampleType::U8);
    let mut square = Layer::raster("Square", doc.pixel_format());
    let format = doc.pixel_format();
    square.surface_mut().unwrap().fill_rect(Rect::new(at * 20, 0, at * 20 + 20, 20), &kition_photo_raster::from_rgba(&format, color));
    doc.layers = vec![square];
    if let Some(source) = object {
        doc.layers.push(Layer::new("Object", LayerContent::Smart(ObjectLayer::new(source, Affine::IDENTITY, None))));
    }
    doc
}

fn linked(path: &std::path::Path) -> SmartSource {
    SmartSource::Linked { path: path.to_string_lossy().into_owned() }
}

/// Which of the three columns of an image show a square.
fn columns(surface: &Surface) -> [bool; 3] {
    [10, 30, 50].map(|x| surface.rgba(x, 10)[3] > 0.5)
}

fn drawn(bytes: &[u8]) -> [bool; 3] {
    columns(&source_image("image.kphoto", bytes, PixelFormat::RGBA8).unwrap().surface)
}

/// Two images that link each other open, each with the picture of the other in it, and give the same
/// picture whichever was drawn first. A Kition Image of a picture that holds one of them is not saved
/// over the picture they had.
#[test]
fn images_that_link_each_other_open_with_each_others_picture() {
    let dir = std::env::temp_dir().join(format!("kition-photo-linked-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let (a, b) = (dir.join("a.kphoto"), dir.join("b.kphoto"));
    let first = encode_source(&with_a_square(0, [1.0, 0.0, 0.0, 1.0], Some(linked(&b)))).unwrap();
    let second = encode_source(&with_a_square(1, [0.0, 0.0, 1.0, 1.0], Some(linked(&a)))).unwrap();
    std::fs::write(&a, &first).unwrap();
    std::fs::write(&b, &second).unwrap();
    // The second is drawn within the first here, without the first in it.
    let opened = crate::kition_photo_bridge::open_document(&first).unwrap();
    assert_eq!(columns(&kition_photo_compose::flatten_to_surface(&opened, opened.pixel_format(), None)), [true, true, false]);
    assert_eq!(drawn(&second), [true, true, false]);
    assert_eq!(drawn(&first), [true, true, false]);

    let mut outer = with_a_square(2, [0.0, 1.0, 0.0, 1.0], Some(linked(&a)));
    outer.layers[1].name = "Placed".into();
    let placed = outer.layers[1].id;
    assert!(refresh(&mut outer, placed).unwrap());
    let mut s = Session::new();
    s.add_document(outer, None);
    let refused = s.active().unwrap().draws_its_objects().unwrap_err().to_string();
    assert!(refused.contains("\"Placed\""), "{refused}");
    // The control: linked to an image that holds nothing of itself, it is saved.
    std::fs::write(&b, encode_source(&with_a_square(1, [0.0, 0.0, 1.0, 1.0], None)).unwrap()).unwrap();
    s.active().unwrap().draws_its_objects().unwrap();
    std::fs::remove_dir_all(&dir).unwrap();
}

/// Contents go into their layer as a `.kphoto`, which draws its objects from their files. An object in an object in
/// them whose file is gone is not drawn again: they are not saved over the picture that has it. A picture that never
/// had it loses nothing.
#[test]
fn contents_are_saved_when_their_objects_draw_the_same_again() {
    let dir = std::env::temp_dir().join(format!("kition-photo-drawn-again-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let logo = dir.join("logo.kphoto");
    let file = encode_source(&with_a_square(2, [0.0, 0.75, 0.0, 1.0], None)).unwrap();
    for (here, seed) in [(true, 0.25), (false, 0.5)] {
        if here {
            std::fs::write(&logo, &file).unwrap();
        }
        let marks = with_a_square(1, [seed, 0.0, 1.0, 1.0], Some(linked(&logo)));
        let card = with_a_square(0, [1.0, seed, 0.0, 1.0], Some(kept(&marks)));
        let mut sheet = with_a_square(0, [0.0, 0.0, 0.0, 1.0], Some(kept(&card)));
        let layer = sheet.layers[1].id;
        assert!(refresh(&mut sheet, layer).unwrap());
        let mut s = Session::new();
        s.add_document(sheet, None);
        let shown = |s: &Session| {
            let LayerContent::Smart(object) = &s.documents()[0].doc.layer(layer).unwrap().content else { panic!("an object") };
            columns(object.cache.as_ref().unwrap())
        };
        assert_eq!(shown(&s), [true, true, here]);
        s.execute("layer.objectLayers.editContents", json!({"layer": layer.0})).unwrap();
        s.execute("layer.new.layer", json!({})).unwrap();
        if here {
            std::fs::remove_file(&logo).unwrap();
            let before = s.documents()[0].doc.clone();
            let refused = s.execute("file.close", json!({"document": 1})).unwrap_err().to_string();
            assert!(refused.contains("the picture of \"Object\" in the contents would be lost"), "{refused}");
            assert!(s.documents().len() == 2 && s.documents()[0].doc == before);
            std::fs::write(&logo, &file).unwrap();
        }
        s.execute("file.close", json!({"document": 1})).unwrap();
        assert_eq!((s.documents().len(), shown(&s)), (1, [true, true, here]));
        let _ = std::fs::remove_file(&logo);
    }
    std::fs::remove_dir_all(&dir).unwrap();
}

/// An object in contents is drawn anew from its file, which changed: that is no change of what a file of the contents holds,
/// and the layer they are in shows it once they close.
#[test]
fn an_object_drawn_anew_in_contents_shows_in_their_layer() {
    let dir = std::env::temp_dir().join(format!("kition-photo-anew-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let logo = dir.join("logo.kphoto");
    std::fs::write(&logo, encode_source(&with_a_square(1, [0.0, 0.5, 0.25, 1.0], None)).unwrap()).unwrap();
    let mut sheet = with_a_square(0, [0.0, 0.0, 0.0, 1.0], Some(kept(&with_a_square(0, [1.0, 0.5, 0.25, 1.0], Some(linked(&logo))))));
    let layer = sheet.layers[1].id;
    assert!(refresh(&mut sheet, layer).unwrap());
    let mut s = Session::new();
    s.add_document(sheet, None);
    let shown = |s: &Session| {
        let LayerContent::Smart(object) = &s.documents()[0].doc.layer(layer).unwrap().content else { panic!("an object") };
        columns(object.cache.as_ref().unwrap())
    };
    assert_eq!(shown(&s), [true, true, false]);
    s.execute("layer.objectLayers.editContents", json!({"layer": layer.0})).unwrap();
    std::fs::write(&logo, encode_source(&with_a_square(2, [0.0, 0.5, 0.25, 1.0], None)).unwrap()).unwrap();
    s.execute("layer.objectLayers.updateAllModifiedContent", json!({})).unwrap();
    s.execute("file.close", json!({"document": 1})).unwrap();
    assert_eq!((s.documents().len(), shown(&s)), (1, [true, false, true]));
    std::fs::remove_dir_all(&dir).unwrap();
}

/// `source` in an image, that image in another, and so on: `deep` images. Each has a color of its own by
/// `seed`, so none was drawn before. The source shows in the third column, the innermost image in the
/// second, and the others in the first.
fn wrapped(source: Option<SmartSource>, deep: usize, seed: f32) -> Document {
    let mut doc = with_a_square(1, [seed, 0.0, 1.0, 1.0], source);
    for level in 1..deep {
        doc = with_a_square(0, [level as f32 / 64.0, seed, 0.0, 1.0], Some(kept(&doc)));
    }
    doc
}

fn kept(doc: &Document) -> SmartSource {
    SmartSource::Embedded { file_name: "inner.kphoto".into(), bytes: Arc::new(encode_source(doc).unwrap()) }
}

/// Objects that hold no image of themselves are all drawn, however deep they are: here a picture and a
/// drawing in seventeen images, each in the next, whether or not the innermost was drawn before. A Kition
/// Image keeps the picture.
#[test]
fn objects_many_deep_are_all_drawn() {
    let leaf = |name: &str| -> SmartSource {
        let bytes = if name.ends_with(".svg") {
            br##"<svg xmlns="http://www.w3.org/2000/svg" width="60" height="20"><rect x="40" width="20" height="20" fill="#0f0"/></svg>"##.to_vec()
        } else {
            kition_photo_io::export(&with_a_square(2, [0.0, 1.0, 0.0, 1.0], None), name, &Default::default()).unwrap().bytes
        };
        SmartSource::Embedded { file_name: name.into(), bytes: Arc::new(bytes) }
    };
    let draw = move || {
        for (kind, name) in ["mark.png", "mark.svg"].into_iter().enumerate() {
            for (again, when) in ["first", "drawn before"].into_iter().enumerate() {
                let inner = wrapped(Some(leaf(name)), 17, (kind * 2 + again) as f32 / 8.0);
                let mut outer = with_a_square(0, [0.0, 0.0, 0.0, 1.0], Some(kept(&inner)));
                let placed = outer.layers[1].id;
                assert!(refresh(&mut outer, placed).unwrap());
                let LayerContent::Smart(object) = &outer.layers[1].content else { panic!("an object") };
                assert_eq!(columns(object.cache.as_ref().unwrap()), [true, true, true], "{name}, {when}");
                let mut s = Session::new();
                s.add_document(outer, None);
                s.active().unwrap().draws_its_objects().unwrap();
            }
        }
    };
    // The stack of a program's main thread: that of a test's thread is smaller.
    std::thread::Builder::new().stack_size(8 << 20).spawn(draw).unwrap().join().unwrap();
}
