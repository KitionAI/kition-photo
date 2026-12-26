//! # kition-photo-io
//!
//! Import and export between [`kition_photo_doc::Document`] and files:
//!
//! * PSD / PSB (detected by the `8BPS` signature) via `kition-photo-psd`, with
//!   fidelity levels 1–3 (raster layers, masks, blend/opacity/fill,
//!   visibility, names, groups, clipping, adjustment and fill layers).
//!   Every layer keeps its unmodelled tagged blocks in `Layer::psd_blocks`
//!   (vector masks, blending options, original adjustment/fill blocks, text
//!   and object-layer data) and re-export writes them back; text, shape and
//!   object layers also keep their pixels as the cached raster, and fill
//!   layers keep the file's stored rendering in `Layer::fill_cache`.
//! * Raw camera files (DNG, CR2, uncompressed / lossless TIFF-EP raws) via
//!   `kition-photo-raw`, developed into a 16-bit ProPhoto RGB "Background"
//!   layer; unsupported raw variants fall back to the embedded JPEG preview.
//! * Layered TIFFs (PSD layer data in tags 37724 and 34377) open with their
//!   layers through the PSD path and are written back the same way; see `tiff_layers`.
//! * Affinity documents (`.af`, `.afdesign`, `.afphoto`, `.afpub`) open natively
//!   with no source save path, what isn't imported listed in the warnings; a file
//!   whose native data can't be read opens as its embedded preview; see `affinity`.
//! * Every other format goes through `kition-photo-codecs` as a single layer
//!   (depth and Gray/RGB/CMYK model preserved): a locked "Background" when the
//!   image is opaque, a normal "Layer 0" when it has transparency.
//!
//! Exports to PSD render the merged composite with
//! `kition_photo_compose::flatten`; flat exports report what is lost.
#![forbid(unsafe_code)]
#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::unimplemented, clippy::todo, clippy::unreachable)]

pub mod abr_map;
mod adjust_map;
pub mod affinity;
pub mod annotations_map;
pub mod blocks;
mod channel_map;
pub mod comps_map;
pub mod effects_map;
mod flat;
mod gradient_bake;
pub mod linked;
mod loss;
mod multichannel_map;
pub mod object_layer_map;
pub mod pattern_map;
pub mod pixels;
mod psd_export;
mod psd_import;
pub mod raw;
mod resource_keys;
pub mod room;
pub mod slices_map;
pub mod stored;
pub mod svg;
mod text_import;
pub mod text_styles_map;
pub mod tiff_layers;
pub mod vector_map;

use kition_photo_codecs::{CodecError, EncodeOptions};
use kition_photo_doc::Document;
use kition_photo_psd::{PsdError, PsdFile};

pub use adjust_map::ADJUSTMENT_KEYS;
pub use flat::{document_to_image, import_tiff_page};
pub use loss::{Loss, list as list_losses, not_in_psd};
pub use psd_export::{PsdExportOptions, document_to_psd, document_to_psd_with};
pub use psd_import::{psd_to_document, psd_to_document_with};

/// Errors from import/export.
#[derive(Debug, thiserror::Error)]
pub enum IoError {
    /// PSD parse/write failure.
    #[error("PSD: {0}")]
    Psd(#[from] PsdError),
    /// Codec failure.
    #[error("codec: {0}")]
    Codec(#[from] CodecError),
    /// The file type could not be determined.
    #[error("unknown file format: {0}")]
    UnknownFormat(String),
    /// The requested conversion is not possible.
    #[error("unsupported: {0}")]
    Unsupported(String),
    /// A `.kphoto` that does not open or save ([`Native`]).
    #[error("kphoto: {0}")]
    KitionPhoto(String),
    /// Raw camera file decode failure.
    #[error("{0}")]
    Raw(#[from] kition_photo_raw::RawError),
    /// An SVG that does not parse (or is too large to rasterise).
    #[error("SVG: {0}")]
    Svg(String),
    /// The image is larger than this engine can save ([`room`]).
    #[error("{0}")]
    TooLarge(String),
    /// A background import was cancelled ([`import_with`]).
    #[error("cancelled")]
    Cancelled,
}

/// Result of [`import`].
#[derive(Debug, Clone)]
pub struct ImportResult {
    /// The imported document.
    pub document: Document,
    /// Human-readable notes about anything approximated or dropped.
    pub warnings: Vec<String>,
    /// What the reader could not read of a PSD, or converted: a save under the file's own name
    /// would take it out of the file.
    pub unread: Vec<Loss>,
    /// Save must not write back to the source (an Affinity document: Kition Photo can't write it).
    pub source_read_only: bool,
    /// Only a stand-in picture of the file (an Affinity document whose native data couldn't be
    /// read): Open shows it with its warning; Place and other auxiliary imports refuse it.
    pub preview_only: bool,
    /// Some of the picture is empty, because the file is damaged or ends early.
    pub damaged: bool,
}

/// The import note for a file whose horizontal and vertical resolutions (`x`, `y`, in pixels per
/// inch) differ: a document has one resolution, so it keeps the horizontal one and saves it on
/// both axes. Differences under 0.01 ppi are below what the warning can show.
pub(crate) fn unequal_resolution_warning(x: f64, y: f64) -> Option<String> {
    ((x - y).abs() >= 0.01)
        .then(|| format!("the vertical resolution ({y:.2} ppi) differs from the horizontal ({x:.2} ppi); the document keeps {x:.2} ppi for both"))
}

/// Result of [`export`].
#[derive(Debug, Clone)]
pub struct ExportResult {
    /// Encoded file.
    pub bytes: Vec<u8>,
    /// Human-readable notes about anything approximated or dropped.
    pub warnings: Vec<String>,
}

/// Which part of the document's XMP packet and free-form text a flat export embeds.
/// PSD/PSB always keep XMP; `.kphoto` keeps both. Save As and conversions keep the whole packet;
/// Export As starts at `None`, because the packet lists the text of
/// every type layer and one id per placed document.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum XmpEmbed {
    /// Embed the document's whole XMP packet and free-form text.
    #[default]
    All,
    /// Embed no XMP or free-form text.
    None,
}

/// Export options.
#[derive(Debug, Clone)]
pub struct ExportOptions {
    /// Codec options for flat formats.
    pub encode: EncodeOptions,
    /// Write PSB even for `.psd` names when the document is small.
    pub force_psb: bool,
    /// TIFF: keep the layers (PSD layer data in tag 37724). Off by default, so scripted
    /// and agent saves (CLI, batch, MCP) write a flat TIFF unless they ask for layers; the app's
    /// Save As sets it from its Layers option, which keeps them. `false` is
    /// "Discard Layers and Save a Copy".
    pub tiff_layers: bool,
    /// Which part of the document's XMP packet and free-form text a flat export embeds.
    /// PSD/PSB always keep XMP; `.kphoto` keeps both. Everything by default, as Save As does;
    /// Export As offers None.
    pub xmp: XmpEmbed,
    /// The `.kphoto` writer, for a `.kphoto` export, and its reader, for a PSD whose object layer
    /// holds a nested `.kphoto` ([`Native`]).
    pub native: Option<NativeFile>,
}

impl Default for ExportOptions {
    fn default() -> Self {
        ExportOptions { encode: EncodeOptions::default(), force_psb: false, tiff_layers: false, xmp: XmpEmbed::All, native: None }
    }
}

/// The reader and writer of the native `.kphoto` file. A `.kphoto` holds the image's content as
/// its KDM state holds it (`kition_photo_format`), which `kdm-model` reads and writes, a layer
/// above this crate: the caller that has it passes it in ([`import_native`], [`ExportOptions::native`],
/// [`PsdExportOptions::native`]); without it a `.kphoto` neither opens nor saves here.
pub trait Native: Sync + std::fmt::Debug {
    /// The document a `.kphoto` holds.
    fn open(&self, bytes: &[u8]) -> Result<Document, String>;
    /// `document` as a `.kphoto`.
    fn save(&self, document: &Document) -> Result<Vec<u8>, String>;
}

/// The `.kphoto` reader and writer a caller passes in.
pub type NativeFile = &'static dyn Native;

/// Why a `.kphoto` did not open or save here: no reader or writer was passed in.
fn no_native() -> IoError {
    IoError::Unsupported("a .kphoto is read and written by the kit's document model (kdm_model::kphoto), which the caller passes in".into())
}

/// `true` if `bytes` start with the PSD/PSB signature.
pub fn is_psd(bytes: &[u8]) -> bool {
    bytes.starts_with(b"8BPS")
}

/// Imports a file. PSD/PSB, Affinity containers and raw camera files are detected by magic; everything
/// else is decoded with `kition-photo-codecs`.
pub fn import(name: &str, bytes: &[u8]) -> Result<ImportResult, IoError> {
    import_with(name, bytes, &kition_photo_raster::Interrupt::NONE)
}

/// [`import`] for a background open: checks `ctl` between stages (and per layer for PSD/PSB) and
/// reports progress. A cancelled import fails with [`IoError::Cancelled`].
pub fn import_with(name: &str, bytes: &[u8], ctl: &kition_photo_raster::Interrupt) -> Result<ImportResult, IoError> {
    import_native(name, bytes, ctl, None)
}

/// [`import_with`] that also opens a `.kphoto`, through `native`.
pub fn import_native(name: &str, bytes: &[u8], ctl: &kition_photo_raster::Interrupt, native: Option<NativeFile>) -> Result<ImportResult, IoError> {
    ctl.check().map_err(|_| IoError::Cancelled)?;
    // Layers made while reading take no numbers of a document being edited around this.
    let detached = kition_photo_doc::detached();
    let mut r = import_stages(name, bytes, ctl, native)?;
    drop(detached);
    // A Kition Image keeps its pixels in tiles and saves at any size; the rest are saved as a PSD.
    if !is_native(name, bytes) {
        room::Canvas::of(&r.document).check(room::LARGEST_BLOCK).map_err(IoError::TooLarge)?;
    }
    // Every layer gets its id the same way on every read (KHP A57): the id the file stores for it
    // (a `.kphoto`'s KDM state keeps its numbers as they are; a PSD's layers take their `lyid`), else
    // numbers from 1 in walk order.
    if !is_native(name, bytes) {
        r.document.number_layers(1);
    }
    ctl.check().map_err(|_| IoError::Cancelled)?;
    ctl.progress(1.0);
    Ok(r)
}

/// Whether `name` and `bytes` are a `.kphoto`, which its own reader reads ([`Native`]).
fn is_native(name: &str, bytes: &[u8]) -> bool {
    has_extension(name, kition_photo_format::EXTENSION) || kition_photo_format::is_kphoto(bytes)
}

fn import_stages(name: &str, bytes: &[u8], ctl: &kition_photo_raster::Interrupt, native: Option<NativeFile>) -> Result<ImportResult, IoError> {
    // A declared native extension must reach its reader so a damaged file keeps its own error.
    if is_native(name, bytes) {
        // The file keeps no title: the document is named after its file, as a PSD is.
        let mut document = native.ok_or_else(no_native)?.open(bytes).map_err(IoError::KitionPhoto)?;
        document.name = name.to_string();
        return Ok(ImportResult { document, warnings: Vec::new(), unread: Vec::new(), source_read_only: false, preview_only: false, damaged: false });
    }
    if is_psd(bytes) {
        let file = PsdFile::from_bytes(bytes)?;
        // Nesting past the document model's cap could never be saved (.kphoto refuses it) and
        // would overflow the importer's recursion; reject the file with the actionable limit.
        if psd_import::group_depth(&file) > kition_photo_doc::MAX_GROUP_DEPTH {
            return Err(IoError::Unsupported(format!("layer groups nested deeper than {}", kition_photo_doc::MAX_GROUP_DEPTH)));
        }
        room::check_psd(&file, room::LARGEST_BLOCK)?;
        ctl.check().map_err(|_| IoError::Cancelled)?;
        ctl.progress(0.05);
        let psd_import::Read { mut document, warnings, unread } = psd_import::read(&file, ctl).ok_or(IoError::Cancelled)?;
        document.name = name.to_string();
        text_import::prepare(&mut document);
        let damaged = unread.iter().any(Loss::is_damage);
        return Ok(ImportResult { document, warnings, unread, source_read_only: false, preview_only: false, damaged });
    }
    if affinity::is_affinity(bytes) || affinity::has_extension(name) {
        return affinity::import(name, bytes);
    }
    if raw::is_raw(bytes) {
        return raw::import_raw(name, bytes);
    }
    if opens_as_svg(name, bytes) {
        return svg::import_svg(name, bytes);
    }
    flat::import_flat(name, bytes)
}

/// Whether all of a file's picture is read ([`import_native`]): not of one that is damaged or ends
/// early, however good its first bytes are. It is decoded and let go again; its layers are not drawn
/// together.
pub fn reads_whole(name: &str, bytes: &[u8], native: Option<NativeFile>) -> bool {
    import_native(name, bytes, &kition_photo_raster::Interrupt::NONE, native).is_ok_and(|read| !read.preview_only && !read.damaged)
}

/// Whether a file opens as an SVG drawing: by its name, or by what it holds.
pub fn opens_as_svg(name: &str, bytes: &[u8]) -> bool {
    has_extension(name, "svg") || has_extension(name, "svgz") || svg::is_svg(bytes)
}

fn extension(name_or_ext: &str) -> String {
    name_or_ext.rsplit(['.', '/', '\\']).next().unwrap_or(name_or_ext).to_ascii_lowercase()
}

fn has_extension(name: &str, expected: &str) -> bool {
    name.rsplit(['/', '\\'])
        .next()
        .and_then(|name| name.rsplit_once('.'))
        .is_some_and(|(base, ext)| !base.is_empty() && ext.eq_ignore_ascii_case(expected))
}

/// Exports `doc` to the format named by `name_or_ext` (a file name, path or
/// bare extension).
pub fn export(doc: &Document, name_or_ext: &str, opts: &ExportOptions) -> Result<ExportResult, IoError> {
    let ext = extension(name_or_ext);
    if affinity::EXTENSIONS.contains(&ext.as_str()) {
        return Err(IoError::Unsupported("Affinity export is not implemented; save a new PSD, PNG or .kphoto copy".into()));
    }
    if ext == kition_photo_format::EXTENSION {
        let native = opts.native.ok_or_else(no_native)?;
        return Ok(ExportResult { bytes: native.save(doc).map_err(IoError::KitionPhoto)?, warnings: Vec::new() });
    }
    if ext == "psd" || ext == "psb" {
        // A Kition Image made on a larger engine opens at any size; as a PSD it needs the room.
        room::Canvas::of(doc).check(room::LARGEST_BLOCK).map_err(IoError::TooLarge)?;
        let o = PsdExportOptions { force_psb: opts.force_psb || ext == "psb", native: opts.native, ..Default::default() };
        let (mut file, mut warnings) = document_to_psd_with(doc, &o);
        if !doc.metadata.text.is_empty() {
            warnings.push("free-form text metadata is not supported by PSD/PSB; it will be dropped".into());
        }
        warnings.extend(tiff_layers::strip_foreign_order_blocks(&mut file));
        // Never write a header the reader would refuse (e.g. a zero-sized canvas).
        file.header.validate()?;
        let bytes = file.to_bytes()?;
        return Ok(ExportResult { bytes, warnings });
    }
    let format = kition_photo_codecs::from_extension(&ext).ok_or_else(|| IoError::UnknownFormat(name_or_ext.to_string()))?;
    if format == kition_photo_codecs::Format::Tiff && opts.tiff_layers && tiff_layers::would_write_layers(doc) {
        room::Canvas::of(doc).check(room::LARGEST_BLOCK).map_err(IoError::TooLarge)?;
        return tiff_layers::export_layered(doc, opts);
    }
    flat::export_flat(doc, format, opts)
}

/// The PSD's merged composite as straight RGBA floats (row-major), converted
/// with the document pixel model and un-matted from white (PSD writers matte
/// the merged image of transparent documents). Used as the compositing oracle.
pub fn merged_composite(file: &PsdFile) -> Result<Vec<[f32; 4]>, IoError> {
    let img = file.composite_rgba8().ok();
    let h = &file.header;
    // CMYK goes through the colour-managed model conversion (the PSD crate's RGBA preview is a
    // naive, profile-free conversion).
    if let (Some(img), false) = (img, matches!(h.color_mode, kition_photo_psd::ColorMode::Lab | kition_photo_psd::ColorMode::Cmyk)) {
        let unmatte = file.merged_has_alpha();
        return Ok(img
            .data
            .as_chunks::<4>()
            .0
            .iter()
            .map(|p| {
                let mut v: [f32; 4] = std::array::from_fn(|i| f32::from(p[i]) / 255.0);
                if unmatte {
                    for c in 0..3 {
                        v[c] = pixels::unmatte(v[c], v[3], 1.0).clamp(0.0, 1.0);
                    }
                }
                v
            })
            .collect());
    }
    // Generic path (Lab, CMYK and others) via the raster model conversion.
    let (doc, _) = psd_to_document(&PsdFile { layer_info: None, ..file.clone() });
    // Multichannel documents keep their channels apart (no layer): composite them.
    if doc.layers.is_empty() && doc.mode == kition_photo_color::ColorMode::Multichannel {
        return Ok(kition_photo_compose::flatten(&doc).px);
    }
    let l = doc.layers.first().ok_or_else(|| IoError::Unsupported("no merged image".into()))?;
    let s = l.surface().ok_or_else(|| IoError::Unsupported("no merged image".into()))?;
    Ok(kition_photo_compose::surface_to_buffer(s, doc.bounds()).px)
}
