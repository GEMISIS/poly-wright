//! Turning a recent project into the card the start page shows.
//!
//! A card reads the project's own files (`.polywright/project.toml` and
//! `.polywright/workspace.yaml`) through the same store the project's window
//! uses, so what the card says is what the window will show. Reading never
//! writes: a folder that is not set up stays untouched.

use std::io::ErrorKind;
use std::path::Path;

use polywright_core::recents::RecentEntry;
use polywright_core::store::{FsStateStore, StateStore};
use polywright_core::{CardStatus, ProjectCard};

/// What a card says when the path exists but is not a folder.
pub const NOT_A_FOLDER: &str = "This isn't a folder anymore.";

/// What a card says when the operating system would not let PolyWright look.
pub const CANNOT_LOOK: &str = "PolyWright isn't allowed to look at this folder.";

/// What a card says when the project's configuration file is damaged.
pub const CANNOT_READ_CONFIG: &str = "This project's settings couldn't be read.";

/// What a card says when the project's panels file is damaged.
pub const CANNOT_READ_PANELS: &str = "This project's panels couldn't be read.";

/// The card for `entry`, from what is on disk now.
pub fn card_for(entry: &RecentEntry) -> ProjectCard {
    let mut card = ProjectCard {
        path: entry.path.clone(),
        name: entry.name.clone(),
        last_opened: entry.last_opened.into(),
        description: String::new(),
        kind: None,
        tools: Vec::new(),
        panels: 0,
        status: CardStatus::Missing,
    };
    card.status = read_project(&entry.path, &mut card);
    card
}

/// Read what is at `path` into `card` and say how it went. Only a project
/// that is `Ready` has its details filled in.
fn read_project(path: &Path, card: &mut ProjectCard) -> CardStatus {
    let shown = path.display();
    match std::fs::metadata(path) {
        Ok(metadata) if metadata.is_dir() => {}
        Ok(_) => return CardStatus::Unreadable(NOT_A_FOLDER.to_string()),
        Err(error) if error.kind() == ErrorKind::NotFound => return CardStatus::Missing,
        Err(error) => {
            tracing::warn!(%shown, %error, "a recent project's folder could not be inspected");
            return CardStatus::Unreadable(CANNOT_LOOK.to_string());
        }
    }
    let store = FsStateStore::new(path);
    if !store.exists() {
        return CardStatus::NotSetUp;
    }
    let manifest = match store.load_manifest() {
        Ok(Some(manifest)) => manifest,
        Ok(None) => return CardStatus::NotSetUp,
        Err(error) => {
            tracing::warn!(%shown, %error, "a recent project's settings could not be read");
            return CardStatus::Unreadable(CANNOT_READ_CONFIG.to_string());
        }
    };
    let workspace = match store.load_workspace() {
        Ok(workspace) => workspace,
        Err(error) => {
            tracing::warn!(%shown, %error, "a recent project's panels could not be read");
            return CardStatus::Unreadable(CANNOT_READ_PANELS.to_string());
        }
    };
    if !manifest.name.trim().is_empty() {
        card.name = manifest.name;
    }
    card.description = manifest.description;
    card.kind = manifest.kind;
    card.tools = manifest.tools;
    card.panels = workspace.views.len();
    CardStatus::Ready
}

#[cfg(test)]
mod tests;
