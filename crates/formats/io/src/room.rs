//! How large an image may be. A PSD keeps the whole canvas once more beside its layers, and writing
//! it lays every channel out in one block of memory: past the largest block an engine can have, the
//! save would stop the engine after the work was done. So a size is refused before the change that
//! gives it, and a file that has it before it opens, both here.

use kition_photo_color::{ColorMode, SampleType};
use kition_photo_doc::Document;
use kition_photo_geom::Size;
use kition_photo_psd::PsdFile;

use crate::IoError;

/// The largest block of memory the channels of a canvas may take: in a browser (a 32-bit engine)
/// half the address space, which is all one allocation can have; elsewhere what the machine has.
pub const LARGEST_BLOCK: u64 = if cfg!(target_pointer_width = "64") { u64::MAX } else { i32::MAX as u64 };

/// The largest canvas Image Size writes pixels for, layer by layer: the decoders' budget.
pub const LARGEST_RESAMPLE: u64 = if cfg!(target_pointer_width = "64") { 8 << 30 } else { LARGEST_BLOCK };

/// What the canvas of an image holds: its size and what a pixel of it takes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Canvas {
    pub size: Size,
    bytes_per_pixel: u64,
}

impl Canvas {
    /// A canvas with `extra` alpha and spot channels beside those of `mode`.
    pub fn new(size: Size, mode: ColorMode, sample: SampleType, extra: usize) -> Self {
        let channels = match mode {
            // Every channel of a Multichannel image is one of its own list.
            ColorMode::Multichannel => extra.max(1),
            _ => mode.color_channels() + 1 + extra,
        };
        Self { size, bytes_per_pixel: (channels * sample.bytes()) as u64 }
    }

    /// The canvas `doc` has.
    pub fn of(doc: &Document) -> Self {
        Self::new(doc.size, doc.mode, doc.depth, doc.channels.len() + usize::from(doc.quick_mask.is_some()))
    }

    /// The same pixels on a canvas of another size.
    pub fn sized(self, size: Size) -> Self {
        Self { size, ..self }
    }

    /// The bytes its channels take in one block.
    pub fn bytes(&self) -> u64 {
        self.size.area().saturating_mul(self.bytes_per_pixel)
    }

    /// Refuses a canvas whose channels take more than `largest` bytes, with what fits instead.
    pub fn check(&self, largest: u64) -> Result<(), String> {
        if self.bytes() <= largest {
            return Ok(());
        }
        let megapixels = |pixels: u64| pixels / 1_000_000;
        Err(format!(
            "{} x {} px is {} megapixels, and an image of this color mode and bit depth is limited to {} megapixels here: a larger one could not be saved. Choose a smaller size",
            self.size.width,
            self.size.height,
            megapixels(self.size.area()),
            megapixels(largest / self.bytes_per_pixel),
        ))
    }
}

/// Refuses a PSD whose canvas or one of whose layers needs a block of more than `largest` bytes.
/// Only a layer with channel data counts: a record can declare any bounds in a few bytes.
pub(crate) fn check_psd(file: &PsdFile, largest: u64) -> Result<(), IoError> {
    let header = &file.header;
    let sample = (u64::from(header.depth) / 8).max(1);
    let too_large = |what: &str, width: i64, height: i64, channels: usize| {
        let area = (width.max(0) as u64).saturating_mul(height.max(0) as u64);
        let pixel = channels as u64 * sample;
        (area.saturating_mul(pixel) > largest).then(|| {
            IoError::TooLarge(format!(
                "{what} is {width} x {height} px, {} megapixels, and an image of this color mode and bit depth is limited to {} megapixels here",
                area / 1_000_000,
                largest / pixel / 1_000_000,
            ))
        })
    };
    let mode = crate::psd_import::doc_mode(header.color_mode).unwrap_or(ColorMode::Rgb);
    // Written back, an image has a transparency channel even where the file has none.
    let color = mode.color_channels();
    let canvas = if mode == ColorMode::Multichannel { usize::from(header.channels) } else { usize::from(header.channels).max(color + 1) };
    let mut found = too_large("the image", i64::from(header.width), i64::from(header.height), canvas);
    for record in file.layers().iter().filter(|record| !record.channels.is_empty()) {
        if found.is_some() {
            break;
        }
        let name = String::from_utf8_lossy(&record.name).into_owned();
        found = too_large(&format!("layer \"{name}\""), record.rect.width(), record.rect.height(), color + 1);
    }
    found.map_or(Ok(()), Err)
}

#[cfg(test)]
mod tests {
    use super::*;
    use kition_photo_psd::{ChannelData, LayerRecord, Rect};

    /// What one block can have in the browser's engine.
    const BROWSER: u64 = i32::MAX as u64;

    #[test]
    fn a_canvas_is_as_large_as_its_channels() {
        let rgb = |w, h| Canvas::new(Size::new(w, h), ColorMode::Rgb, SampleType::U8, 0);
        assert_eq!(rgb(24_000, 24_000).bytes(), 2_304_000_000);
        let refused = rgb(24_000, 24_000).check(BROWSER).unwrap_err();
        assert!(refused.contains("24000 x 24000") && refused.contains("limited to 536 megapixels"), "{refused}");
        rgb(23_000, 23_000).check(BROWSER).unwrap();
        // More channels and a higher bit depth leave room for fewer pixels.
        assert!(Canvas::new(Size::new(23_000, 23_000), ColorMode::Cmyk, SampleType::U8, 0).check(BROWSER).is_err());
        assert!(Canvas::new(Size::new(23_000, 23_000), ColorMode::Rgb, SampleType::U16, 0).check(BROWSER).is_err());
        assert!(Canvas::new(Size::new(23_000, 23_000), ColorMode::Rgb, SampleType::U8, 1).check(BROWSER).is_err());
        // Nothing overflows on the way to the answer.
        assert!(rgb(u32::MAX, u32::MAX).check(BROWSER).is_err());
    }

    #[test]
    fn a_file_with_too_large_a_canvas_or_layer_is_refused() {
        let mut file = kition_photo_psd::testgen::small(kition_photo_psd::Version::Psd, kition_photo_psd::Compression::Raw);
        check_psd(&file, BROWSER).unwrap();
        file.layers_mut().push(LayerRecord { rect: Rect::from_xywh(0, 0, 24_000, 24_000), name: b"Sky".to_vec(), ..Default::default() });
        check_psd(&file, BROWSER).expect("bounds without channel data hold nothing");
        file.layers_mut().last_mut().unwrap().channels.push(ChannelData { id: 0, compression: None, data: Vec::new() });
        let refused = check_psd(&file, BROWSER).unwrap_err().to_string();
        assert!(refused.contains("Sky") && refused.contains("megapixels"), "{refused}");
        file.layers_mut().pop();
        (file.header.width, file.header.height) = (24_000, 24_000);
        let refused = check_psd(&file, BROWSER).unwrap_err().to_string();
        assert!(refused.contains("the image is 24000 x 24000 px"), "{refused}");
    }
}
