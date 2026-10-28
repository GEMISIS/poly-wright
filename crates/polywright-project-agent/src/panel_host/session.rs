//! Panels' view state (selections, scroll, playback, what each component
//! keeps), kept on this machine in `.polywright/local/session/<panel>.json`.
//! It is disposable and never versioned: writes are debounced on the
//! worker ([`Debounced`]) and a lost one costs only a scroll position. The
//! first change to a file starts a wait of [`DEBOUNCE_MS`], later ones
//! replace what is waiting, and reads see what is waiting.

use std::collections::BTreeMap;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use panel_spec::slice::ViewState;
use polywright_core::MARKER_DIR;
use polywright_core::files::write_atomic;
use polywright_core::panel::valid_panel_id;

use super::jobs::Jobs;

/// How long a write waits for more changes, in milliseconds.
pub(crate) const DEBOUNCE_MS: u64 = 400;

/// The session folder, relative to `.polywright/`.
pub(crate) const SESSION_DIR: &str = "local/session";

/// What waits to be written, by file.
type Waiting = BTreeMap<PathBuf, Vec<u8>>;

fn lock(waiting: &Mutex<Waiting>) -> MutexGuard<'_, Waiting> {
    waiting.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Files waiting to be written once their changes settle.
#[derive(Debug)]
pub(crate) struct Debounced {
    /// What waits, shared with the jobs that write it.
    waiting: Arc<Mutex<Waiting>>,
    /// Where the waits and the writes run.
    jobs: Jobs,
    /// How long a write waits, in milliseconds.
    pub(crate) wait_ms: AtomicU64,
}

impl Debounced {
    /// Writes waiting, run by `jobs`.
    pub(crate) fn new(jobs: Jobs) -> Self {
        Self {
            waiting: Arc::default(),
            jobs,
            wait_ms: AtomicU64::new(DEBOUNCE_MS),
        }
    }

    /// Write `data` to `path` once changes settle.
    pub(crate) fn put(&self, path: PathBuf, data: Vec<u8>) {
        let first = lock(&self.waiting).insert(path.clone(), data).is_none();
        if !first {
            return;
        }
        let waiting = Arc::clone(&self.waiting);
        let wait = Duration::from_millis(self.wait_ms.load(Ordering::SeqCst));
        let jobs = self.jobs.clone();
        self.jobs.runtime().spawn(async move {
            tokio::time::sleep(wait).await;
            // Gone when a flush wrote it first.
            let data = lock(&waiting).remove(&path);
            if let Some(data) = data {
                jobs.run("saving a panel's view state", move || apply(&path, &data));
            }
        });
    }

    /// Write everything waiting now.
    pub(crate) fn flush(&self) {
        let waiting = std::mem::take(&mut *lock(&self.waiting));
        for (path, data) in waiting {
            apply(&path, &data);
        }
    }

    /// The bytes of `path`, counting what waits: `None` when there are none.
    pub(crate) fn read(&self, path: &Path) -> io::Result<Option<Vec<u8>>> {
        if let Some(data) = lock(&self.waiting).get(path) {
            return Ok(Some(data.clone()));
        }
        match std::fs::read(path) {
            Ok(bytes) => Ok(Some(bytes)),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(error) => Err(error),
        }
    }
}

/// Write `data` to `path`. A failure is logged: whoever changed the state
/// has moved on.
fn apply(path: &Path, data: &[u8]) {
    if let Err(error) = write_atomic(path, data) {
        let path = path.display().to_string();
        tracing::warn!(%error, %path, "a panel's view state could not be written");
    }
}

/// The panels' view state in the project at `root`.
#[derive(Debug)]
pub(crate) struct Sessions {
    /// The project root.
    root: PathBuf,
    /// Writes waiting for changes to settle.
    pub(crate) writes: Debounced,
}

impl Sessions {
    /// View state in the project at `root`, written by `jobs`.
    pub(crate) fn new(root: &Path, jobs: Jobs) -> Self {
        Self {
            root: root.to_path_buf(),
            writes: Debounced::new(jobs),
        }
    }

    /// The file of the panel `panel`'s view state; `None` for an id that
    /// can't name a file.
    pub(crate) fn file(&self, panel: &str) -> Option<PathBuf> {
        valid_panel_id(panel).then(|| {
            self.root
                .join(MARKER_DIR)
                .join(SESSION_DIR)
                .join(format!("{panel}.json"))
        })
    }

    /// The panel `panel`'s view state, as last saved; `None` when there is
    /// none or it can't be read (it is disposable).
    pub(crate) fn load(&self, panel: &str) -> Option<ViewState> {
        let bytes = self.writes.read(&self.file(panel)?).ok().flatten()?;
        serde_json::from_slice(&bytes).ok()
    }

    /// Save the panel `panel`'s view state once changes settle.
    pub(crate) fn save(&self, panel: &str, state: &ViewState) {
        let Some(path) = self.file(panel) else {
            return;
        };
        // View state is maps of strings, numbers and JSON values.
        let mut text = serde_json::to_string_pretty(state).unwrap_or_default();
        text.push('\n');
        self.writes.put(path, text.into_bytes());
    }
}

#[cfg(test)]
mod tests;
