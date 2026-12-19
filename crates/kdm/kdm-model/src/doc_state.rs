//! `Image.docState`: what in [`Document`] neither the named schema fields nor the object lists
//! ([`crate::resources`], [`crate::guides`]) cover: metadata, global light, the work and clipping
//! paths, the colour table and duotone inks, measurement, text styles, slices, variables and the
//! timeline. Not per-person state (`selection`, the quick mask, the timeline's playhead, the last
//! applied comp and the Last Document State), nor rendered-pixel caches.
//!
//! A KDM map, one entry per part ([`PARTS`], keyed as the parts are named: `globalLight`,
//! `slices`, `textStyles`, …): each part is its own register, so two people changing two parts at
//! once (one the slices, the other the text styles) both keep their change; the same part changed
//! by both is last-writer-wins. A part with no value has no entry. Every part is in the stored
//! form ([`stored`]); the PSD parts kept verbatim are `psdResourcesKept` and `psdGlobalBlocksKept`.

use std::collections::BTreeMap;

use kition_kit::kdm::asset::AssetRef;
use kition_kit::kdm::{KdmError, ObjectId, Tx};
use kition_kit::session::BlobSource;

use kition_photo_color::PixelFormat;
use kition_photo_doc::{
    ClippingPath, ColorTable, Document, Duotone, DuotoneInk, GlobalLight, Measurement, Metadata, Path, Slices, TextStyles, Timeline, Variables,
    stored,
};
use kition_photo_geom::TileCoord;
use kition_photo_raster::Surface;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::kdm_err;
use crate::props;
use crate::tiles::Sink;

type KdmResult<T> = Result<T, KdmError>;

/// A surface embedded whole in a JSON register (not a KDM map): every tile is still a blob (so
/// pixel bytes never sit in the KDM state itself), but the set of tiles is this one register's
/// value, not individually mergeable. Fine for surfaces edited whole (a pattern's pixels, an
/// object layer's filter mask); layer, mask and video frame surfaces keep their own `tiles` map.
#[derive(Clone, Serialize, Deserialize)]
pub(crate) struct EmbeddedSurface {
    format: PixelFormat,
    default_pixel: Vec<f32>,
    /// Each tile's reference by its key, `"x,y"` (as a layer's `tiles` map keys them).
    tiles: BTreeMap<String, AssetRef>,
}

pub(crate) fn embed_surface(surface: &Surface, blobs: &mut Sink<'_>) -> KdmResult<EmbeddedSurface> {
    let format = surface.format();
    let mut tiles = BTreeMap::new();
    for (coord, tile) in surface.tiles() {
        tiles.insert(format!("{},{}", coord.tx, coord.ty), blobs.cache.reference(format, tile, blobs.blobs));
    }
    Ok(EmbeddedSurface { format, default_pixel: surface.default_pixel(), tiles })
}

pub(crate) fn extract_surface(embedded: &EmbeddedSurface, blobs: &dyn BlobSource) -> KdmResult<Surface> {
    let mut surface = Surface::with_default(embedded.format, &embedded.default_pixel);
    for (key, blob) in &embedded.tiles {
        let (tx, ty) = key.split_once(',').ok_or_else(|| KdmError::Engine(format!("bad embedded tile key `{key}`")))?;
        let coord = TileCoord { tx: tx.parse().map_err(kdm_err)?, ty: ty.parse().map_err(kdm_err)? };
        // A tile whose bytes have not arrived reads as the default pixel (it is wanted).
        let Some(bytes) = crate::asset::fetch_tile(blobs, blob)? else { continue };
        let decoded = kition_photo_format::decode_tile(embedded.format, &bytes).map_err(kdm_err)?;
        surface.tile_mut(coord).bytes_mut().copy_from_slice(&decoded);
    }
    Ok(surface)
}

/// One text entry of the image's metadata (a PNG text chunk).
#[derive(Serialize, Deserialize)]
struct TextEntry {
    key: String,
    value: String,
}

/// One kept PSD image resource: its id, its name and its bytes.
#[derive(Serialize, Deserialize)]
struct KeptResource {
    id: u16,
    name: String,
    data: AssetRef,
}

/// One kept PSD global block: its signature and key (4 bytes each, in hexadecimal) and its bytes.
#[derive(Serialize, Deserialize)]
struct KeptGlobalBlock {
    signature: String,
    key: String,
    data: AssetRef,
}

/// Duotone inks with the PSD colour-mode data they came from as an asset.
#[derive(Serialize, Deserialize)]
struct StoredDuotone {
    inks: Vec<DuotoneInk>,
    psd_raw: Option<AssetRef>,
}

/// What `docState` holds (see the module docs), in the stored form: each member is one part.
#[derive(Serialize, Deserialize, Default)]
#[serde(default)]
struct DocState {
    xmp: Option<String>,
    exif: Option<AssetRef>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    text: Vec<TextEntry>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    psd_resources: Vec<KeptResource>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    psd_global_blocks: Vec<KeptGlobalBlock>,
    global_light: GlobalLight,
    work_path: Option<Path>,
    clipping_path: Option<ClippingPath>,
    color_table: Option<ColorTable>,
    duotone: Option<StoredDuotone>,
    measurement: Measurement,
    text_styles: TextStyles,
    slices: Slices,
    variables: Variables,
    timeline: Option<Timeline>,
}

fn hex4(key: [u8; 4]) -> String {
    key.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn unhex4(text: &str) -> KdmResult<[u8; 4]> {
    if text.len() != 8 {
        return Err(KdmError::Engine(format!("bad 4-byte key `{text}`")));
    }
    let mut out = [0u8; 4];
    for (index, slot) in out.iter_mut().enumerate() {
        *slot = u8::from_str_radix(text.get(index * 2..index * 2 + 2).unwrap_or(""), 16).map_err(kdm_err)?;
    }
    Ok(out)
}

/// The timeline without its playhead, which is each person's own.
fn shared_timeline(timeline: &Option<Timeline>) -> Option<Timeline> {
    timeline.clone().map(|timeline| Timeline { current: 0, ..timeline })
}

fn build(document: &Document, blobs: &mut Sink<'_>) -> DocState {
    let meta = &document.metadata;
    DocState {
        xmp: meta.xmp.clone(),
        exif: meta.exif.as_ref().map(|data| props::embed(blobs, data)),
        text: meta.text.iter().map(|(key, value)| TextEntry { key: key.clone(), value: value.clone() }).collect(),
        psd_resources: meta
            .psd_resources
            .iter()
            .map(|(id, name, data)| KeptResource { id: *id, name: name.clone(), data: props::embed(blobs, data) })
            .collect(),
        psd_global_blocks: meta
            .psd_global_blocks
            .iter()
            .map(|(signature, key, data)| KeptGlobalBlock { signature: hex4(*signature), key: hex4(*key), data: props::embed(blobs, data) })
            .collect(),
        global_light: document.global_light,
        work_path: document.work_path.clone(),
        clipping_path: document.clipping_path.clone(),
        color_table: document.color_table.clone(),
        duotone: document
            .duotone
            .as_ref()
            .map(|duotone| StoredDuotone { inks: duotone.inks.clone(), psd_raw: duotone.psd_raw.as_ref().map(|data| props::embed(blobs, data)) }),
        measurement: document.measurement.clone(),
        text_styles: document.text_styles.clone(),
        slices: document.slices.clone(),
        variables: document.variables.clone(),
        timeline: shared_timeline(&document.timeline),
    }
}

/// The parts of `docState`, as its map's keys (the lease scopes `state:image:<part>` name them too).
pub const PARTS: [&str; 15] = [
    "xmp",
    "exif",
    "text",
    "psdResourcesKept",
    "psdGlobalBlocksKept",
    "globalLight",
    "workPath",
    "clippingPath",
    "colorTable",
    "duotone",
    "measurement",
    "textStyles",
    "slices",
    "variables",
    "timeline",
];

/// `docState`'s entries for `document`: each part with a value, by its key.
fn entries(document: &Document, blobs: &mut Sink<'_>) -> KdmResult<serde_json::Map<String, Value>> {
    match stored::to_value(&build(document, blobs)).map_err(kdm_err)? {
        Value::Object(map) => Ok(map.into_iter().filter(|(_, value)| !value.is_null()).collect()),
        _ => Err(KdmError::Engine("docState is not an object".into())),
    }
}

/// Writes every part of `document`'s `docState` (a full write).
pub(crate) fn write_all(tx: &mut Tx<'_>, image: &ObjectId, document: &Document, blobs: &mut Sink<'_>) -> KdmResult<()> {
    for (key, value) in entries(document, blobs)? {
        tx.map_set(image, "docState", &key, value)?;
    }
    Ok(())
}

/// Writes the parts that differ between `before` and `after`, and removes those `after` has no
/// value for. Answers whether it wrote anything.
pub(crate) fn write_diff(tx: &mut Tx<'_>, image: &ObjectId, before: &Document, after: &Document, blobs: &mut Sink<'_>) -> KdmResult<bool> {
    if same_fields(before, after) {
        return Ok(false);
    }
    let old = entries(before, blobs)?;
    let new = entries(after, blobs)?;
    let mut wrote = false;
    for (key, value) in &new {
        if old.get(key) != Some(value) {
            tx.map_set(image, "docState", key, value.clone())?;
            wrote = true;
        }
    }
    for key in old.keys().filter(|key| !new.contains_key(*key)) {
        tx.map_delete(image, "docState", key)?;
        wrote = true;
    }
    Ok(wrote)
}

/// Whether every field [`build`] reads is equal.
fn same_fields(a: &Document, b: &Document) -> bool {
    a.metadata == b.metadata
        && a.global_light == b.global_light
        && a.work_path == b.work_path
        && a.clipping_path == b.clipping_path
        && a.color_table == b.color_table
        && a.duotone == b.duotone
        && a.measurement == b.measurement
        && a.text_styles == b.text_styles
        && a.slices == b.slices
        && a.variables == b.variables
        && shared_timeline(&a.timeline) == shared_timeline(&b.timeline)
}

/// Applies the stored `docState` entries onto `document` (freshly built: its own state for every
/// field here is still the default). A part without an entry keeps its default.
pub(crate) fn apply(document: &mut Document, entries: Vec<(String, Value)>, blobs: &dyn BlobSource) -> KdmResult<()> {
    if let Some((key, _)) = entries.iter().find(|(key, _)| !PARTS.contains(&key.as_str())) {
        return Err(KdmError::Engine(format!("docState has no part `{key}`")));
    }
    let state: DocState = stored::from_value(Value::Object(entries.into_iter().collect())).map_err(kdm_err)?;
    document.metadata = Metadata {
        xmp: state.xmp,
        exif: state.exif.map(|blob| props::fetch(blobs, &blob).map(|bytes| std::sync::Arc::new(bytes.to_vec()))).transpose()?,
        text: state.text.into_iter().map(|entry| (entry.key, entry.value)).collect(),
        psd_resources: state
            .psd_resources
            .into_iter()
            .map(|kept| Ok((kept.id, kept.name, std::sync::Arc::new(props::fetch(blobs, &kept.data)?.to_vec()))))
            .collect::<KdmResult<Vec<_>>>()?,
        psd_global_blocks: state
            .psd_global_blocks
            .into_iter()
            .map(|kept| Ok((unhex4(&kept.signature)?, unhex4(&kept.key)?, std::sync::Arc::new(props::fetch(blobs, &kept.data)?.to_vec()))))
            .collect::<KdmResult<Vec<_>>>()?,
    };
    document.global_light = state.global_light;
    document.work_path = state.work_path;
    document.clipping_path = state.clipping_path;
    document.color_table = state.color_table;
    document.duotone = state
        .duotone
        .map(|duotone| -> KdmResult<Duotone> {
            let psd_raw = duotone.psd_raw.map(|kept| props::fetch(blobs, &kept).map(|bytes| bytes.to_vec())).transpose()?;
            Ok(Duotone { inks: duotone.inks, psd_raw })
        })
        .transpose()?;
    document.measurement = state.measurement;
    document.text_styles = state.text_styles;
    document.slices = state.slices;
    document.variables = state.variables;
    document.timeline = state.timeline;
    Ok(())
}
