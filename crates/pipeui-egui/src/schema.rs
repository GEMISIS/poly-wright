//! The JSON Schema subset a form edits: an object of string (or enum),
//! number, integer, boolean, array-of-strings and one level of nested
//! object fields; and its validation. Pure, unit-tested without a window.

use pipeui_core::wellknown::FieldError;
use serde_json::{Map, Value};

use crate::decode;

/// What a field edits.
#[derive(Debug, Clone, PartialEq)]
pub enum FieldKind {
    /// A string.
    Text,
    /// One of these values.
    Choice(Vec<Value>),
    /// Any number.
    Number,
    /// A whole number.
    Integer,
    /// True or false.
    Bool,
    /// A list of strings.
    Strings,
    /// Any number of these values, picked as chips (a list whose items are
    /// an `enum`).
    Chips(Vec<Value>),
    /// An item of this kind, picked from the kind's items (a string whose
    /// `format` is `ref:<kind>`), or a list of them when `many`.
    Item {
        /// The kind it links to.
        kind: String,
        /// Whether it is a list of items rather than one.
        many: bool,
    },
    /// A nested object's fields (one level deep).
    Object(Vec<Field>),
    /// Something the form can't edit; it is kept as it is.
    Unsupported,
}

/// One form field.
#[derive(Debug, Clone, PartialEq)]
pub struct Field {
    /// Its property name.
    pub key: String,
    /// Its JSON Pointer in the value.
    pub pointer: String,
    /// What it is called.
    pub label: String,
    /// A line of help under it.
    pub help: Option<String>,
    /// What it edits.
    pub kind: FieldKind,
    /// Whether the schema requires it.
    pub required: bool,
    /// Whether to mask it (and leave it out of saved drafts).
    pub secret: bool,
    /// Whether a text field is prose, edited in a tall, growing box: the
    /// schema says `format: "textarea"` or `x-multiline: true`, or allows
    /// more than [`MULTILINE_OVER`] characters.
    pub multiline: bool,
    /// What a new or empty value starts as: the schema's `default`.
    pub default: Option<Value>,
    /// The least number, or the fewest characters.
    pub min: Option<f64>,
    /// The most.
    pub max: Option<f64>,
    /// What a number counts, from a `format` of `unit:<unit>`.
    pub unit: Option<String>,
    /// Whether a number is shown as a slider: the schema asks for it with
    /// `x-widget: "slider"`, and it has both bounds.
    pub slider: bool,
}

/// A text field whose `maxLength` is over this many characters is multiline.
pub const MULTILINE_OVER: f64 = 200.0;

/// The fields of an object `schema`, with per-field `hints`
/// (`{"key": {"label", "help", "secret"}}`; nested fields as
/// `"parent.child"`).
pub fn fields(schema: &Value, hints: Option<&Value>) -> Vec<Field> {
    object_fields(schema, hints, "", 0)
}

/// The fields of the object `schema` at `pointer`, `depth` levels down.
fn object_fields(schema: &Value, hints: Option<&Value>, pointer: &str, depth: usize) -> Vec<Field> {
    let required: Vec<&str> = schema
        .get("required")
        .and_then(Value::as_array)
        .map(|items| items.iter().filter_map(Value::as_str).collect())
        .unwrap_or_default();
    let empty = Map::new();
    let properties = schema
        .get("properties")
        .and_then(Value::as_object)
        .unwrap_or(&empty);
    ordered(schema, properties)
        .into_iter()
        .map(|(key, property)| {
            let at = format!("{pointer}/{key}");
            let hint_key = at.trim_start_matches('/').replace('/', ".");
            let hint = hints.and_then(|hints| hints.get(&hint_key));
            let text = |name: &str| {
                hint.and_then(|hint| hint.get(name))
                    .or_else(|| property.get(name))
                    .and_then(Value::as_str)
                    .map(str::to_owned)
            };
            let secret = hint
                .and_then(|hint| hint.get("secret"))
                .and_then(Value::as_bool)
                .unwrap_or_else(|| {
                    property.get("writeOnly") == Some(&Value::Bool(true))
                        || property.get("format").and_then(Value::as_str) == Some("password")
                });
            let bound = |names: [&str; 2]| {
                names
                    .iter()
                    .find_map(|name| property.get(*name).and_then(Value::as_f64))
            };
            let min = bound(["minimum", "minLength"]);
            let max = bound(["maximum", "maxLength"]);
            let kind = kind(property, hints, &at, depth);
            let numeric = matches!(kind, FieldKind::Number | FieldKind::Integer);
            let slider = numeric
                && slides(
                    property.get("x-widget") == Some(&Value::from("slider")),
                    min,
                    max,
                );
            Field {
                key: key.clone(),
                label: text("label")
                    .or_else(|| text("title"))
                    .unwrap_or_else(|| humanize(key)),
                default: property.get("default").cloned(),
                help: text("help").or_else(|| text("description")),
                unit: property
                    .get("format")
                    .and_then(Value::as_str)
                    .and_then(|format| format.strip_prefix("unit:"))
                    .map(str::to_owned),
                slider,
                kind,
                required: required.contains(&key.as_str()),
                secret,
                multiline: multiline(property),
                min,
                max,
                pointer: at,
            }
        })
        .collect()
}

/// The properties of `schema` in the order its fields are shown: the
/// schema's `x-order` (a list of names) first, then the `required` ones in
/// the order they are listed (authors list those as they think of them),
/// then the rest by name. JSON objects do not keep their order when
/// parsed, so the schema has to say it.
fn ordered<'a>(schema: &Value, properties: &'a Map<String, Value>) -> Vec<(&'a String, &'a Value)> {
    let names = |key: &str| -> Vec<&str> {
        schema
            .get(key)
            .and_then(Value::as_array)
            .map(|items| items.iter().filter_map(Value::as_str).collect())
            .unwrap_or_default()
    };
    let mut first: Vec<&str> = names("x-order");
    first.extend(names("required"));
    let mut out: Vec<(&String, &Value)> = Vec::new();
    for name in first {
        let seen = out.iter().any(|(key, _)| key.as_str() == name);
        if let Some(entry) = properties.get_key_value(name).filter(|_| !seen) {
            out.push(entry);
        }
    }
    for entry in properties {
        if !out.iter().any(|(key, _)| *key == entry.0) {
            out.push(entry);
        }
    }
    out
}

/// A property name as a label: `movement_speed` and `movementSpeed` as
/// "Movement speed".
pub fn humanize(key: &str) -> String {
    let mut words = String::new();
    let mut before = ' ';
    for letter in key.chars() {
        match letter {
            '_' | '-' | ' ' => words.push(' '),
            upper if upper.is_uppercase() && before.is_lowercase() => {
                words.push(' ');
                words.extend(upper.to_lowercase());
            }
            other => words.push(other),
        }
        before = letter;
    }
    let words = words.trim();
    let mut chars = words.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => key.to_owned(),
    }
}

/// `value` with each of `fields` it lacks (or holds null for) set to the
/// schema's default.
pub fn apply_defaults(fields: &[Field], value: &mut Value) {
    for field in fields {
        let lacking = value.pointer(&field.pointer).is_none_or(Value::is_null);
        if let Some(default) = field.default.as_ref().filter(|_| lacking) {
            set(value, &field.pointer, default.clone());
        }
        let nested = value.pointer(&field.pointer).is_some_and(Value::is_object);
        if let (FieldKind::Object(children), true) = (&field.kind, nested) {
            apply_defaults(children, value);
        }
    }
}

/// Whether a number is a slider: it asked for one (`x-widget: "slider"`)
/// and has a range to slide over.
pub(crate) fn slides(asked: bool, min: Option<f64>, max: Option<f64>) -> bool {
    match (asked, min, max) {
        (true, Some(low), Some(high)) => high > low,
        _ => false,
    }
}

/// The step of a slider over a fractional number from `low` to `high`: a
/// power of ten giving about a hundred stops, so it reads `0.25`, not
/// `0.2500000001`.
pub(crate) fn slider_step(low: f64, high: f64) -> f64 {
    let stops = ((high - low) / 100.0).log10() + 1e-9;
    10f64.powf(stops.floor())
}

/// `root` without the value at `pointer` (one or two levels).
pub fn remove(root: &mut Value, pointer: &str) {
    let (parent, key) = pointer.rsplit_once('/').unwrap_or(("", pointer));
    let target = match parent.is_empty() {
        true => Some(root),
        false => root.pointer_mut(parent),
    };
    if let Some(map) = target.and_then(Value::as_object_mut) {
        map.remove(key);
    }
}

/// The kind a `format` of `ref:<kind>` names.
fn ref_kind(schema: &Value) -> Option<String> {
    let format = schema.get("format")?.as_str()?;
    format.strip_prefix("ref:").map(str::to_owned)
}

/// Whether a string property is prose.
fn multiline(property: &Value) -> bool {
    property.get("format").and_then(Value::as_str) == Some("textarea")
        || property.get("x-multiline") == Some(&Value::Bool(true))
        || property
            .get("maxLength")
            .and_then(Value::as_f64)
            .is_some_and(|limit| limit > MULTILINE_OVER)
}

/// What a property edits.
fn kind(property: &Value, hints: Option<&Value>, pointer: &str, depth: usize) -> FieldKind {
    if let Some(options) = property.get("enum").and_then(Value::as_array) {
        return FieldKind::Choice(options.clone());
    }
    let type_name = property.get("type").and_then(Value::as_str);
    if type_name == Some("array")
        && let Some(options) = property.pointer("/items/enum").and_then(Value::as_array)
    {
        return FieldKind::Chips(options.clone());
    }
    if type_name == Some("array")
        && let Some(kind) = property.get("items").and_then(ref_kind)
    {
        return FieldKind::Item { kind, many: true };
    }
    if type_name == Some("string")
        && let Some(kind) = ref_kind(property)
    {
        return FieldKind::Item { kind, many: false };
    }
    match type_name {
        Some("string") => FieldKind::Text,
        Some("number") => FieldKind::Number,
        Some("integer") => FieldKind::Integer,
        Some("boolean") => FieldKind::Bool,
        Some("array") if property.pointer("/items/type") == Some(&Value::from("string")) => {
            FieldKind::Strings
        }
        Some("object") if depth == 0 => {
            FieldKind::Object(object_fields(property, hints, pointer, 1))
        }
        _ => FieldKind::Unsupported,
    }
}

/// Every problem with `value` against `fields`, by pointer.
pub fn validate(fields: &[Field], value: &Value) -> Vec<FieldError> {
    let mut errors = Vec::new();
    for field in fields {
        check(field, value.pointer(&field.pointer), value, &mut errors);
    }
    errors
}

/// The problems with one field's `value`.
fn check(field: &Field, value: Option<&Value>, root: &Value, errors: &mut Vec<FieldError>) {
    let mut fail = |message: String| {
        errors.push(FieldError {
            pointer: field.pointer.clone(),
            message,
        });
    };
    let value = match value {
        None | Some(Value::Null) => {
            if field.required {
                fail(format!("{} is required", field.label));
            }
            return;
        }
        Some(value) => value,
    };
    match &field.kind {
        FieldKind::Text => {
            let length = value.as_str().map_or(0, |text| text.chars().count()) as f64;
            if field.required && length == 0.0 {
                fail(format!("{} is required", field.label));
            } else if field.min.is_some_and(|min| length < min) {
                fail(format!(
                    "{} needs at least {} characters",
                    field.label,
                    decode::json_text(&number(field.min))
                ));
            } else if field.max.is_some_and(|max| length > max) {
                fail(format!(
                    "{} takes at most {} characters",
                    field.label,
                    decode::json_text(&number(field.max))
                ));
            }
        }
        FieldKind::Choice(options) => {
            if !options.contains(value) {
                fail(format!("{} must be one of the choices", field.label));
            }
        }
        FieldKind::Number | FieldKind::Integer => match value.as_f64() {
            None => fail(format!("{} must be a number", field.label)),
            Some(number) if field.kind == FieldKind::Integer && number.fract() != 0.0 => {
                fail(format!("{} must be a whole number", field.label));
            }
            Some(number) if field.min.is_some_and(|min| number < min) => {
                fail(format!(
                    "{} must be at least {}",
                    field.label,
                    decode::json_text(&self::number(field.min))
                ));
            }
            Some(number) if field.max.is_some_and(|max| number > max) => {
                fail(format!(
                    "{} must be at most {}",
                    field.label,
                    decode::json_text(&self::number(field.max))
                ));
            }
            Some(_) => {}
        },
        FieldKind::Chips(options) => {
            let chosen = value.as_array().map(Vec::as_slice).unwrap_or_default();
            if chosen.iter().any(|item| !options.contains(item)) {
                fail(format!(
                    "{} has a value that is not one of the choices",
                    field.label
                ));
            }
        }
        FieldKind::Item { many, .. } => {
            let names = |value: &Value| value.is_string() || value.is_number();
            let fits = match many {
                true => value
                    .as_array()
                    .is_some_and(|items| items.iter().all(names)),
                false => names(value),
            };
            if !fits {
                fail(format!("{} must name an item", field.label));
            }
        }
        FieldKind::Bool | FieldKind::Strings | FieldKind::Unsupported => {}
        FieldKind::Object(children) => {
            for child in children {
                check(child, root.pointer(&child.pointer), root, errors);
            }
        }
    }
}

/// A bound as JSON, whole numbers as integers.
fn number(bound: Option<f64>) -> Value {
    bound.map_or(Value::Null, crate::inputs::number_json)
}

/// `root` with `value` set at `pointer` (one or two levels), objects made
/// on the way.
pub fn set(root: &mut Value, pointer: &str, value: Value) {
    let mut at = root;
    let parts: Vec<&str> = pointer.trim_start_matches('/').split('/').collect();
    for (index, part) in parts.iter().enumerate() {
        if !at.is_object() {
            *at = Value::Object(Map::new());
        }
        let map = at.as_object_mut().expect("made an object above");
        if index + 1 == parts.len() {
            map.insert((*part).to_owned(), value);
            return;
        }
        at = map.entry((*part).to_owned()).or_insert(Value::Null);
    }
}

/// `value` without its secret fields.
pub fn without_secrets(fields: &[Field], value: &Value) -> Value {
    let mut out = value.clone();
    for field in fields {
        match &field.kind {
            FieldKind::Object(children) => {
                if let Some(nested) = out.get_mut(&field.key) {
                    *nested = without_secrets_nested(children, nested);
                }
            }
            _ if field.secret => {
                if let Some(map) = out.as_object_mut() {
                    map.remove(&field.key);
                }
            }
            _ => {}
        }
    }
    out
}

/// A nested object without its secret fields.
fn without_secrets_nested(fields: &[Field], value: &Value) -> Value {
    let mut out = value.clone();
    if let Some(map) = out.as_object_mut() {
        for field in fields.iter().filter(|field| field.secret) {
            map.remove(&field.key);
        }
    }
    out
}
