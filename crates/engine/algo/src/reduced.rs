//! A filter's settings for an image reduced by a whole number, for a preview while a value moves:
//! computed on the reduced image they look as the full-size result looks at that zoom.

use crate::FilterParams;

impl FilterParams {
    /// These settings for the image reduced `k` times: lengths in pixels get `k` times shorter,
    /// percentages, angles and places given as fractions of the image stay. `None` for a filter
    /// whose look depends on the pixel grid itself (grain, cells drawn at random, single-pixel
    /// edges), which only the full-size image shows.
    #[must_use]
    pub fn reduced(&self, k: u32) -> Option<FilterParams> {
        if k <= 1 {
            return Some(self.clone());
        }
        #[allow(clippy::cast_precision_loss)]
        let by = 1.0 / k as f32;
        let whole = |v: i32| (v as f32 * by).round() as i32;
        let mut out = self.clone();
        match &mut out {
            Self::GaussianBlur { radius }
            | Self::BoxBlur { radius }
            | Self::SurfaceBlur { radius, .. }
            | Self::UnsharpMask { radius, .. }
            | Self::SmartSharpen { radius, .. }
            | Self::HighPass { radius }
            | Self::SmartBlur { radius, .. }
            | Self::ShapeBlur { radius, .. } => *radius *= by,
            Self::Median { radius } | Self::DustAndScratches { radius, .. } | Self::Minimum { radius, .. } | Self::Maximum { radius, .. } => {
                *radius *= by;
                // Less than a pixel here: nothing the reduced image could show.
                if *radius < 0.5 {
                    return None;
                }
            }
            // Its depth map is the document's, at full size.
            Self::LensBlur { radius, depth_map, noise, .. } if depth_map.is_none() && *noise == 0.0 => *radius *= by,
            Self::MotionBlur { distance, .. } => *distance = (*distance * by).max(1.0),
            Self::Offset { horizontal, vertical, .. } => (*horizontal, *vertical) = (whole(*horizontal), whole(*vertical)),
            Self::Mosaic { cell_size } => {
                *cell_size *= by;
                if *cell_size < 2.0 {
                    return None;
                }
            }
            Self::Emboss { height, .. } => *height = (*height * by).max(1.0),
            Self::Wave { wavelength_min, wavelength_max, amplitude_min, amplitude_max, .. } => {
                for length in [wavelength_min, wavelength_max, amplitude_min, amplitude_max] {
                    *length *= by;
                }
            }
            Self::TiltShift { blur, .. } => *blur *= by,
            Self::IrisBlur { pins } => pins.iter_mut().for_each(|pin| pin.blur *= by),
            Self::FieldBlur { pins } => pins.iter_mut().for_each(|pin| pin.blur *= by),
            // Per pixel, or laid out in fractions of the image.
            Self::RadialBlur { .. }
            | Self::Solarize
            | Self::Invert
            | Self::Desaturate
            | Self::Twirl { .. }
            | Self::Pinch { .. }
            | Self::Spherize { .. }
            | Self::PolarCoordinates { .. }
            | Self::Shear { .. }
            | Self::LensFlare { .. }
            | Self::SpinBlur { .. }
            | Self::HsbHsl { .. }
            | Self::NtscColors => {}
            _ => return None,
        }
        Some(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lengths_shrink_and_the_rest_stays() {
        let sharpen = FilterParams::UnsharpMask { amount: 80.0, radius: 6.0, threshold: 4.0 };
        assert_eq!(sharpen.reduced(3), Some(FilterParams::UnsharpMask { amount: 80.0, radius: 2.0, threshold: 4.0 }));
        assert_eq!(FilterParams::Twirl { angle: 50.0 }.reduced(4), Some(FilterParams::Twirl { angle: 50.0 }));
        assert_eq!(sharpen.reduced(1), Some(sharpen));
    }

    #[test]
    fn what_only_the_full_size_shows_is_not_reduced() {
        assert_eq!(FilterParams::Crystallize { cell_size: 10.0, seed: 1 }.reduced(2), None);
        assert_eq!(FilterParams::FindEdges.reduced(2), None);
        assert_eq!(FilterParams::Median { radius: 1.0 }.reduced(4), None, "less than a pixel of the reduced image");
    }
}
