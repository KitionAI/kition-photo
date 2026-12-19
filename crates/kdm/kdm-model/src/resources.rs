//! The image's stored resources as object lists: layer comps (`Image.comps`), saved paths
//! (`Image.paths`) and patterns (`Image.patterns`), and its comment threads beside them
//! ([`crate::comments`]). Each item is an object of its own (see [`crate::lists`]): two people
//! editing two comps, or adding a path each, both keep their edit.
//!
//! A comp names layers by their KDM object ids, resolved back through the [`IdMap`]
//! [`crate::read_document`] builds, so it still names the right layer after a reload mints that
//! layer a new local id.

use kition_kit::kdm::asset::AssetRef;
use kition_kit::kdm::{KdmError, KdmState, ObjectId, Tx};
use kition_kit::session::{BlobSource, IdMap};

use kition_photo_doc::{CommentThread, CompAppearance, CompLayerState, Document, LayerComp, LayerId, NamedPath, Path, Pattern, stored};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use crate::doc_state::{EmbeddedSurface, embed_surface, extract_surface};
use crate::lists::{self, Items, identity, set_if, unique};
use crate::props::{self, EffectsData};
use crate::tiles::Sink;
use crate::{image_id, kdm_err};

type KdmResult<T> = Result<T, KdmError>;

fn fields(value: Value) -> Map<String, Value> {
    value.as_object().cloned().unwrap_or_default()
}

fn string(kdm_state: &KdmState, object: &ObjectId, field: &str) -> KdmResult<String> {
    Ok(kdm_state.get(object, field)?.as_str().unwrap_or_default().to_owned())
}

fn parsed<T: serde::de::DeserializeOwned + Default>(kdm_state: &KdmState, object: &ObjectId, field: &str) -> KdmResult<T> {
    let value = kdm_state.get(object, field)?;
    if value.is_null() { Ok(T::default()) } else { stored::from_value(value).map_err(kdm_err) }
}

// ---------- layer comps ----------

#[derive(Serialize, Deserialize)]
struct StoredAppearance {
    blend: kition_photo_doc::BlendMode,
    opacity: f32,
    fill_opacity: f32,
    effects: EffectsData,
}

#[derive(Serialize, Deserialize, Default)]
#[serde(default)]
struct StoredLayerState {
    /// The layer's KDM object id, or `""` if it could not be resolved when this was written.
    layer: String,
    /// The layer's display state the comp recorded, as `hidden`.
    hidden: Option<bool>,
    position: Option<(i32, i32)>,
    appearance: Option<StoredAppearance>,
}

fn comp_fields(comp: &LayerComp, ids: &IdMap<LayerId>, blobs: &mut Sink<'_>) -> KdmResult<Map<String, Value>> {
    let mut states = Vec::with_capacity(comp.states.len());
    for state in &comp.states {
        let appearance = state.appearance.as_ref().map(|appearance| StoredAppearance {
            blend: appearance.blend,
            opacity: appearance.opacity,
            fill_opacity: appearance.fill_opacity,
            effects: EffectsData::from_effects(&appearance.effects, blobs),
        });
        states.push(StoredLayerState {
            layer: ids.object(state.layer).map(ObjectId::as_str).unwrap_or_default().to_owned(),
            hidden: state.visible.map(|visible| !visible),
            position: state.position,
            appearance,
        });
    }
    Ok(fields(json!({
        "number": comp.id,
        "name": comp.name,
        "comment": comp.comment,
        "applyVisibility": comp.apply_visibility,
        "applyPosition": comp.apply_position,
        "applyAppearance": comp.apply_appearance,
        "states": stored::to_value(&states).map_err(kdm_err)?,
    })))
}

struct Comps<'a, 'b> {
    ids: &'a IdMap<LayerId>,
    blobs: &'a mut Sink<'b>,
}

impl Items for Comps<'_, '_> {
    type Item = LayerComp;

    fn create(&mut self, tx: &mut Tx<'_>, comp: &LayerComp) -> KdmResult<ObjectId> {
        tx.create("Comp", comp_fields(comp, self.ids, self.blobs)?)
    }

    fn update(&mut self, tx: &mut Tx<'_>, object: &ObjectId, before: &LayerComp, after: &LayerComp) -> KdmResult<bool> {
        let (old, new) = (comp_fields(before, self.ids, self.blobs)?, comp_fields(after, self.ids, self.blobs)?);
        let mut wrote = false;
        for (field, value) in new {
            if field != "number" {
                wrote |= set_if(tx, object, &field, old.get(&field).unwrap_or(&Value::Null), value)?;
            }
        }
        Ok(wrote)
    }
}

fn read_comp(kdm_state: &KdmState, object: &ObjectId, ids: &IdMap<LayerId>, blobs: &dyn BlobSource) -> KdmResult<LayerComp> {
    let stored: Vec<StoredLayerState> = parsed(kdm_state, object, "states")?;
    let mut states = Vec::with_capacity(stored.len());
    for state in stored {
        // A layer this comp recorded that no longer exists (deleted since): drop it, like
        // `LayerComp::missing_layers` already treats a comp whose layer disappeared.
        let Some(layer) = ids.local(&ObjectId::from_string(state.layer)) else { continue };
        let appearance = match state.appearance {
            Some(appearance) => Some(CompAppearance {
                blend: appearance.blend,
                opacity: appearance.opacity,
                fill_opacity: appearance.fill_opacity,
                effects: appearance.effects.into_effects(blobs)?,
            }),
            None => None,
        };
        states.push(CompLayerState { layer, visible: state.hidden.map(|hidden| !hidden), position: state.position, appearance });
    }
    let flag = |field: &str| -> KdmResult<bool> { Ok(kdm_state.get(object, field)?.as_bool().unwrap_or(false)) };
    Ok(LayerComp {
        id: kdm_state.get(object, "number")?.as_u64().and_then(|n| u32::try_from(n).ok()).unwrap_or_default(),
        name: string(kdm_state, object, "name")?,
        comment: string(kdm_state, object, "comment")?,
        apply_visibility: flag("applyVisibility")?,
        apply_position: flag("applyPosition")?,
        apply_appearance: flag("applyAppearance")?,
        states,
    })
}

// ---------- saved paths ----------

fn path_fields(path: &NamedPath, blobs: &mut Sink<'_>) -> KdmResult<Map<String, Value>> {
    Ok(fields(json!({
        "key": path.key,
        "name": path.name,
        "path": stored::to_value(&path.path).map_err(kdm_err)?,
        "psdKept": path.psd_raw.as_ref().map(|data| props::embed(blobs, data)),
    })))
}

struct Paths<'a, 'b> {
    blobs: &'a mut Sink<'b>,
}

impl Items for Paths<'_, '_> {
    type Item = NamedPath;

    fn create(&mut self, tx: &mut Tx<'_>, path: &NamedPath) -> KdmResult<ObjectId> {
        tx.create("Path", path_fields(path, self.blobs)?)
    }

    fn update(&mut self, tx: &mut Tx<'_>, object: &ObjectId, before: &NamedPath, after: &NamedPath) -> KdmResult<bool> {
        if before == after {
            return Ok(false);
        }
        let (old, new) = (path_fields(before, self.blobs)?, path_fields(after, self.blobs)?);
        let mut wrote = false;
        for (field, value) in new {
            if field != "key" {
                wrote |= set_if(tx, object, &field, old.get(&field).unwrap_or(&Value::Null), value)?;
            }
        }
        Ok(wrote)
    }
}

fn read_path(kdm_state: &KdmState, object: &ObjectId, blobs: &dyn BlobSource) -> KdmResult<NamedPath> {
    let psd_raw = kdm_state.get(object, "psdKept")?;
    Ok(NamedPath {
        key: kdm_state.get(object, "key")?.as_str().map(str::to_owned),
        name: string(kdm_state, object, "name")?,
        path: parsed::<Path>(kdm_state, object, "path")?,
        psd_raw: if psd_raw.is_null() {
            None
        } else {
            let blob: AssetRef = serde_json::from_value(psd_raw).map_err(kdm_err)?;
            Some(std::sync::Arc::new(props::fetch(blobs, &blob)?.to_vec()))
        },
    })
}

// ---------- patterns ----------

fn pattern_fields(pattern: &Pattern, blobs: &mut Sink<'_>) -> KdmResult<Map<String, Value>> {
    Ok(fields(json!({
        "key": pattern.id,
        "name": pattern.name,
        "width": pattern.width,
        "height": pattern.height,
        "pixels": stored::to_value(&embed_surface(&pattern.surface, blobs)?).map_err(kdm_err)?,
    })))
}

struct Patterns<'a, 'b> {
    blobs: &'a mut Sink<'b>,
}

impl Items for Patterns<'_, '_> {
    type Item = Pattern;

    fn create(&mut self, tx: &mut Tx<'_>, pattern: &Pattern) -> KdmResult<ObjectId> {
        tx.create("Pattern", pattern_fields(pattern, self.blobs)?)
    }

    fn update(&mut self, tx: &mut Tx<'_>, object: &ObjectId, before: &Pattern, after: &Pattern) -> KdmResult<bool> {
        if before == after {
            return Ok(false);
        }
        let (old, new) = (pattern_fields(before, self.blobs)?, pattern_fields(after, self.blobs)?);
        let mut wrote = false;
        for (field, value) in new {
            if field != "key" {
                wrote |= set_if(tx, object, &field, old.get(&field).unwrap_or(&Value::Null), value)?;
            }
        }
        Ok(wrote)
    }
}

fn read_pattern(kdm_state: &KdmState, object: &ObjectId, blobs: &dyn BlobSource) -> KdmResult<Pattern> {
    let pixels: EmbeddedSurface = stored::from_value(kdm_state.get(object, "pixels")?).map_err(kdm_err)?;
    let side = |field: &str| -> KdmResult<u32> { Ok(kdm_state.get(object, field)?.as_u64().and_then(|n| u32::try_from(n).ok()).unwrap_or(1)) };
    Ok(Pattern {
        id: string(kdm_state, object, "key")?,
        name: string(kdm_state, object, "name")?,
        width: side("width")?,
        height: side("height")?,
        surface: extract_surface(&pixels, blobs)?,
    })
}

// ---------- the three lists and the threads ----------

fn comp_ids(comps: &[LayerComp]) -> Vec<String> {
    unique(comps.iter().map(|comp| comp.id.to_string()).collect())
}

fn path_ids(paths: &[NamedPath]) -> Vec<String> {
    unique(paths.iter().enumerate().map(|(index, path)| identity(path.key.clone(), index)).collect())
}

fn pattern_ids(patterns: &[Pattern]) -> Vec<String> {
    unique(patterns.iter().enumerate().map(|(index, pattern)| identity(Some(pattern.id.clone()), index)).collect())
}

/// The three lists and the threads of one document.
struct Lists<'a> {
    comments: &'a [CommentThread],
    comps: &'a [LayerComp],
    paths: &'a [NamedPath],
    patterns: &'a [Pattern],
}

impl<'a> Lists<'a> {
    fn of(document: &'a Document) -> Self {
        Self { comments: &document.comments, comps: &document.layer_comps, paths: &document.paths, patterns: &document.patterns }
    }
}

/// Writes every resource of a new document. Needs `ids` fully built: comps name layers.
pub(crate) fn write_all(tx: &mut Tx<'_>, document: &Document, ids: &IdMap<LayerId>, blobs: &mut Sink<'_>) -> KdmResult<()> {
    let none = Lists { comments: &[], comps: &[], paths: &[], patterns: &[] };
    sync_all(tx, &none, &Lists::of(document), ids, blobs).map(|_| ())
}

/// Writes what differs between `before`'s resources and `after`'s. Answers whether it wrote.
pub(crate) fn write_changes(tx: &mut Tx<'_>, before: &Document, after: &Document, ids: &IdMap<LayerId>, blobs: &mut Sink<'_>) -> KdmResult<bool> {
    sync_all(tx, &Lists::of(before), &Lists::of(after), ids, blobs)
}

fn sync_all(tx: &mut Tx<'_>, before: &Lists<'_>, after: &Lists<'_>, ids: &IdMap<LayerId>, blobs: &mut Sink<'_>) -> KdmResult<bool> {
    let image = image_id();
    let mut wrote = false;
    wrote |= crate::comments::write_changes(tx, before.comments, after.comments)?;
    // Comps name layers through `ids`, which the same edit can change (a new layer, a delete):
    // they always take the full comparison when there are any.
    if !before.comps.is_empty() || !after.comps.is_empty() {
        wrote |= lists::sync(
            tx,
            &image,
            "comps",
            Some("number"),
            before.comps,
            &comp_ids(before.comps),
            after.comps,
            &comp_ids(after.comps),
            &mut Comps { ids, blobs: &mut *blobs },
        )?;
    }
    if before.paths != after.paths {
        wrote |= lists::sync(
            tx,
            &image,
            "paths",
            Some("key"),
            before.paths,
            &path_ids(before.paths),
            after.paths,
            &path_ids(after.paths),
            &mut Paths { blobs: &mut *blobs },
        )?;
    }
    if before.patterns != after.patterns {
        wrote |= lists::sync(
            tx,
            &image,
            "patterns",
            Some("key"),
            before.patterns,
            &pattern_ids(before.patterns),
            after.patterns,
            &pattern_ids(after.patterns),
            &mut Patterns { blobs: &mut *blobs },
        )?;
    }
    Ok(wrote)
}

/// Reads the three lists and the threads onto `document`. After `ids`: a comp names layers by object id.
pub(crate) fn read(kdm_state: &KdmState, document: &mut Document, ids: &IdMap<LayerId>, blobs: &dyn BlobSource) -> KdmResult<()> {
    let image = image_id();
    let live = |field: &str| -> KdmResult<Vec<ObjectId>> {
        Ok(kdm_state.list(&image, field)?.into_iter().filter(|object| kdm_state.exists(object)).collect())
    };
    document.comments = crate::comments::read(kdm_state)?;
    document.layer_comps = live("comps")?.iter().map(|object| read_comp(kdm_state, object, ids, blobs)).collect::<KdmResult<_>>()?;
    document.paths = live("paths")?.iter().map(|object| read_path(kdm_state, object, blobs)).collect::<KdmResult<_>>()?;
    document.patterns = live("patterns")?.iter().map(|object| read_pattern(kdm_state, object, blobs)).collect::<KdmResult<_>>()?;
    Ok(())
}
