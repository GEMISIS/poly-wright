//! Where kinds and items are kept: the [`ItemStore`] trait, and its two
//! backends, [`FsItems`] (a project's `.polywright/` folder) and
//! [`MemoryItems`] (tests, and sessions kept in memory).
//!
//! ```text
//! .polywright/
//!   kinds/<id>.yaml          one file per project kind (commit it)
//!   items/<kind>/<id>.yaml   one record per item of that kind (commit it)
//!   mime_types.toml          the project's own mime rows, `[mime_types]`
//!   local/blobs/<sha256>     bytes not yet kept as a project file
//!   local/log/<yyyy-mm>.jsonl the mutation log (see [`crate::log`])
//!   local/working/<kind>/<id>/<slot>/copy.yaml a working copy (see [`crate::working`])
//! ```
//!
//! Reading is open to anyone. Writing a kind or an item takes a
//! [`WriteToken`], which only this crate can make: everything else writes
//! through [`crate::Store::apply`], which checks, versions, logs and
//! announces each change.

use std::ffi::OsStr;
use std::path::{Path, PathBuf};

use panel_spec::path::ProjectPath;

use crate::files;
use crate::item::{ItemKey, ItemRecord};
use crate::kind::{KindDef, KindId};
use crate::working::{self, WorkingCopy};

mod adopted;
mod fs;
mod memory;

pub use adopted::MAX_ADOPTED_BYTES;
pub use fs::{FsItems, blob_path};
pub use memory::MemoryItems;

/// The project kinds' directory in `.polywright/`, committed with the
/// project.
pub const KINDS_DIR: &str = "kinds";
/// The item records' directory in `.polywright/`, one folder per kind,
/// committed with the project.
pub const ITEMS_DIR: &str = "items";
/// The blob cache's directory in `.polywright/`, on this machine only.
pub const BLOBS_DIR: &str = "local/blobs";
/// The mutation log's directory in `.polywright/`, on this machine only.
pub const LOG_DIR: &str = "local/log";
/// The project's own mime rows' file name in `.polywright/`.
pub const MIME_TYPES_FILE: &str = "mime_types.toml";
/// A kind's or an item's file extension.
pub const RECORD_EXTENSION: &str = "yaml";
/// The ignore file that keeps local state out of git.
pub const GITIGNORE_FILE: &str = ".gitignore";
/// What [`GITIGNORE_FILE`] holds: transcripts may carry sensitive text, and
/// task records and local panels belong to this machine, as do the git
/// worktrees older versions left in `worktrees/`.
pub const GITIGNORE: &str = "conversations/\ntasks/\nworktrees/\nlocal/\n";
/// The line of [`GITIGNORE`] that keeps `local/` out of git.
pub const LOCAL_IGNORE: &str = "local/";

/// Why project state could not be read or written.
#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    /// The project has no `.polywright/` directory yet.
    #[error("this project has no {} directory yet", crate::MARKER_DIR)]
    NotInitialized,
    /// A file could not be read or written.
    #[error("could not access {}: {source}", path.display())]
    Io {
        /// The file.
        path: PathBuf,
        /// The underlying error.
        #[source]
        source: std::io::Error,
    },
    /// A file's contents are not valid.
    #[error("{} is not valid: {message}", path.display())]
    Invalid {
        /// The file.
        path: PathBuf,
        /// What is wrong with it.
        message: String,
    },
}

/// The right to write a kind or an item record directly, which only this
/// crate can grant: [`crate::Store::apply`] is the one writer.
#[derive(Debug, Clone, Copy)]
pub struct WriteToken(());

impl WriteToken {
    /// A token, for this crate's own writes.
    pub(crate) fn new() -> Self {
        Self(())
    }
}

/// Reads and writes a project's kinds, items, blob cache and mime rows.
pub trait ItemStore: Send + Sync {
    /// The project's own kinds, by id; none before any is saved. A file
    /// that does not parse, or holds a kind other than the one it is named
    /// after, is skipped with a warning. They are not checked against each
    /// other here: [`crate::kind::KindCatalog::with_project`] does that.
    fn load_kinds(&self) -> Result<Vec<KindDef>, StoreError>;
    /// Write or replace a project kind, keyed by its id.
    fn write_kind(&self, kind: &KindDef, token: WriteToken) -> Result<(), StoreError>;
    /// Remove the project kind `id`; its items stay. Removing one that is
    /// not there is not an error.
    fn delete_kind(&self, id: &KindId, token: WriteToken) -> Result<(), StoreError>;
    /// The item `key`, or `None` when it has no record.
    fn load_item(&self, key: &ItemKey) -> Result<Option<ItemRecord>, StoreError>;
    /// Every item of `kind`, by id. A record that does not parse, or is
    /// not the item its file is named after, is skipped with a warning.
    fn load_items(&self, kind: &KindId) -> Result<Vec<ItemRecord>, StoreError>;
    /// Every item of every kind, by kind and then id.
    fn load_all_items(&self) -> Result<Vec<ItemRecord>, StoreError>;
    /// Write or replace an item's record, keyed by its kind and id. The
    /// record is not checked against its kind here.
    fn write_item(&self, item: &ItemRecord, token: WriteToken) -> Result<(), StoreError>;
    /// Remove the item `key`'s record; its parts' files stay. Removing one
    /// that is not there is not an error.
    fn delete_item(&self, key: &ItemKey, token: WriteToken) -> Result<(), StoreError>;
    /// Keep `bytes` in the blob cache under `sha256`, which must be their
    /// SHA-256 in lowercase hex, and say where they are. Keeping bytes the
    /// cache has already is not an error, and does not write them again.
    fn put_blob(&self, sha256: &str, bytes: &[u8]) -> Result<ProjectPath, StoreError>;
    /// The bytes the blob cache keeps under `sha256`, or `None` when it
    /// has none. Bytes that no longer hash to `sha256` are refused.
    fn load_blob(&self, sha256: &str) -> Result<Option<Vec<u8>>, StoreError>;
    /// The project's own mime rows: the `[mime_types]` table of
    /// [`MIME_TYPES_FILE`], laid out as in a Leviath config or blueprint.
    /// Empty when there is none.
    fn load_mime_rows(&self) -> Result<toml::Table, StoreError>;
    /// Replace the project's own mime rows.
    fn save_mime_rows(&self, rows: &toml::Table) -> Result<(), StoreError>;
    /// The project's root folder, when the store keeps it on disk: where
    /// parts' files are, and the mutation log.
    fn project_root(&self) -> Option<PathBuf> {
        None
    }
    /// The working copy of `key`'s asset `slot`, or `None` when it has
    /// none. Kept in the project's `local/working/` (see
    /// [`crate::working`]); a store not on disk keeps none.
    fn load_working(&self, key: &ItemKey, slot: &str) -> Result<Option<WorkingCopy>, StoreError> {
        working::load(self.project_root().as_deref(), key, slot)
    }
    /// Write the working copy of `key`'s asset `slot`, or remove it for
    /// `None`.
    fn write_working(
        &self,
        key: &ItemKey,
        slot: &str,
        copy: Option<&WorkingCopy>,
        token: WriteToken,
    ) -> Result<(), StoreError> {
        let _ = token;
        working::save(self.project_root().as_deref(), key, slot, copy)
    }
    /// The bytes of the project file `path`, or `None` when it is not
    /// there (or the store is not on disk).
    fn read_file(&self, path: &ProjectPath) -> Result<Option<Vec<u8>>, StoreError> {
        working::read_file(self.project_root().as_deref(), path)
    }
    /// Replace the project file `path` with `bytes`, atomically: a
    /// committed working copy's new version.
    fn write_file(
        &self,
        path: &ProjectPath,
        bytes: &[u8],
        token: WriteToken,
    ) -> Result<(), StoreError> {
        let _ = token;
        working::write_file(self.project_root().as_deref(), path, bytes)
    }
    /// Remove the project file `path`: what undoing a write that made it
    /// does. Removing one that is not there is not an error.
    fn remove_file(&self, path: &ProjectPath, token: WriteToken) -> Result<(), StoreError> {
        let _ = token;
        working::remove_file(self.project_root().as_deref(), path)
    }
    /// The project kind `id` as its record holds it, before the reading
    /// that [`ItemStore::load_kinds`] does (field order, dropdowns its
    /// items fit); `None` when the project has no such kind.
    fn load_kind_record(&self, id: &KindId) -> Result<Option<KindDef>, StoreError> {
        Ok(self.load_kinds()?.into_iter().find(|kind| kind.id == *id))
    }
}

/// Whether `id` is safe as a file name: ASCII letters, digits, `-` and `_`,
/// as every generated id is. Anything else (a separator, `..`) is refused.
pub fn is_record_id(id: &str) -> bool {
    !id.is_empty()
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

/// Maps an I/O error on `path` to a [`StoreError::Io`].
pub fn io(path: &Path) -> impl FnOnce(std::io::Error) -> StoreError + '_ {
    move |source| StoreError::Io {
        path: path.to_path_buf(),
        source,
    }
}

/// A [`StoreError::Invalid`] for `path`, saying `error`.
pub fn invalid(path: &Path, error: &dyn std::fmt::Display) -> StoreError {
    StoreError::Invalid {
        path: path.to_path_buf(),
        message: error.to_string().trim().to_string(),
    }
}

/// The entries of `dir` with `extension`, sorted by name; none when `dir`
/// does not exist.
pub fn list_files(dir: &Path, extension: &str) -> Result<Vec<PathBuf>, StoreError> {
    let entries = match std::fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(io(dir)(error)),
    };
    let mut paths: Vec<PathBuf> = entries
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.extension() == Some(OsStr::new(extension)))
        .collect();
    paths.sort();
    Ok(paths)
}

/// `path`'s file name without its extension.
pub fn file_stem(path: &Path) -> String {
    path.file_stem()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned()
}

/// Make sure the `.gitignore` in the state directory `dir` lists
/// [`LOCAL_IGNORE`], adding it to one from before there were local files,
/// or writing the whole file when there is none.
pub fn ignore_local(dir: &Path) -> Result<(), StoreError> {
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
