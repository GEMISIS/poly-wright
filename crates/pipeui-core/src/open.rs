//! What an `open` sink opens: the targets a host offers ([`OpenTarget`],
//! registered on the [`crate::Catalog`]) and the requests a sink reads
//! from what reaches it ([`OpenRequest`]).
//!
//! A sink takes four kinds of value:
//!
//! - [`wellknown::OPEN`]: `{"target": ..., ...}`, checked against the
//!   target's fields.
//! - [`wellknown::FILE_REF`]: the file at its `path`.
//! - Text: a project path, with an optional `#L12` or `#L12C3` suffix.
//! - [`wellknown::EVENT`]: its `href`, or else its `hit`, as text, so a
//!   markdown `link` pipes straight in.
//!
//! Every path follows [`crate::path::check`]: relative, inside the project,
//! never in `.git`.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use crate::catalog::shape::{Field, Ty, opt, req};
use crate::path::{ProjectPath, project_path_error};
use crate::payload::Payload;
use crate::wellknown;

/// A line or column number.
const NUMBER: Ty = Ty::UInt {
    min: 1,
    max: 10_000_000,
};

/// Something a host can open, and the fields a request for it takes
/// besides `target`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OpenTarget {
    /// The `target` a request names it by.
    pub name: &'static str,
    /// What it opens, one sentence, for the guide.
    pub summary: &'static str,
    /// The fields a request for it takes.
    pub fields: &'static [Field],
}

impl OpenTarget {
    /// The JSON Schema of a request for it.
    pub fn schema(&self) -> Value {
        let mut schema = crate::catalog::schema::fields(self.fields);
        schema["description"] = json!(self.summary);
        schema["properties"]["target"] = json!({"const": self.name});
        let mut required = vec![json!("target")];
        required.extend(schema["required"].as_array().cloned().unwrap_or_default());
        schema["required"] = Value::Array(required);
        schema
    }
}

/// A project file, the one target every host has.
pub const FILE: OpenTarget = OpenTarget {
    name: "file",
    summary: "A project file, scrolled to a line and column when given.",
    fields: &[
        req("path", Ty::Path, "The file."),
        opt("line", NUMBER, "The line, from 1."),
        opt("column", NUMBER, "The column on that line, from 1."),
    ],
};

/// What to open: a target and its fields.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OpenRequest {
    /// The target's name.
    pub target: String,
    /// What to open, for a target that names things by id.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    /// The file, for a target that opens one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<ProjectPath>,
    /// The line, from 1.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line: Option<u32>,
    /// The column on that line, from 1.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub column: Option<u32>,
    /// Any other fields the target takes (a settings section, say).
    #[serde(flatten)]
    pub extra: BTreeMap<String, Value>,
}

impl OpenRequest {
    /// The file at `path`.
    pub fn file(path: ProjectPath) -> Self {
        Self {
            target: FILE.name.to_owned(),
            id: None,
            path: Some(path),
            line: None,
            column: None,
            extra: BTreeMap::new(),
        }
    }

    /// The request in `payload`, checked against `targets`; the message
    /// says what is wrong otherwise.
    pub fn from_payload(payload: &Payload, targets: &[OpenTarget]) -> Result<Self, String> {
        let value = request_json(payload)?;
        let name = value
            .get("target")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_owned();
        let Some(target) = targets.iter().find(|target| target.name == name) else {
            let known: Vec<&str> = targets.iter().map(|target| target.name).collect();
            return Err(format!(
                "there is no open target {name:?}; the host opens {}",
                known.join(", ")
            ));
        };
        if let Some(error) = crate::schema::validate(&target.schema(), &value).first() {
            let at = if error.pointer.is_empty() {
                String::new()
            } else {
                format!(" at {}", error.pointer)
            };
            return Err(format!(
                "the {name} request doesn't fit{at}: {}",
                error.message
            ));
        }
        for field in target.fields.iter().filter(|field| field.ty == Ty::Path) {
            let path = value.get(field.name).and_then(Value::as_str);
            if let Some(why) = path.and_then(project_path_error) {
                return Err(why);
            }
        }
        serde_json::from_value(value)
            .map_err(|error| format!("the {name} request can't be read: {error}"))
    }
}

/// The request in `payload` as JSON, before it is checked.
fn request_json(payload: &Payload) -> Result<Value, String> {
    let essence = payload.mime.without_params().essence();
    let json = || payload.as_json().map_err(|error| error.to_string());
    match essence.as_str() {
        wellknown::OPEN => json(),
        wellknown::FILE_REF => {
            let path = json()?.get("path").cloned().unwrap_or(Value::Null);
            Ok(json!({"target": FILE.name, "path": path}))
        }
        wellknown::EVENT => {
            let event = json()?;
            let text = ["href", "hit"]
                .iter()
                .find_map(|key| event.get(key).and_then(Value::as_str));
            match text {
                Some(text) => Ok(location(text)),
                None => Err("the event has no href or text hit to open".to_owned()),
            }
        }
        _ if payload.mime.is_text() => Ok(location(
            payload.as_text().map_err(|error| error.to_string())?.trim(),
        )),
        _ => Err(format!("an open sink can't read {essence}")),
    }
}

/// An open request from JSON that names something to open, for the
/// `to-open` builtin: a request (it has a `target`) as is, `{"path"}` (with
/// any `line` and `column`) or `{"href"}` as a file, or a string as a
/// project path; the message says what is missing otherwise.
pub fn request_from_json(value: &Value) -> Result<Value, String> {
    let text = |key: &str| value.get(key).and_then(Value::as_str);
    if value.get("target").is_some() {
        return Ok(value.clone());
    }
    if let Some(path) = text("path") {
        let mut request = location(path);
        for key in ["line", "column"] {
            if let (Some(number), Value::Object(fields)) = (value.get(key), &mut request) {
                fields.insert(key.to_owned(), number.clone());
            }
        }
        return Ok(request);
    }
    match (text("href"), value.as_str()) {
        (Some(href), _) => Ok(location(href)),
        (None, Some(path)) => Ok(location(path)),
        (None, None) => Err(format!(
            "to-open needs a path, an href or a target to open, not {}",
            crate::pointer::describe(value)
        )),
    }
}

/// A file request from `path`, `path#L12` or `path#L12C3`; any other
/// `#fragment` is dropped.
fn location(text: &str) -> Value {
    let (path, fragment) = text.split_once('#').unwrap_or((text, ""));
    let mut request = Map::new();
    request.insert("target".to_owned(), json!(FILE.name));
    request.insert("path".to_owned(), json!(path));
    if let Some((line, column)) = line_column(fragment) {
        request.insert("line".to_owned(), json!(line));
        if let Some(column) = column {
            request.insert("column".to_owned(), json!(column));
        }
    }
    Value::Object(request)
}

/// `L12` as line 12, `L12C3` as line 12 column 3.
fn line_column(fragment: &str) -> Option<(u32, Option<u32>)> {
    let rest = fragment.strip_prefix('L')?;
    let (line, column) = match rest.split_once('C') {
        Some((line, column)) => (line, Some(column.parse().ok()?)),
        None => (rest, None),
    };
    Some((line.parse().ok()?, column))
}

#[cfg(test)]
mod tests;
