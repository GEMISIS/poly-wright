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
///
/// Every source is typed from YAML text, so a scalar means the same
/// whether or not the source used merge keys or was JSON (`title: 2024`
/// is the string `"2024"` either way). A source without merge keys is
/// typed from its own text, so its type errors carry their line and
/// column; a merged or JSON one from the merged value written back out,
/// whose positions are not the source's and are left off.
pub fn from_yaml<T: DeserializeOwned>(source: &str) -> Result<T, PanelError> {
    match load(source)? {
        None => serde_norway::from_str(source).map_err(parse_error),
        Some(value) => {
            let text = serde_norway::to_string(&value).unwrap_or_default();
            serde_norway::from_str(&text).map_err(type_error)
        }
    }
}

/// Parse a panel spec.
pub fn parse_panel(source: &str) -> Result<PanelSpec, PanelError> {
    from_yaml(source)
}

/// `source` as a YAML value with merge keys applied, or `None` when it
/// had none and is typed from its own text. A source starting with `{` or
/// `[` is read as JSON when it is JSON, else as YAML (a flow collection);
/// when it is neither, the JSON error is the one told.
fn load(source: &str) -> Result<Option<Value>, PanelError> {
    let trimmed = source.trim_start();
    let json_like = trimmed.starts_with('{') || trimmed.starts_with('[');
    let json = json_like.then(|| serde_json::from_str::<serde_json::Value>(source));
    if let Some(Ok(json)) = json {
        return Ok(Some(serde_norway::to_value(json).unwrap_or_default()));
    }
    let mut value: Value = serde_norway::from_str(source).map_err(|error| match json {
        Some(Err(json)) => json_error(json),
        _ => parse_error(error),
    })?;
    let before = value.clone();
    value.apply_merge().map_err(parse_error)?;
    Ok((value != before).then_some(value))
}

/// A YAML syntax (or located type) error.
fn parse_error(error: serde_norway::Error) -> PanelError {
    let at = error
        .location()
        .map_or_else(Where::new, |l| Where::new().at(l.line(), l.column()));
    PanelError::new(ErrorCode::ParseError, error.to_string()).at(at)
}

/// A type error from a merged value, which has no location of the
/// source's: any position the error names is dropped from its message.
fn type_error(error: serde_norway::Error) -> PanelError {
    let message = error.to_string();
    let message = match error.location() {
        Some(at) => {
            let suffix = format!(" at line {} column {}", at.line(), at.column());
            message.strip_suffix(&suffix).unwrap_or(&message).to_owned()
        }
        None => message,
    };
    PanelError::new(ErrorCode::ParseError, message)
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
        quoted(text)
    } else {
        text.to_owned()
    }
}

/// `text` double-quoted, every character outside YAML's printable set
/// escaped, and the ones a reader folds or drops too: the line breaks
/// U+0085, U+2028 and U+2029, and the byte-order mark U+FEFF.
fn quoted(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 2);
    out.push('"');
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\t' => out.push_str("\\t"),
            '\r' => out.push_str("\\r"),
            c if printable(c) => out.push(c),
            c if u32::from(c) < 0x100 => out.push_str(&format!("\\x{:02X}", u32::from(c))),
            c => out.push_str(&format!("\\u{:04X}", u32::from(c))),
        }
    }
    out.push('"');
    out
}

/// Whether `c` is in YAML's printable set and is kept as it is in a
/// double-quoted scalar.
fn printable(c: char) -> bool {
    matches!(u32::from(c),
        0x20..=0x7E | 0xA0..=0x2027 | 0x202A..=0xD7FF | 0xE000..=0xFEFE | 0xFF00..=0xFFFD | 0x1_0000..)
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
