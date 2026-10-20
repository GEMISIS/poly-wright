//! A pipeui panel's assets as its checker reads them: the files in its
//! folder (`.polywright/panels/<id>/`, or the local one), and the ones a
//! `propose_panel` call brings, which it then writes there.
//!
//! What a call may bring is held to [`PANEL_ASSET_EXTENSIONS`],
//! [`PANEL_ASSET_CAP`] each and [`PANEL_ASSETS_CAP`] in all; what the
//! checker reads from a folder, to the fence's types and caps
//! ([`crate::fence`]), never through a symbolic link.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use pipeui_core::host::{AssetReader, PortError, PortErrorKind};
use polywright_backend::tools::{PANEL_ASSET_CAP, PANEL_ASSET_EXTENSIONS, PANEL_ASSETS_CAP};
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

/// A proposed panel's assets: the call's own first, then its folder's.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ProposedAssets {
    /// The call's assets, by path in the panel's folder.
    pub(crate) assets: BTreeMap<String, String>,
    /// The panel's folder, for the assets the call doesn't bring.
    pub(crate) folder: FolderAssets,
}

impl AssetReader for ProposedAssets {
    fn read(&self, panel: &str, path: &str) -> Result<Option<Arc<[u8]>>, PortError> {
        match self.assets.get(path) {
            Some(text) => Ok(Some(Arc::from(text.as_bytes()))),
            None => self.folder.read(panel, path),
        }
    }
}

/// Why a `propose_panel` call's `assets` can't be taken, or `None` when they
/// can: every path a safe relative path of an allowed type, each within its
/// cap and all within theirs.
pub(crate) fn assets_problem(assets: &BTreeMap<String, String>) -> Option<String> {
    let mut total = 0;
    for (path, text) in assets {
        if let Err(why) = pipeui_core::path::check(path) {
            return Some(format!("The asset path {path:?} is not allowed: {why}."));
        }
        let extension = path.rsplit_once('.').map(|(_, ext)| ext).unwrap_or("");
        if !PANEL_ASSET_EXTENSIONS.contains(&extension) {
            return Some(format!(
                "The asset {path:?} must be one of: .{}.",
                PANEL_ASSET_EXTENSIONS.join(", .")
            ));
        }
        if text.len() > PANEL_ASSET_CAP {
            return Some(format!(
                "The asset {path:?} is {} bytes; each may have at most {PANEL_ASSET_CAP}.",
                text.len()
            ));
        }
        total += text.len();
    }
    (total > PANEL_ASSETS_CAP).then(|| {
        format!("The assets are {total} bytes in all; together they may have at most {PANEL_ASSETS_CAP}.")
    })
}

/// Write `assets` into the panel folder `dir`.
pub(crate) fn write_assets(dir: &Path, assets: &BTreeMap<String, String>) -> std::io::Result<()> {
    for (path, text) in assets {
        let file = dir.join(path);
        std::fs::create_dir_all(file.with_file_name(""))?;
        std::fs::write(&file, text)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests;
