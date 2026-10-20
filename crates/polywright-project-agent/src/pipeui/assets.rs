//! Panels' own assets (`transforms/`, `web/`, `schemas/`), read from each
//! panel's folder beside its file: `.polywright/panels/<id>/` for a
//! committed panel, `.polywright/local/panels/<id>/` for a local one.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, PoisonError, RwLock};

use pipeui_core::host::{AssetReader, PortError, PortErrorKind};
use pipeui_core::path::check;
use polywright_core::panel::{self, PanelStorage};
use polywright_core::project_file;

use super::ports::port_error;

/// Reads each panel's assets from its folder, where its file is kept.
#[derive(Debug)]
pub(crate) struct PanelAssets {
    /// The project root.
    root: PathBuf,
    /// Where each panel's file is kept, by id; committed when unknown.
    storages: RwLock<BTreeMap<String, PanelStorage>>,
}

impl PanelAssets {
    /// Assets of the panels in the project at `root`.
    pub(crate) fn new(root: &Path) -> Self {
        Self {
            root: root.to_path_buf(),
            storages: RwLock::default(),
        }
    }

    /// Note where each panel's file is kept.
    pub(crate) fn set(&self, storages: BTreeMap<String, PanelStorage>) {
        *self
            .storages
            .write()
            .unwrap_or_else(PoisonError::into_inner) = storages;
    }

    /// The panel `id`'s folder, relative to the project root.
    pub(crate) fn folder(&self, id: &str) -> String {
        let storage = self
            .storages
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .get(id)
            .copied()
            .unwrap_or_default();
        let dir = panel::panels_dir(Path::new(""), storage).join(id);
        dir.to_string_lossy().replace('\\', "/")
    }
}

impl AssetReader for PanelAssets {
    fn read(&self, panel: &str, path: &str) -> Result<Option<Arc<[u8]>>, PortError> {
        if !panel::valid_panel_id(panel) {
            let message = format!("{panel:?} is not a panel id");
            return Err(PortError::new(PortErrorKind::Invalid, message));
        }
        if let Err(why) = check(path) {
            let message = format!("the asset {path:?} can't be used: {why}");
            return Err(PortError::new(PortErrorKind::Invalid, message));
        }
        let full = format!("{}/{path}", self.folder(panel));
        if self.root.join(&full).symlink_metadata().is_err() {
            return Ok(None);
        }
        let real = project_file::contained(&self.root, &full)
            .map_err(|why| PortError::new(PortErrorKind::Denied, why))?;
        std::fs::read(real)
            .map(|bytes| Some(Arc::from(bytes)))
            .map_err(|error| port_error(&error))
    }
}

#[cfg(test)]
mod tests;
