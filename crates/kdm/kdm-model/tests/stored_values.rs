//! The values a document's content holds follow kition-sdk's `KitModel` M28 to M30 (plan
//! 2026-12-05-office-shared-types step 8): lower camel case member names and words, a value of
//! several shapes told apart by `kind`, no `null`, bytes as asset references. The first test scans
//! the content of a document that uses every layer kind and every part of the image; the second
//! states, by hand from those rules, the exact objects of a pixel layer with its tiles, a type
//! layer, an object layer and an adjustment layer.

mod common;

use std::sync::Arc;

use kdm_model::{Nodes, PhotoModel, write_document};
use kition_kit::kdm::asset::{AssetRef, sha256_hex};
use kition_kit::kdm::{ActorId, DocId, KdmState, Origin};
use kition_kit::session::{IdMap, KitModel, MemoryBlobs};
use kition_photo_color::{BlendMode, Color, ColorMode, PixelFormat, SampleType};
use kition_photo_doc::text::{CharStyle, ParagraphRun, ParagraphStyle, TextRun, TextShape};
use kition_photo_doc::*;
use kition_photo_geom::TileCoord;
use serde_json::{Value, json};

/// The content (`content.json`) a KDM state made from `document` holds.
fn content_of(document: &Document) -> Value {
    let mut ids = IdMap::default();
    let mut nodes = Nodes::default();
    let mut blobs = MemoryBlobs::default();
    let (kdm_state, ()) = KdmState::create_with(PhotoModel::schema(), DocId::new(), ActorId::from_u64(1).unwrap(), &Origin::system("import"), |tx| {
        write_document(tx, document, &mut ids, &mut nodes, &mut blobs).map(|_| ())
    })
    .unwrap();
    serde_json::from_slice(&kdm_state.content_snapshot().unwrap()).unwrap()
}

/// `rich_doc` with what it lacks: a video layer, an adjustment kept for the PSD and one without
/// settings, a group that is an artboard, a custom contour, a comment, a layer comp, a character
/// style and variables.
fn every_part() -> Document {
    let mut doc = common::rich_doc(ColorMode::Rgb, SampleType::U8);
    let pf = doc.pixel_format();
    let mut video = Layer::raster("Video", pf);
    let mut frame = Surface::new(pf);
    frame.write_pixel(3, 3, &[1.0, 0.0, 0.0, 1.0]);
    video.video = Some(VideoData { sound: None, frames: vec![frame], source: VideoSource::Blank, fps: 30.0, show_altered: false });
    let kept = Layer::new("Kept", LayerContent::Adjustment(Adjustment::Unsupported { psd_key: "blwh".into(), raw: vec![1, 2, 3, 4] }));
    let invert = Layer::new("Invert", LayerContent::Adjustment(Adjustment::Invert));
    let mut board = Layer::group("Board", vec![]);
    if let LayerContent::Group(group) = &mut board.content {
        group.artboard = Some(Artboard {
            rect: kition_photo_geom::Rect::new(0, 0, 100, 80),
            background: ArtboardBackground::Custom(Color::WHITE),
            preset: String::new(),
        });
    }
    let mut shadowed = Layer::raster("Shadowed", pf);
    let mut shadow = Effect::default_drop_shadow();
    if let Effect::DropShadow(shadow) = &mut shadow {
        shadow.contour = Contour::Custom {
            name: "Cone".into(),
            points: vec![adjust::CurvePoint { input: 0.0, output: 0.0 }, adjust::CurvePoint { input: 1.0, output: 1.0 }],
        };
    }
    shadowed.effects.items.push(shadow);
    shadowed.link_group = Some(7);
    let layer = shadowed.id;
    doc.layers.extend([video, kept, invert, board, shadowed]);

    let id = || kition_photo_doc::comments::fresh_object_id().unwrap();
    let first = Comment {
        id: id(),
        author: "Agent".into(),
        name: None,
        body: "Check the horizon".into(),
        created: Some("2026-12-03T09:00:00Z".into()),
        mentions: Vec::new(),
    };
    doc.comments.push(CommentThread::new(id(), ThreadAnchor::on_image([12.0, 30.0]), first));
    doc.layer_comps.push(LayerComp {
        id: 1,
        name: "Comp 1".into(),
        comment: "".into(),
        apply_visibility: true,
        apply_position: true,
        apply_appearance: true,
        states: vec![CompLayerState {
            layer,
            visible: Some(true),
            position: Some((2, 3)),
            appearance: Some(CompAppearance { blend: BlendMode::Screen, opacity: 0.5, fill_opacity: 1.0, effects: Effects::default() }),
        }],
    });
    let attrs = json!({"fontSize": 40.0, "underline": true}).as_object().cloned().unwrap();
    doc.text_styles.character.push(text_styles::CharacterStyleDef { id: 1, name: "Big".into(), attrs });
    doc.variables = Variables {
        defs: vec![VariableDef {
            name: "shown".into(),
            layer,
            kind: VarKind::PixelReplacement { method: PixelMethod::AsIs, align: PixelAlign::TopLeft, clip: true },
        }],
        data_sets: vec![DataSet {
            name: "first".into(),
            values: vec![DataValue { variable: "shown".into(), value: variables::Value::Pixels("a.png".into()) }],
        }],
        ..Default::default()
    };
    doc
}

/// Members whose keys are data, not member names: a surface's tiles by `"x,y"`, the guides by key.
const DATA_KEYS: [&str; 2] = ["tiles", "guides"];

/// Members whose strings are text a person or a file gave (a name, a font, a path, a comment's
/// words, a PSD key) or an object id, never one of the model's words.
const FREE_TEXT: [&str; 27] = [
    "name",
    "fontFamily",
    "fontStyle",
    "postscriptName",
    "fileName",
    "path",
    "comment",
    "author",
    "created",
    "body",
    "insert",
    "xmp",
    "key",
    "value",
    "variable",
    "psdKey",
    "signature",
    "preset",
    "language",
    "layer",
    "layers",
    "ids",
    "styles",
    "frames",
    "mask",
    "text",
    "surface",
];

fn is_camel(text: &str) -> bool {
    text.chars().next().is_some_and(|first| first.is_ascii_lowercase()) && text.chars().all(|c| c.is_ascii_alphanumeric())
}

fn is_word(text: &str) -> bool {
    text.chars().next().is_some_and(|first| first.is_ascii_alphabetic()) && text.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// What in `value` (held by member `member`, at `path`) breaks the value rules.
fn scan(value: &Value, member: &str, path: &str, out: &mut Vec<String>) {
    match value {
        Value::Null => out.push(format!("{path}: null")),
        Value::String(text) => {
            if !FREE_TEXT.contains(&member) && is_word(text) && !is_camel(text) {
                out.push(format!("{path}: the word {text:?} is not lower camel case"));
            }
        }
        Value::Array(items) => {
            for (index, item) in items.iter().enumerate() {
                scan(item, member, &format!("{path}[{index}]"), out);
            }
        }
        Value::Object(members) => {
            // A kept member holds another format's own data as it was read.
            if member.ends_with("Kept") {
                return;
            }
            let data = DATA_KEYS.contains(&member);
            if !data && members.len() == 1 && members.keys().all(|key| key.starts_with(|c: char| c.is_ascii_uppercase())) {
                out.push(format!("{path}: a value of several shapes that does not name its shape by `kind`"));
            }
            for (key, item) in members {
                if !data && !is_camel(key) {
                    out.push(format!("{path}.{key}: not a lower camel case name"));
                }
                if key == "kind" && !data && !item.as_str().is_some_and(is_camel) {
                    out.push(format!("{path}.kind: {item} does not name a shape"));
                }
                scan(item, if data { member } else { key }, &format!("{path}.{key}"), out);
            }
        }
        Value::Bool(_) | Value::Number(_) => {}
    }
}

#[test]
fn every_stored_value_follows_the_value_rules() {
    let content = content_of(&every_part());
    let objects = content["objects"].as_object().unwrap();
    let mut kinds: Vec<&str> = objects.values().filter(|object| object["$type"] == "Layer").filter_map(|object| object["kind"].as_str()).collect();
    kinds.sort_unstable();
    kinds.dedup();
    assert_eq!(kinds, ["adjustment", "fill", "group", "raster", "shape", "smart", "text"], "every layer kind is in the scan");
    for wanted in ["Surface", "Channel", "Style", "TextBody", "Comp", "Path", "Pattern", "CommentThread", "Comment"] {
        assert!(objects.values().any(|object| object["$type"] == wanted), "the scan holds a {wanted}");
    }
    let image = &objects["image"];
    assert!(image["icc"].is_object() && image["guides"].is_object() && image["docState"].is_object(), "{image}");
    assert!(objects.values().any(|object| object["extra"]["video"].is_object()), "a video layer");

    let mut broken = Vec::new();
    for (id, object) in objects {
        for (field, value) in object.as_object().unwrap() {
            if field != "$type" {
                scan(value, field, &format!("{id}.{field}"), &mut broken);
            }
        }
    }
    assert!(broken.is_empty(), "values that break the rules:\n{}", broken.join("\n"));
}

/// Every number as an `f32`, as the model holds it, so a hand-written `0.1` is the stored one.
fn numbers_as_f32(value: Value) -> Value {
    match value {
        Value::Number(number) => json!(f64::from(number.as_f64().unwrap_or(f64::NAN) as f32)),
        Value::Array(items) => Value::Array(items.into_iter().map(numbers_as_f32).collect()),
        Value::Object(members) => Value::Object(members.into_iter().map(|(key, item)| (key, numbers_as_f32(item))).collect()),
        other => other,
    }
}

/// The layer named `name` in `content`, and the content's objects.
fn layer<'a>(content: &'a Value, name: &str) -> &'a Value {
    content["objects"].as_object().unwrap().values().find(|object| object["$type"] == "Layer" && object["name"] == name).unwrap()
}

fn same(actual: &Value, expected: Value) {
    assert_eq!(numbers_as_f32(actual.clone()), numbers_as_f32(expected.clone()), "\nactual:   {actual}\nexpected: {expected}");
}

/// What every layer of [`exact`] stores beside its own members: its locks, its PSD bookkeeping
/// (no label, every channel, every pixel blending, the Advanced Blending defaults) and its style's
/// settings (on, nothing kept).
fn common_members(name: &str, number: u64, kind: &str) -> serde_json::Map<String, Value> {
    json!({
        "$type": "Layer",
        "name": name,
        "number": number,
        "kind": kind,
        "hidden": false,
        "locks": {"transparentPixels": false, "pixels": false, "position": false, "artboard": false, "all": false},
        "blend": "normal",
        "opacity": 1.0,
        "fillOpacity": 1.0,
        "clipped": false,
        "extra": {
            "label": "none",
            "excludedChannels": 0,
            "blendIf": {"ranges": []},
            "advanced": {
                "knockout": "none",
                "blendInterior": false,
                "blendClipped": true,
                "transparencyShapes": true,
                "layerMaskHidesEffects": false,
                "vectorMaskHidesEffects": false
            }
        },
        "styleSettings": {"hidden": false}
    })
    .as_object()
    .cloned()
    .unwrap()
}

#[test]
fn a_pixel_layer_a_type_layer_an_object_layer_and_an_adjustment_layer_are_stored_as_the_rules_write_them() {
    let mut doc = Document::new("t", Size::new(64, 64), ColorMode::Rgb, SampleType::U8);
    let mut pixels = Layer::raster("Pixels", PixelFormat::RGBA8);
    pixels.id = LayerId(1);
    pixels.surface_mut().unwrap().write_pixel(3, 4, &[1.0, 0.0, 0.0, 1.0]);
    let tile = kition_photo_format::encode_tile(PixelFormat::RGBA8, pixels.surface_mut().unwrap().tile(TileCoord { tx: 0, ty: 0 }).unwrap());

    let style = CharStyle { font_family: "Inter".into(), font_size: 24.0, ..CharStyle::default() };
    let mut title = Layer::new(
        "Title",
        LayerContent::Text(TextLayer {
            text: "Hi".into(),
            font_family: "Inter".into(),
            font_size: 24.0,
            color: Color::BLACK,
            transform: Affine::translate(10.0, 20.0),
            cache: None,
            psd_raw: None,
            runs: vec![TextRun { len: 2, style }],
            paragraphs: vec![ParagraphRun { len: 2, style: ParagraphStyle::default() }],
            shape: TextShape::Point,
            orientation: text::Orientation::Horizontal,
            antialias: text::AntiAlias::Smooth,
            warp: None,
        }),
    );
    title.id = LayerId(2);

    let inner = Arc::new(vec![7u8, 8, 9]);
    let mut object = Layer::new(
        "Object",
        LayerContent::Smart(ObjectLayer {
            source: SmartSource::Embedded { file_name: "inner.png".into(), bytes: inner.clone() },
            transform: Affine::scale(0.5),
            editable_filters: vec![],
            cache: None,
            psd_raw: None,
            filters_enabled: true,
            filter_mask: None,
            warp: None,
            stack_mode: None,
            perspective: None,
        }),
    );
    object.id = LayerId(3);

    let mut exposure = Layer::new("Exposure", LayerContent::Adjustment(Adjustment::Exposure { exposure: 0.5, offset: 0.0, gamma: 1.0 }));
    exposure.id = LayerId(4);
    doc.layers = vec![pixels, title, object, exposure];

    let content = content_of(&doc);

    // A pixel layer: its pixels are its `tiles` map, each tile an asset reference to the tile
    // codec's bytes; it stores no `data`.
    let mut expected = common_members("Pixels", 1, "raster");
    expected.insert(
        "tiles".into(),
        json!({"0,0": {"asset": format!("kition-asset:{}", sha256_hex(&tile)), "mime": "application/x-kition-photo-tile+zstd", "size": tile.len()}}),
    );
    same(layer(&content, "Pixels"), Value::Object(expected));

    // A type layer: its font, size, colour, frame and anti-aliasing are `data`; its characters
    // are a `TextBody` whose runs carry the character and paragraph styles as marks.
    let stored = layer(&content, "Title");
    let mut expected = common_members("Title", 2, "text");
    expected.insert(
        "data".into(),
        json!({
            "fontFamily": "Inter",
            "fontSize": 24.0,
            "color": {"rgb": "#000000"},
            "transform": {"a": 1.0, "b": 0.0, "c": 0.0, "d": 1.0, "e": 10.0, "f": 20.0},
            "shape": {"kind": "point"},
            "orientation": "horizontal",
            "antialias": "smooth"
        }),
    );
    expected.insert("text".into(), stored["text"].clone());
    same(stored, Value::Object(expected));
    let body = &content["objects"][stored["text"].as_str().unwrap()];
    same(
        body,
        json!({
            "$type": "TextBody",
            "content": [{
                "insert": "Hi",
                "attributes": {
                    "run": 0,
                    "paragraphRun": 0,
                    "char": {
                        "fontFamily": "Inter",
                        "fontStyle": "",
                        "weight": 400,
                        "italic": false,
                        "fontSize": 24.0,
                        "color": {"rgb": "#000000"},
                        "tracking": 0.0,
                        "baselineShift": 0.0,
                        "horizontalScale": 1.0,
                        "verticalScale": 1.0,
                        "underline": false,
                        "strikethrough": false,
                        "fauxBold": false,
                        "fauxItalic": false,
                        "kerning": "metrics",
                        "manualKerning": 0.0,
                        "caps": "normal",
                        "ligatures": true,
                        "discretionaryLigatures": false,
                        "features": [],
                        "variations": []
                    },
                    "paragraph": {
                        "align": "left",
                        "firstLineIndent": 0.0,
                        "startIndent": 0.0,
                        "endIndent": 0.0,
                        "spaceBefore": 0.0,
                        "spaceAfter": 0.0,
                        "autoLeading": 1.2,
                        "direction": "auto",
                        "hyphenate": false
                    }
                }
            }]
        }),
    );

    // An object layer: where its contents come from is a value of two shapes, named by `kind`;
    // embedded contents are an asset reference, never bytes.
    let mut expected = common_members("Object", 3, "smart");
    expected.insert(
        "data".into(),
        json!({
            "source": {
                "kind": "embedded",
                "fileName": "inner.png",
                "contents": {"asset": format!("kition-asset:{}", sha256_hex(&inner)), "mime": "application/octet-stream", "size": 3}
            },
            "transform": {"a": 0.5, "b": 0.0, "c": 0.0, "d": 0.5, "e": 0.0, "f": 0.0},
            "editableFilters": [],
            "filtersEnabled": true
        }),
    );
    same(layer(&content, "Object"), Value::Object(expected));
    assert_eq!(AssetRef::of_bytes(&inner, "application/octet-stream").asset, format!("kition-asset:{}", sha256_hex(&inner)));

    // An adjustment layer: its settings are `data`, the adjustment named by `kind`.
    let mut expected = common_members("Exposure", 4, "adjustment");
    expected.insert("data".into(), json!({"kind": "exposure", "exposure": 0.5, "offset": 0.0, "gamma": 1.0}));
    same(layer(&content, "Exposure"), Value::Object(expected));
}

/// A document holding a member made automatic over its style (plan 2026-12-05-office-shared-types
/// step 8): character style 1 sets a fixed leading, a paragraph style makes the leading automatic
/// again, and the type layer's second run is in style 1 with an automatic leading (its override).
fn automatic_over_a_style() -> Document {
    use kition_photo_doc::text_styles::{CharacterStyleDef, ParagraphStyleDef};
    let mut doc = common::rich_doc(ColorMode::Rgb, SampleType::U8);
    let set = |value: Value| value.as_object().unwrap().clone();
    doc.text_styles.character.push(CharacterStyleDef { id: 1, name: "Fixed".into(), attrs: set(json!({"leading": 30, "fontSize": 18})) });
    doc.text_styles.paragraph.push(ParagraphStyleDef {
        id: 1,
        name: "Loose".into(),
        paragraph: Default::default(),
        character: set(json!({"leading": {"kind": "auto"}, "language": {"kind": "auto"}})),
    });
    let text = doc.layers.iter_mut().find_map(|layer| match &mut layer.content {
        LayerContent::Text(text) => Some(text),
        _ => None,
    });
    let run = &mut text.unwrap().runs[1].style;
    *run = CharStyle { font_size: 18.0, leading: None, style_sheet: Some(1), ..run.clone() };
    doc
}

/// The type layer's second run's overrides of its styles.
fn second_run_overrides(doc: &Document) -> kition_photo_doc::text_styles::StyleAttrs {
    let text = doc.layers.iter().find_map(|layer| match &layer.content {
        LayerContent::Text(text) => Some(text),
        _ => None,
    });
    doc.text_styles.char_overrides(&text.unwrap().runs[1].style, None, "")
}

/// A run whose leading is automatic under a style with a fixed leading, and a style that makes the
/// leading and the language automatic over its basis: `{"kind":"auto"}` in the content, never
/// `null` (which the content never holds), and read back the same through the KDM state.
#[test]
fn a_member_made_automatic_over_its_style_round_trips_through_the_kdm_state_and_the_file() {
    let doc = automatic_over_a_style();
    assert_eq!(second_run_overrides(&doc), json!({"leading": {"kind": "auto"}}).as_object().unwrap().clone());
    let content = content_of(&doc);
    let styles = &content["objects"]["image"]["docState"]["textStyles"];
    assert_eq!(styles["paragraph"][0]["character"], json!({"leading": {"kind": "auto"}, "language": {"kind": "auto"}}), "{styles}");

    let mut ids = IdMap::default();
    let mut nodes = Nodes::default();
    let mut blobs = MemoryBlobs::default();
    let (kdm_state, ()) = KdmState::create_with(PhotoModel::schema(), DocId::new(), ActorId::from_u64(1).unwrap(), &Origin::system("import"), |tx| {
        write_document(tx, &doc, &mut ids, &mut nodes, &mut blobs).map(|_| ())
    })
    .unwrap();
    let back = kdm_model::read_document(&kdm_state, &blobs).unwrap().document;
    assert_eq!(back.text_styles, doc.text_styles);
    assert_eq!(second_run_overrides(&back), second_run_overrides(&doc), "the run keeps its automatic leading as an override");

    // And through the file: saved as a `.kphoto` and opened again.
    let file = kdm_model::kphoto::open_document(&kdm_model::kphoto::save(&doc, None).unwrap()).unwrap();
    assert_eq!(file.text_styles, doc.text_styles);
    assert_eq!(second_run_overrides(&file), second_run_overrides(&doc), "the file keeps the automatic leading too");
}

/// The members named by the shared vocabulary: the image's bit depth and a pixel format's are the
/// integer `bitDepth` (8, 16 or 32), a pixel format's alpha channel is `alphaChannel`, Lock
/// Transparent Pixels is `locks.transparentPixels`, manual kerning is `manualKerning`, and a
/// paragraph style's members are `paragraph` and `character`. Each is read back the same, through
/// the KDM state and the file; the old names (`depth`, `sample`, `alpha`, `locks.opacity`, `kern`,
/// `paraAttrs`, `charAttrs`) are not stored, and a pixel format or locks in the old form are refused.
#[test]
fn members_named_by_the_vocabulary_are_stored_by_those_names_and_read_back() {
    use kition_photo_doc::text_styles::ParagraphStyleDef;
    for depth in SampleType::ALL {
        let mut doc = common::rich_doc(ColorMode::Rgb, depth);
        let set = |value: Value| value.as_object().unwrap().clone();
        doc.text_styles.paragraph.push(ParagraphStyleDef {
            id: 1,
            name: "Centered".into(),
            paragraph: set(json!({"align": "center"})),
            character: set(json!({"fontSize": 14})),
        });
        doc.layers[0].locks.transparency = true;
        let mut surface = Surface::new(doc.pixel_format());
        surface.fill_rect(kition_photo_geom::Rect::new(0, 0, 4, 4), &[1.0, 0.0, 0.0, 1.0]);
        doc.patterns.push(Pattern::new("Red", surface, 4, 4));

        let content = content_of(&doc);
        let image = &content["objects"]["image"];
        assert_eq!(image["bitDepth"], json!(depth.bits()), "{depth:?}");
        assert!(image.get("depth").is_none(), "{depth:?}");
        let pattern = content["objects"]
            .as_object()
            .unwrap()
            .values()
            .find(|object| object["$type"] == "Pattern" && object["name"] == "Red")
            .expect("the pattern");
        assert_eq!(pattern["pixels"]["format"], json!({"mode": "rgb", "bitDepth": depth.bits(), "alphaChannel": true}), "{depth:?}");
        let locked = content["objects"].as_object().unwrap().values().find(|object| object["locks"]["transparentPixels"] == true);
        assert!(locked.is_some(), "{depth:?}: no layer stores locks.transparentPixels");
        let styles = &image["docState"]["textStyles"]["paragraph"][0];
        assert_eq!((&styles["paragraph"], &styles["character"]), (&json!({"align": "center"}), &json!({"fontSize": 14})), "{depth:?}");
        let text = content.to_string();
        for old in ["\"sample\"", "\"kern\"", "\"paraAttrs\"", "\"charAttrs\""] {
            assert!(!text.contains(old), "{depth:?}: the content still holds {old}");
        }
        assert!(text.contains("\"manualKerning\":120"), "{depth:?}: the run's manual kerning");

        let kdm_state = kdm_state_of(&doc);
        let (clean, report) = conforms(&kdm_state);
        assert!(clean, "{depth:?}: {report}");
        let file = kdm_model::kphoto::open_document(&kdm_model::kphoto::save(&doc, None).unwrap()).unwrap();
        assert_eq!(file.depth, depth);
        assert_eq!(file.layers[0].locks, doc.layers[0].locks);
        assert_eq!(file.text_styles, doc.text_styles);
        assert_eq!(file.patterns.iter().find(|pattern| pattern.name == "Red").map(|pattern| pattern.surface.format()), Some(doc.pixel_format()));
    }

    let format = json!({"mode": "rgb", "bitDepth": 16, "alphaChannel": false});
    let read: PixelFormat = kition_photo_doc::stored::from_value(format.clone()).unwrap();
    assert_eq!(read, PixelFormat::new(ColorMode::Rgb, SampleType::U16, false));
    assert_eq!(kition_photo_doc::stored::to_value(&read).unwrap(), format);
    for refused in [
        json!({"mode": "rgb", "sample": "u16", "alpha": false}),
        json!({"mode": "rgb", "bitDepth": 12, "alphaChannel": false}),
        json!({"mode": "rgb", "bitDepth": "u16", "alphaChannel": false}),
    ] {
        assert!(kition_photo_doc::stored::from_value::<PixelFormat>(refused.clone()).is_err(), "{refused}");
    }
    assert!(
        kition_photo_doc::stored::from_value::<Locks>(json!({"opacity": true, "pixels": false, "position": false, "artboard": false, "all": false}))
            .is_err()
    );
}

// ---------- conformance to the schema (KitModel M31) ----------

/// `every_part` with every other value the content can hold: every adjustment, fill, layer
/// effect, effect paint and contour, live shape, warp and frame, a pixel layer whose untouched
/// pixels are not transparent, a white artboard, Blend If ranges, a linked layer, a video layer
/// from a file, a fully set character and paragraph style with its style references, paragraph
/// styles making members automatic, every variable and data value, slices, a timeline, the
/// measurement marks, a comp holding a whole layer style, and a comment anchored on a layer.
fn every_feature() -> Document {
    use kition_photo_doc::adjust::{CurvePoint, LevelsChannel, ToneSpace};
    use kition_photo_doc::text::{AntiAlias, Caps, FontFeature, FontVariation, Kerning, Orientation, TextAlign, TextDirection, TextWarp};
    use kition_photo_doc::text_styles::ParagraphStyleDef;
    let mut doc = every_part();
    let pf = doc.pixel_format();
    let pattern = doc.patterns[0].id.clone();
    let line = || vec![CurvePoint { input: 0.0, output: 0.0 }, CurvePoint { input: 0.5, output: 0.6 }, CurvePoint { input: 1.0, output: 1.0 }];

    let adjustments = [
        Adjustment::BrightnessContrast { brightness: 20.0, contrast: -10.0, legacy: true },
        Adjustment::Levels {
            master: LevelsChannel { in_black: 0.1, ..LevelsChannel::default() },
            per_channel: Default::default(),
            space: ToneSpace::Cmyk,
            black: LevelsChannel { gamma: 1.2, ..LevelsChannel::default() },
        },
        Adjustment::Curves { master: line(), per_channel: [line(), line(), line()], space: ToneSpace::Lab, black: line() },
        Adjustment::Exposure { exposure: 0.5, offset: 0.01, gamma: 1.1 },
        Adjustment::Vibrance { vibrance: 0.1, saturation: -0.05 },
        Adjustment::ColorBalance { shadows: [1.0, 2.0, 3.0], midtones: [0.0; 3], highlights: [-1.0, 0.0, 1.0], preserve_luminosity: true },
        Adjustment::BlackWhite { weights: [0.4, 0.6, 0.4, 0.6, 0.2, 0.8], tint: Some([0.9, 0.8, 0.6]) },
        Adjustment::PhotoFilter { color: [1.0, 0.5, 0.0], density: 0.25, preserve_luminosity: true },
        Adjustment::ChannelMixer { matrix: [[1.0, 0.0, 0.0, 0.0], [0.0, 1.0, 0.0, 0.0], [0.0, 0.0, 1.0, 0.1]], monochrome: false },
        Adjustment::ColorLookup { name: "Warm".into(), lut: Some(Arc::new(vec![0.5; 24])), size: 2, tetrahedral: true, dither: true },
        Adjustment::ColorLookup { name: "Profile".into(), lut: None, size: 33, tetrahedral: false, dither: false },
        Adjustment::Posterize { levels: 4 },
        Adjustment::Threshold { level: 0.5 },
        Adjustment::GradientMap { stops: vec![(0.0, [0.0, 0.0, 0.0]), (1.0, [1.0, 0.9, 0.8])], reverse: true, dither: true },
        Adjustment::SelectiveColor { relative: true, adjustments: [[0.0, 0.05, -0.05, 0.0]; 9] },
    ];
    for (index, adjustment) in adjustments.into_iter().enumerate() {
        doc.layers.push(Layer::new(format!("Adjustment {index}"), LayerContent::Adjustment(adjustment)));
    }
    doc.layers.push(Layer::new(
        "Pattern fill",
        LayerContent::Fill(LayerFill::Pattern {
            name: "Scribble".into(),
            scale: 0.5,
            id: pattern.clone(),
            angle: 15.0,
            link: false,
            phase: (2.0, 3.0),
        }),
    ));
    let mut solid = Layer::raster("Solid", pf);
    solid.content = LayerContent::Raster(Surface::with_default(pf, &vec![0.5; pf.channels()]));
    doc.layers.push(solid);

    // Every layer effect, effect paint and contour.
    let common = || FxCommon::new(BlendMode::Screen, 0.75);
    let cone = Contour::Custom { name: "Cone".into(), points: vec![CurvePoint { input: 0.0, output: 1.0 }, CurvePoint { input: 1.0, output: 0.0 }] };
    let gradient = LayerGradient { opacity_stops: vec![(0.0, 1.0), (1.0, 0.5)], ..LayerGradient::default() };
    let glow = LayerStyleGlow {
        common: common(),
        paint: FxPaint::Color(Color::rgb(1.0, 1.0, 0.0)),
        technique: GlowTechnique::Softer,
        spread: 0.1,
        size: 5.0,
        contour: Contour::Linear,
        anti_alias: false,
        range: 0.5,
        jitter: 0.1,
        noise: 0.05,
        source: GlowSource::Edge,
    };
    let Effect::DropShadow(shadow) = Effect::default_drop_shadow() else { unreachable!() };
    let mut styled = Layer::raster("Styled", pf);
    styled.effects.items = vec![
        Effect::DropShadow(shadow.clone()),
        Effect::InnerShadow(LayerStyleShadow { contour: cone.clone(), knocks_out: false, ..shadow }),
        Effect::OuterGlow(glow.clone()),
        Effect::InnerGlow(LayerStyleGlow {
            paint: FxPaint::Gradient(gradient.clone()),
            technique: GlowTechnique::Precise,
            source: GlowSource::Center,
            ..glow
        }),
        Effect::Stroke(StrokeFx {
            common: common(),
            size: 3.0,
            position: StrokePosition::Outside,
            paint: FxPaint::Pattern { name: "Scribble".into(), id: pattern.clone(), scale: 1.0 },
        }),
        Effect::ColorOverlay { common: common(), color: Color::rgba(0.1, 0.2, 0.3, 0.4) },
        Effect::GradientOverlay { common: common(), gradient, dither: false },
        Effect::PatternOverlay {
            common: common(),
            name: "Scribble".into(),
            id: pattern.clone(),
            scale: 1.0,
            angle: 10.0,
            link: true,
            phase: (1.0, 2.0),
        },
        Effect::Satin(Satin {
            common: common(),
            color: Color::BLACK,
            angle: 19.0,
            distance: 11.0,
            size: 14.0,
            contour: cone.clone(),
            anti_alias: true,
            invert: true,
        }),
        Effect::BevelEmboss(Bevel {
            hidden: false,
            style: BevelStyle::PillowEmboss,
            technique: BevelTechnique::ChiselHard,
            depth: 1.0,
            up: false,
            size: 5.0,
            soften: 1.0,
            angle: 120.0,
            altitude: 30.0,
            use_global_light: true,
            gloss_contour: cone,
            highlight: BevelLight::new(BlendMode::Screen, 0.75),
            highlight_color: Color::WHITE,
            shadow: BevelLight::new(BlendMode::Multiply, 0.75),
            shadow_color: Color::BLACK,
            contour: Some(BevelContour::default()),
            texture: Some(BevelTexture {
                name: "Scribble".into(),
                id: pattern.clone(),
                scale: 1.0,
                depth: -0.5,
                invert: true,
                link: true,
                phase: (0.0, 1.0),
            }),
        }),
    ];
    styled.effects.reference = Some((4.0, 5.0));
    styled.blend_if.set(0, [BlendRange { black: [10, 20], white: [200, 250] }, BlendRange::FULL]);
    styled.blend_if.set(2, [BlendRange::FULL, BlendRange { black: [0, 0], white: [128, 140] }]);
    styled.excluded_channels = 0b10;
    styled.link_group = Some(u64::MAX);
    doc.layers.push(styled);

    // Every live shape.
    let shape = |live: LiveShape, stroke: Option<ShapeStroke>| {
        Layer::new(
            "Live shape",
            LayerContent::Shape(ShapeLayer { path: common::vector_path(), fill: None, stroke, live: Some(live), cache: None, psd_raw: None }),
        )
    };
    let stroke = ShapeStroke {
        paint: LayerFill::gradient(vec![(0.0, Color::BLACK), (1.0, Color::WHITE)], 0.0, 1.0, GradientStyle::Radial, false),
        ..ShapeStroke::default()
    };
    doc.layers.extend([
        shape(LiveShape::Ellipse { rect: [1.0, 2.0, 30.0, 40.0] }, Some(stroke)),
        shape(LiveShape::Polygon { rect: [1.0, 2.0, 30.0, 40.0], sides: 5, star_ratio: 0.5 }, None),
        shape(LiveShape::Line { from: [0.0, 0.0], to: [10.0, 5.0], weight: 2.0 }, None),
    ]);

    // A type layer whose run and paragraph set every member and name their styles.
    let char_style = CharStyle {
        font_family: "Inter".into(),
        font_style: "Bold".into(),
        postscript_name: Some("Inter-Bold".into()),
        weight: 700,
        italic: true,
        font_size: 18.0,
        leading: Some(22.0),
        kerning: Kerning::Optical,
        caps: Caps::SmallCaps,
        features: vec![FontFeature { tag: "ss01".into(), value: 1 }],
        variations: vec![FontVariation { axis: "wght".into(), value: 700.0 }],
        language: Some("en-GB".into()),
        style_sheet: Some(1),
        ..CharStyle::default()
    };
    let paragraph = ParagraphStyle { align: TextAlign::JustifyAll, direction: TextDirection::Rtl, style_sheet: Some(1), ..ParagraphStyle::default() };
    doc.layers.push(Layer::new(
        "Styled type",
        LayerContent::Text(TextLayer {
            text: "Styled".into(),
            font_family: "Inter".into(),
            font_size: 18.0,
            color: Color::BLACK,
            transform: Affine::translate(4.0, 8.0),
            cache: None,
            psd_raw: None,
            runs: vec![TextRun { len: 6, style: char_style }],
            paragraphs: vec![ParagraphRun { len: 6, style: paragraph }],
            shape: TextShape::Point,
            orientation: Orientation::Horizontal,
            antialias: AntiAlias::WindowsLcd,
            warp: Some(TextWarp {
                style: kition_photo_geom::warp::WarpStyle::Flag,
                bend: -0.2,
                horizontal_distortion: 0.05,
                vertical_distortion: -0.05,
                orientation: kition_photo_geom::warp::WarpOrientation::Horizontal,
            }),
        }),
    ));
    let set = |value: Value| value.as_object().cloned().unwrap();
    doc.text_styles.paragraph.push(ParagraphStyleDef {
        id: 1,
        name: "Loose".into(),
        paragraph: set(json!({"align": "center", "spaceAfter": 6})),
        character: set(json!({"leading": {"kind": "auto"}, "language": {"kind": "auto"}, "postscriptName": {"kind": "auto"}, "fontSize": 12})),
    });
    doc.text_styles.basic.character = set(json!({"fontFamily": "Inter", "leading": 14, "language": "en"}));
    doc.text_styles.psd_raw = Some(json!({"styleSheets": [{"name": "Normal"}]}));

    // A video layer from a file, a white artboard.
    let mut film = Layer::raster("Film", pf);
    film.video = Some(VideoData {
        sound: None,
        frames: vec![Surface::new(pf)],
        source: VideoSource::File { path: "clip.mp4".into() },
        fps: 24.0,
        show_altered: true,
    });
    let mut board = Layer::group("White board", vec![film]);
    if let LayerContent::Group(group) = &mut board.content {
        group.artboard =
            Some(Artboard { rect: kition_photo_geom::Rect::new(0, 0, 64, 48), background: ArtboardBackground::White, preset: "Icon".into() });
    }
    let board_layer = board.id;
    doc.layers.push(board);

    // The image's other parts.
    doc.measurement = Measurement {
        scale: MeasurementScale { pixel_length: 100.0, logical_length: 2.5, units: "cm".into() },
        count_groups: vec![CountGroup { name: "Birds".into(), points: vec![[1.0, 2.0], [3.0, 4.0]], ..CountGroup::default() }],
        active_count_group: 0,
        ruler: Some(Ruler { start: [0.0, 0.0], end: [10.0, 0.0], protractor: Some([0.0, 10.0]) }),
    };
    doc.slices = Slices {
        group_name: "Web".into(),
        list: vec![
            Slice {
                id: 1,
                name: "Header".into(),
                rect: kition_photo_geom::Rect::new(0, 0, 100, 20),
                url: "https://example.com".into(),
                ..Slice::default()
            },
            Slice {
                id: 2,
                group_id: 1,
                origin: SliceOrigin::Layer,
                layer: Some(board_layer),
                kind: SliceKind::NoImage,
                cell_text: "Hello".into(),
                horizontal_align: 2,
                vertical_align: 1,
                background: Some([255, 200, 100, 50]),
                outsets: [1, 2, 3, 4],
                ..Slice::default()
            },
        ],
    };
    let shown = doc.variables.defs[0].layer;
    doc.variables.defs.push(VariableDef { name: "visible".into(), layer: shown, kind: VarKind::Visibility });
    doc.variables.defs.push(VariableDef { name: "words".into(), layer: shown, kind: VarKind::TextReplacement });
    doc.variables.data_sets[0].values.push(DataValue { variable: "visible".into(), value: variables::Value::Visibility(false) });
    doc.variables.data_sets[0].values.push(DataValue { variable: "words".into(), value: variables::Value::Text("Hi".into()) });
    doc.variables.active = Some(0);
    doc.timeline = Some(Timeline { fps: 24.0, duration: 48, current: 12, work_start: 2, work_end: 40 });

    // A comp that records a whole layer style, and a comment on a layer.
    if let Some(appearance) = doc.layer_comps[0].states[0].appearance.as_mut() {
        appearance.effects =
            Effects { enabled: true, items: vec![Effect::default_drop_shadow()], psd_raw: Some(common::blob(40, 16)), reference: Some((1.0, 1.0)) };
    }
    let id = || kition_photo_doc::comments::fresh_object_id().unwrap();
    let first = Comment {
        id: id(),
        author: "person:ann".into(),
        name: Some("Ann".into()),
        body: "Brighter".into(),
        created: Some("2026-12-04T10:00:00Z".into()),
        mentions: Vec::new(),
    };
    let mut thread = CommentThread::new(
        id(),
        ThreadAnchor {
            ids: vec!["image".into()],
            point: [5.0, 6.0],
            area: Some([5.0, 6.0, 40.0, 30.0]),
            quote: Some("Northern".into()),
            label: Some("Sky".into()),
        },
        first,
    );
    thread.resolved = true;
    thread.popup = [10.0, 10.0, 110.0, 60.0];
    doc.comments.push(thread);
    doc
}

/// What the conformance check reports of `kdm_state`, and whether it is clean: the schema describes
/// every value, every type it names resolves, and the content holds what it describes.
fn conforms(kdm_state: &KdmState) -> (bool, String) {
    let report = kition_kit::kdm::testing::conformance(kdm_state).unwrap_or_else(|error| panic!("conformance: {error}"));
    (report.is_clean(), report.to_string())
}

/// `document` as a fresh KDM state, as an import writes it.
fn kdm_state_of(document: &Document) -> KdmState {
    let mut ids = IdMap::default();
    let mut nodes = Nodes::default();
    let mut blobs = MemoryBlobs::default();
    let (kdm_state, ()) = KdmState::create_with(PhotoModel::schema(), DocId::new(), ActorId::from_u64(1).unwrap(), &Origin::system("import"), |tx| {
        write_document(tx, document, &mut ids, &mut nodes, &mut blobs).map(|_| ())
    })
    .unwrap();
    kdm_state
}

/// The schema describes every value an image stores (`KitModel` M31), and an image using every
/// feature conforms to it: each field holds its kind's value and each described value has the
/// described shape, the shared types (`kdm.AssetRef`, `kdm.CommentAnchor`) as kition-sdk
/// publishes them; the same image saved as a `.kphoto` and opened again too. Every variant the
/// schema's tagged definitions name is in the image, so the check sees every shape.
#[test]
fn an_image_using_every_feature_conforms_to_the_schema() {
    let doc = every_feature();
    let kdm_state = kdm_state_of(&doc);
    let (clean, report) = conforms(&kdm_state);
    assert!(clean, "{report}");

    let content = String::from_utf8(kdm_state.content_snapshot().unwrap()).unwrap();
    let schema: Value = serde_json::from_str(include_str!("../model/schema.json")).unwrap();
    let mut missing = Vec::new();
    for name in ["Adjustment", "LayerFill", "Effect", "FxPaint", "Contour", "LiveShape", "TextShape", "VariableDef"] {
        for variant in schema["definitions"][name]["variants"].as_object().unwrap().keys() {
            if !content.contains(&format!("\"kind\":\"{variant}\"")) {
                missing.push(format!("{name}.{variant}"));
            }
        }
    }
    assert!(missing.is_empty(), "the image holds no {missing:?}");

    let file = kdm_model::kphoto::save(&doc, None).unwrap();
    let opened = kdm_model::kphoto::open(&file).unwrap();
    let (clean, report) = conforms(opened.session.kdm_state());
    assert!(clean, "the image read back from a .kphoto:\n{report}");
}

/// Every committed `.kphoto` (the conformance fixtures and any case input) conforms to the schema.
#[test]
fn every_committed_kphoto_conforms_to_the_schema() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
    let mut files = Vec::new();
    let mut folders = vec![root.join("conformance"), root.join("cases"), root.join("corpus")];
    while let Some(folder) = folders.pop() {
        let Ok(entries) = std::fs::read_dir(&folder) else { continue };
        for entry in entries {
            let path = entry.unwrap().path();
            if path.is_dir() {
                folders.push(path);
            } else if path.extension().is_some_and(|ext| ext == "kphoto") {
                files.push(path);
            }
        }
    }
    assert!(files.len() >= 3, "the committed .kphoto files: {files:?}");
    for file in files {
        let bytes = std::fs::read(&file).unwrap_or_else(|error| panic!("{}: {error}", file.display()));
        let opened = kdm_model::kphoto::open(&bytes).unwrap_or_else(|error| panic!("{}: {error}", file.display()));
        let (clean, report) = conforms(opened.session.kdm_state());
        assert!(clean, "{}:\n{report}", file.display());
    }
}

/// The JSON block of `docs/format.md`'s "A minimal file" section.
fn minimal_file_on_the_format_page() -> Value {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../docs/format.md");
    let page = std::fs::read_to_string(&path).unwrap_or_else(|error| panic!("{}: {error}", path.display()));
    let section = page.split_once("## A minimal file").map_or("", |(_, rest)| rest);
    let block = section.split_once("```json\n").and_then(|(_, rest)| rest.split_once("\n```")).map(|(block, _)| block);
    let block = block.unwrap_or_else(|| panic!("docs/format.md: no ```json block under \"A minimal file\""));
    serde_json::from_str(block).unwrap_or_else(|error| panic!("docs/format.md: the minimal file is not JSON: {error}"))
}

/// The format page's minimal file is the `content.json` of a new 2 × 2 image (File › New, a white
/// background) saved as a `.kphoto`, its minted ids aside: the page's stand for them, the document
/// id by its member and each object's by its type (each type has one object here).
#[test]
fn the_minimal_file_on_the_format_page_is_what_the_kit_stores() {
    let mut doc = Document::with_background("Minimal", Size::new(2, 2), ColorMode::Rgb, SampleType::U8, Color::WHITE);
    doc.layers[0].id = LayerId(1);
    let file = kdm_model::kphoto::save(&doc, None).unwrap();
    let opened = kdm_model::kphoto::open(&file).unwrap();
    let stored: Value = serde_json::from_slice(&opened.session.kdm_state().content_snapshot().unwrap()).unwrap();
    let page = minimal_file_on_the_format_page();
    let mut text = stored.to_string();
    if let (Some(ours), Some(theirs)) = (stored["docId"].as_str(), page["docId"].as_str()) {
        text = text.replace(ours, theirs);
    }
    let by_type = |content: &Value| -> std::collections::BTreeMap<String, String> {
        content["objects"]
            .as_object()
            .into_iter()
            .flatten()
            .map(|(id, object)| (object["$type"].as_str().unwrap_or_default().to_owned(), id.clone()))
            .collect()
    };
    let theirs = by_type(&page);
    for (ty, ours) in by_type(&stored) {
        if let Some(theirs) = theirs.get(&ty) {
            text = text.replace(&ours, theirs);
        }
    }
    let stored: Value = serde_json::from_str(&text).unwrap();
    let pretty = serde_json::to_string_pretty(&stored).unwrap_or_default();
    assert!(stored == page, "docs/format.md's minimal file is not what the kit stores; the kit stores:\n{pretty}");
    let (clean, report) = conforms(opened.session.kdm_state());
    assert!(clean, "{report}");
}
