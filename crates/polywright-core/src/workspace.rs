//! The generated workspace, `.polywright/workspace.toml`: the views a project
//! has beyond the built-in ones.

use serde::{Deserialize, Deserializer, Serialize, Serializer};

/// The views generated for a project.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct WorkspaceManifest {
    /// The views, in display order.
    #[serde(default)]
    pub views: Vec<ViewSpec>,
}

/// One generated view.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ViewSpec {
    /// A stable id, unique within the workspace, such as `open-todos`.
    pub id: String,
    /// The title shown in the Views list.
    pub title: String,
    /// What the view is for.
    #[serde(default)]
    pub description: String,
    /// The view's UI as an A2UI v0.9 subset document: `{"components": [...],
    /// "data": {...}}`. Validated by polywright-a2ui before it is stored or drawn.
    /// Stored as JSON text, so any JSON value (including `null`, which TOML
    /// cannot represent) survives a save.
    #[serde(serialize_with = "json_text", deserialize_with = "from_json_text")]
    pub a2ui: serde_json::Value,
    /// Whether the user accepted it. Proposed views are shown, marked as
    /// proposals, until accepted or removed.
    pub accepted: bool,
}

/// Serialize a JSON value as JSON text, for a TOML file.
pub(crate) fn json_text<S: Serializer>(
    value: &serde_json::Value,
    serializer: S,
) -> Result<S::Ok, S::Error> {
    serializer.serialize_str(&value.to_string())
}

/// Read a JSON value stored as JSON text by [`json_text`].
pub(crate) fn from_json_text<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<serde_json::Value, D::Error> {
    let text = String::deserialize(deserializer)?;
    serde_json::from_str(&text).map_err(serde::de::Error::custom)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn workspace() -> WorkspaceManifest {
        WorkspaceManifest {
            views: vec![
                ViewSpec {
                    id: "open-todos".to_string(),
                    title: "Open todos".to_string(),
                    description: "What is left to do".to_string(),
                    a2ui: serde_json::json!({
                        "components": [
                            {"id": "root", "type": "Column", "children": ["title"]},
                            {"id": "title", "type": "Text", "text": {"path": "/title"}},
                        ],
                        "data": {"title": "Todos", "count": 2, "ratio": 0.5},
                    }),
                    accepted: true,
                },
                ViewSpec {
                    id: "proposed".to_string(),
                    title: "Proposed".to_string(),
                    description: String::new(),
                    a2ui: serde_json::json!({"components": []}),
                    accepted: false,
                },
            ],
        }
    }

    #[test]
    fn a_workspace_starts_empty() {
        assert_eq!(WorkspaceManifest::default().views, vec![]);
        let empty: WorkspaceManifest = toml::from_str("").unwrap();
        assert_eq!(empty, WorkspaceManifest::default());
    }

    #[test]
    fn a_workspace_round_trips_through_toml_and_json() {
        let workspace = workspace();
        let toml_back: WorkspaceManifest =
            toml::from_str(&toml::to_string_pretty(&workspace).unwrap()).unwrap();
        assert_eq!(toml_back, workspace);
        let json_back: WorkspaceManifest =
            serde_json::from_str(&serde_json::to_string(&workspace).unwrap()).unwrap();
        assert_eq!(json_back, workspace);
    }

    #[test]
    fn a_view_without_a_description_takes_an_empty_one() {
        let view: ViewSpec =
            serde_json::from_str(r#"{"id":"v","title":"V","a2ui":"{}","accepted":false}"#).unwrap();
        assert_eq!(view.description, "");
        assert_eq!(view.a2ui, serde_json::json!({}));
    }

    #[test]
    fn a2ui_must_be_json_text() {
        let not_text = serde_json::from_str::<ViewSpec>(
            r#"{"id":"v","title":"V","a2ui":{},"accepted":false}"#,
        );
        assert!(not_text.is_err());
        let not_json = serde_json::from_str::<ViewSpec>(
            r#"{"id":"v","title":"V","a2ui":"{nope","accepted":false}"#,
        );
        assert!(not_json.is_err());
    }
}
