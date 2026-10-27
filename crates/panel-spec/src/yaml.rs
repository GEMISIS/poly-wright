//! YAML in and out: typed parsing with anchors, aliases and `<<` merge
//! keys, and a canonical formatter that round-trips.
//!
//! [`from_yaml`] parses any `serde` type (specs here; kinds and items in
//! the crates built on this one). Syntax errors carry their line and
//! column. JSON is accepted too: a source starting with `{` or `[` is read
//! as JSON.
//!
//! [`to_yaml`] (and [`to_canonical_yaml`] for specs) writes block-style
//! YAML in a fixed form: struct fields in declaration order, map keys in
//! their map's order, and every string that a YAML 1.1 reader could take
//! for something else double-quoted. That covers the Norway problem
//! (`no`, `yes`, `on`, `off`, `y`, `n`), `~` and `null`, and anything that
//! looks like a number, so the text means the same to every reader.

use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_norway::{Mapping, Value};

use crate::error::{ErrorCode, PanelError, Where};
use crate::spec::PanelSpec;

/// Words YAML 1.1 reads as booleans or null, compared case-insensitively.
pub const RESERVED_WORDS: [&str; 10] = [
    "y", "n", "yes", "no", "on", "off", "true", "false", "null", "~",
];

/// Parse `source` (YAML, or JSON) into a `T`, applying merge keys.
pub fn from_yaml<T: DeserializeOwned>(source: &str) -> Result<T, PanelError> {
    let (value, merged) = load(source)?;
    if merged {
        serde_norway::from_value(value).map_err(type_error)
    } else {
        serde_norway::from_str(source).map_err(parse_error)
    }
}

/// Parse a panel spec.
pub fn parse_panel(source: &str) -> Result<PanelSpec, PanelError> {
    from_yaml(source)
}

/// `source` as a YAML value with merge keys applied, and whether it had
/// any (in which case typed errors lose their location). JSON sources
/// count as merged so they are read from the value.
fn load(source: &str) -> Result<(Value, bool), PanelError> {
    let trimmed = source.trim_start();
    if trimmed.starts_with('{') || trimmed.starts_with('[') {
        let json: serde_json::Value = serde_json::from_str(source).map_err(json_error)?;
        return Ok((serde_norway::to_value(json).unwrap_or(Value::Null), true));
    }
    let mut value: Value = serde_norway::from_str(source).map_err(parse_error)?;
    let before = value.clone();
    value.apply_merge().map_err(parse_error)?;
    let merged = value != before;
    Ok((value, merged))
}

/// A YAML syntax (or located type) error.
fn parse_error(error: serde_norway::Error) -> PanelError {
    let at = error
        .location()
        .map_or_else(Where::new, |l| Where::new().at(l.line(), l.column()));
    PanelError::new(ErrorCode::ParseError, error.to_string()).at(at)
}

/// A type error from a merged value, which has no location.
fn type_error(error: serde_norway::Error) -> PanelError {
    PanelError::new(ErrorCode::ParseError, error.to_string())
}

/// A JSON syntax or type error.
fn json_error(error: serde_json::Error) -> PanelError {
    PanelError::new(ErrorCode::ParseError, error.to_string())
        .at(Where::new().at(error.line(), error.column()))
}

/// `spec` in canonical YAML.
pub fn to_canonical_yaml(spec: &PanelSpec) -> String {
    to_yaml(spec)
}

/// `value` in canonical YAML (see the module docs).
pub fn to_yaml<T: Serialize>(value: &T) -> String {
    emit(&serde_norway::to_value(value).unwrap_or(Value::Null))
}

/// A YAML value as canonical text.
pub fn emit(value: &Value) -> String {
    let mut out = String::new();
    match untagged(value) {
        Value::Mapping(map) if !map.is_empty() => mapping(map, 0, false, &mut out),
        Value::Sequence(items) if !items.is_empty() => sequence(items, 0, &mut out),
        other => {
            out.push_str(&scalar(other));
            out.push('\n');
        }
    }
    out
}

/// `value` without its tag (tags never appear in specs).
fn untagged(value: &Value) -> &Value {
    match value {
        Value::Tagged(tagged) => untagged(&tagged.value),
        other => other,
    }
}

/// A block mapping at `indent`; when `continued`, its first key follows a
/// `- ` already written.
fn mapping(map: &Mapping, indent: usize, continued: bool, out: &mut String) {
    for (index, (key, value)) in map.iter().enumerate() {
        if index > 0 || !continued {
            out.push_str(&" ".repeat(indent));
        }
        out.push_str(&scalar(key));
        out.push(':');
        entry(value, indent + 2, out);
    }
}

/// A block sequence at `indent`.
fn sequence(items: &[Value], indent: usize, out: &mut String) {
    for item in items {
        out.push_str(&" ".repeat(indent));
        out.push('-');
        match untagged(item) {
            Value::Mapping(map) if !map.is_empty() => {
                out.push(' ');
                mapping(map, indent + 2, true, out);
            }
            other => entry(other, indent + 2, out),
        }
    }
}

/// What follows a key's colon or a dash: an inline value, or a nested
/// block at `indent` on the next lines.
fn entry(value: &Value, indent: usize, out: &mut String) {
    match untagged(value) {
        Value::Mapping(map) if !map.is_empty() => {
            out.push('\n');
            mapping(map, indent, false, out);
        }
        Value::Sequence(items) if !items.is_empty() => {
            out.push('\n');
            sequence(items, indent, out);
        }
        other => {
            out.push(' ');
            out.push_str(&scalar(other));
            out.push('\n');
        }
    }
}

/// A scalar (or empty collection) as text.
fn scalar(value: &Value) -> String {
    match untagged(value) {
        Value::Null => "null".to_owned(),
        Value::Bool(b) => b.to_string(),
        Value::Number(n) => n.to_string(),
        Value::String(text) => string(text),
        Value::Sequence(_) => "[]".to_owned(),
        _ => "{}".to_owned(),
    }
}

/// `text`, plain when that is unambiguous, else double-quoted.
pub fn string(text: &str) -> String {
    if needs_quotes(text) {
        serde_json::to_string(text).unwrap_or_default()
    } else {
        text.to_owned()
    }
}

/// Whether `text` must be quoted to stay a string for every YAML reader.
/// Plain text starts with a letter, `_`, `$` or `/`, holds only letters,
/// digits, spaces and `_ . / $ - ( ) ,`, does not end in a space, and is
/// not a [`RESERVED_WORDS`] word.
pub fn needs_quotes(text: &str) -> bool {
    let Some(first) = text.chars().next() else {
        return true;
    };
    let starts_well = first.is_ascii_alphabetic() || matches!(first, '_' | '$' | '/');
    let safe = text.chars().all(|c| {
        c.is_ascii_alphanumeric()
            || matches!(c, ' ' | '_' | '.' | '/' | '$' | '-' | '(' | ')' | ',')
    });
    let reserved = RESERVED_WORDS.contains(&text.to_ascii_lowercase().as_str());
    !starts_well || !safe || text.ends_with(' ') || reserved
}

#[cfg(test)]
mod tests;
