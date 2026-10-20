//! Panels' persistent state, as JSON files under `.polywright/`:
//!
//! - local (the default): `.polywright/local/pipeui/state/<panel>/<key>.json`
//! - shared: `.polywright/pipeui/state/<panel>/<key>.json`
//! - attached to a project file:
//!   `.polywright/local/pipeui/attached/<path>.d/<panel>--<key>.json`
//!   (under `.polywright/pipeui/` when shared). It follows its file's
//!   renames and is listed as orphaned once the file is gone.
//! - a panel's UI-only state (tabs, drafts):
//!   `.polywright/local/pipeui/ui/<panel>.json`
//!
//! Writes are debounced like a panel's own state ([`crate::panel_state`]):
//! the first change to a file starts a wait of [`DEBOUNCE_MS`], later ones
//! replace what is waiting, and reads see what is waiting.

use std::collections::BTreeMap;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use pipeui_core::host::{PortError, PortErrorKind, StateKey, StateStore, Storage};
use pipeui_core::path::ProjectPath;
use polywright_core::MARKER_DIR;
use polywright_core::files::write_atomic;
use polywright_core::panel::valid_panel_id;
use serde_json::Value;
use tokio::runtime::Handle;

use super::ports::port_error;

/// How long a state write waits for more changes, in milliseconds.
pub(crate) const DEBOUNCE_MS: u64 = 400;

/// What waits to be written, by file: the bytes, or `None` to remove it.
type Waiting = BTreeMap<PathBuf, Option<Vec<u8>>>;

fn lock(waiting: &Mutex<Waiting>) -> MutexGuard<'_, Waiting> {
    waiting.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Files waiting to be written once their changes settle.
#[derive(Debug)]
pub(crate) struct Debounced {
    /// What waits, shared with the jobs that write it.
    waiting: Arc<Mutex<Waiting>>,
    /// Where the waits run.
    runtime: Handle,
    /// How long a write waits, in milliseconds.
    pub(crate) wait_ms: AtomicU64,
}

impl Debounced {
    /// Writes waiting on `runtime`'s blocking pool.
    pub(crate) fn new(runtime: Handle) -> Self {
        Self {
            waiting: Arc::default(),
            runtime,
            wait_ms: AtomicU64::new(DEBOUNCE_MS),
        }
    }

    /// Write `data` to `path` (remove it for `None`) once changes settle.
    pub(crate) fn put(&self, path: PathBuf, data: Option<Vec<u8>>) {
        let first = lock(&self.waiting).insert(path.clone(), data).is_none();
        if !first {
            return;
        }
        let waiting = Arc::clone(&self.waiting);
        let wait = Duration::from_millis(self.wait_ms.load(Ordering::SeqCst));
        let runtime = self.runtime.clone();
        self.runtime.spawn(async move {
            tokio::time::sleep(wait).await;
            // Gone when a flush wrote it first.
            let data = lock(&waiting).remove(&path);
            if let Some(data) = data {
                runtime.spawn_blocking(move || apply(&path, data));
            }
        });
    }

    /// What waits to be written to `path`: `Some(None)` for a removal.
    pub(crate) fn pending(&self, path: &Path) -> Option<Option<Vec<u8>>> {
        lock(&self.waiting).get(path).cloned()
    }

    /// Write everything waiting now.
    pub(crate) fn flush(&self) {
        let waiting = std::mem::take(&mut *lock(&self.waiting));
        for (path, data) in waiting {
            apply(&path, data);
        }
    }

    /// The bytes of `path`, counting what waits: `None` when there are none.
    pub(crate) fn read(&self, path: &Path) -> Result<Option<Vec<u8>>, PortError> {
        if let Some(data) = self.pending(path) {
            return Ok(data);
        }
        match std::fs::read(path) {
            Ok(bytes) => Ok(Some(bytes)),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(error) => Err(port_error(&error)),
        }
    }
}

/// Write `data` to `path`, or remove it for `None`. A failure is logged:
/// whoever changed the state has moved on.
fn apply(path: &Path, data: Option<Vec<u8>>) {
    let result = match data {
        Some(bytes) => write_atomic(path, &bytes),
        None => match std::fs::remove_file(path) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
            other => other,
        },
    };
    if let Err(error) = result {
        let path = path.display().to_string();
        tracing::warn!(%error, %path, "a panel's state could not be written");
    }
}

/// `value` as a state file holds it: pretty JSON with a trailing newline.
fn to_bytes(value: &Value) -> Vec<u8> {
    let mut text = serde_json::to_string_pretty(value).unwrap_or_default();
    text.push('\n');
    text.into_bytes()
}

/// `bytes` read as JSON, or why not.
fn from_bytes(path: &Path, bytes: &[u8]) -> Result<Value, PortError> {
    serde_json::from_slice(bytes).map_err(|error| {
        let path = path.display();
        PortError::new(PortErrorKind::Io, format!("{path} isn't JSON: {error}"))
    })
}

/// Whether `key` can name a state file: 1-64 ASCII letters, digits, `-`,
/// `_` and `.`, not starting with `.`.
fn valid_key(key: &str) -> bool {
    (1..=64).contains(&key.len())
        && !key.starts_with('.')
        && key
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.'))
}

/// The folder `storage`'s pipeui files are kept in, relative to the root.
fn base(storage: Storage) -> PathBuf {
    let marker = Path::new(MARKER_DIR);
    match storage {
        Storage::Local => marker.join("local").join("pipeui"),
        Storage::Shared => marker.join("pipeui"),
    }
}

/// The folder of the values attached to `path`, relative to the root.
fn attached(storage: Storage, path: &str) -> PathBuf {
    base(storage).join("attached").join(format!("{path}.d"))
}

/// The panels' persistent state in the project at `root`.
#[derive(Debug)]
pub(crate) struct PolyState {
    /// The project root.
    root: PathBuf,
    /// Writes waiting for changes to settle, shared with UI state.
    writes: Arc<Debounced>,
}

impl PolyState {
    /// State in the project at `root`, written through `writes`.
    pub(crate) fn new(root: &Path, writes: Arc<Debounced>) -> Self {
        Self {
            root: root.to_path_buf(),
            writes,
        }
    }

    /// The file `key` is kept in.
    fn file(&self, key: &StateKey) -> Result<PathBuf, PortError> {
        if !valid_panel_id(&key.panel) || !valid_key(&key.key) {
            let message = format!(
                "the state key {:?} of the panel {:?} can't name a file; use letters, digits, \
                 \"-\", \"_\" and \".\"",
                key.key, key.panel
            );
            return Err(PortError::new(PortErrorKind::Invalid, message));
        }
        let relative = match &key.attach {
            None => base(key.storage)
                .join("state")
                .join(&key.panel)
                .join(format!("{}.json", key.key)),
            Some(path) => attached(key.storage, path.as_str())
                .join(format!("{}--{}.json", key.panel, key.key)),
        };
        Ok(self.root.join(relative))
    }

    /// The file of the panel `panel`'s UI-only state.
    pub(crate) fn ui_file(&self, panel: &str) -> PathBuf {
        self.root
            .join(base(Storage::Local))
            .join("ui")
            .join(format!("{panel}.json"))
    }

    /// The panel `panel`'s UI-only state, as last saved.
    pub(crate) fn load_ui(&self, panel: &str) -> Option<Value> {
        let path = self.ui_file(panel);
        let bytes = self.writes.read(&path).ok().flatten()?;
        serde_json::from_slice(&bytes).ok()
    }

    /// Save the panel `panel`'s UI-only state once changes settle.
    pub(crate) fn save_ui(&self, panel: &str, state: &Value) {
        self.writes.put(self.ui_file(panel), Some(to_bytes(state)));
    }

    /// Every value attached to a file in `dir` (relative to `storage`'s
    /// `attached/` folder `top`), whose file is gone, for `panel`.
    fn orphans_in(
        &self,
        top: &Path,
        dir: &Path,
        storage: Storage,
        panel: &str,
        out: &mut Vec<StateKey>,
    ) {
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        let prefix = format!("{panel}--");
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                self.orphans_in(top, &path, storage, panel, out);
                continue;
            }
            let name = entry.file_name().to_string_lossy().into_owned();
            let Some(key) = name
                .strip_prefix(&prefix)
                .and_then(|rest| rest.strip_suffix(".json"))
            else {
                continue;
            };
            let folder = dir.strip_prefix(top).unwrap_or(dir);
            let folder = folder.to_string_lossy().replace('\\', "/");
            let Some(file) = folder.strip_suffix(".d") else {
                continue;
            };
            let Ok(attach) = ProjectPath::new(file) else {
                continue;
            };
            if self.root.join(file).symlink_metadata().is_err() {
                out.push(StateKey {
                    panel: panel.to_owned(),
                    key: key.to_owned(),
                    attach: Some(attach),
                    storage,
                });
            }
        }
    }
}

impl StateStore for PolyState {
    fn load(&self, key: &StateKey) -> Result<Option<Value>, PortError> {
        let path = self.file(key)?;
        match self.writes.read(&path)? {
            Some(bytes) => from_bytes(&path, &bytes).map(Some),
            None => Ok(None),
        }
    }

    fn save(&self, key: &StateKey, value: &Value) -> Result<(), PortError> {
        let path = self.file(key)?;
        self.writes.put(path, Some(to_bytes(value)));
        Ok(())
    }

    fn remove(&self, key: &StateKey) -> Result<(), PortError> {
        let path = self.file(key)?;
        self.writes.put(path, None);
        Ok(())
    }

    fn rename(&self, from: &ProjectPath, to: &ProjectPath) -> Result<(), PortError> {
        // What waits under the old folder is written first, so it moves too.
        self.writes.flush();
        for storage in [Storage::Local, Storage::Shared] {
            let old = self.root.join(attached(storage, from.as_str()));
            let Ok(entries) = std::fs::read_dir(&old) else {
                continue;
            };
            let new = self.root.join(attached(storage, to.as_str()));
            std::fs::create_dir_all(&new).map_err(|e| port_error(&e))?;
            for entry in entries.flatten() {
                std::fs::rename(entry.path(), new.join(entry.file_name()))
                    .map_err(|e| port_error(&e))?;
            }
            // Empty now; a folder that isn't keeps what couldn't move.
            let _ = std::fs::remove_dir(&old);
        }
        Ok(())
    }

    fn orphans(&self, panel: &str) -> Result<Vec<StateKey>, PortError> {
        let mut out = Vec::new();
        for storage in [Storage::Local, Storage::Shared] {
            let top = self.root.join(base(storage)).join("attached");
            self.orphans_in(&top, &top, storage, panel, &mut out);
        }
        out.sort_by(|a, b| (&a.attach, &a.key).cmp(&(&b.attach, &b.key)));
        Ok(out)
    }
}

#[cfg(test)]
mod tests;
