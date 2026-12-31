//! File I/O shared by the automation session: open/save any supported format, a `.kphoto`
//! through the kit's document model ([`kition_photo_engine::kition_photo_bridge::NATIVE`]).

use std::path::Path;

use kition_photo_doc::Document;
use kition_photo_engine::kition_photo_bridge;
use kition_photo_io::ExportOptions;

use crate::AutomationError;

/// Result of opening a file.
pub struct Opened {
    pub document: Document,
    pub warnings: Vec<String>,
    pub source_read_only: bool,
}

/// Decode a document that was read through a filesystem capability. The file keeps no title: the
/// document is named after its file.
pub fn open_bytes(name: &str, bytes: &[u8]) -> Result<Opened, AutomationError> {
    let r = kition_photo_bridge::import(name, bytes)?;
    Ok(Opened { document: r.document, warnings: r.warnings, source_read_only: r.source_read_only })
}

/// Open a document from disk: a `.kphoto`, a PSD, a PNG, … (`kition-photo-io`).
pub fn open(path: &Path) -> Result<Opened, AutomationError> {
    let bytes = kition_photo_format::read_file(path).map_err(|e| AutomationError::Io(format!("{}: {e}", path.display())))?;
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    open_bytes(&name, &bytes)
}

/// The export options `opts` with the `.kphoto` writer, which saves a document as a package (a
/// fresh KDM state and the bytes of every asset it names: no host keeps them here).
fn with_native(opts: &ExportOptions) -> ExportOptions {
    ExportOptions { native: Some(kition_photo_bridge::NATIVE), ..opts.clone() }
}

/// Save or export `doc` to `path`, choosing the format from the extension (or `format_override`,
/// an extension such as `"png"`). Returns the bytes written and warnings about lost data.
pub fn save(doc: &Document, path: &Path, format_override: Option<&str>, opts: &ExportOptions) -> Result<(Vec<u8>, Vec<String>), AutomationError> {
    let ext = format_override
        .map(|f| f.trim_start_matches('.').to_ascii_lowercase())
        .or_else(|| path.extension().map(|e| e.to_string_lossy().to_ascii_lowercase()))
        .ok_or_else(|| AutomationError::BadRequest(format!("cannot tell the format of `{}`; pass a format", path.display())))?;
    let r = kition_photo_io::export(doc, &ext, &with_native(opts))?;
    // Crash-safe: a failed write never destroys the previous file.
    kition_photo_format::atomic_write(path, &r.bytes).map_err(|e| AutomationError::Io(e.to_string()))?;
    Ok((r.bytes, r.warnings))
}

/// Encode a document for a capability-scoped write. Unlike [`save`], this never obtains ambient
/// filesystem authority.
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
    let result = kition_photo_io::export(doc, &ext, &with_native(opts))?;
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
