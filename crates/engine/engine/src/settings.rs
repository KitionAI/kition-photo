//! A command's settings in the form its parameter notation gives them, or a refusal.
//!
//! The commands read their settings through small helpers (`f(p, "radius", 1.0)`, `num`, `flag`)
//! that take the default for a value they cannot read. So that a setting written in another form
//! (`"radius": "40"`, `"mode": "union"` where the notation lists other words, an `[x, y]` where an
//! object goes) is refused instead of replaced by the default, every call is checked, before it
//! runs, against the schema the command's notation (`CommandSpec::params`) converts to: the same
//! schema the kit publishes for the command and Kition's gate checks an agent's call with, so a
//! person's editor, a script and a command another command runs are held to it too. A setting
//! that is absent still takes its default; only the settings the notation gives as a number, a
//! whole number or a boolean are checked here ([`first_error`] says why).
//!
//! The one difference from the gate: a whole-number setting also takes a fractional number, which
//! the commands round (`commands::int`), as the editor's sliders send them. The agent's own
//! commands (`agent_cmds`) are not checked here: they read every member with checked readers.

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

use kdm_model::kition_kit::schema::{expected, from_kit_params};
use serde_json::{Map, Value, json};

use crate::{EngineError, Result};

/// The schema `notation` converts to, once per command.
fn schema_of(id: &str, notation: &str) -> Value {
    static SCHEMAS: OnceLock<Mutex<HashMap<String, Value>>> = OnceLock::new();
    let schemas = SCHEMAS.get_or_init(|| Mutex::new(HashMap::new()));
    let mut schemas = schemas.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    schemas
        .entry(id.to_owned())
        .or_insert_with(|| from_kit_params(notation).map(|conversion| conversion.schema).unwrap_or_else(|_| json!({})))
        .clone()
}

/// Whether `value` is of the scalar `kind` (`number`, `integer` or `boolean`); `None` for a node
/// of another kind, which is not checked here. A whole number takes a fractional one too.
fn fits(kind: &str, value: &Value) -> Option<bool> {
    match kind {
        "number" | "integer" => Some(value.as_f64().is_some_and(f64::is_finite)),
        "boolean" => Some(value.is_boolean()),
        _ => None,
    }
}

/// `value` as an error shows it: its kind and its JSON, shortened.
fn shown(value: &Value) -> String {
    let kind = match value {
        Value::Null => "null",
        Value::Bool(_) => "a boolean",
        Value::Number(_) => "a number",
        Value::String(_) => "a string",
        Value::Array(_) => "a list",
        Value::Object(_) => "an object",
    };
    let text = value.to_string();
    let text = if text.chars().count() > 60 { format!("{}…", text.chars().take(60).collect::<String>()) } else { text };
    format!("{kind} {text}")
}

/// The first of `fields` whose node in `schema` is a number, a whole number or a boolean and that
/// is given in another form (`null` is "none" and passes), as its message, named `prefix` + key.
fn first_unreadable(schema: &Value, fields: &Map<String, Value>, prefix: &str) -> Option<String> {
    fields.iter().find_map(|(key, value)| {
        let node = schema.get(key)?;
        let kind = node.get("type").and_then(Value::as_str)?;
        (!value.is_null() && fits(kind, value) == Some(false)).then(|| format!("`{prefix}{key}`: expected {}, got {}", expected(node), shown(value)))
    })
}

/// The first of `params` that is not in the form `notation` gives it, as its refusal message.
///
/// Only the scalar settings (numbers, whole numbers, booleans) are held to the notation: its words
/// and nested forms are written for people and the converter does not read all of them as the
/// command does (`"naming": "{name}|{index}"` is a template, not three words). The words, lists
/// and objects are checked where the commands read them (`filters::check_words`,
/// `filters_ext::check_lists`, `color_arg`).
fn first_error(id: &str, notation: &str, params: &Value) -> Option<String> {
    first_unreadable(&schema_of(id, notation), params.as_object()?, "")
}

/// Refuses a call of `id` whose settings are not in the form `notation` gives them (the module
/// docs), naming the setting, what it got and the form to write.
pub(crate) fn refuse_unreadable(id: &str, notation: &str, params: &Value) -> Result<()> {
    // The agent's own commands read every member with checked readers (`agent_cmds`), and the
    // kit publishes their parameters in the agent's words, not their notation's.
    if crate::agent_cmds::COMMANDS.contains(&id) {
        return Ok(());
    }
    match first_error(id, notation, params) {
        Some(msg) => Err(EngineError::BadParams { cmd: id.to_owned(), msg }),
        None => Ok(()),
    }
}

/// Refuses settings of command `id` given inside another command's member `member` (`filter.apply`'s
/// `filter`): a scalar not in the form `id`'s notation gives it ([`first_error`]) and, when
/// `closed`, a key the notation does not name, named by its path in the call (`filter.radius`).
/// `allowed` are the member's own keys besides the settings (`kind`).
pub(crate) fn refuse_nested(
    cmd: &str,
    member: &str,
    id: &str,
    notation: &str,
    settings: &Map<String, Value>,
    allowed: &[&str],
    closed: bool,
) -> Result<()> {
    let schema = schema_of(id, notation);
    let bad = |msg: String| Err(EngineError::BadParams { cmd: cmd.to_owned(), msg });
    if closed {
        let names = |key: &str| schema.get(key).is_some() || allowed.contains(&key);
        if let Some(extra) = settings.keys().find(|key| !names(key)) {
            let mut known: Vec<&str> = schema.as_object().map(|s| s.keys().map(String::as_str).collect()).unwrap_or_default();
            known.extend(allowed);
            return bad(format!("`{member}.{extra}` is not a setting of `{id}`: its settings are {}", known.join(", ")));
        }
    }
    match first_unreadable(&schema, settings, &format!("{member}.")) {
        Some(msg) => bad(msg),
        None => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::{refuse_nested, refuse_unreadable};

    #[test]
    fn a_setting_in_another_form_is_refused_by_name() {
        let notation = r##"{"radius":0.1..1000=1,"monochromatic":bool=false}"##;
        for (params, named) in
            [(json!({"radius": "40"}), "`radius`"), (json!({"radius": [4]}), "`radius`"), (json!({"monochromatic": "yes"}), "`monochromatic`")]
        {
            let error = refuse_unreadable("test.settings", notation, &params).expect_err(&params.to_string()).to_string();
            assert!(error.contains(named), "{error}");
            assert!(error.contains("got"), "it says what it got: {error}");
        }
        for params in [json!({}), json!({"radius": 4.5}), json!({"radius": null}), json!({"monochromatic": true})] {
            refuse_unreadable("test.settings", notation, &params).unwrap();
        }
    }

    #[test]
    fn a_whole_number_setting_takes_a_fraction_it_rounds() {
        let notation = r##"{"count":int=3}"##;
        refuse_unreadable("test.rounded", notation, &json!({"count": 2.5})).unwrap();
        assert!(refuse_unreadable("test.rounded", notation, &json!({"count": "2"})).is_err());
    }

    #[test]
    fn nested_settings_are_named_by_their_path_in_the_call() {
        let notation = r##"{"radius":0.1..1000=1}"##;
        let settings = |value: serde_json::Value| value.as_object().cloned().unwrap();
        let wrong = refuse_nested("x.apply", "filter", "test.nested", notation, &settings(json!({"kind": "blur", "radius": "40"})), &["kind"], true);
        assert!(wrong.unwrap_err().to_string().contains("`filter.radius`"));
        let unknown = refuse_nested("x.apply", "filter", "test.nested", notation, &settings(json!({"kind": "blur", "radus": 4})), &["kind"], true);
        let unknown = unknown.unwrap_err().to_string();
        assert!(unknown.contains("`filter.radus`") && unknown.contains("radius"), "{unknown}");
        refuse_nested("x.apply", "filter", "test.nested", notation, &settings(json!({"kind": "blur", "radius": 4})), &["kind"], true).unwrap();
    }
}
