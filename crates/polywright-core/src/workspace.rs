//! The generated workspace, `.polywright/workspace.toml`: the views a project
//! has beyond the built-in ones.

use serde::{Deserialize, Serialize};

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
    pub a2ui: serde_json::Value,
    /// Whether the user accepted it. Proposed views are shown, marked as
    /// proposals, until accepted or removed.
    pub accepted: bool,
}
