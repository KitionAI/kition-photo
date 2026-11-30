//! File I/O shared by the automation session: open/save any supported
//! format, with `.kphoto` (ZIP or directory bundle) handled natively.

use std::path::Path;

use kition_photo_doc::Document;
use kition_photo_format::{KitionPhotoWriter, SaveOptions};
use kition_photo_io::ExportOptions;

use crate::AutomationError;

/// Result of opening a file.
pub struct Opened {
    pub document: Document,
    pub warnings: Vec<String>,
    pub source_read_only: bool,
}

/// Decode a document that was read through a filesystem capability.
pub fn open_bytes(name: &str, bytes: &[u8]) -> Result<Opened, AutomationError> {
    if Path::new(name).extension().is_some_and(|extension| extension.eq_ignore_ascii_case(kition_photo_format::EXTENSION)) {
        // The bundle keeps no title: the document is named after its file.
        let mut document = kition_photo_format::load_from_bytes(bytes)?;
        document.name = name.to_owned();
        return Ok(Opened { document, warnings: Vec::new(), source_read_only: false });
    }
    let r = kition_photo_io::import(name, bytes)?;
    Ok(Opened { document: r.document, warnings: r.warnings, source_read_only: r.source_read_only })
}

/// Open a document from disk. Directory bundles and `.kphoto` ZIPs load
/// natively; everything else goes through `kition-photo-io` (PSD, PNG, …).
pub fn open(path: &Path) -> Result<Opened, AutomationError> {
    if path.is_dir() {
        let mut document = kition_photo_format::load_path(path)?;
        document.name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        return Ok(Opened { document, warnings: Vec::new(), source_read_only: false });
    }
    let bytes = kition_photo_format::read_file(path).map_err(|e| AutomationError::Io(format!("{}: {e}", path.display())))?;
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    open_bytes(&name, &bytes)
}

/// Save or export `doc` to `path`, choosing the format from the extension
/// (or `format_override`, an extension such as `"png"`). `writer` makes
/// repeated `.kphoto` saves incremental. Returns warnings about lost data.
pub fn save(
    doc: &Document,
    path: &Path,
    format_override: Option<&str>,
    opts: &ExportOptions,
    writer: Option<&mut KitionPhotoWriter>,
) -> Result<Vec<String>, AutomationError> {
    let ext = format_override
        .map(|f| f.trim_start_matches('.').to_ascii_lowercase())
        .or_else(|| path.extension().map(|e| e.to_string_lossy().to_ascii_lowercase()))
        .ok_or_else(|| AutomationError::BadRequest(format!("cannot tell the format of `{}`; pass a format", path.display())))?;
    if ext == kition_photo_format::EXTENSION {
        let mut local = KitionPhotoWriter::new();
        let w = writer.unwrap_or(&mut local);
        w.save_path(doc, path, &SaveOptions::default())?;
        return Ok(Vec::new());
    }
    let r = kition_photo_io::export(doc, &ext, opts)?;
    // Crash-safe: a failed write never destroys the previous file.
    kition_photo_format::atomic_write(path, &r.bytes).map_err(|e| AutomationError::Io(e.to_string()))?;
    Ok(r.warnings)
}

/// Encode a document for a capability-scoped write. Unlike [`save`], this
/// never obtains ambient filesystem authority and emits `.kphoto` as a ZIP.
pub fn save_bytes(
    doc: &Document,
    name: &str,
    format_override: Option<&str>,
    opts: &ExportOptions,
) -> Result<(Vec<u8>, Vec<String>), AutomationError> {
    let ext = format_override
        .map(|format| format.trim_start_matches('.').to_ascii_lowercase())
        .or_else(|| Path::new(name).extension().map(|extension| extension.to_string_lossy().to_ascii_lowercase()))
        .ok_or_else(|| AutomationError::BadRequest(format!("cannot tell the format of `{name}`; pass a format")))?;
    if ext == kition_photo_format::EXTENSION {
        return Ok((kition_photo_format::save_to_bytes(doc, &SaveOptions::default())?, Vec::new()));
    }
    let result = kition_photo_io::export(doc, &ext, opts)?;
    Ok((result.bytes, result.warnings))
}

/// Flattened document as PNG, scaled to fit `max_side` (0 = full size).
pub fn render_png(doc: &Document, max_side: u32) -> Result<Vec<u8>, AutomationError> {
    let side = if max_side == 0 { doc.size.width.max(doc.size.height) } else { max_side };
    let img = kition_photo_compose::thumbnail(doc, side.max(1));
    let image = kition_photo_codecs::Image::from_u8(img.width, img.height, kition_photo_codecs::ChannelLayout::Rgba, img.pixels)
        .map_err(|e| AutomationError::Other(e.to_string()))?;
    kition_photo_codecs::encode(&image, kition_photo_codecs::Format::Png, &Default::default()).map_err(|e| AutomationError::Other(e.to_string()))
}
