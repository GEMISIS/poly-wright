//! The one place the shell calls `polywright_a2ui`: validating a view's
//! document into a tree to draw, and writing an edit into a view's local data
//! copy before drawing it again. Drawing the tree is
//! [`crate::views::generated`]'s job, tested with hand-built trees.

use polywright_a2ui::{A2uiError, Node, Surface, render, set_value};
use polywright_core::workspace::ViewSpec;

/// A value a control in a generated view writes back to the view's data.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum EditValue {
    /// A checkbox's state.
    Bool(bool),
    /// A text field's text.
    Text(String),
}

/// Validate `spec`'s document and resolve it into a tree to draw, or say why
/// it is not a valid view.
pub(crate) fn build(spec: &ViewSpec) -> Result<(Surface, Node), String> {
    polywright_a2ui::parse(&spec.a2ui)
        .and_then(|surface| render(&surface).map(|tree| (surface, tree)))
        .map_err(describe)
}

/// Write `value` at `path` in `surface`'s data and resolve the tree again.
pub(crate) fn edit(surface: &mut Surface, path: &str, value: EditValue) -> Result<Node, String> {
    let written = match value {
        EditValue::Bool(checked) => set_value(&mut surface.data, path, checked.into()),
        EditValue::Text(text) => set_value(&mut surface.data, path, text.into()),
    };
    written.and_then(|()| render(surface)).map_err(describe)
}

/// `error` in words the user (and the agent that wrote the view) can act on.
fn describe(error: A2uiError) -> String {
    error.to_string()
}

#[cfg(test)]
#[path = "a2ui_bridge_tests.rs"]
mod tests;
