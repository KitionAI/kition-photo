//! Named type styles (the Character Styles and Paragraph Styles panels).
//!
//! A document owns a list of **character styles** (partial character attributes) and
//! **paragraph styles** (partial paragraph *and* character attributes). "None" (no character
//! style) and "Basic Paragraph" (the default paragraph style, which can be redefined but not
//! deleted) are implicit.
//!
//! Text keeps fully resolved attributes in its runs (so layout never needs the style list). A run
//! references its styles through [`CharStyle::style_sheet`] (character style id) and the
//! paragraph's [`ParagraphStyle::style_sheet`] (paragraph style id, `None` = Basic Paragraph).
//! The attributes a run would have from its styles alone are
//! `defaults ← Basic Paragraph ← paragraph style ← character style`; whatever differs from that
//! is a **local override**, shown as "+" after the style name.
//!
//! Attribute sets are JSON objects keyed by the stored member names of [`CharStyle`] /
//! [`ParagraphStyle`] (`sizePt`, `fontFamily`, `align`, …, [`crate::stored`]), with their stored
//! values, so a set can name any subset of the fields and new fields need no extra code. A member
//! that is automatic when it holds nothing (auto leading `leadingPt`, the PostScript name, the
//! language) and that a set makes automatic over a value its basis sets is [`AUTO`],
//! `{"kind":"auto"}`: no member of a set is ever `null`, and a member a set leaves to its basis is
//! not in it.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::text::{CharStyle, ParagraphStyle};

/// A partial attribute set: stored member name → stored value.
pub type StyleAttrs = Map<String, Value>;

/// The key that holds a run's style reference; never part of an attribute set.
const REF_KEY: &str = "styleSheet";

/// The value of a member an attribute set makes automatic (holding nothing) over a value its basis
/// sets: an auto-leading run under a style with a fixed leading, a style that drops its basis's
/// PostScript name or language.
pub fn auto() -> Value {
    serde_json::json!({ "kind": AUTO_KIND })
}

/// The `kind` of [`auto`]'s value.
pub const AUTO_KIND: &str = "auto";

/// Whether `value` is [`auto`]'s value.
pub fn is_auto(value: &Value) -> bool {
    value.as_object().is_some_and(|object| object.len() == 1 && object.get("kind").and_then(Value::as_str) == Some(AUTO_KIND))
}

/// `attrs` in the one form an attribute set holds: every `null` member (how a command may name a
/// member made automatic) written as [`auto`]'s value, and every whole number as an integer (`20`,
/// not `20.0`), as the document's content holds it.
pub fn normalized(mut attrs: StyleAttrs) -> StyleAttrs {
    for value in attrs.values_mut() {
        if value.is_null() {
            *value = auto();
        }
        whole_numbers(value);
    }
    attrs
}

/// Writes every whole number in `value` as an integer.
fn whole_numbers(value: &mut Value) {
    match value {
        Value::Number(number) if !number.is_i64() && !number.is_u64() => {
            if let Some(float) = number.as_f64()
                && float.fract() == 0.0
                && float.abs() < 9.0e15
            {
                *value = Value::from(float as i64);
            }
        }
        Value::Array(items) => items.iter_mut().for_each(whole_numbers),
        Value::Object(members) => members.values_mut().for_each(whole_numbers),
        _ => {}
    }
}

/// A named character style.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct CharacterStyleDef {
    /// Stable id (≥ 1), referenced by [`CharStyle::style_sheet`].
    pub id: u32,
    pub name: String,
    /// Character attributes this style sets (others come from the paragraph style).
    pub attrs: StyleAttrs,
}

/// A named paragraph style (or Basic Paragraph).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ParagraphStyleDef {
    /// Stable id (≥ 1; Basic Paragraph is 0), referenced by [`ParagraphStyle::style_sheet`].
    pub id: u32,
    pub name: String,
    /// Paragraph attributes this style sets.
    pub para_attrs: StyleAttrs,
    /// Character attributes this style sets (the basis of every run in its paragraphs).
    pub char_attrs: StyleAttrs,
}

/// The document's named type styles.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TextStyles {
    /// Character styles in panel order ("None" is implicit and first).
    pub character: Vec<CharacterStyleDef>,
    /// Paragraph styles in panel order (Basic Paragraph is `basic`, listed first).
    pub paragraph: Vec<ParagraphStyleDef>,
    /// Basic Paragraph (id 0). Empty attribute sets = the defaults.
    pub basic: ParagraphStyleDef,
    /// Style sheets of the PSD text engine this document was read from (`ResourceDict`
    /// `StyleSheetSet` / `ParagraphSheetSet`), kept so unmapped data survives a round trip.
    pub psd_raw: Option<Value>,
}

/// Name of the implicit default paragraph style.
pub const BASIC_PARAGRAPH: &str = "Basic Paragraph";
/// Name of the implicit "no character style" entry.
pub const NO_CHARACTER_STYLE: &str = "None";

impl Default for TextStyles {
    fn default() -> Self {
        Self {
            character: Vec::new(),
            paragraph: Vec::new(),
            basic: ParagraphStyleDef { id: 0, name: BASIC_PARAGRAPH.into(), ..Default::default() },
            psd_raw: None,
        }
    }
}

/// Serializes a style to its stored JSON object (without the style reference).
fn object<T: Serialize>(s: &T) -> StyleAttrs {
    match crate::stored::to_value(s) {
        Ok(Value::Object(mut m)) => {
            m.remove(REF_KEY);
            m
        }
        _ => Map::new(),
    }
}

/// `base` with `attrs` applied. Fails if an attribute has the wrong type.
pub fn apply_attrs<T: Serialize + serde::de::DeserializeOwned>(base: &T, attrs: &StyleAttrs) -> Result<T, String> {
    let mut v = crate::stored::to_value(base).map_err(|e| e.to_string())?;
    if attrs.is_empty() {
        return crate::stored::from_value(v).map_err(|e| e.to_string());
    }
    let known = crate::stored::members::<T>();
    let Value::Object(m) = &mut v else { return Err("style is not an object".into()) };
    for (k, x) in attrs {
        if k == REF_KEY {
            continue;
        }
        if !known.contains(k) {
            return Err(format!("unknown style attribute {k:?}"));
        }
        if is_auto(x) || x.is_null() {
            m.remove(k);
        } else {
            m.insert(k.clone(), x.clone());
        }
    }
    let applied: T = crate::stored::from_value(v).map_err(|e| e.to_string())?;
    // Only a member that holds nothing when it is automatic can be made automatic.
    if let Some(k) = attrs.iter().find(|(_, x)| is_auto(x) || x.is_null()).map(|(k, _)| k)
        && object(&applied).contains_key(k)
    {
        return Err(format!("style attribute {k:?} has no automatic value"));
    }
    Ok(applied)
}

/// Attributes of `style` that differ from `base` (the style reference is ignored); a member
/// `style` leaves automatic where `base` sets it is [`auto`]'s value.
pub fn diff_attrs<T: Serialize>(style: &T, base: &T) -> StyleAttrs {
    let (a, b) = (object(style), object(base));
    let mut out: StyleAttrs = b.keys().filter(|k| !a.contains_key(*k)).map(|k| (k.clone(), auto())).collect();
    out.extend(a.into_iter().filter(|(k, v)| b.get(k) != Some(v)));
    normalized(out)
}

/// Every attribute of a character style (a full set, for "redefine from text").
pub fn char_attrs(s: &CharStyle) -> StyleAttrs {
    object(s)
}

/// Every attribute of a paragraph style.
pub fn para_attrs(s: &ParagraphStyle) -> StyleAttrs {
    object(s)
}

/// Checks that `attrs` only names fields of `T` with values of the right type.
pub fn validate<T: Serialize + serde::de::DeserializeOwned + Default>(attrs: &StyleAttrs) -> Result<(), String> {
    apply_attrs(&T::default(), attrs).map(|_| ())
}

impl TextStyles {
    pub fn is_empty(&self) -> bool {
        self.character.is_empty() && self.paragraph.is_empty() && self.basic.char_attrs.is_empty() && self.basic.para_attrs.is_empty()
    }

    pub fn char_style(&self, id: u32) -> Option<&CharacterStyleDef> {
        self.character.iter().find(|s| s.id == id)
    }

    pub fn char_style_mut(&mut self, id: u32) -> Option<&mut CharacterStyleDef> {
        self.character.iter_mut().find(|s| s.id == id)
    }

    /// Paragraph style by id (0 = Basic Paragraph).
    pub fn para_style(&self, id: u32) -> Option<&ParagraphStyleDef> {
        if id == 0 { Some(&self.basic) } else { self.paragraph.iter().find(|s| s.id == id) }
    }

    pub fn para_style_mut(&mut self, id: u32) -> Option<&mut ParagraphStyleDef> {
        if id == 0 { Some(&mut self.basic) } else { self.paragraph.iter_mut().find(|s| s.id == id) }
    }

    /// A fresh character style id, or `None` when the stored ids exhaust the `u32` id space.
    pub fn next_char_id(&self) -> Option<u32> {
        self.character.iter().map(|s| s.id).max().unwrap_or(0).checked_add(1)
    }

    /// A fresh paragraph style id, or `None` when the stored ids exhaust the `u32` id space.
    pub fn next_para_id(&self) -> Option<u32> {
        self.paragraph.iter().map(|s| s.id).max().unwrap_or(0).checked_add(1)
    }

    /// "Character Style N" / "Paragraph Style N" with the first unused N.
    pub fn unique_name(&self, paragraph: bool, base: &str) -> String {
        let taken = |n: &str| {
            if paragraph {
                n == BASIC_PARAGRAPH || self.paragraph.iter().any(|s| s.name == n)
            } else {
                n == NO_CHARACTER_STYLE || self.character.iter().any(|s| s.name == n)
            }
        };
        (1..).map(|i| format!("{base} {i}")).find(|n| !taken(n)).unwrap_or_default()
    }

    /// Paragraph attributes from Basic Paragraph and `para` (a missing id falls back to Basic
    /// Paragraph). The result references `para`.
    pub fn resolve_para(&self, para: Option<u32>) -> ParagraphStyle {
        let mut s = apply_attrs(&ParagraphStyle::default(), &self.basic.para_attrs).unwrap_or_default();
        if let Some(def) = para.and_then(|id| self.para_style(id)) {
            s = apply_attrs(&s, &def.para_attrs).unwrap_or(s);
        }
        s.style_sheet = para.filter(|id| *id != 0 && self.para_style(*id).is_some());
        s
    }

    /// Character attributes a run gets from its styles alone: defaults (with `default_family`
    /// for an unset family) ← Basic Paragraph ← paragraph style ← character style. The result
    /// references `chr`.
    pub fn resolve_char(&self, para: Option<u32>, chr: Option<u32>, default_family: &str) -> CharStyle {
        let base = CharStyle { font_family: default_family.to_string(), ..Default::default() };
        let mut s = apply_attrs(&base, &self.basic.char_attrs).unwrap_or(base);
        if let Some(def) = para.and_then(|id| self.para_style(id)).filter(|d| d.id != 0) {
            s = apply_attrs(&s, &def.char_attrs).unwrap_or(s);
        }
        let chr = chr.filter(|id| self.char_style(*id).is_some());
        if let Some(def) = chr.and_then(|id| self.char_style(id)) {
            s = apply_attrs(&s, &def.attrs).unwrap_or(s);
        }
        s.style_sheet = chr;
        s
    }

    /// The local overrides of a run (attributes that differ from its styles).
    pub fn char_overrides(&self, run: &CharStyle, para: Option<u32>, default_family: &str) -> StyleAttrs {
        let base = self.resolve_char(para, run.style_sheet, default_family);
        diff_attrs(run, &base)
    }

    /// The local overrides of a paragraph.
    pub fn para_overrides(&self, p: &ParagraphStyle) -> StyleAttrs {
        diff_attrs(p, &self.resolve_para(p.style_sheet))
    }

    /// Re-resolves a run against (possibly changed) styles, keeping its overrides: `old` gives
    /// the styles as they were when the overrides were made.
    pub fn restyle_char(
        &self,
        old: &TextStyles,
        run: &CharStyle,
        old_para: Option<u32>,
        new_para: Option<u32>,
        new_chr: Option<u32>,
        family: &str,
    ) -> CharStyle {
        let overrides = old.char_overrides(run, old_para, family);
        let base = self.resolve_char(new_para, new_chr, family);
        apply_attrs(&base, &overrides).unwrap_or(base)
    }

    /// Re-resolves a paragraph against (possibly changed) styles, keeping its overrides.
    pub fn restyle_para(&self, old: &TextStyles, p: &ParagraphStyle, new_para: Option<u32>) -> ParagraphStyle {
        let overrides = old.para_overrides(p);
        let base = self.resolve_para(new_para);
        let mut s = apply_attrs(&base, &overrides).unwrap_or(base);
        s.style_sheet = new_para.filter(|id| *id != 0 && self.para_style(*id).is_some());
        s
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::text::TextAlign;
    use serde_json::json;

    fn attrs(v: Value) -> StyleAttrs {
        v.as_object().unwrap().clone()
    }

    fn styles() -> TextStyles {
        let mut s = TextStyles::default();
        s.character.push(CharacterStyleDef { id: 1, name: "Big".into(), attrs: attrs(json!({"sizePt": 40.0, "underline": true})) });
        s.paragraph.push(ParagraphStyleDef {
            id: 1,
            name: "Head".into(),
            para_attrs: attrs(json!({"align": "center"})),
            char_attrs: attrs(json!({"sizePt": 20.0, "weight": 700})),
        });
        s
    }

    #[test]
    fn resolution_layers_styles() {
        let s = styles();
        let none = s.resolve_char(None, None, "Inter");
        assert_eq!((none.font_family.as_str(), none.size_pt, none.style_sheet), ("Inter", 12.0, None));
        let head = s.resolve_char(Some(1), None, "Inter");
        assert_eq!((head.size_pt, head.weight), (20.0, 700));
        let big = s.resolve_char(Some(1), Some(1), "Inter");
        assert_eq!((big.size_pt, big.weight, big.underline, big.style_sheet), (40.0, 700, true, Some(1)));
        // Missing ids fall back.
        assert_eq!(s.resolve_char(Some(9), Some(9), "Inter").style_sheet, None);
        let p = s.resolve_para(Some(1));
        assert_eq!((p.align, p.style_sheet), (TextAlign::Center, Some(1)));
        assert_eq!(s.resolve_para(None).align, TextAlign::Left);
    }

    #[test]
    fn overrides_survive_restyling() {
        let old = styles();
        let mut run = old.resolve_char(None, Some(1), "Inter");
        assert!(old.char_overrides(&run, None, "Inter").is_empty());
        run.italic = true;
        let ov = old.char_overrides(&run, None, "Inter");
        assert_eq!(ov, attrs(json!({"italic": true})));
        // Redefine "Big" to 50 pt: the run follows and keeps its italic override.
        let mut new = old.clone();
        new.char_style_mut(1).unwrap().attrs.insert("sizePt".into(), json!(50.0));
        let r = new.restyle_char(&old, &run, None, None, Some(1), "Inter");
        assert_eq!((r.size_pt, r.italic, r.underline), (50.0, true, true));
        // Clearing the character style keeps overrides on the paragraph basis.
        let r = new.restyle_char(&old, &run, None, None, None, "Inter");
        assert_eq!((r.size_pt, r.italic, r.underline, r.style_sheet), (12.0, true, false, None));
    }

    #[test]
    fn attrs_validate_and_diff() {
        assert!(validate::<CharStyle>(&attrs(json!({"sizePt": 3.0}))).is_ok());
        assert!(validate::<CharStyle>(&attrs(json!({"sizePt": "big"}))).is_err());
        assert!(validate::<CharStyle>(&attrs(json!({"nope": 1}))).is_err());
        let a = CharStyle { size_pt: 30.0, style_sheet: Some(3), ..Default::default() };
        assert_eq!(diff_attrs(&a, &CharStyle::default()), attrs(json!({"sizePt": 30})));
        assert!(!char_attrs(&a).contains_key("styleSheet"));
        assert!(validate::<CharStyle>(&attrs(json!({"sizePt": {"kind": "auto"}}))).is_err(), "a size is never automatic");
    }

    /// An auto-leading run under a style with a fixed leading: its override is the automatic
    /// leading, written as `{"kind":"auto"}` (never `null`), and it survives restyling.
    #[test]
    fn a_member_made_automatic_over_its_style_is_an_override() {
        let mut old = styles();
        old.char_style_mut(1).unwrap().attrs.insert("leadingPt".into(), json!(30.0));
        let mut run = old.resolve_char(None, Some(1), "Inter");
        assert_eq!(run.leading_pt, Some(30.0));
        run.leading_pt = None;
        let ov = old.char_overrides(&run, None, "Inter");
        assert_eq!(ov, attrs(json!({"leadingPt": {"kind": "auto"}})));
        let mut new = old.clone();
        new.char_style_mut(1).unwrap().attrs.insert("sizePt".into(), json!(50.0));
        let r = new.restyle_char(&old, &run, None, None, Some(1), "Inter");
        assert_eq!((r.size_pt, r.leading_pt), (50.0, None), "the run keeps its automatic leading");
        assert_eq!(normalized(attrs(json!({"leadingPt": null, "sizePt": 9.0}))), attrs(json!({"leadingPt": {"kind": "auto"}, "sizePt": 9.0})));
        let cleared =
            apply_attrs(&CharStyle { leading_pt: Some(14.0), ..Default::default() }, &attrs(json!({"leadingPt": {"kind": "auto"}}))).unwrap();
        assert_eq!(cleared.leading_pt, None);
    }

    #[test]
    fn names_and_ids() {
        let s = styles();
        assert_eq!(s.unique_name(false, "Character Style"), "Character Style 1");
        assert_eq!((s.next_char_id(), s.next_para_id()), (Some(2), Some(2)));
        assert_eq!(s.para_style(0).unwrap().name, BASIC_PARAGRAPH);
        let v = serde_json::to_value(&s).unwrap();
        let back: TextStyles = serde_json::from_value(v).unwrap();
        assert_eq!(back, s);
        let empty: TextStyles = serde_json::from_str("{}").unwrap();
        assert_eq!(empty.basic.name, BASIC_PARAGRAPH);
    }

    #[test]
    fn exhausted_style_ids_survive_serialization() {
        let mut s = TextStyles::default();
        s.character.push(CharacterStyleDef { id: u32::MAX, ..Default::default() });
        s.paragraph.push(ParagraphStyleDef { id: u32::MAX, ..Default::default() });
        let value = serde_json::to_value(&s).unwrap();
        let loaded: TextStyles = serde_json::from_value(value).unwrap();
        assert_eq!(loaded.next_char_id(), None);
        assert_eq!(loaded.next_para_id(), None);
    }
}
