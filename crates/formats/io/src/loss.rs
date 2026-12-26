//! What a PSD and the image Photo holds do not share: what the reader could not read of a file
//! ([`crate::ImportResult::unread`]), and what the writer has no place for ([`not_in_psd`]). A save
//! in place writes neither, so whoever saves asks first.

use kition_photo_color::ColorMode;
use kition_photo_doc::{Adjustment, Document, Layer, LayerContent, LayerId, ObjectLayer};
use kition_photo_geom::warp::WarpStyle;

/// One thing a save would leave out of the file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Loss {
    /// What it is, for a caller that words it itself (the editor's `loss.<kind>`).
    pub kind: &'static str,
    /// The layer's name, or the colour mode's; empty when the kind says it all.
    pub name: String,
    /// The layer it is on, when the image has it.
    pub layer: Option<LayerId>,
    /// The same in words.
    pub text: String,
}

impl Loss {
    pub(crate) fn new(kind: &'static str, name: impl Into<String>, text: impl Into<String>) -> Self {
        Self { kind, name: name.into(), layer: None, text: text.into() }
    }

    /// Whether it is a part of the picture that the file has, damaged: not a mode, a channel or a
    /// structure Photo reads as another.
    pub(crate) fn is_damage(&self) -> bool {
        matches!(self.kind, "layerPixels" | "layerMask" | "filterMask" | "filterMasks" | "picture")
    }

    fn on(kind: &'static str, layer: &Layer, text: String) -> Self {
        Self { kind, name: layer.name.clone(), layer: Some(layer.id), text }
    }
}

/// Several of them as one phrase, at most [`TOLD`] by name.
pub fn list(losses: &[Loss]) -> String {
    let mut told: Vec<&str> = losses.iter().take(TOLD).map(|loss| loss.text.as_str()).collect();
    let more = losses.len().saturating_sub(TOLD);
    let rest = format!("{more} more");
    if more > 0 {
        told.push(&rest);
    }
    told.join("; ")
}

/// How many [`list`] names.
const TOLD: usize = 5;

/// A colour mode's name.
pub(crate) fn mode_name(mode: ColorMode) -> &'static str {
    match mode {
        ColorMode::Bitmap => "Bitmap",
        ColorMode::Grayscale => "Grayscale",
        ColorMode::Indexed => "Indexed Color",
        ColorMode::Rgb => "RGB",
        ColorMode::Cmyk => "CMYK",
        ColorMode::Lab => "Lab",
        ColorMode::Multichannel => "Multichannel",
        ColorMode::Duotone => "Duotone",
    }
}

/// What `doc` holds that its PSD or PSB does not: movies, the timeline, variables and data sets, a
/// colour mode written as another, editable filters, warps and stack modes with no PSD form, and
/// channels and paths past the format's limits. A `.kphoto` holds them all.
pub fn not_in_psd(doc: &Document) -> Vec<Loss> {
    let mut lost = Vec::new();
    for (_, _, layer) in doc.walk() {
        layer_losses(layer, &mut lost);
    }
    if doc.timeline.is_some() {
        lost.push(Loss::new("timeline", "", "the timeline"));
    }
    if !doc.variables.is_empty() {
        lost.push(Loss::new("variables", "", "the variables and data sets"));
    }
    let written = doc.pixel_format().mode;
    if doc.mode != ColorMode::Multichannel && written != doc.mode {
        let (from, to) = (mode_name(doc.mode), mode_name(written));
        lost.push(Loss::new("colorMode", from, format!("the {from} mode (the file is written in {to})")));
    }
    let room = if doc.mode == ColorMode::Multichannel { CHANNELS } else { CHANNELS - written.color_channels() - 1 };
    if doc.channels.len() + usize::from(doc.quick_mask.is_some()) > room {
        lost.push(Loss::new("channels", "", format!("the channels past the {room} a PSD has room for")));
    }
    let paths = usize::from(*crate::vector_map::SAVED_PATHS.end() - *crate::vector_map::SAVED_PATHS.start()) + 1;
    if doc.paths.len() > paths {
        lost.push(Loss::new("paths", "", format!("the saved paths past the {paths} a PSD has room for")));
    }
    lost
}

/// The channels a PSD holds, the colour ones and transparency among them.
const CHANNELS: usize = 56;

fn layer_losses(layer: &Layer, lost: &mut Vec<Loss>) {
    let name = &layer.name;
    if layer.video.is_some() {
        lost.push(Loss::on("movie", layer, format!("the movie of layer \"{name}\" (only the frame it shows is written)")));
    }
    match &layer.content {
        LayerContent::Adjustment(a) if !matches!(a, Adjustment::Unsupported { .. }) && crate::adjust_map::write(a).is_empty() => {
            lost.push(Loss::on("adjustment", layer, format!("the {} adjustment of layer \"{name}\"", a.label())));
        }
        LayerContent::Smart(object) => object_losses(layer, object, lost),
        _ => {}
    }
}

fn object_losses(layer: &Layer, object: &ObjectLayer, lost: &mut Vec<Loss>) {
    let name = &layer.name;
    if object.stack_mode.is_some() {
        lost.push(Loss::on("stackMode", layer, format!("the stack mode of layer \"{name}\"")));
    }
    let filters: Vec<&str> =
        object.editable_filters.iter().filter(|f| crate::object_layer_map::item_for_filter(f).is_err()).map(|f| f.command.as_str()).collect();
    let warp = object.warp.as_ref().is_some_and(|w| w.style == WarpStyle::Custom && w.mesh.as_ref().is_none_or(|m| m.points.len() != 16));
    if filters.is_empty() && !warp {
        return;
    }
    // Placed-layer data of the file that still says what the layer is goes back as it came.
    let kept = object.psd_raw.as_deref().and_then(|data| crate::object_layer_map::parse_sold(data));
    if !filters.is_empty() && kept.as_ref().and_then(|placed| placed.stack.as_ref()).is_none_or(|stack| stack.filters != object.editable_filters) {
        lost.push(Loss::on(
            "editableFilter",
            layer,
            format!("the editable filters of layer \"{name}\" a PSD has no form for ({})", filters.join(", ")),
        ));
    }
    if warp && object.psd_raw.as_deref().and_then(|data| crate::blocks::parse_placed_warp(b"SoLd", data)) != object.warp {
        lost.push(Loss::on("warp", layer, format!("the warp of layer \"{name}\", which has more than one patch")));
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

    use kition_photo_color::{BlendMode, SampleType};
    use kition_photo_doc::{EditableFilter, SmartSource, VideoData};
    use kition_photo_geom::{Affine, Size};

    use super::*;

    fn kinds(doc: &Document) -> Vec<&'static str> {
        not_in_psd(doc).into_iter().map(|loss| loss.kind).collect()
    }

    #[test]
    fn an_ordinary_image_loses_nothing() {
        for mode in [ColorMode::Rgb, ColorMode::Grayscale, ColorMode::Cmyk, ColorMode::Lab, ColorMode::Multichannel] {
            let mut doc = Document::new("a", Size::new(8, 8), mode, SampleType::U8);
            doc.layers.push(Layer::raster("Ink", doc.pixel_format()));
            assert_eq!(kinds(&doc), Vec::<&str>::new(), "{mode:?}");
        }
    }

    #[test]
    fn what_a_psd_has_no_place_for_is_named() {
        let mut doc = Document::new("a", Size::new(8, 8), ColorMode::Indexed, SampleType::U8);
        let mut movie = Layer::raster("Clip", doc.pixel_format());
        movie.video = Some(VideoData::new(Vec::new(), 25.0));
        doc.layers.push(movie);
        let mut object = ObjectLayer::new(SmartSource::Linked { path: "x".into() }, Affine::IDENTITY, None);
        object.editable_filters = vec![EditableFilter {
            command: "filter.sharpen.smartSharpen".into(),
            params: serde_json::json!({}),
            blend: BlendMode::Normal,
            opacity: 1.0,
            visible: true,
        }];
        doc.layers.push(Layer::new("Photo", LayerContent::Smart(object)));
        assert_eq!(kinds(&doc), ["movie", "editableFilter", "colorMode"]);
        let told = list(&not_in_psd(&doc));
        assert!(told.contains("the movie of layer \"Clip\"") && told.contains("of layer \"Photo\"") && told.contains("Indexed Color"), "{told}");
    }

    /// One damaged channel leaves the rest of the file readable, and the reader says what it lacks.
    #[test]
    fn a_damaged_channel_is_named_as_not_read() {
        let mut doc = Document::new("a", Size::new(8, 8), ColorMode::Rgb, SampleType::U8);
        let area = kition_photo_geom::Rect::new(1, 1, 6, 6);
        let mut ink = Layer::raster("Ink", doc.pixel_format());
        ink.surface_mut().unwrap().fill_rect(area, &[0.8, 0.1, 0.1, 1.0]);
        let mut mask = kition_photo_doc::LayerMask::reveal_all();
        mask.surface.fill_rect(area, &[0.5]);
        ink.mask = Some(mask);
        doc.layers.push(ink);
        let bytes = crate::export(&doc, "a.psd", &crate::ExportOptions::default()).unwrap().bytes;
        let unread = |damaged: Option<i16>| {
            let mut file = kition_photo_psd::PsdFile::from_bytes(&bytes).unwrap();
            for channel in file.layers_mut()[0].channels.iter_mut().filter(|channel| Some(channel.id) == damaged) {
                (channel.compression, channel.data) = (Some(kition_photo_psd::Compression::Zip), vec![0xff; 4]);
            }
            let read = crate::import("a.psd", &file.to_bytes().unwrap()).unwrap();
            assert_eq!(read.document.layers.len(), 1);
            read.unread.into_iter().map(|loss| (loss.kind, loss.name)).collect::<Vec<_>>()
        };
        assert_eq!(unread(None), []);
        assert_eq!(unread(Some(0)), [("layerPixels", "Ink".to_owned())]);
        assert_eq!(unread(Some(-2)), [("layerMask", "Ink".to_owned())]);
    }
}
