//! The generated workspace: each panel as the workspace stores it (the
//! panels themselves are checked and served by the worker's panel host,
//! see [`super::panels`]), what is pending about each, and which are new
//! or changed since the user last looked. It also holds the kinds with
//! pieces nobody chose a component for, as the worker last said, so a
//! panel's menu can offer to choose.

use std::collections::{BTreeMap, BTreeSet};

use polywright_core::worker::UndecidedKind;
use polywright_core::workspace::{ViewSpec, WorkspaceManifest};

/// One generated panel.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct GeneratedView {
    /// The panel as the workspace stores it.
    pub(crate) spec: ViewSpec,
}

impl GeneratedView {
    /// The panel `spec`.
    pub(crate) fn new(spec: ViewSpec) -> Self {
        Self { spec }
    }

    /// Whether its file is broken.
    pub(crate) fn broken(&self) -> bool {
        self.spec.error.is_some()
    }
}

/// What the shell knows about the generated workspace.
#[derive(Debug, Default)]
pub(crate) struct Workspace {
    /// The panels, in display order.
    pub(crate) views: Vec<GeneratedView>,
    /// Whether the workspace was asked for and has not arrived.
    pub(crate) loading: bool,
    /// Panels the user accepted, removed or moved, until the workspace
    /// changes.
    pub(crate) pending: BTreeSet<String>,
    /// Why the last command about a panel was refused, until the user
    /// sends another about it.
    pub(crate) refusals: BTreeMap<String, String>,
    /// Panels whose content changed since the user last looked at them.
    pub(crate) changed: BTreeSet<String>,
    /// Panels new to the workspace since the user last looked at them:
    /// landed by a task, or arrived from the project's files.
    pub(crate) fresh: BTreeSet<String>,
    /// Whether a workspace has arrived before, so panels new in a later one
    /// count as changed.
    seen: bool,
    /// The kinds with pieces nobody chose a component for.
    pub(crate) undecided: Vec<UndecidedKind>,
    /// The kinds, by id, the user asked to have chosen for, until the
    /// worker says what is left.
    pub(crate) deciding: BTreeSet<String>,
}

impl Workspace {
    /// The panel `id`, if the workspace has it.
    pub(crate) fn get(&self, id: &str) -> Option<&GeneratedView> {
        self.views.iter().find(|view| view.spec.id == id)
    }

    /// The workspace arrived. A panel new since the last workspace is
    /// marked new, and one whose content changed (not just renamed, moved
    /// or kept) is marked changed, until the user looks at it.
    pub(crate) fn loaded(&mut self, manifest: WorkspaceManifest) {
        for spec in &manifest.views {
            let before = self.get(&spec.id);
            match before {
                None if self.seen => {
                    self.fresh.insert(spec.id.clone());
                }
                Some(view) if view.spec.doc != spec.doc => {
                    self.changed.insert(spec.id.clone());
                }
                _ => {}
            }
        }
        let shown = |id: &String| manifest.views.iter().any(|spec| &spec.id == id);
        self.changed.retain(shown);
        self.fresh.retain(shown);
        self.seen = true;
        self.views = manifest.views.into_iter().map(GeneratedView::new).collect();
        self.loading = false;
        self.pending.clear();
    }

    /// A command about the panel `id` was refused: an accept, remove or
    /// move waits no more, and the reason shows instead.
    pub(crate) fn refused(&mut self, id: String, message: String) {
        self.pending.remove(&id);
        self.refusals.insert(id, message);
    }

    /// The worker said which kinds have pieces nobody chose for: whatever
    /// was asked to be chosen is over.
    pub(crate) fn undecided(&mut self, kinds: Vec<UndecidedKind>) {
        self.undecided = kinds;
        self.deciding.clear();
    }

    /// The kinds the panel `id` shows that have pieces to choose for.
    pub(crate) fn undecided_in(&self, id: &str) -> Vec<&UndecidedKind> {
        self.undecided
            .iter()
            .filter(|kind| kind.panels.iter().any(|panel| panel == id))
            .collect()
    }

    /// Forget everything waiting on the worker, which has stopped.
    pub(crate) fn worker_stopped(&mut self) {
        self.loading = false;
        self.pending.clear();
        self.deciding.clear();
    }
}

#[cfg(test)]
mod tests;
