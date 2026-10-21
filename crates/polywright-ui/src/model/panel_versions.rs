//! A panel's kept versions, as the worker last sent them, and what putting
//! each back would change. A preview is from the panel as it was then, so a
//! new list, or any change to the workspace, lets it go to be read again.

use std::collections::BTreeMap;

use polywright_core::panel_versions::PanelVersion;

use crate::diff::{self, DiffLine};

/// What putting one version back would change.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Preview {
    /// Asked for.
    Loading,
    /// The version is no longer kept.
    Gone,
    /// The diff from the panel now to the version; empty when they are the
    /// same.
    Lines(Vec<DiffLine>),
}

/// The panels' versions the shell knows.
#[derive(Debug, Default)]
pub(crate) struct PanelVersions {
    /// Each panel's versions, newest first, by panel id.
    pub(crate) lists: BTreeMap<String, Vec<PanelVersion>>,
    /// Each version's preview, by panel id and version number.
    pub(crate) previews: BTreeMap<(String, u64), Preview>,
}

impl PanelVersions {
    /// The panel `panel`'s versions arrived.
    pub(crate) fn listed(&mut self, panel: String, versions: Vec<PanelVersion>) {
        self.previews.retain(|(known, _), _| *known != panel);
        self.lists.insert(panel, versions);
    }

    /// What putting the panel `panel`'s version `seq` back would change
    /// arrived; `None` when it is gone.
    pub(crate) fn previewed(&mut self, panel: String, seq: u64, diff: Option<&str>) {
        let preview = match diff {
            Some(diff) => Preview::Lines(diff::parse(diff)),
            None => Preview::Gone,
        };
        self.previews.insert((panel, seq), preview);
    }

    /// The workspace changed: every preview is from an older panel.
    pub(crate) fn workspace_changed(&mut self) {
        self.previews.clear();
    }
}
