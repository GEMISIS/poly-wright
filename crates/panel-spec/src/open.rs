//! What a host is asked to open ([`OpenRequest`]): a project file (at a
//! line and column), or another of the host's targets by name, such as a
//! panel or a task by id.
//!
//! Every path follows [`crate::path::check`]: relative, inside the project,
//! never in `.git`.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::path::ProjectPath;

/// The target a project file is opened by, the one every host has.
pub const FILE: &str = "file";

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
            target: FILE.to_owned(),
            id: None,
            path: Some(path),
            line: None,
            column: None,
            extra: BTreeMap::new(),
        }
    }

    /// The file `text` names: `path`, `path#L12` or `path#L12C3` (any other
    /// `#fragment` is dropped). The message says why the path can't be
    /// opened otherwise.
    pub fn location(text: &str) -> Result<Self, String> {
        let (path, fragment) = text.split_once('#').unwrap_or((text, ""));
        let mut request = Self::file(ProjectPath::new(path)?);
        if let Some((line, column)) = line_column(fragment) {
            request.line = Some(line);
            request.column = column;
        }
        Ok(request)
    }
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
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn a_location_is_a_file_at_its_line_and_column() {
        let plain = OpenRequest::location("src/a.rs").unwrap();
        assert_eq!(plain.target, FILE);
        assert_eq!(
            plain.path.as_ref().map(ProjectPath::as_str),
            Some("src/a.rs")
        );
        assert_eq!((plain.line, plain.column), (None, None));
        let line = OpenRequest::location("src/a.rs#L12").unwrap();
        assert_eq!((line.line, line.column), (Some(12), None));
        let both = OpenRequest::location("src/a.rs#L12C3").unwrap();
        assert_eq!((both.line, both.column), (Some(12), Some(3)));
        for dropped in ["src/a.rs#intro", "src/a.rs#Lx", "src/a.rs#L1Cx"] {
            let request = OpenRequest::location(dropped).unwrap();
            assert_eq!((request.line, request.column), (None, None), "{dropped}");
        }
        assert!(OpenRequest::location("../etc/passwd").is_err());
    }

    #[test]
    fn a_request_round_trips_with_its_extra_fields() {
        let value = json!({"target": "settings", "section": "model"});
        let request: OpenRequest = serde_json::from_value(value.clone()).unwrap();
        assert_eq!(request.extra["section"], "model");
        assert_eq!(serde_json::to_value(&request).unwrap(), value);
    }
}
