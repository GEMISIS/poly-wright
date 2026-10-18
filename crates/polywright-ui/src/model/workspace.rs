//! The generated workspace: each view's spec, its local data copy and the
//! tree drawn from it.

use std::collections::{BTreeMap, BTreeSet};

use polywright_a2ui::{Node, Surface};
use polywright_core::workspace::{ViewSpec, WorkspaceManifest};

use crate::a2ui_bridge::{self, EditValue};

/// A view that drew: its data and its tree.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Drawn {
    /// The validated view with the local copy of its data.
    pub(crate) surface: Surface,
    /// The tree drawn from it.
    pub(crate) tree: Node,
    /// Why the last edit could not be written, if it could not.
    pub(crate) edit_error: Option<String>,
}

/// One generated view.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct GeneratedView {
    /// The view as the workspace stores it.
    pub(crate) spec: ViewSpec,
    /// What to draw, or why it is not a valid view.
    pub(crate) drawn: Result<Drawn, String>,
}

impl GeneratedView {
    /// Validate `spec` and draw it.
    pub(crate) fn new(spec: ViewSpec) -> Self {
        let drawn = a2ui_bridge::build(&spec).map(|(surface, tree)| Drawn {
            surface,
            tree,
            edit_error: None,
        });
        Self { spec, drawn }
    }
}

/// What the shell knows about the generated workspace.
#[derive(Debug, Default)]
pub(crate) struct Workspace {
    /// The views, in display order.
    pub(crate) views: Vec<GeneratedView>,
    /// Whether the workspace was asked for and has not arrived.
    pub(crate) loading: bool,
    /// Views the user accepted or removed, until the workspace changes.
    pub(crate) pending: BTreeSet<String>,
    /// The last action each view sent to the Project Agent.
    pub(crate) sent_actions: BTreeMap<String, String>,
    /// Why the last command about a view was refused, until the user sends
    /// another about it.
    pub(crate) refusals: BTreeMap<String, String>,
    /// Views whose content changed since the user last looked at them.
    pub(crate) changed: BTreeSet<String>,
    /// Whether a workspace has arrived before, so views new in a later one
    /// count as changed.
    seen: bool,
}

impl Workspace {
    /// The view `id`, if the workspace has it.
    pub(crate) fn get(&self, id: &str) -> Option<&GeneratedView> {
        self.views.iter().find(|view| view.spec.id == id)
    }

    /// The workspace arrived. A view whose spec is unchanged keeps its local
    /// data, so edits survive a reload. A view whose content is new since
    /// the last workspace (not just renamed, moved or kept) is marked
    /// changed until the user looks at it.
    pub(crate) fn loaded(&mut self, manifest: WorkspaceManifest) {
        let mut old = std::mem::take(&mut self.views);
        for spec in &manifest.views {
            let before = old.iter().find(|view| view.spec.id == spec.id);
            let new_content = before.map_or(self.seen, |view| view.spec.a2ui != spec.a2ui);
            if new_content {
                self.changed.insert(spec.id.clone());
            }
        }
        self.changed
            .retain(|id| manifest.views.iter().any(|spec| &spec.id == id));
        self.seen = true;
        self.views = manifest
            .views
            .into_iter()
            .map(|spec| match old.iter().position(|view| view.spec == spec) {
                Some(index) => old.swap_remove(index),
                None => GeneratedView::new(spec),
            })
            .collect();
        self.loading = false;
        self.pending.clear();
    }

    /// Write `value` at `path` in the view `id`'s data and draw it again.
    pub(crate) fn apply_edit(&mut self, id: &str, path: &str, value: EditValue) {
        let drawn = self
            .views
            .iter_mut()
            .filter(|view| view.spec.id == id)
            .find_map(|view| view.drawn.as_mut().ok());
        if let Some(drawn) = drawn {
            match a2ui_bridge::edit(&mut drawn.surface, path, value) {
                Ok(tree) => {
                    drawn.tree = tree;
                    drawn.edit_error = None;
                }
                Err(message) => drawn.edit_error = Some(message),
            }
        }
    }

    /// A command about the view `id` was refused: an accept or remove
    /// waits no more, an action was not sent after all, and the reason
    /// shows instead.
    pub(crate) fn refused(&mut self, id: String, message: String) {
        self.pending.remove(&id);
        self.sent_actions.remove(&id);
        self.refusals.insert(id, message);
    }

    /// Forget everything waiting on the worker, which has stopped.
    pub(crate) fn worker_stopped(&mut self) {
        self.loading = false;
        self.pending.clear();
    }
}

#[cfg(test)]
mod tests;
