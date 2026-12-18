//! Editing a Solid Color Fill is an undoable content edit, independent of its masks.

use kition_photo_color::Color;
#[cfg(test)]
use kition_photo_color::ColorMode;
use kition_photo_doc::{LayerContent, LayerFill};
use serde_json::{Value, json};

use crate::commands::{CommandSpec, check_pixels_unlocked, layer_param};
use crate::{EngineError, Result, Session};

pub const SET: &str = "layer.fill.setSolidColor";

fn bad(msg: &str) -> EngineError {
    EngineError::BadParams { cmd: SET.into(), msg: msg.into() }
}

/// The fill's new colour: a `kdm.Color` object, the one spelling (`{"rgb": "#RRGGBB"}`, `alpha`
/// when translucent). A `"#rrggbb"` string or an `[r, g, b]` array is refused with how to write it.
/// Two rules of the colour picker hold for the one spelling: a colour given without `alpha` keeps
/// the layer's alpha, and an RGB colour (`rgb`, `rgbFloat`) is converted to a CMYK, Lab or gray
/// document's mode when it is written, as the picker's RGB fields do. A colour in the document's
/// model, or in another model than RGB (`cmyk`, `lab`, `gray`), is kept as written. The colour read
/// back goes back unchanged.
pub fn color_param(value: &Value) -> Result<Color> {
    crate::color_arg::parse(SET, "color", value)
}

fn set(s: &mut Session, p: &Value) -> Result<Value> {
    if !p.is_object() || p.get("layer").is_some_and(|v| v.as_u64().is_none()) {
        return Err(bad("params must be an object and layer an unsigned id"));
    }
    let st = s.active().ok_or(EngineError::NoDocument)?;
    if let Some(document) = p.get("document")
        && document.as_u64() != Some(st.doc.id.0)
    {
        return Err(bad("the target document is no longer active"));
    }
    let id = layer_param(s, p)?;
    let layer = st.doc.layer(id).ok_or(EngineError::NoLayer(id))?;
    let LayerContent::Fill(LayerFill::Solid(original)) = layer.content else { return Err(bad("the target must be a Solid Color Fill layer")) };
    let given = p.get("color").ok_or_else(|| bad("color is required"))?;
    let mut color = color_param(given)?;
    if given.get("alpha").is_none() {
        color.alpha = original.alpha;
    }
    let color = if color.model() == kition_photo_color::ColorMode::Rgb { color.in_mode(st.doc.mode) } else { color };
    if color != original {
        check_pixels_unlocked(&st.doc, id)?;
        if st.doc.effective_locks(id).transparency && color.alpha != original.alpha {
            return Err(bad("the layer's transparency is locked"));
        }
        s.edit("Solid Color", |doc, _| {
            let layer = doc.layer_mut(id).ok_or(EngineError::NoLayer(id))?;
            layer.content = LayerContent::Fill(LayerFill::Solid(color));
            Ok(())
        })?;
    }
    Ok(json!({"layer": id.0, "color": color}))
}

pub fn specs() -> Vec<CommandSpec> {
    vec![CommandSpec {
        id: SET,
        label: "Solid Color…",
        menu: &[],
        shortcut: None,
        params: r##"{"layer":id? (default active),"document":id? (reject a stale dialog),"color":{"rgb":"#RRGGBB","alpha"?:0..1}|{"rgbFloat":[r,g,b]}|{"gray"}|{"cmyk"}|{"lab"}} (kdm.Color; without alpha the layer keeps its alpha; an RGB colour is converted to the document's mode)"##,
        enabled: |s| s.active().map(|_| ()).ok_or_else(|| "no document open".into()),
        run: set,
        journal: true,
    }]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn edit_preserves_layer_and_masks_at_all_depths_and_undo_redo() {
        for depth in [8, 16, 32] {
            let mut s = Session::new();
            s.execute("file.new", json!({"width": 32, "height": 24, "bitDepth": depth})).unwrap();
            let id = s.execute("layer.newFillLayer.solidColor", json!({"color": {"rgb": "#123456", "alpha": 0.5019608}})).unwrap()["layer"]
                .as_u64()
                .unwrap();
            s.execute("layer.layerMask.revealAll", json!({})).unwrap();
            s.execute("layer.vectorMask.revealAll", json!({})).unwrap();
            let before = s.active().unwrap().doc.clone();
            let count = s.active().unwrap().history.entries().len();
            let color = Color { mode: ColorMode::Lab, c: [0.512345, 0.48, 0.6, 0.0], alpha: 0.345678 };
            s.execute(SET, json!({"layer": id, "color": color})).unwrap();
            let mut expected = (*before).clone();
            expected.layer_mut(kition_photo_doc::LayerId(id)).unwrap().content = LayerContent::Fill(LayerFill::Solid(color));
            assert_eq!(*s.active().unwrap().doc, expected);
            assert_eq!(s.active().unwrap().history.entries().len(), count + 1);
            s.execute("edit.undo", json!({})).unwrap();
            assert_eq!(*s.active().unwrap().doc, *before);
            s.execute("edit.redo", json!({})).unwrap();
            assert_eq!(s.active().unwrap().doc.layer(kition_photo_doc::LayerId(id)).unwrap().content, LayerContent::Fill(LayerFill::Solid(color)));
            let count = s.active().unwrap().history.entries().len();
            s.execute(SET, json!({"color": color})).unwrap();
            assert_eq!(s.active().unwrap().history.entries().len(), count, "unchanged colour is not a history step");
            s.execute(SET, json!({"color": {"rgb": "#abcdef"}})).unwrap();
            let LayerContent::Fill(LayerFill::Solid(changed)) = s.active().unwrap().doc.layer(kition_photo_doc::LayerId(id)).unwrap().content else {
                panic!()
            };
            assert_eq!(changed.alpha, color.alpha);
        }
    }

    #[test]
    fn bad_params_wrong_layer_and_stale_document_leave_history_untouched() {
        let mut s = Session::new();
        assert!(s.execute(SET, json!({"color": {"rgb": "#ffffff"}})).is_err());
        s.execute("file.new", json!({"width": 2, "height": 2})).unwrap();
        let pixels = s.execute("layer.new.layer", json!({})).unwrap()["layer"].as_u64().unwrap();
        s.execute("layer.newFillLayer.solidColor", json!({})).unwrap();
        let before = s.active().unwrap().doc.clone();
        let count = s.active().unwrap().history.entries().len();
        for p in [
            json!({}),
            json!(null),
            json!({"color": true}),
            json!({"color": [1, "bad", 0]}),
            json!({"color": {"rgbFloat": [1, 0, 0], "alpha": 2}}),
            json!({"color": "#💥💥"}),
            json!({"layer": "bad", "color": {"rgb": "#ffffff"}}),
            json!({"layer": pixels, "color": {"rgb": "#ffffff"}}),
            json!({"layer": u64::MAX, "color": {"rgb": "#ffffff"}}),
            json!({"document": u64::MAX, "color": {"rgb": "#ffffff"}}),
        ] {
            assert!(s.execute(SET, p.clone()).is_err(), "{p}");
            assert!(std::sync::Arc::ptr_eq(&before, &s.active().unwrap().doc));
            assert_eq!(s.active().unwrap().history.entries().len(), count);
        }
    }

    #[test]
    fn edits_respect_layer_and_transparency_locks() {
        let mut s = Session::new();
        s.execute("file.new", json!({"width": 2, "height": 2})).unwrap();
        s.execute("layer.newFillLayer.solidColor", json!({"color": {"rgb": "#123456", "alpha": 0.5019608}})).unwrap();
        for locks in [json!({"all": true}), json!({"all": false, "pixels": true}), json!({"pixels": false, "transparentPixels": true})] {
            s.execute("layer.setProps", json!({"locks": locks})).unwrap();
            let before = s.active().unwrap().doc.clone();
            assert!(s.execute(SET, json!({"color": {"rgb": "#abcdef", "alpha": 0}})).is_err());
            assert!(std::sync::Arc::ptr_eq(&before, &s.active().unwrap().doc));
        }
        s.execute(SET, json!({"color": {"rgb": "#abcdef"}})).unwrap();
    }

    #[test]
    fn rgb_picker_inputs_follow_document_mode_and_preserve_alpha() {
        for (mode_command, mode) in [(None, ColorMode::Rgb), (Some("image.mode.cmyk"), ColorMode::Cmyk), (Some("image.mode.lab"), ColorMode::Lab)] {
            let mut s = Session::new();
            s.execute("file.new", json!({"width": 8, "height": 8, "bitDepth": 16})).unwrap();
            if let Some(cmd) = mode_command {
                s.execute(cmd, json!({})).unwrap();
            }
            let id = s.execute("layer.newFillLayer.solidColor", json!({"color": {"rgb": "#123456", "alpha": 0.5019608}})).unwrap()["layer"]
                .as_u64()
                .unwrap();
            let original = match s.active().unwrap().doc.layer(kition_photo_doc::LayerId(id)).unwrap().content {
                LayerContent::Fill(LayerFill::Solid(c)) => c,
                _ => panic!(),
            };
            assert_eq!(s.active().unwrap().doc.mode, mode);
            let count = s.active().unwrap().history.entries().len();
            for (value, rgb) in [
                (json!({"rgb": "#336699"}), Color::rgba(51.0 / 255.0, 102.0 / 255.0, 153.0 / 255.0, original.alpha)),
                (json!({"rgbFloat": [0.25, 0.5, 0.75]}), Color::rgba(0.25, 0.5, 0.75, original.alpha)),
            ] {
                let expected = rgb.in_mode(mode);
                let result = s.execute(SET, json!({"layer": id, "color": value})).unwrap();
                assert_eq!(serde_json::from_value::<Color>(result["color"].clone()).unwrap(), expected);
                let LayerContent::Fill(LayerFill::Solid(stored)) = s.active().unwrap().doc.layer(kition_photo_doc::LayerId(id)).unwrap().content
                else {
                    panic!()
                };
                assert_eq!(stored, expected);
                assert_eq!(stored.alpha, original.alpha);
            }
            assert_eq!(s.active().unwrap().history.entries().len(), count + 2);
            // Reapplying the same RGB array is a no-op, including after mode conversion.
            let before_noop = s.active().unwrap().doc.clone();
            s.execute(SET, json!({"layer": id, "color": {"rgbFloat": [0.25, 0.5, 0.75]}})).unwrap();
            assert!(std::sync::Arc::ptr_eq(&before_noop, &s.active().unwrap().doc));
            assert_eq!(s.active().unwrap().history.entries().len(), count + 2);
            let expected = Color::rgba(0.25, 0.5, 0.75, 0.25).in_mode(mode);
            s.execute(SET, json!({"layer": id, "color": {"rgbFloat": [0.25, 0.5, 0.75], "alpha": 0.25}})).unwrap();
            let LayerContent::Fill(LayerFill::Solid(stored)) = s.active().unwrap().doc.layer(kition_photo_doc::LayerId(id)).unwrap().content else {
                panic!()
            };
            assert_eq!(stored, expected);
            s.execute("edit.undo", json!({})).unwrap();
            let LayerContent::Fill(LayerFill::Solid(stored)) = s.active().unwrap().doc.layer(kition_photo_doc::LayerId(id)).unwrap().content else {
                panic!()
            };
            assert_eq!(stored, Color::rgba(0.25, 0.5, 0.75, original.alpha).in_mode(mode));
            s.execute("edit.redo", json!({})).unwrap();
            let LayerContent::Fill(LayerFill::Solid(stored)) = s.active().unwrap().doc.layer(kition_photo_doc::LayerId(id)).unwrap().content else {
                panic!()
            };
            assert_eq!(stored, expected);
        }
    }

    #[test]
    fn stored_colour_remains_exact_without_rgb_conversion_or_extra_history() {
        let mut s = Session::new();
        s.execute("file.new", json!({"width": 4, "height": 4})).unwrap();
        s.execute("image.mode.cmyk", json!({})).unwrap();
        s.execute("layer.newFillLayer.solidColor", json!({})).unwrap();
        let imported = Color { mode: ColorMode::Lab, c: [0.5123457, 0.4987654, 0.5678912, 0.0], alpha: 0.3456789 };
        s.execute(SET, json!({"color": imported})).unwrap();
        let before = s.active().unwrap().doc.clone();
        let count = s.active().unwrap().history.entries().len();
        let result = s.execute(SET, json!({"color": imported})).unwrap();
        assert_eq!(serde_json::from_value::<Color>(result["color"].clone()).unwrap(), imported);
        assert!(std::sync::Arc::ptr_eq(&before, &s.active().unwrap().doc));
        assert_eq!(s.active().unwrap().history.entries().len(), count);
    }

    #[test]
    fn invalid_rgb_components_leave_document_and_history_unchanged() {
        let mut s = Session::new();
        s.execute("file.new", json!({"width": 4, "height": 4})).unwrap();
        s.execute("layer.newFillLayer.solidColor", json!({})).unwrap();
        let before = s.active().unwrap().doc.clone();
        let count = s.active().unwrap().history.entries().len();
        for color in [
            json!([5.0, 0.0, 0.0]),
            json!([-0.01, 0.0, 0.0]),
            json!([1.00000000000001_f64, 0.0, 0.0]),
            json!([0.0, 0.0, 0.0, -0.1]),
            json!([0.0, 0.0, 0.0, 1.1]),
            json!([1e300, 0.0, 0.0]),
            json!(["NaN", 0.0, 0.0]),
            json!(["Infinity", 0.0, 0.0]),
            json!([null, 0.0, 0.0]),
            json!([0.0, 0.0]),
            json!([0.0, 0.0, 0.0, 0.0, 0.0]),
        ] {
            let err = s.execute(SET, json!({"color": color})).unwrap_err();
            assert!(matches!(err, EngineError::BadParams { .. }), "{err}");
            assert!(std::sync::Arc::ptr_eq(&before, &s.active().unwrap().doc));
            assert_eq!(s.active().unwrap().history.entries().len(), count);
        }
        // Stored non-RGB colours are not subject to the RGB picker component limits: a Lab colour at
        // the ends of the Lab range (L 100, a -128) is kept as it is.
        let wide = Color { mode: ColorMode::Lab, c: [1.0, 0.0, 0.6, 0.0], alpha: 0.75 };
        s.execute(SET, json!({"color": wide})).unwrap();
        let active = s.active().unwrap().active_layer.unwrap();
        let LayerContent::Fill(LayerFill::Solid(stored)) = s.active().unwrap().doc.layer(active).unwrap().content else { panic!() };
        assert_eq!(stored, wide);
    }
}
