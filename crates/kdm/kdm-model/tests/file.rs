//! doc → `.kphoto` → doc (`kdm_model::kphoto`): the file's content and the view state's view make
//! the document again; the file holds no view, no preview and no bytes of its own (a package
//! carries them); damaged files are refused without a panic. A document saved here has no session
//! KDM state, so it saves through a fresh one, as a package.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing, clippy::panic)]

mod common;

use common::*;
use kdm_model::kphoto;
use kition_photo_color::{ColorMode, SampleType};
use kition_photo_doc::text::{CharStyle, ParagraphStyle, TextRun};
use kition_photo_doc::text_styles::{CharacterStyleDef, ParagraphStyleDef};
use kition_photo_doc::{Document, LabelColor, Layer, LayerContent, MAX_GROUP_DEPTH, Slice, TextLayer};
use kition_photo_format::view_state::{BYTES_LIMIT, put_view_state, view_state, without_view};

/// `doc` without the rendered appearance of its type, shape and object layers, which no KDM state
/// holds (the engine renders it again on open).
fn without_caches(doc: &Document) -> Document {
    fn layers(list: &mut [Layer]) {
        for layer in list {
            layer.fill_cache = None;
            match &mut layer.content {
                LayerContent::Text(text) => text.cache = None,
                LayerContent::Shape(shape) => shape.cache = None,
                LayerContent::Smart(object) => object.cache = None,
                LayerContent::Group(group) => layers(&mut group.children),
                _ => {}
            }
        }
    }
    let mut doc = doc.clone();
    layers(&mut doc.layers);
    doc
}

/// `doc` saved and opened again.
fn round_trip(doc: &Document) -> Document {
    kphoto::open_document(&kphoto::save(doc, None).unwrap()).unwrap()
}

/// `doc` and what a save and an open make of it, both without caches, the second with `doc`'s view
/// put back ([`viewed`]).
fn same_after_a_round_trip(doc: &Document) -> (Document, Document) {
    let doc = without_caches(doc);
    (viewed(without_caches(&round_trip(&doc)), &doc), doc)
}

fn check(mode: ColorMode, depth: SampleType) {
    let (back, doc) = same_after_a_round_trip(&rich_doc(mode, depth));
    assert_eq!(back, doc, "{mode:?} {depth:?}");
}

macro_rules! cases {
    ($($name:ident: $m:ident, $d:ident;)*) => {$(
        #[test]
        fn $name() {
            check(ColorMode::$m, SampleType::$d);
        }
    )*};
}

cases! {
    rgb_u8: Rgb, U8; rgb_u16: Rgb, U16; rgb_f32: Rgb, F32;
    gray_u8: Grayscale, U8; gray_u16: Grayscale, U16; gray_f32: Grayscale, F32;
    cmyk_u8: Cmyk, U8; cmyk_u16: Cmyk, U16; cmyk_f32: Cmyk, F32;
    lab_u8: Lab, U8; lab_u16: Lab, U16; lab_f32: Lab, F32;
}

/// Deepest group nesting in `layers` (0 when there are no groups).
fn group_depth(layers: &[Layer]) -> usize {
    layers.iter().map(|l| if let LayerContent::Group(g) = &l.content { 1 + group_depth(&g.children) } else { 0 }).max().unwrap_or(0)
}

/// [`rich_doc`] with its layers wrapped in groups until they are nested `levels` deep.
fn nested_doc(levels: usize, depth: SampleType) -> Document {
    let mut doc = rich_doc(ColorMode::Rgb, depth);
    let mut layers = std::mem::take(&mut doc.layers);
    for i in group_depth(&layers)..levels {
        layers = vec![Layer::group(format!("Level {i}"), layers)];
    }
    doc.layers = layers;
    assert_eq!(group_depth(&doc.layers), levels);
    doc
}

/// Groups nested as deep as a document holds open again, on a 1 MiB stack, the smallest
/// main-thread stack the kit ships on (Windows, wasm).
#[test]
fn deeply_nested_groups_roundtrip() {
    let run = || {
        for (levels, depth) in [(40, SampleType::U8), (MAX_GROUP_DEPTH, SampleType::U16), (MAX_GROUP_DEPTH, SampleType::F32)] {
            let (back, doc) = same_after_a_round_trip(&nested_doc(levels, depth));
            assert_eq!(back, doc, "{levels} levels at {depth:?}");
        }
    };
    std::thread::Builder::new().stack_size(1 << 20).spawn(run).unwrap().join().unwrap();
}

/// A save never writes a file whose nesting a document cannot hold.
#[test]
fn nesting_beyond_the_load_limit_is_refused_at_save() {
    let message = kphoto::save(&nested_doc(MAX_GROUP_DEPTH + 1, SampleType::U8), None).err().unwrap().to_string();
    assert!(message.contains("nested deeper"), "{message}");
}

#[test]
fn empty_document_roundtrips() {
    let doc = Document::new("empty", kition_photo_doc::Size::new(1, 1), ColorMode::Rgb, SampleType::U8);
    let (back, doc) = same_after_a_round_trip(&doc);
    assert_eq!(back, doc);
}

#[test]
fn exhausted_document_ids_and_maximal_text_runs_roundtrip() {
    let mut doc = Document::new("exhausted", kition_photo_doc::Size::new(2, 1), ColorMode::Rgb, SampleType::U8);
    doc.slices.list.push(Slice { id: u32::MAX, ..Default::default() });
    doc.text_styles.character.push(CharacterStyleDef { id: u32::MAX, ..Default::default() });
    doc.text_styles.paragraph.push(ParagraphStyleDef { id: u32::MAX, ..Default::default() });
    doc.layers.push(Layer::new(
        "Text",
        LayerContent::Text(TextLayer {
            text: "ab".into(),
            runs: vec![
                TextRun { len: 1, style: CharStyle::default() },
                TextRun { len: usize::MAX, style: CharStyle { font_size: 24.0, ..Default::default() } },
            ],
            paragraphs: vec![
                kition_photo_doc::text::ParagraphRun { len: 1, style: ParagraphStyle::default() },
                kition_photo_doc::text::ParagraphRun { len: usize::MAX, style: ParagraphStyle::default() },
            ],
            ..Default::default()
        }),
    ));
    let loaded = round_trip(&doc);
    assert_eq!(loaded.slices.next_id(), None);
    assert_eq!(loaded.text_styles.next_char_id(), None);
    assert_eq!(loaded.text_styles.next_para_id(), None);
    let LayerContent::Text(text) = &loaded.layers.last().unwrap().content else { panic!("text layer must roundtrip") };
    assert_eq!(text.char_runs().iter().map(|r| r.len).sum::<usize>(), text.text.len());
    assert_eq!(text.char_runs()[1].len, 1);
    assert_eq!(text.char_runs()[1].style.font_size, 24.0);
    assert_eq!(text.paragraph_runs().iter().map(|r| r.len).sum::<usize>(), text.text.len());
}

/// Every layer keeps its id (the KDM state stores each layer's number), and a layer made after the
/// open takes an id no loaded layer has.
#[test]
fn ids_preserved_and_counter_advanced() {
    let mut doc = rich_doc(ColorMode::Rgb, SampleType::U8);
    doc.layers[0].id = kition_photo_doc::LayerId(kition_photo_doc::LayerId::fresh().0 + 5000);
    let big = doc.layers[0].id.0;
    let back = round_trip(&doc);
    let ids = |doc: &Document| doc.walk().into_iter().map(|(_, _, layer)| layer.id).collect::<Vec<_>>();
    assert_eq!(ids(&back), ids(&doc));
    assert_eq!(back.layers[0].id.0, big);
    assert!(kition_photo_doc::LayerId::fresh().0 > big, "fresh ids must not collide with loaded ids");
}

/// Owner decision: no thumbnail or preview image in the file, which no other program opens as a
/// picture. A file holds `mimetype`, `meta.json` and `content.json`, and a package the bytes its
/// content names under `assets/`, nothing else.
#[test]
fn the_bundle_holds_no_preview() {
    let doc = rich_doc(ColorMode::Rgb, SampleType::U8);
    let file = kition_photo_format::read(&kphoto::save(&doc, None).unwrap()).unwrap();
    assert_eq!(file.meta.format_version, kition_photo_format::FORMAT_VERSION);
    for (name, _) in &file.extra {
        assert!(name.starts_with("assets/"), "{name}");
    }
    let content = String::from_utf8(file.content).unwrap();
    assert!(!content.contains("thumbnail") && !content.contains("composite"), "{content}");
}

/// A rich image with every part of one person's view set: a collapsed group, a selection and a
/// quick mask ([`rich_doc`]), the timeline at frame 4, and a layer comp applied with its Last
/// Document State.
fn viewed_doc(depth: SampleType) -> Document {
    use kition_photo_doc::{CompLayerState, LayerComp, Timeline};
    let mut doc = rich_doc(ColorMode::Rgb, depth);
    let mut timeline = Timeline::new(10, 24.0);
    timeline.current = 4;
    doc.timeline = Some(timeline);
    let layer = doc.layers[0].id;
    let comp = LayerComp {
        id: 7,
        name: "Comp".into(),
        comment: String::new(),
        apply_visibility: true,
        apply_position: false,
        apply_appearance: false,
        states: vec![CompLayerState { layer, visible: Some(false), position: None, appearance: None }],
    };
    doc.layer_comps.push(comp.clone());
    doc.last_applied_comp = Some(7);
    // The Last Document State holds a layer's look with its effects' kept PSD block: the bytes a
    // view state carries now that it keeps no selection (H9).
    let mut look = comp.clone();
    look.states[0].appearance = Some(kition_photo_doc::CompAppearance {
        blend: doc.layers[0].blend,
        opacity: 0.5,
        fill_opacity: 1.0,
        effects: kition_photo_doc::Effects { psd_raw: Some(std::sync::Arc::new((0..64u8).collect())), ..doc.layers[0].effects.clone() },
    });
    doc.last_document_state = Some(LayerComp { id: 0, name: "Last Document State".into(), ..look });
    doc
}

/// The file holds the image's content and nobody's view, nor the session's handle or title: the
/// same image saved with another view, handle and title opens as the same document. Put back from
/// the view state, the view makes the whole document again.
#[test]
fn the_file_keeps_no_view_and_the_view_state_keeps_it() {
    for depth in SampleType::ALL {
        let doc = without_caches(&viewed_doc(depth));
        let bytes = kphoto::save(&doc, None).unwrap();
        let mut other = without_view(&doc);
        other.id = kition_photo_doc::DocId::fresh();
        other.name = "Elsewhere.kphoto".into();
        assert_ne!(other, doc);
        let (mut again, first) = (round_trip(&other), kphoto::open_document(&bytes).unwrap());
        again.id = first.id;
        assert_eq!(again, first, "{depth:?}: the same image");
        let text = String::from_utf8(kition_photo_format::read(&bytes).unwrap().content).unwrap();
        for key in ["\"selection\"", "\"quickMask\"", "\"expanded\"", "\"lastAppliedComp\"", "\"lastDocumentState\"", "\"Rich\""] {
            assert!(!text.contains(key), "{depth:?}: the content holds {key}");
        }

        let mut back = without_caches(&kphoto::open_document(&bytes).unwrap());
        assert_eq!(back, without_view(&back), "{depth:?}: opened with no view");
        let view = view_state(&doc);
        let state = view.state.as_ref().expect("a view to keep");
        assert!(serde_json::to_vec(state).unwrap().len() <= kition_photo_format::view_state::JSON_LIMIT);
        put_view_state(&mut back, state, &view.bytes).unwrap();
        back.id = doc.id;
        back.name.clone_from(&doc.name);
        // The view state keeps no selection and no quick mask (H9): an image opens with none.
        let mut kept = doc.clone();
        kept.selection = None;
        kept.quick_mask = None;
        assert_eq!(back, kept, "{depth:?}: the file and the view state make the whole document but its selection");
        assert!(state.get("selection").is_none() && state.get("quickMask").is_none(), "{depth:?}: {state}");
    }
}

/// A view with nothing in it is not kept (the host deletes what it kept); a value of another
/// version or another kit changes nothing; a damaged one is an error and changes nothing.
#[test]
fn an_empty_view_is_not_kept_and_a_foreign_one_changes_nothing() {
    let doc = viewed_doc(SampleType::U8);
    assert_eq!(view_state(&without_view(&doc)), Default::default());
    let view = view_state(&doc);
    let state = view.state.clone().unwrap();
    let mut back = without_view(&doc);
    let before = back.clone();
    let mut other = state.clone();
    other["v"] = 2.into();
    put_view_state(&mut back, &other, &view.bytes).unwrap();
    put_view_state(&mut back, &serde_json::json!({ "zoom": 2 }), &[]).unwrap();
    assert_eq!(back, before, "another version and another payload are ignored");
    assert!(put_view_state(&mut back, &state, &view.bytes[..view.bytes.len() / 2]).is_err(), "cut bytes");
    let mut flipped = view.bytes.clone();
    flipped[0] ^= 1;
    assert!(put_view_state(&mut back, &state, &flipped).is_err(), "a changed byte");
    assert_eq!(back, before, "a damaged value changes nothing");
}

/// A selection whose compressed pixels pass the host's 16 MB is not kept (nor the quick mask);
/// the rest of the view is.
#[test]
fn a_view_too_large_for_the_host_keeps_all_but_its_pixels() {
    let mut doc = viewed_doc(SampleType::U8);
    let mut selection = kition_photo_raster::Surface::new(kition_photo_color::PixelFormat::GRAY8);
    let mut rng = Rng::new(3);
    for i in 0..300 {
        for byte in selection.tile_mut(kition_photo_geom::TileCoord::new(i % 20, i / 20)).bytes_mut() {
            *byte = rng.next() as u8;
        }
    }
    doc.selection = Some(selection);
    let view = view_state(&doc);
    assert!(view.bytes.len() <= BYTES_LIMIT, "{}", view.bytes.len());
    let state = view.state.unwrap();
    assert!(state.get("selection").is_none() && state.get("quickMask").is_none(), "{state}");
    assert_eq!(state["frame"], 4);
    assert_eq!(state["lastAppliedComp"], 7);
    assert!(state.get("lastDocumentState").is_some());
}

/// One session's KDM state saves to the same bytes every time, and so does the document opened from
/// them: the content depends on the state alone.
#[test]
fn save_is_deterministic() {
    let bytes = kphoto::save(&rich_doc(ColorMode::Cmyk, SampleType::U16), None).unwrap();
    let opened = kphoto::open(&bytes).unwrap();
    assert!(opened.package);
    assert_eq!(kphoto::write(&opened.session, &opened.extra, true).unwrap(), bytes);
    assert_eq!(kphoto::write(&opened.session, &opened.extra, true).unwrap(), bytes);
}

#[test]
fn not_kphoto() {
    assert!(!kition_photo_format::is_kphoto(b""));
    assert!(!kition_photo_format::is_kphoto(b"8BPS...."));
    assert!(kphoto::open(b"PK\x03\x04 not a photo").is_err());
}

/// A plain file holds no bytes, yet opened again in the process that wrote it, it shows its pixels
/// (the process keeps what its plain files name), also once the session that saved it is gone; a
/// package missing them asks the host ([`a_package_missing_an_asset_opens_and_wants_it`]).
#[test]
fn a_file_reopened_in_the_same_process_finds_its_bytes() {
    // Pixels no other test of this process paints, so no other session holds them.
    let mut doc = Document::new("Own", kition_photo_doc::Size::new(300, 200), ColorMode::Rgb, SampleType::U8);
    doc.layers.push(Layer::raster("Under", doc.pixel_format()));
    let mut painted = Layer::raster("Own pixels", doc.pixel_format());
    scribble(painted.surface_mut().unwrap(), 0x5eed_f11e, false);
    doc.layers.push(painted);
    let session = kdm_model::PhotoSession::create(&doc).unwrap();
    let plain = kphoto::write(&session, &[], false).unwrap();
    assert!(kition_photo_format::read(&plain).unwrap().extra.is_empty(), "a plain file holds no bytes");
    let again = kphoto::open(&plain).unwrap();
    assert!(again.session.wanted_assets().is_empty(), "every byte was found in this process");
    assert_eq!(without_caches(again.session.document()).layers[1].surface(), doc.layers[1].surface());
    drop((session, again));
    let alone = kphoto::open(&plain).unwrap();
    assert!(alone.session.wanted_assets().is_empty(), "the process still finds the bytes its file names");
}

#[test]
fn layer_labels_kition_photo_roundtrip_all_colors_and_depths() {
    for depth in SampleType::ALL {
        let mut doc = Document::new("Labels", kition_photo_doc::Size::new(2, 2), ColorMode::Rgb, depth);
        for color in LabelColor::ALL {
            let mut child = Layer::raster("Child", doc.pixel_format());
            child.label = color;
            let mut group = Layer::group(color.label(), vec![child]);
            group.label = color;
            doc.layers.push(group);
        }
        let bytes = kphoto::save(&doc, None).unwrap();
        assert_eq!(viewed(kphoto::open_document(&bytes).unwrap(), &doc), doc, "{depth:?}");
        assert!(kphoto::open_document(&bytes[..bytes.len() / 2]).is_err());
    }
}

#[test]
fn measurement_and_comments_roundtrip() {
    use kition_photo_color::Color;
    use kition_photo_doc::{Comment, CommentThread, CountGroup, MeasurementScale, Ruler, Size, ThreadAnchor};
    let mut doc = Document::new("a", Size::new(40, 30), ColorMode::Rgb, SampleType::U16);
    doc.measurement.scale = MeasurementScale { pixel_length: 72.0, logical_length: 1.0, units: "inches".into() };
    doc.measurement.count_groups = vec![CountGroup {
        name: "Cells".into(),
        color: Color::rgb(0.0, 0.5, 1.0),
        marker_size: 3,
        label_size: 12,
        visible: true,
        points: vec![[1.0, 2.0], [5.5, 6.5]],
    }];
    doc.measurement.ruler = Some(Ruler { start: [1.0, 1.0], end: [30.0, 20.0], protractor: Some([1.0, 25.0]) });
    let id = || kition_photo_doc::comments::fresh_object_id().unwrap();
    let first = Comment {
        id: id(),
        author: "A".into(),
        name: Some("Ann".into()),
        body: "Fix the sky\nplease".into(),
        created: Some("2026-12-03T09:00:00Z".into()),
        mentions: Vec::new(),
    };
    let mut thread = CommentThread::new(id(), ThreadAnchor::on_image([10.0, 12.0]), first);
    thread.popup = [10.0, 30.0, 200.0, 150.0];
    thread.resolved = true;
    doc.comments = vec![thread];
    let back = round_trip(&doc);
    assert_eq!(back.measurement, doc.measurement);
    assert_eq!(back.comments, doc.comments, "the thread is all there");
}

#[test]
fn channel_restrictions_bevel_elements_blend_if_and_advanced_blending_roundtrip() {
    use kition_photo_doc::{AdvancedBlending, Bevel, BevelContour, BevelTexture, BlendIf, BlendRange, Contour, Effect, Knockout};
    let mut doc = rich_doc(ColorMode::Rgb, SampleType::U16);
    doc.layers[0].excluded_channels = 0b101;
    let bevel = Bevel {
        hidden: false,
        style: kition_photo_doc::BevelStyle::Emboss,
        technique: kition_photo_doc::BevelTechnique::ChiselHard,
        depth: 1.2,
        up: false,
        size: 9.0,
        soften: 1.0,
        angle: 30.0,
        altitude: 40.0,
        use_global_light: false,
        gloss_contour: Contour::Linear,
        highlight: kition_photo_doc::BevelLight::new(kition_photo_color::BlendMode::Screen, 0.7),
        highlight_color: kition_photo_color::Color::WHITE,
        shadow: kition_photo_doc::BevelLight::new(kition_photo_color::BlendMode::Multiply, 0.6),
        shadow_color: kition_photo_color::Color::BLACK,
        contour: Some(BevelContour { contour: Contour::Linear, range: 0.3, anti_alias: true }),
        texture: Some(BevelTexture { name: "p".into(), id: "i".into(), scale: 0.5, depth: -1.5, invert: true, link: false, phase: (1.0, 2.0) }),
    };
    doc.layers[0].effects.items.push(Effect::BevelEmboss(bevel));
    let mut blend_if = BlendIf::default();
    blend_if.set(0, [BlendRange { black: [20, 60], white: [255, 255] }, BlendRange::FULL]);
    blend_if.set(3, [BlendRange::FULL, BlendRange { black: [0, 0], white: [180, 220] }]);
    doc.layers[0].blend_if = blend_if.clone();
    let advanced = AdvancedBlending {
        knockout: Knockout::Deep,
        blend_interior: true,
        blend_clipped: false,
        transparency_shapes: false,
        layer_mask_hides_effects: true,
        vector_mask_hides_effects: true,
    };
    doc.layers[0].advanced = advanced;
    let (back, doc) = same_after_a_round_trip(&doc);
    assert_eq!(back, doc);
    assert_eq!((back.layers[0].excluded_channels, &back.layers[0].blend_if, back.layers[0].advanced), (0b101, &blend_if, advanced));
}

#[test]
fn video_layer_frames_survive_roundtrip() {
    use kition_photo_doc::{Timeline, VideoData, VideoSource};
    use kition_photo_geom::Rect;
    let mut doc = Document::new("Vid", kition_photo_geom::Size { width: 8, height: 6 }, ColorMode::Rgb, SampleType::U8);
    doc.timeline = Some(Timeline::new(3, 24.0));
    let fmt = doc.pixel_format();
    let mut l = Layer::raster("Clip", fmt);
    let mut frames = Vec::new();
    for i in 0..3u8 {
        let mut s = kition_photo_raster::Surface::new(fmt);
        let v = f32::from(i) / 2.0;
        s.fill_rect(Rect::new(0, 0, 8, 6), &kition_photo_raster::from_rgba(&fmt, [v, 0.0, 1.0 - v, 1.0]));
        frames.push(s);
    }
    let mut vd = VideoData::new(frames, 24.0);
    vd.source = VideoSource::File { path: "/tmp/seq".into() };
    vd.show_altered = false;
    l.video = Some(vd);
    doc.layers.push(l);
    let back = round_trip(&doc);
    let v = back.layers.last().unwrap().video.as_ref().expect("video survived");
    assert_eq!(v.frames.len(), 3);
    assert_eq!(v.fps, 24.0);
    assert!(!v.show_altered);
    assert_eq!(v.source, VideoSource::File { path: "/tmp/seq".into() });
    assert_eq!(back.timeline.as_ref().unwrap().duration, 3);
    let mut px = [[0.0f32; 4]; 1];
    v.frames[2].read_rgba_into(Rect::from_xywh(1, 1, 1, 1), &mut px);
    assert!(px[0][0] > 0.9 && px[0][2] < 0.1, "frame 2 is reddish: {:?}", px[0]);
}

/// JSON has no NaN or infinity: such a value stored as `null` would make the image never open
/// again, so the save is refused instead, naming the value; finite documents are unaffected.
#[test]
fn a_non_finite_float_is_refused_at_save_rather_than_breaking_every_later_load() {
    use kition_photo_doc::Adjustment;
    type Mutate = Box<dyn Fn(&mut Document)>;
    let base = rich_doc(ColorMode::Rgb, SampleType::U8);
    let exposure = |exposure: f32, gamma: f32| Layer::new("adj", LayerContent::Adjustment(Adjustment::Exposure { exposure, offset: 0.0, gamma }));
    let cases: Vec<(&str, Mutate)> = vec![
        (
            "exposure",
            Box::new(move |d| {
                d.insert_above(None, exposure(f32::NAN, 1.0));
            }),
        ),
        (
            "gamma",
            Box::new(move |d| {
                d.insert_above(None, exposure(0.0, f32::NEG_INFINITY));
            }),
        ),
        ("dpi", Box::new(|d| d.resolution_dpi = f32::INFINITY)),
    ];
    for (field, mutate) in cases {
        let mut doc = base.clone();
        mutate(&mut doc);
        let message = kphoto::save(&doc, None).expect_err(field).to_string();
        assert!(message.contains(field) && message.contains("NaN or infinite"), "{field}: {message}");
    }
    let mut doc = without_caches(&base);
    doc.insert_above(None, exposure(0.5, 1.0));
    let (back, doc) = same_after_a_round_trip(&doc);
    assert_eq!(back, doc);
}

/// A damaged file is refused, never a panic: cut anywhere, a byte changed, another kit's file, a
/// newer format, content that is not a KDM state, a `meta.json` naming another document.
#[test]
fn damaged_files_are_refused_without_a_panic() {
    let bytes = kphoto::save(&rich_doc(ColorMode::Rgb, SampleType::U8), None).unwrap();
    for cut in (0..bytes.len()).step_by(bytes.len() / 97 + 1) {
        assert!(kphoto::open(&bytes[..cut]).is_err(), "cut at {cut}");
    }
    let mut rng = Rng::new(11);
    for _ in 0..200 {
        let mut flipped = bytes.clone();
        let at = (rng.next() as usize) % flipped.len();
        flipped[at] ^= 1 << (rng.next() % 8);
        let _ = kphoto::open(&flipped);
    }
    let file = kition_photo_format::read(&bytes).unwrap();
    let other_document = kition_photo_format::Container {
        meta: kition_photo_format::Meta { doc_id: "00000000-0000-4000-8000-000000000000".into(), ..file.meta.clone() },
        ..file.clone()
    };
    let message = kphoto::open(&kition_photo_format::write(&other_document).unwrap()).err().unwrap().to_string();
    assert!(message.starts_with("damaged"), "{message}");
    let not_a_kdm_state = kition_photo_format::Container { content: b"{\"words\":1}".to_vec(), ..file };
    let message = kphoto::open(&kition_photo_format::write(&not_a_kdm_state).unwrap()).err().unwrap().to_string();
    assert!(message.starts_with("damaged"), "{message}");
}

/// A package missing one of its assets still opens, and asks for the missing bytes.
#[test]
fn a_package_missing_an_asset_opens_and_wants_it() {
    let bytes = kphoto::save(&rich_doc(ColorMode::Rgb, SampleType::U8), None).unwrap();
    let mut file = kition_photo_format::read(&bytes).unwrap();
    let (gone, _) = file.extra.remove(0);
    let opened = kphoto::open(&kition_photo_format::write(&file).unwrap()).unwrap();
    assert!(opened.session.wanted_assets().iter().any(|hash| gone.ends_with(hash.as_str())), "{gone}");
}

/// Each tile is stored once: a package names every asset by the SHA-256 of its bytes, so two
/// layers with the same pixels hold one set of tile assets.
#[test]
fn identical_tiles_are_stored_once() {
    let mut doc = Document::new("d", kition_photo_doc::Size::new(600, 300), ColorMode::Rgb, SampleType::U8);
    let mut a = Layer::raster("a", doc.pixel_format());
    scribble(a.surface_mut().unwrap(), 5, false);
    let b = a.duplicate();
    let per_layer = a.surface().unwrap().tile_count();
    doc.layers.push(a);
    doc.layers.push(b);
    let file = kition_photo_format::read(&kphoto::save(&doc, None).unwrap()).unwrap();
    let tiles = kition_photo_format::packed_assets(&file.extra).into_iter().filter(|(_, bytes)| bytes.starts_with(&[0x28, 0xb5, 0x2f, 0xfd])).count();
    assert_eq!(tiles, per_layer);
    assert_eq!(kition_photo_format::packed_assets(&file.extra).len(), file.extra.len(), "every entry is an asset under its own hash, none twice");
}
