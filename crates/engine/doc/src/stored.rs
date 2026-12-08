//! The stored form of the model's values: how a value is written in the document's content
//! (kition-sdk `KitModel` M28) and how commands, `inspect` and the editor see it, one JSON form for
//! one value.
//!
//! The model's Rust types keep their derived serde shapes (Rust names, externally tagged enums);
//! [`to_value`] writes any of them in the stored form and [`from_value`] reads it back:
//!
//! - A member name is lower camel case (`font_size` → `fontSize`); a member that only keeps what a
//!   `.psd` needs to be written back unchanged is named by [`KEPT`] (`psd_raw` → `psdKept`).
//! - A variant without data is a lower camel case word (`PassThrough` → `"passThrough"`), except
//!   in an enum whose other variants carry data ([`SHAPES`]), where it is `{"kind":"invert"}`.
//! - A variant with data is an object whose `kind` names it (`{"kind":"dropShadow",…}`): a struct
//!   variant's members beside `kind`; a newtype variant's payload members beside `kind` when the
//!   payload is an object without its own `kind`, else `{"kind":…,"value":…}`; a tuple variant
//!   `{"kind":…,"value":[…]}`.
//! - A struct member that is not set (`None`) is left out, so no struct member is ever `null`.
//! - A pair of values of two meanings is an object with named members ([`PAIRS`]): a gradient's
//!   colour stop `{"offset":0.5,"color":…}`, an opacity stop `{"offset":0.5,"opacity":1}`, a Blend
//!   If entry `{"thisLayer":…,"underlying":…}`.
//!
//! Map keys and strings are data and stay as they are. An enum that tags itself (`#[serde(tag =
//! "kind")]`) keeps its own form; such an enum's members are named in its own serde attributes,
//! because serde reads it through its own buffer, not through [`from_value`].

use serde::de::{self, DeserializeOwned, DeserializeSeed, Visitor};
use serde::ser::{self, Serialize};
use serde_json::{Error, Map, Value};

/// Members that only keep another format's own data, by their Rust name, with their stored name.
/// An editor or an agent never reads them; they are written only when there is something to keep.
pub const KEPT: [(&str, &str); 4] =
    [("psd_raw", "psdKept"), ("psd_blocks", "psdBlocksKept"), ("psd_resources", "psdResourcesKept"), ("psd_global_blocks", "psdGlobalBlocksKept")];

/// Enums (by their serde name) whose variants are shapes, some of them with data: a variant
/// without data is `{"kind":…}`, not a bare word, so every value of the enum is an object.
pub const SHAPES: [&str; 5] = ["Adjustment", "Contour", "VideoSource", "ArtboardBackground", "TextShape"];

/// Members (by their stored name) holding a list of pairs whose two values mean two things, with
/// the names each pair's values take (M28(e): only a tuple of numbers of one meaning stays an
/// array): a gradient's colour stops (a fill's, an effect's, a gradient map's), its opacity
/// stops, and Blend If's ranges, each channel's pair of the layer's own range and the underlying
/// layers' (`[BlendRange; 2]`, as `inspect` and `layer.layerStyle.blendingOptions` name them). A list whose
/// items are not pairs (Hue/Saturation's six `ranges`) stays as it is.
pub const PAIRS: [(&str, [&str; 2]); 3] =
    [("stops", ["offset", "color"]), ("opacityStops", ["offset", "opacity"]), ("ranges", ["thisLayer", "underlying"])];

/// The names of the pairs member `name` holds, if it is one of [`PAIRS`].
fn pair_names(name: &str) -> Option<[&'static str; 2]> {
    PAIRS.iter().find(|(member, _)| *member == name).map(|(_, names)| *names)
}

/// A list of pairs (`[[a, b], …]`) as objects with `names`; anything else as it is.
fn pairs_to_objects(value: Value, names: [&str; 2]) -> Value {
    match value {
        Value::Array(items) if items.iter().all(|item| item.as_array().is_some_and(|pair| pair.len() == 2)) => Value::Array(
            items
                .into_iter()
                .map(|item| match item {
                    Value::Array(pair) => Value::Object(names.iter().map(|name| (*name).to_owned()).zip(pair).collect()),
                    other => other,
                })
                .collect(),
        ),
        other => other,
    }
}

/// [`pairs_to_objects`] read back: objects holding exactly `names` as pairs; anything else as it is.
fn objects_to_pairs(value: Value, names: [&str; 2]) -> Value {
    match value {
        Value::Array(items)
            if items
                .iter()
                .all(|item| item.as_object().is_some_and(|object| object.len() == 2 && names.iter().all(|name| object.contains_key(*name)))) =>
        {
            Value::Array(
                items
                    .into_iter()
                    .map(|item| match item {
                        Value::Object(mut object) => Value::Array(names.iter().map(|name| object.remove(*name).unwrap_or(Value::Null)).collect()),
                        other => other,
                    })
                    .collect(),
            )
        }
        other => other,
    }
}

/// `value` in the stored form.
pub fn to_value<T: Serialize + ?Sized>(value: &T) -> Result<Value, Error> {
    value.serialize(Ser)
}

/// A value read from its stored form.
pub fn from_value<T: DeserializeOwned>(value: Value) -> Result<T, Error> {
    T::deserialize(De(value))
}

/// The stored names of a struct's members, in their order: every member, set or not.
pub fn members<T: DeserializeOwned>() -> Vec<String> {
    struct Probe;
    #[derive(Debug)]
    struct Found(Vec<String>);
    impl std::fmt::Display for Found {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.write_str("members")
        }
    }
    impl std::error::Error for Found {}
    impl de::Error for Found {
        fn custom<M: std::fmt::Display>(_: M) -> Self {
            Found(Vec::new())
        }
    }
    impl<'de> de::Deserializer<'de> for Probe {
        type Error = Found;
        fn deserialize_any<V: Visitor<'de>>(self, _: V) -> Result<V::Value, Found> {
            Err(Found(Vec::new()))
        }
        fn deserialize_struct<V: Visitor<'de>>(self, _: &'static str, fields: &'static [&'static str], _: V) -> Result<V::Value, Found> {
            Err(Found(fields.iter().map(|field| member(field)).collect()))
        }
        serde::forward_to_deserialize_any! {
            bool i8 i16 i32 i64 i128 u8 u16 u32 u64 u128 f32 f64 char str string bytes byte_buf option unit unit_struct
            newtype_struct seq tuple tuple_struct map enum identifier ignored_any
        }
    }
    match T::deserialize(Probe) {
        Err(Found(fields)) => fields,
        Ok(_) => Vec::new(),
    }
}

/// The stored name of the member `name`: [`KEPT`]'s name, else [`camel`].
pub fn member(name: &str) -> String {
    match KEPT.iter().find(|(rust, _)| *rust == name) {
        Some((_, stored)) => (*stored).to_owned(),
        None => camel(name),
    }
}

/// A Rust or serde name in lower camel case: `font_size` → `fontSize`, `PassThrough` → `passThrough`,
/// `U8` → `u8`, `HSBColor` → `hsbColor`; a lower camel case name stays as it is.
pub fn camel(name: &str) -> String {
    let chars: Vec<char> = name.chars().collect();
    let run = chars.iter().take_while(|c| c.is_ascii_uppercase()).count();
    // The leading capitals: all of them lower case, but the last of several when a lower case
    // letter follows it (it starts the next word).
    let lower = if run > 1 && chars.get(run).is_some_and(char::is_ascii_lowercase) { run - 1 } else { run };
    let mut out = String::with_capacity(name.len());
    let mut upper = false;
    for (index, c) in chars.into_iter().enumerate() {
        if c == '_' || c == '-' {
            upper = !out.is_empty();
            continue;
        }
        if index < lower {
            out.push(c.to_ascii_lowercase());
        } else if upper {
            out.push(c.to_ascii_uppercase());
        } else {
            out.push(c);
        }
        upper = false;
    }
    out
}

fn kind(variant: &str) -> Map<String, Value> {
    let mut map = Map::new();
    map.insert("kind".into(), Value::String(camel(variant)));
    map
}

/// Why a number is refused: JSON has no NaN or infinity, and a `null` in its place would make the
/// stored value unreadable.
const NOT_FINITE: &str = "NaN or infinite, which a stored value cannot hold";

struct Ser;

impl ser::Serializer for Ser {
    type Ok = Value;
    type Error = Error;
    type SerializeSeq = SeqSer;
    type SerializeTuple = SeqSer;
    type SerializeTupleStruct = SeqSer;
    type SerializeTupleVariant = TupleVariantSer;
    type SerializeMap = MapSer;
    type SerializeStruct = StructSer;
    type SerializeStructVariant = StructSer;

    fn serialize_bool(self, v: bool) -> Result<Value, Error> {
        Ok(Value::Bool(v))
    }
    fn serialize_i8(self, v: i8) -> Result<Value, Error> {
        Ok(Value::from(v))
    }
    fn serialize_i16(self, v: i16) -> Result<Value, Error> {
        Ok(Value::from(v))
    }
    fn serialize_i32(self, v: i32) -> Result<Value, Error> {
        Ok(Value::from(v))
    }
    fn serialize_i64(self, v: i64) -> Result<Value, Error> {
        Ok(Value::from(v))
    }
    fn serialize_u8(self, v: u8) -> Result<Value, Error> {
        Ok(Value::from(v))
    }
    fn serialize_u16(self, v: u16) -> Result<Value, Error> {
        Ok(Value::from(v))
    }
    fn serialize_u32(self, v: u32) -> Result<Value, Error> {
        Ok(Value::from(v))
    }
    fn serialize_u64(self, v: u64) -> Result<Value, Error> {
        Ok(Value::from(v))
    }
    fn serialize_f32(self, v: f32) -> Result<Value, Error> {
        if !v.is_finite() {
            return Err(ser::Error::custom(NOT_FINITE));
        }
        ser::Serializer::serialize_f32(serde_json::value::Serializer, v)
    }
    fn serialize_f64(self, v: f64) -> Result<Value, Error> {
        if !v.is_finite() {
            return Err(ser::Error::custom(NOT_FINITE));
        }
        ser::Serializer::serialize_f64(serde_json::value::Serializer, v)
    }
    fn serialize_char(self, v: char) -> Result<Value, Error> {
        Ok(Value::String(v.to_string()))
    }
    fn serialize_str(self, v: &str) -> Result<Value, Error> {
        Ok(Value::String(v.to_owned()))
    }
    fn serialize_bytes(self, v: &[u8]) -> Result<Value, Error> {
        Ok(Value::Array(v.iter().map(|byte| Value::from(*byte)).collect()))
    }
    fn serialize_none(self) -> Result<Value, Error> {
        Ok(Value::Null)
    }
    fn serialize_some<T: Serialize + ?Sized>(self, value: &T) -> Result<Value, Error> {
        value.serialize(self)
    }
    fn serialize_unit(self) -> Result<Value, Error> {
        Ok(Value::Null)
    }
    fn serialize_unit_struct(self, _: &'static str) -> Result<Value, Error> {
        Ok(Value::Null)
    }
    fn serialize_unit_variant(self, name: &'static str, _: u32, variant: &'static str) -> Result<Value, Error> {
        Ok(if SHAPES.contains(&name) { Value::Object(kind(variant)) } else { Value::String(camel(variant)) })
    }
    fn serialize_newtype_struct<T: Serialize + ?Sized>(self, _: &'static str, value: &T) -> Result<Value, Error> {
        value.serialize(self)
    }
    fn serialize_newtype_variant<T: Serialize + ?Sized>(self, _: &'static str, _: u32, variant: &'static str, value: &T) -> Result<Value, Error> {
        let mut map = kind(variant);
        match value.serialize(Ser)? {
            Value::Object(members) if !members.contains_key("kind") => map.extend(members),
            Value::Null => {}
            other => {
                map.insert("value".into(), other);
            }
        }
        Ok(Value::Object(map))
    }
    fn serialize_seq(self, len: Option<usize>) -> Result<SeqSer, Error> {
        Ok(SeqSer(Vec::with_capacity(len.unwrap_or(0))))
    }
    fn serialize_tuple(self, len: usize) -> Result<SeqSer, Error> {
        Ok(SeqSer(Vec::with_capacity(len)))
    }
    fn serialize_tuple_struct(self, _: &'static str, len: usize) -> Result<SeqSer, Error> {
        Ok(SeqSer(Vec::with_capacity(len)))
    }
    fn serialize_tuple_variant(self, _: &'static str, _: u32, variant: &'static str, len: usize) -> Result<TupleVariantSer, Error> {
        Ok(TupleVariantSer(kind(variant), Vec::with_capacity(len)))
    }
    fn serialize_map(self, _: Option<usize>) -> Result<MapSer, Error> {
        Ok(MapSer(Map::new(), None))
    }
    fn serialize_struct(self, _: &'static str, _: usize) -> Result<StructSer, Error> {
        Ok(StructSer(Map::new()))
    }
    fn serialize_struct_variant(self, _: &'static str, _: u32, variant: &'static str, _: usize) -> Result<StructSer, Error> {
        Ok(StructSer(kind(variant)))
    }
}

struct SeqSer(Vec<Value>);

impl ser::SerializeSeq for SeqSer {
    type Ok = Value;
    type Error = Error;
    fn serialize_element<T: Serialize + ?Sized>(&mut self, value: &T) -> Result<(), Error> {
        self.0.push(value.serialize(Ser)?);
        Ok(())
    }
    fn end(self) -> Result<Value, Error> {
        Ok(Value::Array(self.0))
    }
}

impl ser::SerializeTuple for SeqSer {
    type Ok = Value;
    type Error = Error;
    fn serialize_element<T: Serialize + ?Sized>(&mut self, value: &T) -> Result<(), Error> {
        ser::SerializeSeq::serialize_element(self, value)
    }
    fn end(self) -> Result<Value, Error> {
        Ok(Value::Array(self.0))
    }
}

impl ser::SerializeTupleStruct for SeqSer {
    type Ok = Value;
    type Error = Error;
    fn serialize_field<T: Serialize + ?Sized>(&mut self, value: &T) -> Result<(), Error> {
        ser::SerializeSeq::serialize_element(self, value)
    }
    fn end(self) -> Result<Value, Error> {
        Ok(Value::Array(self.0))
    }
}

struct TupleVariantSer(Map<String, Value>, Vec<Value>);

impl ser::SerializeTupleVariant for TupleVariantSer {
    type Ok = Value;
    type Error = Error;
    fn serialize_field<T: Serialize + ?Sized>(&mut self, value: &T) -> Result<(), Error> {
        self.1.push(value.serialize(Ser)?);
        Ok(())
    }
    fn end(mut self) -> Result<Value, Error> {
        self.0.insert("value".into(), Value::Array(self.1));
        Ok(Value::Object(self.0))
    }
}

struct MapSer(Map<String, Value>, Option<String>);

impl ser::SerializeMap for MapSer {
    type Ok = Value;
    type Error = Error;
    fn serialize_key<T: Serialize + ?Sized>(&mut self, key: &T) -> Result<(), Error> {
        let key = match key.serialize(Ser)? {
            Value::String(text) => text,
            Value::Number(number) => number.to_string(),
            Value::Bool(flag) => flag.to_string(),
            Value::Object(object) if object.len() == 1 => match object.get("kind") {
                Some(Value::String(text)) => text.clone(),
                _ => return Err(ser::Error::custom("a map key must be a string, a number or a word")),
            },
            _ => return Err(ser::Error::custom("a map key must be a string, a number or a word")),
        };
        self.1 = Some(key);
        Ok(())
    }
    fn serialize_value<T: Serialize + ?Sized>(&mut self, value: &T) -> Result<(), Error> {
        let key = self.1.take().ok_or_else(|| <Error as ser::Error>::custom("a map value without its key"))?;
        self.0.insert(key, value.serialize(Ser)?);
        Ok(())
    }
    fn end(self) -> Result<Value, Error> {
        Ok(Value::Object(self.0))
    }
}

struct StructSer(Map<String, Value>);

impl ser::SerializeStruct for StructSer {
    type Ok = Value;
    type Error = Error;
    fn serialize_field<T: Serialize + ?Sized>(&mut self, key: &'static str, value: &T) -> Result<(), Error> {
        let value = value.serialize(Ser).map_err(|error| <Error as ser::Error>::custom(format!("`{}`: {error}", member(key))))?;
        if !value.is_null() {
            let name = member(key);
            let value = match pair_names(&name) {
                Some(names) => pairs_to_objects(value, names),
                None => value,
            };
            self.0.insert(name, value);
        }
        Ok(())
    }
    fn end(self) -> Result<Value, Error> {
        Ok(Value::Object(self.0))
    }
}

impl ser::SerializeStructVariant for StructSer {
    type Ok = Value;
    type Error = Error;
    fn serialize_field<T: Serialize + ?Sized>(&mut self, key: &'static str, value: &T) -> Result<(), Error> {
        ser::SerializeStruct::serialize_field(self, key, value)
    }
    fn end(self) -> Result<Value, Error> {
        Ok(Value::Object(self.0))
    }
}

/// The name among `names` (Rust or serde names) whose stored form is `stored`. A stored name
/// that is not one is passed on as it is, unless it is itself one of `names` in a form that is not
/// stored: an earlier form is not read.
fn original(stored: String, names: &'static [&'static str], to_stored: fn(&str) -> String) -> String {
    if let Some(name) = names.iter().find(|name| to_stored(name) == stored) {
        return String::from(*name);
    }
    if names.contains(&stored.as_str()) { format!("{stored}\u{0}") } else { stored }
}

fn unexpected(value: &Value) -> de::Unexpected<'_> {
    match value {
        Value::Null => de::Unexpected::Unit,
        Value::Bool(flag) => de::Unexpected::Bool(*flag),
        Value::Number(_) => de::Unexpected::Other("a number"),
        Value::String(text) => de::Unexpected::Str(text),
        Value::Array(_) => de::Unexpected::Seq,
        Value::Object(_) => de::Unexpected::Map,
    }
}

struct De(Value);

fn visit_array<'de, V: Visitor<'de>>(items: Vec<Value>, visitor: V) -> Result<V::Value, Error> {
    visitor.visit_seq(SeqDe(items.into_iter()))
}

impl<'de> de::Deserializer<'de> for De {
    type Error = Error;

    fn deserialize_any<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Error> {
        match self.0 {
            Value::Null => visitor.visit_unit(),
            Value::Bool(flag) => visitor.visit_bool(flag),
            Value::Number(number) => {
                if let Some(whole) = number.as_u64() {
                    visitor.visit_u64(whole)
                } else if let Some(whole) = number.as_i64() {
                    visitor.visit_i64(whole)
                } else {
                    visitor.visit_f64(number.as_f64().unwrap_or(f64::NAN))
                }
            }
            Value::String(text) => visitor.visit_string(text),
            Value::Array(items) => visit_array(items, visitor),
            Value::Object(members) => visitor.visit_map(MapDe { iter: members.into_iter(), value: None, fields: None }),
        }
    }

    fn deserialize_option<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Error> {
        match self.0 {
            Value::Null => visitor.visit_none(),
            other => visitor.visit_some(De(other)),
        }
    }

    fn deserialize_unit<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Error> {
        match self.0 {
            Value::Null => visitor.visit_unit(),
            other => Err(de::Error::invalid_type(unexpected(&other), &visitor)),
        }
    }

    fn deserialize_unit_struct<V: Visitor<'de>>(self, _: &'static str, visitor: V) -> Result<V::Value, Error> {
        self.deserialize_unit(visitor)
    }

    fn deserialize_newtype_struct<V: Visitor<'de>>(self, _: &'static str, visitor: V) -> Result<V::Value, Error> {
        visitor.visit_newtype_struct(self)
    }

    fn deserialize_seq<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Error> {
        match self.0 {
            Value::Array(items) => visit_array(items, visitor),
            other => Err(de::Error::invalid_type(unexpected(&other), &visitor)),
        }
    }

    fn deserialize_tuple<V: Visitor<'de>>(self, _: usize, visitor: V) -> Result<V::Value, Error> {
        self.deserialize_seq(visitor)
    }

    fn deserialize_tuple_struct<V: Visitor<'de>>(self, _: &'static str, _: usize, visitor: V) -> Result<V::Value, Error> {
        self.deserialize_seq(visitor)
    }

    fn deserialize_map<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Error> {
        match self.0 {
            Value::Object(members) => visitor.visit_map(MapDe { iter: members.into_iter(), value: None, fields: None }),
            other => Err(de::Error::invalid_type(unexpected(&other), &visitor)),
        }
    }

    fn deserialize_struct<V: Visitor<'de>>(self, _: &'static str, fields: &'static [&'static str], visitor: V) -> Result<V::Value, Error> {
        match self.0 {
            // Every member left out.
            Value::Null => visitor.visit_map(MapDe { iter: Map::new().into_iter(), value: None, fields: Some(fields) }),
            Value::Object(members) => visitor.visit_map(MapDe { iter: members.into_iter(), value: None, fields: Some(fields) }),
            Value::Array(items) => visit_array(items, visitor),
            other => Err(de::Error::invalid_type(unexpected(&other), &visitor)),
        }
    }

    fn deserialize_enum<V: Visitor<'de>>(self, _: &'static str, variants: &'static [&'static str], visitor: V) -> Result<V::Value, Error> {
        match self.0 {
            Value::String(word) => visitor.visit_enum(EnumDe { variant: original(word, variants, camel), payload: None }),
            Value::Object(mut members) => {
                let Some(Value::String(word)) = members.remove("kind") else {
                    return Err(de::Error::custom("a value of several shapes names its shape by `kind`"));
                };
                visitor.visit_enum(EnumDe { variant: original(word, variants, camel), payload: Some(members) })
            }
            other => Err(de::Error::invalid_type(unexpected(&other), &visitor)),
        }
    }

    fn deserialize_ignored_any<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Error> {
        visitor.visit_unit()
    }

    serde::forward_to_deserialize_any! {
        bool i8 i16 i32 i64 i128 u8 u16 u32 u64 u128 f32 f64 char str string bytes byte_buf identifier
    }
}

struct SeqDe(std::vec::IntoIter<Value>);

impl<'de> de::SeqAccess<'de> for SeqDe {
    type Error = Error;
    fn next_element_seed<T: DeserializeSeed<'de>>(&mut self, seed: T) -> Result<Option<T::Value>, Error> {
        self.0.next().map(|value| seed.deserialize(De(value))).transpose()
    }
    fn size_hint(&self) -> Option<usize> {
        Some(self.0.len())
    }
}

struct MapDe {
    iter: serde_json::map::IntoIter,
    value: Option<Value>,
    /// A struct's members (their Rust names), to read its stored names back; `None` for a map,
    /// whose keys are data.
    fields: Option<&'static [&'static str]>,
}

impl<'de> de::MapAccess<'de> for MapDe {
    type Error = Error;
    fn next_key_seed<K: DeserializeSeed<'de>>(&mut self, seed: K) -> Result<Option<K::Value>, Error> {
        let Some((key, value)) = self.iter.next() else { return Ok(None) };
        let key = match self.fields {
            Some(fields) => {
                self.value = Some(match pair_names(&key) {
                    Some(names) => objects_to_pairs(value, names),
                    None => value,
                });
                original(key, fields, member)
            }
            None => {
                self.value = Some(value);
                key
            }
        };
        seed.deserialize(de::value::StringDeserializer::<Error>::new(key)).map(Some)
    }
    fn next_value_seed<V: DeserializeSeed<'de>>(&mut self, seed: V) -> Result<V::Value, Error> {
        let value = self.value.take().ok_or_else(|| <Error as de::Error>::custom("a member without its value"))?;
        seed.deserialize(De(value))
    }
    fn size_hint(&self) -> Option<usize> {
        Some(self.iter.len())
    }
}

struct EnumDe {
    variant: String,
    payload: Option<Map<String, Value>>,
}

impl<'de> de::EnumAccess<'de> for EnumDe {
    type Error = Error;
    type Variant = VariantDe;
    fn variant_seed<V: DeserializeSeed<'de>>(self, seed: V) -> Result<(V::Value, VariantDe), Error> {
        let variant = seed.deserialize(de::value::StringDeserializer::<Error>::new(self.variant))?;
        Ok((variant, VariantDe(self.payload)))
    }
}

struct VariantDe(Option<Map<String, Value>>);

impl<'de> de::VariantAccess<'de> for VariantDe {
    type Error = Error;
    fn unit_variant(self) -> Result<(), Error> {
        Ok(())
    }
    fn newtype_variant_seed<T: DeserializeSeed<'de>>(self, seed: T) -> Result<T::Value, Error> {
        let mut members = self.0.unwrap_or_default();
        let payload = if members.is_empty() {
            Value::Null
        } else if members.len() == 1 && members.contains_key("value") {
            members.remove("value").unwrap_or(Value::Null)
        } else {
            Value::Object(members)
        };
        seed.deserialize(De(payload))
    }
    fn tuple_variant<V: Visitor<'de>>(self, _: usize, visitor: V) -> Result<V::Value, Error> {
        match self.0.and_then(|mut members| members.remove("value")) {
            Some(Value::Array(items)) => visit_array(items, visitor),
            _ => Err(de::Error::custom("a tuple variant holds its values in `value`")),
        }
    }
    fn struct_variant<V: Visitor<'de>>(self, fields: &'static [&'static str], visitor: V) -> Result<V::Value, Error> {
        de::Deserializer::deserialize_struct(De(Value::Object(self.0.unwrap_or_default())), "", fields, visitor)
    }
}

/// A `visible` member of the model stored as `hidden`, the value reversed: an object's own display
/// state is `hidden` in storage, parameters and readouts (`#[serde(rename = "hidden", with =
/// "crate::stored::hidden")]` on a `visible: bool`).
pub mod hidden {
    use serde::{Deserialize, Deserializer, Serializer};

    pub fn serialize<S: Serializer>(visible: &bool, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_bool(!*visible)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<bool, D::Error> {
        bool::deserialize(deserializer).map(|hidden| !hidden)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde::{Deserialize, Serialize};
    use serde_json::json;

    #[derive(Debug, PartialEq, Serialize, Deserialize)]
    enum Shape {
        Point,
        Box { x: f32, top_left: bool },
    }

    #[derive(Debug, PartialEq, Serialize, Deserialize)]
    enum Word {
        PassThrough,
        U8,
    }

    #[derive(Debug, PartialEq, Serialize, Deserialize)]
    struct Inner {
        font_size: f32,
    }

    #[derive(Debug, PartialEq, Serialize, Deserialize)]
    enum Paint {
        Solid(Inner),
        Amount(f32),
        Pair(f32, f32),
    }

    #[derive(Debug, PartialEq, Serialize, Deserialize)]
    struct Outer {
        font_family: String,
        leading: Option<f32>,
        word: Word,
        paint: Paint,
        psd_raw: Option<Vec<u8>>,
        keyed: std::collections::BTreeMap<String, u8>,
    }

    #[test]
    fn names_are_lower_camel_case() {
        assert_eq!(camel("font_size"), "fontSize");
        assert_eq!(camel("PassThrough"), "passThrough");
        assert_eq!(camel("U8"), "u8");
        assert_eq!(camel("HSBColor"), "hsbColor");
        assert_eq!(camel("fillOpacity"), "fillOpacity");
        assert_eq!(camel("CMYK"), "cmyk");
        assert_eq!(member("psd_raw"), "psdKept");
    }

    #[test]
    fn values_take_the_stored_form_and_read_back() {
        let value = Outer {
            font_family: "Inter".into(),
            leading: None,
            word: Word::PassThrough,
            paint: Paint::Solid(Inner { font_size: 2.0 }),
            psd_raw: Some(vec![1, 2]),
            keyed: [("Some_Key".to_owned(), 1)].into(),
        };
        let stored = to_value(&value).unwrap();
        assert_eq!(
            stored,
            json!({"fontFamily": "Inter", "word": "passThrough", "paint": {"kind": "solid", "fontSize": 2.0}, "psdKept": [1, 2], "keyed": {"Some_Key": 1}})
        );
        assert_eq!(from_value::<Outer>(stored).unwrap(), value);
        for paint in [Paint::Amount(0.5), Paint::Pair(1.0, 2.0)] {
            let stored = to_value(&paint).unwrap();
            assert_eq!(from_value::<Paint>(stored).unwrap(), paint);
        }
        assert_eq!(to_value(&Paint::Amount(0.5)).unwrap(), json!({"kind": "amount", "value": 0.5}));
        assert_eq!(to_value(&Shape::Box { x: 1.0, top_left: true }).unwrap(), json!({"kind": "box", "x": 1.0, "topLeft": true}));
        assert_eq!(to_value(&Word::U8).unwrap(), json!("u8"));
        assert_eq!(members::<Outer>(), ["fontFamily", "leading", "word", "paint", "psdKept", "keyed"]);
    }

    /// A gradient's stops are pairs of two meanings: objects with named members, read back.
    #[test]
    fn pairs_of_two_meanings_are_objects() {
        #[derive(Debug, PartialEq, Serialize, Deserialize)]
        struct Gradient {
            stops: Vec<(f32, [f32; 3])>,
            opacity_stops: Vec<(f32, f32)>,
        }
        let value = Gradient { stops: vec![(0.0, [1.0, 0.0, 0.0]), (1.0, [0.0, 0.0, 1.0])], opacity_stops: vec![(0.5, 1.0)] };
        let stored = to_value(&value).unwrap();
        assert_eq!(
            stored,
            json!({"stops": [{"offset": 0.0, "color": [1.0, 0.0, 0.0]}, {"offset": 1.0, "color": [0.0, 0.0, 1.0]}], "opacityStops": [{"offset": 0.5, "opacity": 1.0}]})
        );
        assert_eq!(from_value::<Gradient>(stored).unwrap(), value);
    }

    /// Blend If's ranges: each channel's pair of the layer's own range and the underlying layers'
    /// is an object naming the two; Hue/Saturation's six ranges, which are no pairs, stay a list.
    #[test]
    fn blend_if_ranges_are_objects_and_hue_ranges_stay_a_list() {
        let blend_if = crate::BlendIf { ranges: vec![[crate::BlendRange { black: [10, 20], white: [200, 250] }, crate::BlendRange::FULL]] };
        let stored = to_value(&blend_if).unwrap();
        assert_eq!(
            stored,
            json!({"ranges": [{"thisLayer": {"black": [10, 20], "white": [200, 250]}, "underlying": {"black": [0, 0], "white": [255, 255]}}]})
        );
        assert_eq!(from_value::<crate::BlendIf>(stored).unwrap(), blend_if);

        let hue = crate::Adjustment::default_hue_saturation();
        let stored = to_value(&hue).unwrap();
        assert_eq!(stored["ranges"].as_array().map(Vec::len), Some(6), "{stored}");
        assert!(stored["ranges"][0]["bounds"].is_array(), "{stored}");
        assert_eq!(from_value::<crate::Adjustment>(stored).unwrap(), hue);
    }

    #[test]
    fn an_earlier_form_is_not_read() {
        assert!(from_value::<Word>(json!("PassThrough")).is_err());
        assert!(from_value::<Inner>(json!({"font_size": 1.0})).is_err());
        assert!(from_value::<Paint>(json!({"Solid": {"fontSize": 1.0}})).is_err());
    }
}
