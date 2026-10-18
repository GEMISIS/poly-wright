//! The recent projects, kept outside every project in the OS config directory.
//!
//! The list is what the start page shows and the File menu's Open Recent
//! lists. It holds at most [`MAX_RECENTS`] projects, one per folder, most
//! recently opened first. A missing or damaged file is an empty list, never an
//! error: the list is a convenience, and losing it must not stop PolyWright
//! from starting.

use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::SystemTime;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use crate::files;
use crate::project::Project;
use crate::settings::CONFIG_DIR_NAME;

/// The recents file's name inside [`CONFIG_DIR_NAME`].
pub const RECENTS_FILE_NAME: &str = "recents.toml";

/// The most projects the list keeps. Opening one more drops the oldest.
pub const MAX_RECENTS: usize = 20;

/// One recent project.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecentEntry {
    /// The project's canonical folder, which identifies it.
    pub path: PathBuf,
    /// The folder's name when it was last opened.
    pub name: String,
    /// When a window last opened it.
    pub last_opened: DateTime<Utc>,
}

impl RecentEntry {
    /// An entry for `project`, opened at `when`.
    pub fn of(project: &Project, when: SystemTime) -> Self {
        Self {
            path: project.root.clone(),
            name: project.name.clone(),
            last_opened: DateTime::from(when),
        }
    }
}

/// Put `entry` first in `entries`, dropping any earlier entry for the same
/// folder and anything past [`MAX_RECENTS`].
pub fn touched(mut entries: Vec<RecentEntry>, entry: RecentEntry) -> Vec<RecentEntry> {
    entries.retain(|existing| existing.path != entry.path);
    entries.insert(0, entry);
    entries.truncate(MAX_RECENTS);
    entries
}

/// `entries` as the list should read: most recently opened first, one entry
/// per folder (the newest), at most [`MAX_RECENTS`].
pub fn normalized(mut entries: Vec<RecentEntry>) -> Vec<RecentEntry> {
    // Stable, so entries opened at the same instant keep their stored order.
    entries.sort_by_key(|entry| std::cmp::Reverse(entry.last_opened));
    let mut seen: Vec<PathBuf> = Vec::new();
    entries.retain(|entry| {
        let new = !seen.contains(&entry.path);
        if new {
            seen.push(entry.path.clone());
        }
        new
    });
    entries.truncate(MAX_RECENTS);
    entries
}

/// Why the recents could not be saved.
#[derive(Debug, thiserror::Error)]
pub enum RecentsError {
    /// The recents file could not be written.
    #[error("could not write {}: {source}", path.display())]
    Io {
        /// The recents file.
        path: PathBuf,
        /// The underlying error.
        #[source]
        source: std::io::Error,
    },
}

/// Loads and saves the recent projects.
pub trait RecentsStore: Send + Sync {
    /// The recent projects, most recent first. A list that is missing or cannot
    /// be read is empty; the reason is logged.
    fn load(&self) -> Vec<RecentEntry>;
    /// Replace the list with `entries`.
    fn save(&self, entries: &[RecentEntry]) -> Result<(), RecentsError>;
}

/// Record `project` as opened at `when`: first in the list, once.
pub fn touch(
    store: &dyn RecentsStore,
    project: &Project,
    when: SystemTime,
) -> Result<(), RecentsError> {
    store.save(&touched(store.load(), RecentEntry::of(project, when)))
}

/// The file's shape: `[[projects]]` tables with plain-text paths.
#[derive(Default, Serialize, Deserialize)]
struct RecentsFile {
    #[serde(default)]
    projects: Vec<Record>,
}

/// One entry as written to the file. The path is text so that a folder whose
/// name is not Unicode cannot make saving fail; it reads back as the nearest
/// path, which at worst shows as missing.
#[derive(Serialize, Deserialize)]
struct Record {
    path: String,
    name: String,
    last_opened: DateTime<Utc>,
}

impl From<&RecentEntry> for Record {
    fn from(entry: &RecentEntry) -> Self {
        Self {
            path: entry.path.to_string_lossy().into_owned(),
            name: entry.name.clone(),
            last_opened: entry.last_opened,
        }
    }
}

impl From<Record> for RecentEntry {
    fn from(record: Record) -> Self {
        Self {
            path: PathBuf::from(record.path),
            name: record.name,
            last_opened: record.last_opened,
        }
    }
}

/// Recents in a TOML file, by default `<config dir>/dev.polywright.app/recents.toml`.
pub struct FileRecentsStore {
    path: PathBuf,
}

impl FileRecentsStore {
    /// A store for the recents file at `path`.
    pub fn at(path: PathBuf) -> Self {
        Self { path }
    }

    /// The default recents path for this user, if the OS has a config directory.
    pub fn default_path() -> Option<PathBuf> {
        dirs::config_dir().map(|dir| dir.join(CONFIG_DIR_NAME).join(RECENTS_FILE_NAME))
    }

    /// The recents file this store reads and writes.
    pub fn path(&self) -> &Path {
        &self.path
    }
}

impl RecentsStore for FileRecentsStore {
    /// A missing file is an empty list. A file that cannot be read or is not
    /// valid recents TOML is also an empty list, with a warning: the next save
    /// replaces it.
    fn load(&self) -> Vec<RecentEntry> {
        let path = self.path.display();
        let text = match files::read_if_exists(&self.path) {
            Ok(Some(text)) => text,
            Ok(None) => return Vec::new(),
            Err(error) => {
                tracing::warn!(%path, %error, "the recent projects could not be read, so the list starts empty");
                return Vec::new();
            }
        };
        match toml::from_str::<RecentsFile>(&text) {
            Ok(file) => normalized(file.projects.into_iter().map(RecentEntry::from).collect()),
            Err(error) => {
                tracing::warn!(%path, %error, "the recent projects file is damaged, so the list starts empty");
                Vec::new()
            }
        }
    }

    /// Writes atomically, creating the config directory if needed.
    fn save(&self, entries: &[RecentEntry]) -> Result<(), RecentsError> {
        let file = RecentsFile {
            projects: entries.iter().map(Record::from).collect(),
        };
        let text = toml::to_string_pretty(&file).expect("recents always serialize to TOML");
        files::write_atomic(&self.path, text.as_bytes()).map_err(|source| RecentsError::Io {
            path: self.path.clone(),
            source,
        })
    }
}

/// Recents held in memory, for tests and for a session that should not persist.
#[derive(Default)]
pub struct MemoryRecentsStore {
    entries: Mutex<Vec<RecentEntry>>,
}

impl MemoryRecentsStore {
    /// A store holding `entries`.
    pub fn with(entries: Vec<RecentEntry>) -> Self {
        Self {
            entries: Mutex::new(entries),
        }
    }
}

impl RecentsStore for MemoryRecentsStore {
    fn load(&self) -> Vec<RecentEntry> {
        self.entries
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    fn save(&self, entries: &[RecentEntry]) -> Result<(), RecentsError> {
        *self.entries.lock().unwrap_or_else(|e| e.into_inner()) = entries.to_vec();
        Ok(())
    }
}

#[cfg(test)]
mod tests;
