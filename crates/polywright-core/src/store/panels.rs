//! The generated workspace on disk: `workspace.toml` for the panels' order
//! and acceptance, and one file per panel, committed or local (see
//! [`crate::panel`]).

use std::collections::HashSet;
use std::path::Path;

use super::{GITIGNORE, GITIGNORE_FILE, StoreError, file_stem, io, list_files};
use crate::files;
use crate::panel::{self, PanelError, PanelStorage};
use crate::workspace::{FoundPanel, WorkspaceManifest};

/// What `.polywright/.gitignore` lists so local panels stay on this
/// machine.
pub(crate) const LOCAL_IGNORE: &str = "local/";

/// Every panel file in the project at `root`, committed then local, each
/// folder sorted by name: the panel, or why it cannot be read. A panel in
/// the format before pipeui is passed over.
pub(crate) fn found(root: &Path) -> Result<Vec<FoundPanel>, StoreError> {
    let mut found = Vec::new();
    for storage in [PanelStorage::Committed, PanelStorage::Local] {
        for path in list_files(&panel::panels_dir(root, storage), "json")? {
            let name = file_stem(&path);
            match read(&path, &name) {
                Err(PanelError::Legacy) => {}
                read => found.push((name, storage, read)),
            }
        }
    }
    Ok(found)
}

/// The panel in the file at `path`, named `name`.
fn read(path: &Path, name: &str) -> Result<panel::PanelFile, PanelError> {
    let text = std::fs::read_to_string(path).map_err(|e| PanelError::Read {
        path: path.display().to_string(),
        message: e.to_string(),
    })?;
    let panel = panel::from_json(&text)?;
    if panel.id == name {
        Ok(panel)
    } else {
        Err(PanelError::Mismatch {
            file: name.to_string(),
            id: panel.id,
        })
    }
}

/// Write every panel of `workspace` whose file says otherwise, and remove
/// the panel files it no longer has: a removed panel's, and a moved panel's
/// old one. A broken panel's file is left as it is, and so is a panel's in
/// the format before pipeui, which the workspace never has.
pub(crate) fn write(root: &Path, workspace: &WorkspaceManifest) -> Result<(), StoreError> {
    for view in workspace.views.iter().filter(|view| view.error.is_none()) {
        let file = view.panel_file();
        let path = panel::panel_path(root, view.storage, &view.id);
        let text = panel::to_json(&file);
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
        for path in list_files(&panel::panels_dir(root, storage), "json")? {
            let name = file_stem(&path);
            let legacy = || matches!(read(&path, &name), Err(PanelError::Legacy));
            if !kept.contains(&(storage, name.as_str())) && !legacy() {
                std::fs::remove_file(&path).map_err(io(&path))?;
            }
        }
    }
    Ok(())
}

/// Make sure the `.gitignore` in the state directory `dir` lists
/// [`LOCAL_IGNORE`], adding it to one from before there were local panels,
/// or writing the whole file when there is none.
pub(crate) fn ignore_local(dir: &Path) -> Result<(), StoreError> {
    let path = dir.join(GITIGNORE_FILE);
    let text = match files::read_if_exists(&path).map_err(io(&path))? {
        Some(text) if ignores_local(&text) => return Ok(()),
        Some(mut text) => {
            if !text.is_empty() && !text.ends_with('\n') {
                text.push('\n');
            }
            text.push_str(LOCAL_IGNORE);
            text.push('\n');
            text
        }
        None => GITIGNORE.to_string(),
    };
    files::write_atomic(&path, text.as_bytes()).map_err(io(&path))
}

/// Whether the ignore file `text` already keeps `local/` out of git.
fn ignores_local(text: &str) -> bool {
    text.lines()
        .any(|line| matches!(line.trim(), "local/" | "local" | "/local/" | "/local"))
}

#[cfg(test)]
mod tests;
