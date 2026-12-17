//! A colour a command takes or reads: the shared `kdm.Color`, one spelling.
//!
//! A parameter is a colour object, `{"rgb": "#RRGGBB"}` (with `"alpha": 0.5` when translucent),
//! `{"rgbFloat": [r, g, b]}`, `{"gray": level}`, `{"cmyk": [c, m, y, k]}` or `{"lab": [l, a, b]}`.
//! A `"#rrggbb"` string or an `[r, g, b]` array is refused with how to write it. A readout gives
//! the same object, so a colour read goes back to the parameter unchanged.

use kition_photo_color::Color;
use serde_json::Value;

use crate::{EngineError, Result};

/// How to write a colour, for the errors.
pub(crate) const HOW: &str =
    r##"a colour object such as {"rgb": "#RRGGBB"} (translucent: {"rgb": "#RRGGBB", "alpha": 0.5}; also rgbFloat, gray, cmyk, lab)"##;

fn refuse(cmd: &str, key: &str, got: &Value) -> EngineError {
    let shown = got.to_string();
    let shown = if shown.len() > 60 { format!("{}…", &shown[..shown.char_indices().nth(60).map_or(shown.len(), |(i, _)| i)]) } else { shown };
    EngineError::BadParams { cmd: cmd.into(), msg: format!("`{key}` takes {HOW}; got {shown}") }
}

/// The colour `v` names, or an error naming `cmd`, `key`, what it got and how to write it.
pub(crate) fn parse(cmd: &str, key: &str, v: &Value) -> Result<Color> {
    if !v.is_object() {
        return Err(refuse(cmd, key, v));
    }
    let color: Color =
        serde_json::from_value(v.clone()).map_err(|e| EngineError::BadParams { cmd: cmd.into(), msg: format!("`{key}`: {e}; write {HOW}") })?;
    if !color.c.iter().all(|c| c.is_finite()) || !(0.0..=1.0).contains(&color.alpha) {
        return Err(EngineError::BadParams { cmd: cmd.into(), msg: format!("`{key}`: components must be finite and `alpha` within 0 to 1") });
    }
    Ok(color)
}

/// `p[key]` as a colour: `None` when absent or null, an error when it is not a colour object.
pub(crate) fn opt(cmd: &str, p: &Value, key: &str) -> Result<Option<Color>> {
    match p.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(v) => parse(cmd, key, v).map(Some),
    }
}

/// `p[key]` as straight RGBA (display RGB, 0 to 1), `default` when absent.
pub(crate) fn rgba_or(cmd: &str, p: &Value, key: &str, default: [f32; 4]) -> Result<[f32; 4]> {
    Ok(opt(cmd, p, key)?.map_or(default, |c| rgba(&c)))
}

/// A colour as straight RGBA (display RGB, 0 to 1, and its alpha).
pub(crate) fn rgba(c: &Color) -> [f32; 4] {
    let [r, g, b] = c.to_rgb();
    [r, g, b, c.alpha]
}

/// The readout of a colour: the `kdm.Color` object a parameter takes back.
pub(crate) fn json(c: &Color) -> Value {
    serde_json::to_value(c).unwrap_or(Value::Null)
}

/// The readout of a straight RGBA colour (display RGB, 0 to 1).
pub(crate) fn json_rgba(c: [f32; 4]) -> Value {
    json(&Color::rgba(c[0], c[1], c[2], c[3]))
}

/// Whether `s` is a `"#rrggbb"` or `"#rrggbbaa"` string: a colour written the old way.
fn is_hex(s: &str) -> bool {
    s.strip_prefix('#').is_some_and(|h| (h.len() == 6 || h.len() == 8) && h.bytes().all(|b| b.is_ascii_hexdigit()))
}

/// Whether a member named `key` holds a colour.
fn colour_key(key: &str) -> bool {
    let k = key.to_ascii_lowercase();
    k.ends_with("color") || k.ends_with("colour") || matches!(k.as_str(), "foreground" | "background")
}

/// Whether a member named `key` (or an item of a list named `key`) may hold a colour: a colour's
/// name, a gradient's stops and ends, a fill, a stroke, a matte, a colour table's entries. Text and
/// names (`text`, `name`, …) may hold any string, `"#ff0000"` too.
fn holds_colour(key: &str) -> bool {
    colour_key(key)
        || matches!(key, "stops" | "colors" | "from" | "to" | "fill" | "stroke" | "matte")
        || (!key.is_empty() && key.bytes().all(|b| b.is_ascii_digit()))
}

/// Commands whose `color` member is no colour but a map to a colour's name (Edit › Menus: each
/// command's row colour, `{"edit.fill": "red"}`).
const NAMES_COLOURS: &[&str] = &["edit.menus"];

/// Refuses a call whose parameters write a colour as a `"#rrggbb"` string where a colour goes, as
/// an `[r, g, b]` array under a colour's name, or as an object under a colour's name that is no
/// colour, anywhere in them: every colour parameter takes only the
/// `kdm.Color` object. The error names the parameter's path, what it got and how to write it.
/// Preferences (`prefs.*`) take their colours the same way, except [`NAMES_COLOURS`].
pub(crate) fn refuse_old_spellings(cmd: &str, params: &Value) -> Result<()> {
    fn walk(cmd: &str, path: &str, key: &str, v: &Value) -> Result<()> {
        match v {
            Value::String(s) if is_hex(s) && holds_colour(key) => Err(refuse(cmd, path, v)),
            Value::Array(a) if colour_key(key) && (3..=4).contains(&a.len()) && a.iter().all(Value::is_number) => Err(refuse(cmd, path, v)),
            Value::Array(a) => a.iter().enumerate().try_for_each(|(i, item)| walk(cmd, &format!("{path}.{i}"), key, item)),
            // An object under a colour's name is a colour: one that is not (`{"red": 1}`) is
            // refused, not read as the default colour.
            Value::Object(_) if colour_key(key) && !NAMES_COLOURS.contains(&cmd) => parse(cmd, path, v).map(|_| ()),
            Value::Object(m) => {
                m.iter().try_for_each(|(k, item)| walk(cmd, &if path.is_empty() { k.clone() } else { format!("{path}.{k}") }, k, item))
            }
            _ => Ok(()),
        }
    }
    walk(cmd, "", "", params)
}
