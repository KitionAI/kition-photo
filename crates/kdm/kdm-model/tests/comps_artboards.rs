//! Layer comps and artboards through `.kphoto` (`kdm_model::kphoto`): the comps and artboards are
//! the file's, the comp applied last and the Last Document State the person's view state's; a
//! `.kphoto` opens whatever its name, and bytes that are not one are refused as one.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]

use kition_photo_color::{BlendMode, Color, ColorMode, PixelFormat, SampleType};
use kition_photo_doc::comps::capture_states;
use kition_photo_doc::{Artboard, ArtboardBackground, Document, Layer, LayerComp, LayerContent};
use kition_photo_geom::{Rect, Size};
use kition_photo_io::{ExportOptions, export, import, import_native};

/// The `.kphoto` reader `kition-photo-io` takes.
fn native() -> Option<kition_photo_io::NativeFile> {
    Some(&kdm_model::kphoto::NATIVE)
}

fn synthetic(depth: SampleType) -> Document {
    let mut d = Document::new("s", Size::new(80, 40), ColorMode::Rgb, depth);
    let fmt = PixelFormat::new(ColorMode::Rgb, depth, true);
    let mut a = Layer::raster("A", fmt);
    a.surface_mut().unwrap().fill_rect(Rect::new(4, 4, 20, 20), &[1.0, 0.0, 0.0, 1.0]);
    let mut b = Layer::raster("B", fmt);
    b.surface_mut().unwrap().fill_rect(Rect::new(44, 4, 60, 20), &[0.0, 0.0, 1.0, 1.0]);
    let mut g1 = Layer::group("Board 1", vec![a]);
    let mut g2 = Layer::group("Board 2", vec![b]);
    if let LayerContent::Group(g) = &mut g1.content {
        g.artboard = Some(Artboard { rect: Rect::new(0, 0, 40, 40), background: ArtboardBackground::White, preset: "Custom".into() });
    }
    if let LayerContent::Group(g) = &mut g2.content {
        g.artboard = Some(Artboard {
            rect: Rect::new(40, 0, 80, 40),
            background: ArtboardBackground::Custom(Color::rgb(0.0, 1.0, 0.0)),
            preset: String::new(),
        });
    }
    d.layers = vec![g1, g2];
    let states = capture_states(&d);
    d.layer_comps.push(LayerComp {
        id: 11,
        name: "Both".into(),
        comment: "all".into(),
        apply_visibility: true,
        apply_position: true,
        apply_appearance: false,
        states,
    });
    d.layers[1].visible = false;
    if let Some(ch) = d.layers[0].children_mut() {
        ch[0].blend = BlendMode::Multiply;
    }
    let mut states = capture_states(&d);
    states.retain(|s| s.layer != d.layers[0].id);
    d.layer_comps.push(LayerComp {
        id: 12,
        name: "One".into(),
        comment: String::new(),
        apply_visibility: true,
        apply_position: false,
        apply_appearance: true,
        states,
    });
    d.last_applied_comp = Some(12);
    d
}

#[test]
fn synthetic_kition_photo_roundtrip_keeps_everything() {
    let mut d = synthetic(SampleType::U16);
    d.last_document_state = Some(LayerComp {
        id: 0,
        name: "Last Document State".into(),
        comment: String::new(),
        apply_visibility: true,
        apply_position: true,
        apply_appearance: true,
        states: capture_states(&d),
    });
    let bytes = kdm_model::kphoto::save(&d, None).unwrap();
    let back = kdm_model::kphoto::open_document(&bytes).unwrap();
    assert_eq!(back.layer_comps, d.layer_comps);
    // The comp applied last and the Last Document State are the person's: not in the file, kept
    // by the view state.
    assert_eq!((back.last_applied_comp, &back.last_document_state), (None, &None));
    let view = kition_photo_format::view_state::view_state(&d);
    let mut viewed = back.clone();
    kition_photo_format::view_state::put_view_state(&mut viewed, view.state.as_ref().unwrap(), &view.bytes).unwrap();
    assert_eq!(viewed.last_applied_comp, d.last_applied_comp);
    assert_eq!(viewed.last_document_state, d.last_document_state);
    assert_eq!(back.artboards().len(), 2);
    assert_eq!(back.layers[1].artboard(), d.layers[1].artboard());
    // The comps' states point at the layers they were made of.
    let c = &back.layer_comps[0];
    assert_eq!(c.states.len(), back.layer_count());
    assert!(c.states.iter().all(|s| back.layer(s.layer).is_some()));

    // A `.kphoto` is told by its bytes whatever its name, and keeps an entry another program
    // added.
    let mut parts = kition_photo_format::read(&bytes).unwrap();
    parts.extra.insert(0, ("extra.txt".into(), b"not the content".to_vec()));
    let other = kition_photo_format::write(&parts).unwrap();
    for name in ["x.kphoto", "no-extension"] {
        let imported = import_native(name, &other, &kition_photo_raster::Interrupt::NONE, native()).unwrap().document;
        assert_eq!(imported.layer_comps, d.layer_comps);
        assert_eq!(imported.layers[1].artboard(), d.layers[1].artboard());
    }

    let png = export(&d, "x.png", &ExportOptions::default()).unwrap().bytes;
    assert!(import("kphoto", &png).is_ok());
    let refused = import_native("broken.kphoto", b"not a native bundle", &kition_photo_raster::Interrupt::NONE, native());
    assert!(matches!(refused, Err(kition_photo_io::IoError::KitionPhoto(_))));
}
