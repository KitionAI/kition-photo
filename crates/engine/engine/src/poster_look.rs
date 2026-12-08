//! Named poster grades. Each recipe is a stack of normal PSD adjustments. Only
//! the group identity and child roles need private tags to survive layer renames.

use std::sync::Arc;

use kition_photo_doc::adjust::CurvePoint;
use kition_photo_doc::{Adjustment, Layer, LayerContent, LayerId, LayerMask, Rect, Size};
use serde_json::{Value, json};

use crate::{EngineError, Result, Session};

const GROUP_KEY: &[u8; 4] = b"kLuk";
const ROLE_KEY: &[u8; 4] = b"kLyr";

struct Grade {
    style: &'static str,
    name: &'static str,
    // Composite curve outputs at 0, 48, 128, 208 and 255.
    tone: [u8; 5],
    // Cyan/red, magenta/green and yellow/blue in shadows, midtones and highlights.
    balance: Option<[[i8; 3]; 3]>,
    /// Vibrance and saturation in whole percent (the Vibrance adjustment stores them as ratios).
    vibrance: i8,
    saturation: i8,
    vignette_ev: f32,
    grain_ev: f32,
}

const GRADES: [Grade; 5] = [
    Grade {
        style: "cinematic",
        name: "Cinematic",
        tone: [5, 42, 132, 217, 250],
        balance: Some([[-12, 5, 8], [-2, 1, -1], [15, 4, -12]]),
        vibrance: 12,
        saturation: -5,
        vignette_ev: -0.4,
        grain_ev: 0.0,
    },
    Grade {
        style: "night-neon",
        name: "Night neon",
        tone: [3, 41, 137, 224, 253],
        balance: Some([[-8, -4, 18], [-4, 3, 12], [14, -10, 5]]),
        vibrance: 22,
        saturation: 5,
        vignette_ev: -0.32,
        grain_ev: 0.0,
    },
    Grade {
        style: "japanese-film",
        name: "Japanese film",
        tone: [14, 60, 145, 211, 243],
        balance: Some([[-4, 5, 7], [3, 4, -4], [9, 1, -7]]),
        vibrance: -8,
        saturation: -9,
        vignette_ev: -0.18,
        grain_ev: 0.16,
    },
    Grade {
        style: "golden-hour",
        name: "Golden hour",
        tone: [5, 50, 143, 221, 252],
        balance: Some([[4, -2, 3], [18, 5, -15], [22, 6, -20]]),
        vibrance: 9,
        saturation: -2,
        vignette_ev: -0.28,
        grain_ev: 0.0,
    },
    Grade {
        style: "mono",
        name: "Mono",
        tone: [4, 37, 128, 221, 251],
        balance: None,
        vibrance: 0,
        saturation: 0,
        vignette_ev: -0.42,
        grain_ev: 0.20,
    },
];

fn tag<'a>(layer: &'a Layer, key: &[u8; 4]) -> Option<&'a str> {
    layer.psd_blocks.iter().find(|(k, _)| k == key).and_then(|(_, data)| std::str::from_utf8(data).ok().map(|s| s.trim_end_matches('\0')))
}

fn set_tag(layer: &mut Layer, key: &[u8; 4], value: &str) {
    layer.psd_blocks.retain(|(k, _)| k != key);
    layer.psd_blocks.push((*key, Arc::new(value.as_bytes().to_vec())));
}

fn exposure(ev: f32) -> Adjustment {
    Adjustment::Exposure { exposure: ev, offset: 0.0, gamma: 1.0 }
}

fn spatial_mask(size: Size, grain: bool) -> LayerMask {
    let mut mask = LayerMask::hide_all();
    let bounds = Rect::from_size(size);
    let sx = 2.0 / size.width as f32;
    let sy = 2.0 / size.height as f32;
    let mut coverage = Vec::new();
    for tile in bounds.tiles() {
        let rect = tile.rect().intersect(&bounds);
        coverage.clear();
        for y in rect.y0..rect.y1 {
            let dy = (y as f32 + 0.5) * sy - 1.0;
            for x in rect.x0..rect.x1 {
                let k = if grain {
                    kition_photo_compose::effects::hash_noise(i64::from(x), i64::from(y))
                } else {
                    // The middle half of the frame is clear. Smoothstep rolls
                    // into the corners without a visible elliptical boundary.
                    let dx = (x as f32 + 0.5) * sx - 1.0;
                    let t = ((dx * dx + dy * dy - 0.25) / 1.65).clamp(0.0, 1.0);
                    t * t * (3.0 - 2.0 * t)
                };
                coverage.push(k);
            }
        }
        if coverage.iter().any(|v| *v > 0.0) {
            mask.surface.write_region(rect, &coverage);
        }
    }
    mask
}

// In bottom-to-top order. Tags let a style change keep common layers in
// place, including their ids, renamed labels, opacity and hand-painted masks.
const ROLES: [&str; 5] = ["Tone curve", "Color mix", "Vibrance", "Edge vignette", "Fine grain"];

impl Grade {
    fn group_name(&self) -> String {
        format!("Poster look — {}", self.name)
    }

    fn populate(&self, group: &mut Layer, size: Size) -> Result<()> {
        // Each spatial adjustment needs a full-resolution grayscale mask. Use
        // the normal image limits before materializing tiles of a sparse canvas.
        kition_photo_codecs::Limits::default()
            .check(size.width, size.height, kition_photo_codecs::ChannelLayout::Gray, kition_photo_codecs::SampleType::U8)
            .map_err(|e| EngineError::Other(e.to_string()))?;
        let mut curve = Adjustment::identity_curves();
        if let Adjustment::Curves { master, .. } = &mut curve {
            *master = [0u8, 48, 128, 208, 255]
                .into_iter()
                .zip(self.tone)
                .map(|(x, y)| CurvePoint { input: f32::from(x) / 255.0, output: f32::from(y) / 255.0 })
                .collect();
        }
        let color = match self.balance {
            Some(tones) => {
                let [shadows, midtones, highlights] = tones.map(|row| row.map(f32::from));
                Adjustment::ColorBalance { shadows, midtones, highlights, preserve_luminosity: true }
            }
            None => Adjustment::BlackWhite { weights: [0.52, 0.68, 0.46, 0.5, 0.3, 0.65], tint: None },
        };
        let chroma =
            self.balance.map(|_| Adjustment::Vibrance { vibrance: f32::from(self.vibrance) / 100.0, saturation: f32::from(self.saturation) / 100.0 });
        let adjustments =
            [Some(curve), Some(color), chroma, Some(exposure(self.vignette_ev)), (self.grain_ev > 0.0).then(|| exposure(self.grain_ev))];
        let children = group.children_mut().ok_or_else(|| bad("the look must be a layer group"))?;
        for (index, (role, adjustment)) in ROLES.iter().zip(adjustments).enumerate() {
            let at = children.iter().position(|l| tag(l, ROLE_KEY) == Some(*role));
            match (at, adjustment) {
                (Some(i), Some(adj)) => children[i].content = LayerContent::Adjustment(adj),
                (Some(i), None) => {
                    children.remove(i);
                }
                (None, Some(adj)) => {
                    let mut layer = Layer::new(*role, LayerContent::Adjustment(adj));
                    set_tag(&mut layer, ROLE_KEY, role);
                    if matches!(*role, "Edge vignette" | "Fine grain") {
                        layer.mask = Some(spatial_mask(size, *role == "Fine grain"));
                    }
                    let next = children.iter().position(|l| tag(l, ROLE_KEY).is_some_and(|r| ROLES[index + 1..].contains(&r)));
                    children.insert(next.unwrap_or(children.len()), layer);
                }
                (None, None) => {}
            }
        }
        set_tag(group, GROUP_KEY, self.style);
        Ok(())
    }
}

fn bad(msg: &str) -> EngineError {
    EngineError::BadParams { cmd: "image.applyLook".into(), msg: msg.into() }
}

fn response(id: LayerId, style: &str, opacity: f32) -> Value {
    json!({"groupId":id.0, "style":style, "amount":opacity})
}

fn typography(layer: &Layer) -> bool {
    matches!(layer.content, LayerContent::Text(_))
        || layer.children().is_some_and(|children| {
            layer.psd_blocks.iter().any(|(key, _)| key == b"kPst") || (!children.is_empty() && children.iter().all(typography))
        })
}

/// Create a look, change its style in place, or revise its group opacity.
/// Repeating a request is a read and does not consume an undo step.
pub(crate) fn apply(s: &mut Session, p: &Value) -> Result<Value> {
    let doc = &s.active().ok_or(EngineError::NoDocument)?.doc;
    if !p.is_object() {
        return Err(bad("expected an object with style or amount"));
    }
    let existing = doc
        .walk()
        .into_iter()
        .map(|(_, _, l)| l)
        .find(|l| l.is_group() && tag(l, GROUP_KEY).is_some_and(|name| GRADES.iter().any(|g| g.style == name)));
    let previous = existing.and_then(|l| tag(l, GROUP_KEY));
    let style = match p.get("style") {
        Some(v) => v.as_str().ok_or_else(|| bad("style must be a named look"))?,
        None => previous.ok_or_else(|| bad("style is required to create a look"))?,
    };
    let grade =
        GRADES.iter().find(|g| g.style == style).ok_or_else(|| bad("style must be cinematic, night-neon, japanese-film, golden-hour or mono"))?;
    let amount = match p.get("amount") {
        Some(v) => {
            let value = v.as_f64().filter(|x| (0.0..=1.0).contains(x)).ok_or_else(|| bad("amount must be a number from 0 through 1"))?;
            // PSD stores opacity in one byte. Matching it here keeps an absolute
            // strength revision idempotent on either side of a save.
            kition_photo_io::stored::psd_fraction(value as f32)
        }
        None => existing.map_or(1.0, |l| l.opacity),
    };
    let id = existing.map(|l| l.id);
    let replace = previous != Some(grade.style);
    if let Some(group) = existing {
        if !replace && group.opacity == amount {
            return Ok(response(group.id, grade.style, amount));
        }
        if doc.effective_locks(group.id).all {
            return Err(bad("the poster look group is locked"));
        }
    }

    s.edit("Apply poster look", |doc, active| {
        let size = doc.size;
        let group = if let Some(id) = id {
            let group = doc.layer_mut(id).ok_or(EngineError::NoLayer(id))?;
            if replace && GRADES.iter().any(|g| group.name == g.group_name()) {
                group.name = grade.group_name();
            }
            group
        } else {
            // Keep an existing title stack above the grade. Never split layers
            // clipped to the same base.
            let index = doc.layers.iter().rposition(|l| l.clipped || !typography(l)).map_or(0, |i| i + 1);
            doc.layers.insert(index, Layer::group(grade.group_name(), vec![]));
            &mut doc.layers[index]
        };
        if replace {
            grade.populate(group, size)?;
        }
        group.opacity = amount;
        *active = Some(group.id);
        Ok(response(group.id, grade.style, amount))
    })
}

#[cfg(test)]
#[path = "poster_look/tests.rs"]
mod tests;
