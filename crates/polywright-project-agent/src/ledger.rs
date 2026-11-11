//! A small ledger PolyWright keeps for one project in `.polywright/local/`:
//! what waits on the user or on a task, read once when the project opens
//! and written whole on every change, so it outlives a restart. The
//! repairs under way ([`crate::mend::Repairs`]), the duplicate cards
//! ([`crate::place::Duplicates`]) and the panel requests waiting on kinds
//! ([`crate::kinds_first::Routes`]) each keep one.
//!
//! A file that is there but can't be read as the ledger (changed by hand,
//! cut short, from another build) is never taken for an empty one and
//! written over: it is said in the log and set aside beside it, as
//! `<file>.unreadable`, and the ledger starts empty. When even that can't
//! be done, the ledger never writes, so the file stays as it was.

use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};

use polywright_core::MARKER_DIR;
use polywright_core::files::write_atomic;
use serde::Serialize;
use serde::de::DeserializeOwned;

/// What an unreadable ledger's file is set aside as, after its name.
pub(crate) const UNREADABLE: &str = "unreadable";

/// A ledger of `T`, kept in memory and in its file.
#[derive(Debug)]
pub(crate) struct Ledger<T> {
    /// Its file.
    file: LedgerFile,
    /// What it holds, read from the file when the project opened.
    held: Mutex<T>,
}

impl<T: Serialize + DeserializeOwned + Default> Ledger<T> {
    /// The ledger kept in `file` (relative to `.polywright/`) of the
    /// project at `root`, holding `what`: empty when the file is missing,
    /// and when it can't be read, which is set aside.
    pub(crate) fn new(root: &Path, file: &str, what: &'static str) -> Self {
        let fits = |bytes: &[u8]| serde_json::from_slice::<T>(bytes).is_ok();
        let (file, bytes) = LedgerFile::open(root.join(MARKER_DIR).join(file), what, &fits);
        let held = bytes.and_then(|bytes| serde_json::from_slice(&bytes).ok());
        Self {
            file,
            held: Mutex::new(held.unwrap_or_default()),
        }
    }

    /// What it holds, locked.
    pub(crate) fn lock(&self) -> MutexGuard<'_, T> {
        self.held.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Whether its file was there but could not be read, so what it held
    /// is not known: it starts empty all the same.
    pub(crate) fn unread(&self) -> bool {
        self.file.unread
    }

    /// Keep `held` in the file. One that can't be written is said in the
    /// log: what it holds still holds in memory until the app closes.
    pub(crate) fn save(&self, held: &T) {
        self.file.write(serde_json::to_vec_pretty(held).ok());
    }
}

/// A ledger's file.
#[derive(Debug)]
struct LedgerFile {
    /// Where it is.
    path: PathBuf,
    /// What it holds, in words, for the log.
    what: &'static str,
    /// Whether it may be written: not when an unreadable one couldn't be
    /// set aside.
    writes: bool,
    /// Whether it was there but could not be read, so it starts empty.
    unread: bool,
}

impl LedgerFile {
    /// The file at `path`, holding `what`, and its bytes when they `fit`
    /// the ledger; bytes that don't are set aside.
    fn open(
        path: PathBuf,
        what: &'static str,
        fits: &dyn Fn(&[u8]) -> bool,
    ) -> (Self, Option<Vec<u8>>) {
        let (bytes, writes, unread) = match std::fs::read(&path) {
            Ok(bytes) if fits(&bytes) => (Some(bytes), true, false),
            Ok(_) => (None, set_aside(&path, what), true),
            Err(_) => (None, true, false),
        };
        let file = Self {
            path,
            what,
            writes,
            unread,
        };
        (file, bytes)
    }

    /// Write `text`, the ledger as JSON, when it could be made and the
    /// file may be written; say in the log when not.
    fn write(&self, text: Option<Vec<u8>>) {
        let what = self.what;
        let written = match (self.writes, text) {
            (true, Some(text)) => {
                write_atomic(&self.path, &text).map_err(|error| error.to_string())
            }
            (true, None) => Err("it couldn't be written as JSON".to_string()),
            (false, _) => Err("its unreadable file couldn't be set aside".to_string()),
        };
        if let Err(error) = written {
            tracing::warn!(%error, what, "a ledger couldn't be kept for a restart");
        }
    }
}

/// Set the unreadable ledger file at `path`, of `what`, aside: whether
/// that was done, so the ledger may write its own.
fn set_aside(path: &Path, what: &str) -> bool {
    let mut aside = path.as_os_str().to_owned();
    aside.push(format!(".{UNREADABLE}"));
    let moved = std::fs::rename(path, &aside).is_ok();
    tracing::warn!(
        what,
        moved,
        "a ledger couldn't be read: it starts empty, its file set aside"
    );
    moved
}

#[cfg(test)]
mod tests;
