//! The one place the shell calls `polywright_a2ui`: validating a view's
//! document into a tree to draw, with the text of the project files it
//! binds, and writing an edit into a view's local data copy before drawing
//! it again. Drawing the tree is [`crate::views::generated`]'s job, tested
//! with hand-built trees.

use std::collections::BTreeMap;

use polywright_a2ui::{A2uiError, Node, Surface, render_with_files, set_value};
use polywright_core::workspace::ViewSpec;

/// A value a control in a generated view writes back to the view's data.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum EditValue {
    /// A checkbox's state.
    Bool(bool),
    /// A text field's text.
    Text(String),
    /// Anything else: a slider's number, a button's value, playback.
    Json(serde_json::Value),
}

impl EditValue {
    /// The value as JSON.
    pub(crate) fn json(self) -> serde_json::Value {
        match self {
            Self::Bool(on) => on.into(),
            Self::Text(text) => text.into(),
            Self::Json(value) => value,
        }
    }
}

/// Validate `spec`'s document and resolve it into a tree to draw with the
/// bound `files`, or say why it is not a valid view.
pub(crate) fn build(
    spec: &ViewSpec,
    files: &BTreeMap<String, String>,
) -> Result<(Surface, Node), String> {
    polywright_a2ui::parse(&spec.a2ui)
        .and_then(|surface| render_with_files(&surface, files).map(|tree| (surface, tree)))
        .map_err(describe)
}

/// Write `value` at `path` in `surface`'s data and resolve the tree again
/// with the bound `files`.
pub(crate) fn edit(
    surface: &mut Surface,
    path: &str,
    value: EditValue,
    files: &BTreeMap<String, String>,
) -> Result<Node, String> {
    set_value(&mut surface.data, path, value.json())
        .and_then(|()| render_with_files(surface, files))
        .map_err(describe)
}

/// Write `value` at `pointer` in the project file `file`, as `files` holds
/// it (read as JSON; an object when it is missing or not JSON), and
/// resolve `surface` again. Returns the tree and the file's new text.
pub(crate) fn edit_file(
    surface: &Surface,
    file: &str,
    pointer: &str,
    value: EditValue,
    files: &mut BTreeMap<String, String>,
) -> Result<(Node, String), String> {
    let mut json = files
        .get(file)
        .and_then(|text| serde_json::from_str(text).ok())
        .filter(serde_json::Value::is_object)
        .unwrap_or_else(|| serde_json::json!({}));
    set_value(&mut json, pointer, value.json()).map_err(describe)?;
    let text = serde_json::to_string_pretty(&json).expect("JSON values always serialize") + "\n";
    files.insert(file.to_owned(), text.clone());
    render_with_files(surface, files)
        .map(|tree| (tree, text))
        .map_err(describe)
}

/// `error` in words the user (and the agent that wrote the view) can act on.
fn describe(error: A2uiError) -> String {
    error.to_string()
}

#[cfg(test)]
#[path = "a2ui_bridge_tests.rs"]
mod tests;
