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
    /// The file.
    path: PathBuf,
    /// What it holds, in words, for the log.
    what: &'static str,
    /// Whether it may write its file: not when an unreadable one couldn't
    /// be set aside.
    writes: bool,
    /// What it holds, read from the file when the project opened.
    held: Mutex<T>,
}

impl<T: Serialize + DeserializeOwned + Default> Ledger<T> {
    /// The ledger kept in `file` (relative to `.polywright/`) of the
    /// project at `root`, holding `what`: empty when the file is missing,
    /// and when it can't be read, which is set aside.
    pub(crate) fn new(root: &Path, file: &str, what: &'static str) -> Self {
        let path = root.join(MARKER_DIR).join(file);
        let read = std::fs::read(&path).map(|bytes| serde_json::from_slice::<T>(&bytes));
        let (held, writes) = match read {
            Ok(Ok(held)) => (held, true),
            Ok(Err(error)) => (T::default(), set_aside(&path, what, &error.to_string())),
            Err(_) => (T::default(), true),
        };
        Self {
            path,
            what,
            writes,
            held: Mutex::new(held),
        }
    }

    /// What it holds, locked.
    pub(crate) fn lock(&self) -> MutexGuard<'_, T> {
        self.held.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Keep `held` in the file. One that can't be written is said in the
    /// log: what it holds still holds in memory until the app closes.
    pub(crate) fn save(&self, held: &T) {
        if !self.writes {
            tracing::warn!(what = self.what, "a ledger kept aside isn't written");
            return;
        }
        let saved = serde_json::to_vec_pretty(held)
            .map_err(std::io::Error::other)
            .and_then(|text| write_atomic(&self.path, &text));
        if let Err(error) = saved {
            tracing::warn!(%error, what = self.what, "a ledger couldn't be kept for a restart");
        }
    }
}

/// Set the unreadable ledger file at `path`, of `what`, aside, for
/// `error`: whether that was done, so the ledger may write its own.
fn set_aside(path: &Path, what: &str, error: &str) -> bool {
    let mut aside = path.as_os_str().to_owned();
    aside.push(format!(".{UNREADABLE}"));
    let moved = std::fs::rename(path, &aside);
    tracing::warn!(%error, what, aside = ?aside, set_aside = moved.is_ok(),
        "a ledger couldn't be read: it starts empty, its file set aside");
    moved.is_ok()
}

#[cfg(test)]
mod tests;
