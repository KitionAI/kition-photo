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
use kition_kit::kdm::{ActorId, DocId, Origin, Replica};
use kition_kit::session::{IdMap, KitModel, MemoryBlobs};
use kition_photo_color::{BlendMode, Color, ColorMode, PixelFormat, SampleType};
use kition_photo_doc::text::{CharStyle, ParagraphRun, ParagraphStyle, TextRun, TextShape};
use kition_photo_doc::*;
use kition_photo_geom::TileCoord;
use serde_json::{Value, json};

/// The content (`content.json`) a replica made from `document` holds.
fn content_of(document: &Document) -> Value {
    let mut ids = IdMap::default();
    let mut nodes = Nodes::default();
    let mut blobs = MemoryBlobs::default();
    let (replica, ()) = Replica::create_with(PhotoModel::schema(), DocId::new(), ActorId::from_u64(1).unwrap(), &Origin::system("import"), |tx| {
        write_document(tx, document, &mut ids, &mut nodes, &mut blobs).map(|_| ())
    })
    .unwrap();
    serde_json::from_slice(&replica.content_snapshot().unwrap()).unwrap()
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
    video.video = Some(VideoData { frames: vec![frame], source: VideoSource::Blank, fps: 30.0, show_altered: false });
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
    let first = Comment { id: id(), author: "Agent".into(), name: None, body: "Check the horizon".into(), created: "2026-12-03T09:00:00Z".into() };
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
    let attrs = json!({"sizePt": 40.0, "underline": true}).as_object().cloned().unwrap();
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
        "visible": true,
        "locks": {"transparency": false, "pixels": false, "position": false, "artboard": false, "all": false},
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
        "styleSettings": {"enabled": true}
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

    let style = CharStyle { font_family: "Inter".into(), size_pt: 24.0, ..CharStyle::default() };
    let mut title = Layer::new(
        "Title",
        LayerContent::Text(TextLayer {
            text: "Hi".into(),
            font_family: "Inter".into(),
            size_pt: 24.0,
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
            "sizePt": 24.0,
            "color": {"mode": "rgb", "c": [0.0, 0.0, 0.0, 0.0], "alpha": 1.0},
            "transform": {"m": [1.0, 0.0, 0.0, 1.0, 10.0, 20.0]},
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
                        "sizePt": 24.0,
                        "color": {"mode": "rgb", "c": [0.0, 0.0, 0.0, 0.0], "alpha": 1.0},
                        "tracking": 0.0,
                        "baselineShiftPt": 0.0,
                        "horizontalScale": 1.0,
                        "verticalScale": 1.0,
                        "underline": false,
                        "strikethrough": false,
                        "fauxBold": false,
                        "fauxItalic": false,
                        "kerning": "metrics",
                        "kern": 0.0,
                        "caps": "normal",
                        "ligatures": true,
                        "discretionaryLigatures": false,
                        "features": [],
                        "variations": []
                    },
                    "paragraph": {
                        "align": "left",
                        "firstLineIndentPt": 0.0,
                        "startIndentPt": 0.0,
                        "endIndentPt": 0.0,
                        "spaceBeforePt": 0.0,
                        "spaceAfterPt": 0.0,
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
            "transform": {"m": [0.5, 0.0, 0.0, 0.5, 0.0, 0.0]},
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
    doc.text_styles.character.push(CharacterStyleDef { id: 1, name: "Fixed".into(), attrs: set(json!({"leadingPt": 30.0, "sizePt": 18.0})) });
    doc.text_styles.paragraph.push(ParagraphStyleDef {
        id: 1,
        name: "Loose".into(),
        para_attrs: Default::default(),
        char_attrs: set(json!({"leadingPt": {"kind": "auto"}, "language": {"kind": "auto"}})),
    });
    let text = doc.layers.iter_mut().find_map(|layer| match &mut layer.content {
        LayerContent::Text(text) => Some(text),
        _ => None,
    });
    let run = &mut text.unwrap().runs[1].style;
    *run = CharStyle { size_pt: 18.0, leading_pt: None, style_sheet: Some(1), ..run.clone() };
    doc
}

/// The type layer's second run's overrides of its styles.
fn second_run_overrides(doc: &Document) -> kition_photo_doc::text_styles::StyleAttrs {
    let text = doc.layers.iter().find_map(|layer| match &layer.content {
        LayerContent::Text(text) => Some(text),
        _ => None,
    });
    doc.text_styles.char_overrides(&text.unwrap().runs[1].style, None, "Inter")
}

/// A run whose leading is automatic under a style with a fixed leading, and a style that makes the
/// leading and the language automatic over its basis: `{"kind":"auto"}` in the content, never
/// `null` (which the content never holds), and read back the same through the replica.
#[test]
fn a_member_made_automatic_over_its_style_round_trips_through_the_replica_and_the_file() {
    let doc = automatic_over_a_style();
    assert_eq!(second_run_overrides(&doc), json!({"leadingPt": {"kind": "auto"}}).as_object().unwrap().clone());
    let content = content_of(&doc);
    let styles = &content["objects"]["image"]["docState"]["textStyles"];
    assert_eq!(styles["paragraph"][0]["charAttrs"], json!({"leadingPt": {"kind": "auto"}, "language": {"kind": "auto"}}), "{styles}");

    let mut ids = IdMap::default();
    let mut nodes = Nodes::default();
    let mut blobs = MemoryBlobs::default();
    let (replica, ()) = Replica::create_with(PhotoModel::schema(), DocId::new(), ActorId::from_u64(1).unwrap(), &Origin::system("import"), |tx| {
        write_document(tx, &doc, &mut ids, &mut nodes, &mut blobs).map(|_| ())
    })
    .unwrap();
    let back = kdm_model::read_document(&replica, &blobs).unwrap().document;
    assert_eq!(back.text_styles, doc.text_styles);
    assert_eq!(second_run_overrides(&back), second_run_overrides(&doc), "the run keeps its automatic leading as an override");

    // And through the file: saved as a `.kphoto` and opened again.
    let file = kdm_model::kphoto::open_document(&kdm_model::kphoto::save(&doc, None).unwrap()).unwrap();
    assert_eq!(file.text_styles, doc.text_styles);
    assert_eq!(second_run_overrides(&file), second_run_overrides(&doc), "the file keeps the automatic leading too");
}
