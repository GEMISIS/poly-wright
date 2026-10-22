//! A pipeui panel's assets as its checker reads them: the files in its
//! folder (`.polywright/panels/<id>/`, or the local one), held to the
//! fence's types and caps ([`crate::fence`]), never through a symbolic link.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use pipeui_core::host::{AssetReader, PortError, PortErrorKind};
use polywright_core::panel::{PanelStorage, panels_dir};

use crate::fence::asset_allowed;

/// The folder of the panel `id`, kept in `storage`, in the project at
/// `root`.
pub(crate) fn panel_folder(root: &Path, storage: PanelStorage, id: &str) -> PathBuf {
    panels_dir(root, storage).join(id)
}

/// A panel's assets on disk, in its folder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct FolderAssets {
    /// The panel's folder.
    pub(crate) dir: PathBuf,
}

impl AssetReader for FolderAssets {
    fn read(&self, _panel: &str, path: &str) -> Result<Option<Arc<[u8]>>, PortError> {
        if pipeui_core::path::check(path).is_err() {
            return Ok(None);
        }
        let file = self.dir.join(path);
        if !file.exists() {
            return Ok(None);
        }
        if !asset_allowed(&file) {
            return Err(PortError::new(
                PortErrorKind::Denied,
                format!(
                    "{path} is not a panel asset PolyWright reads: a link, a folder, a file type it doesn't allow, or too large"
                ),
            ));
        }
        std::fs::read(&file)
            .map(|bytes| Some(Arc::from(bytes)))
            .map_err(|error| PortError::new(PortErrorKind::Io, error.to_string()))
    }
}

#[cfg(test)]
mod tests;
