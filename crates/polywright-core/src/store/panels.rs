//! The generated workspace on disk: `workspace.yaml` for the panels' order
//! and acceptance, and one file per panel, committed or local (see
//! [`crate::panel`]).

use std::collections::HashSet;
use std::path::Path;

use super::{StoreError, file_stem, io, list_files};
use crate::files;
use crate::panel::{self, PanelStorage};
use crate::workspace::{FoundPanel, WorkspaceManifest};

pub(crate) use polywright_context::backend::ignore_local;

/// Every panel file in the project at `root`, committed then local, each
/// folder sorted by name: the panel, or why it cannot be read.
pub(crate) fn found(root: &Path) -> Result<Vec<FoundPanel>, StoreError> {
    let mut found = Vec::new();
    for storage in [PanelStorage::Committed, PanelStorage::Local] {
        for path in list_files(&panel::panels_dir(root, storage), panel::PANEL_EXTENSION)? {
            let name = file_stem(&path);
            let read = panel::read_panel(&path, &name);
            found.push((name, storage, read));
        }
    }
    Ok(found)
}

/// Write every panel of `workspace` whose file says otherwise, and remove
/// the panel files it no longer has: a removed panel's, and a moved panel's
/// old one. A broken panel's file is left as it is.
pub(crate) fn write(root: &Path, workspace: &WorkspaceManifest) -> Result<(), StoreError> {
    for view in workspace.views.iter().filter(|view| view.error.is_none()) {
        let file = view.panel_file();
        let path = panel::panel_path(root, view.storage, &view.id);
        let text = panel::to_text(&file);
        if files::read_if_exists(&path).ok().flatten().as_deref() != Some(text.as_str()) {
            panel::write_panel(root, view.storage, &file).map_err(io(&path))?;
        }
    }
    let kept: HashSet<(PanelStorage, &str)> = workspace
        .views
        .iter()
        .map(|view| (view.storage, view.id.as_str()))
        .collect();
    for storage in [PanelStorage::Committed, PanelStorage::Local] {
        for path in list_files(&panel::panels_dir(root, storage), panel::PANEL_EXTENSION)? {
            let name = file_stem(&path);
            if !kept.contains(&(storage, name.as_str())) {
                std::fs::remove_file(&path).map_err(io(&path))?;
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests;
