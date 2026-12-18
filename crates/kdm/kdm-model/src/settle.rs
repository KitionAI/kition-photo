//! Canonical model values, before a batch commits or produces its receipt.
use std::sync::OnceLock;

use kition_kit::kdm::conformance::{self, SharedTypes};
use kition_kit::kdm::{KdmError, Tx, words};
use kition_kit::session::MemoryBlobs;
use kition_photo_doc::{Effect, Effects, Locks, stored};
use serde_json::{Value, json};

use crate::props::{LayerExtra, StyleSettings, SurfaceMeta};

pub fn settle(tx: &mut Tx<'_>, psd: bool) -> Result<(), KdmError> {
    blend_modes(tx)?;
    let tree = tx.tree(&crate::image_id(), "layers")?;
    for entry in &tree {
        if let Some(parent) = &entry.parent {
            let owner = tree.iter().find(|candidate| candidate.node == *parent).ok_or_else(|| crate::kdm_err("layer parent is missing"))?;
            if tx.get(&owner.object, "kind")? != "group" {
                return Err(crate::kdm_err("only a group can hold child layers"));
            }
        }
    }
    for id in tx.objects_of_type("Layer") {
        if !tree.iter().any(|entry| entry.object == id) {
            return Err(crate::kdm_err("a layer must be placed in image.layers before committing"));
        }
        for (field, default) in [
            ("locks", stored::to_value(&Locks::default()).map_err(crate::kdm_err)?),
            ("extra", stored::to_value(&LayerExtra::default()).map_err(crate::kdm_err)?),
            ("styleSettings", stored::to_value(&StyleSettings::of(&Effects::default(), &mut MemoryBlobs::default())).map_err(crate::kdm_err)?),
        ] {
            if tx.get(&id, field)?.is_null() {
                tx.set(&id, field, default)?;
            }
        }
        let kind = tx.get(&id, "kind")?;
        // A pixel layer and a group without an artboard store no data.
        if kind != "raster" && kind != "group" && tx.get(&id, "data")?.is_null() {
            return Err(crate::kdm_err(format!("Layer kind {kind} requires data; no layer was created")));
        }
        let extra = tx.get(&id, "extra")?;
        if let Some(mask) = extra.get("vectorMask").filter(|mask| !mask.is_null()) {
            limits(mask, "density", 0.0, 1.0)?;
            limits(mask, "feather", 0.0, f64::from(f32::MAX))?;
        }
        let mut kept: LayerExtra = stored::from_value(extra).map_err(crate::kdm_err)?;
        if psd && let Some(mask) = kept.vector_mask.as_mut() {
            mask.density = kition_photo_io::stored::psd_fraction(mask.density);
        }
        set_if_different(tx, &id, "extra", stored::to_value(&kept).map_err(crate::kdm_err)?)?;
        // Stored effects use fractions, unlike the commands' percentage parameters.
        let styles = tx.list_items(&id, "styles")?;
        let mut settings = tx.get(&id, "styleSettings")?;
        if psd && styles.is_empty() {
            settings["hidden"] = json!(false);
            tx.set(&id, "styleSettings", settings.clone())?;
        }
        let settings: StyleSettings = stored::from_value(settings).map_err(crate::kdm_err)?;
        set_if_different(tx, &id, "styleSettings", stored::to_value(&settings).map_err(crate::kdm_err)?)?;
        for style in styles {
            if !tx.exists(&style) {
                continue;
            }
            let effect = tx.get(&style, "effect")?;
            for value in effect.as_object().into_iter().flat_map(|object| object.values()) {
                effect_limits(value, 0)?;
            }
            let effect: Effect = stored::from_value(effect).map_err(crate::kdm_err)?;
            set_if_different(tx, &style, "effect", stored::to_value(&effect).map_err(crate::kdm_err)?)?;
        }
    }
    for id in tx.objects_of_type("Surface") {
        let props = tx.get(&id, "props")?;
        if props.is_null() {
            continue;
        }
        let mut meta: SurfaceMeta = stored::from_value(props).map_err(crate::kdm_err)?;
        if psd {
            meta.density = kition_photo_io::stored::psd_fraction(meta.density);
        }
        set_if_different(tx, &id, "props", stored::to_value(&meta).map_err(crate::kdm_err)?)?;
    }
    Ok(())
}

/// The stored fields whose values hold a `kdm.BlendMode`: a layer style's effect, a layer comp's
/// appearances, and an object layer's editable filters (in its `data`).
const BLEND_FIELDS: [(&str, &str); 3] = [("Style", "effect"), ("Comp", "states"), ("Layer", "data")];

/// What [`blend_modes`] checks with: the kit's schema, the shared types with `kdm.BlendMode`
/// narrowed to the modes the kit draws (kit.json `agent.values`), and the shared types as published.
struct BlendCheck {
    schema: kition_kit::kdm::Schema,
    kit: SharedTypes,
    published: SharedTypes,
}

fn blend_check() -> Option<&'static BlendCheck> {
    static CHECK: OnceLock<Option<BlendCheck>> = OnceLock::new();
    CHECK
        .get_or_init(|| {
            let schema = kition_kit::kdm::Schema::parse(crate::SCHEMA).ok()?;
            let published = SharedTypes::published().ok()?;
            let mut types = published.types().clone();
            types.get_mut(words::BLEND_MODE_TYPE)?.values = crate::BLEND_MODES.iter().map(|word| (*word).to_owned()).collect();
            Some(BlendCheck { schema, kit: SharedTypes::new(types).ok()?, published })
        })
        .as_ref()
}

/// Refuses a blend mode of the shared `kdm.BlendMode` that the kit does not draw, naming the kit's
/// modes, wherever a stored value holds one: the schema's own check takes every shared word.
fn blend_modes(tx: &Tx<'_>) -> Result<(), KdmError> {
    let Some(check) = blend_check() else { return Ok(()) };
    for (ty, field) in BLEND_FIELDS {
        for id in tx.objects_of_type(ty) {
            let value = tx.get(&id, field)?;
            if value.is_null() {
                continue;
            }
            let found = conformance::field_violations(&check.schema, &check.kit, ty, field, &value);
            if found.is_empty() {
                continue;
            }
            let before = conformance::field_violations(&check.schema, &check.published, ty, field, &value);
            for (path, _) in found.iter().filter(|violation| !before.contains(violation)) {
                let word = conformance::value_at(&value, path).unwrap_or(&Value::Null);
                if let Err(why) = words::word(word, words::BLEND_MODE_TYPE, words::BLEND_MODES, Some(crate::BLEND_MODES)) {
                    return Err(crate::kdm_err(format!("`{ty}.{field}.{path}`: {why}")));
                }
            }
        }
    }
    Ok(())
}

fn set_if_different(tx: &mut Tx<'_>, id: &kition_kit::kdm::ObjectId, field: &str, value: Value) -> Result<(), KdmError> {
    if tx.get(id, field)? != value {
        tx.set(id, field, value)?;
    }
    Ok(())
}

fn limits(value: &Value, member: &str, minimum: f64, maximum: f64) -> Result<(), KdmError> {
    if let Some(number) = value.get(member)
        && number.as_f64().is_none_or(|n| !n.is_finite() || n < minimum || n > maximum)
    {
        return Err(crate::kdm_err(format!("{member} must be between {minimum} and {maximum}")));
    }
    Ok(())
}

fn effect_limits(value: &Value, depth: usize) -> Result<(), KdmError> {
    if depth > 16 {
        return Err(crate::kdm_err("effect parameters are nested too deeply"));
    }
    for member in ["opacity", "spread", "noise", "jitter", "highlightOpacity", "shadowOpacity"] {
        limits(value, member, 0.0, 1.0)?;
    }
    limits(value, "range", 0.01, 1.0)?;
    for child in value.as_object().into_iter().flat_map(|object| object.values()) {
        if child.is_object() {
            effect_limits(child, depth + 1)?;
        }
    }
    Ok(())
}
