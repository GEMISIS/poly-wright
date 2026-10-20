//! "Always allow in this panel", remembered on this machine in
//! `.polywright/local/pipeui/approvals.json`: for each panel, the template
//! hashes of the commands the user always allowed. A command whose
//! declaration changes hashes differently, so any edit asks again. Only
//! two-way commands are ever remembered.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

use pipeui_core::host::PortError;
use pipeui_core::payload::ContentHash;
use polywright_core::MARKER_DIR;
use polywright_core::files::write_atomic;

use super::ports::port_error;

/// The file, relative to the project root.
pub(crate) const APPROVALS_FILE: &str = "local/pipeui/approvals.json";

/// What the file holds: template hashes by panel.
type Remembered = BTreeMap<String, BTreeSet<ContentHash>>;

/// The remembered approvals of one project.
#[derive(Debug)]
pub(crate) struct Approvals {
    /// The file.
    path: PathBuf,
    /// Held across a read and the write after it.
    writing: Mutex<()>,
}

impl Approvals {
    /// The approvals remembered in the project at `root`.
    pub(crate) fn new(root: &Path) -> Self {
        Self {
            path: root.join(MARKER_DIR).join(APPROVALS_FILE),
            writing: Mutex::new(()),
        }
    }

    /// Everything remembered; nothing when the file is missing or broken
    /// (so a broken file asks again rather than allowing anything).
    fn read(&self) -> Remembered {
        std::fs::read(&self.path)
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .unwrap_or_default()
    }

    /// Whether the user always allowed `template` in `panel`.
    pub(crate) fn remembered(&self, panel: &str, template: ContentHash) -> bool {
        self.read()
            .get(panel)
            .is_some_and(|templates| templates.contains(&template))
    }

    /// Remember that the user always allows `template` in `panel`.
    pub(crate) fn remember(&self, panel: &str, template: ContentHash) -> Result<(), PortError> {
        let _writing = self.writing.lock().unwrap_or_else(PoisonError::into_inner);
        let mut all = self.read();
        all.entry(panel.to_owned()).or_default().insert(template);
        // A map of strings to hex strings always serializes.
        let mut text = serde_json::to_string_pretty(&all).unwrap_or_default();
        text.push('\n');
        write_atomic(&self.path, text.as_bytes()).map_err(|error| port_error(&error))
    }
}

#[cfg(test)]
mod tests;
