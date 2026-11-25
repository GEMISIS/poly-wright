//! What a file measured as, kept by its content: the facts
//! [`super::facts`] gives a file, by its SHA-256 and the type it was read
//! as, so a reader that asks of the same file again (a panel's rows, read
//! again on every change) decodes it once.
//!
//! A file's facts depend on its bytes and the type they are read as and on
//! nothing else, so what is kept never goes out of date: a changed file
//! has another SHA-256 and is measured as new, and an item's values are
//! not part of the facts (the check that holds them to the item's spec
//! runs on every read, and is cheap). Facts are kept only under the hash
//! of the very bytes they were measured from, and only when measuring
//! worked: a measuring that failed (a sound's read past its time budget, a
//! video's spill that couldn't be written) may work next time.
//!
//! What is kept is shared by every reader of one project in the process
//! ([`Kept::for_root`]), as the project's bus is, and holds the facts of at
//! most [`MAX_KEPT`] files, the oldest let go first. What took decoding (a
//! sound, a video) is also kept on disk beside the project's other
//! machine-local state ([`MEASURED_DIR`]), so the next launch, or a run's
//! own process, doesn't decode it again:
//!
//! ```mermaid
//! flowchart LR
//!     A[asked: sha256, type] --> M{in memory?}
//!     M -- yes --> F[facts]
//!     M -- no --> D{on disk?}
//!     D -- yes --> F
//!     D -- no --> R[read the bytes] --> H{hash to sha256?}
//!     H -- no --> N[nothing: it changed under the read]
//!     H -- yes --> X[measure] --> F
//! ```

use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};

use leviath_core::mime::sha256_hex;
use panel_spec::contract::FileFacts;
use serde::{Deserialize, Serialize};

/// The most files whose facts one project keeps in memory.
pub const MAX_KEPT: usize = 4096;

/// Where, under the project's `.polywright/`, what took decoding is kept:
/// its name carries the format's version, so a change to what is measured
/// starts it again.
pub const MEASURED_DIR: &str = "local/measured-v1";

/// What a file measured as, or why it couldn't be.
pub type Measured = Result<FileFacts, String>;

/// How a file's bytes, of a type, are measured.
pub type Measure = dyn Fn(&[u8], &str) -> Measured + Send + Sync;

/// A file's content and the type it was read as.
type Key = (String, String);

/// What is kept in memory, and in what order it came.
#[derive(Default)]
struct Held {
    /// Each file's facts.
    facts: HashMap<Key, Arc<FileFacts>>,
    /// The keys, oldest first.
    order: VecDeque<Key>,
}

/// The facts measured of a project's files, by content.
pub struct Kept {
    /// What is kept in memory.
    held: Mutex<Held>,
    /// How many files it measured.
    measures: AtomicUsize,
    /// How it measures.
    measure: Box<Measure>,
    /// The project's `.polywright/` folder, for one kept on disk too.
    marker: Option<PathBuf>,
    /// Whether the project's `.gitignore` is known to keep `local/` out of
    /// version control: ensured once, before the first facts written to
    /// disk.
    ignored: AtomicBool,
}

impl Default for Kept {
    fn default() -> Self {
        Self {
            held: Mutex::default(),
            measures: AtomicUsize::new(0),
            measure: Box::new(super::facts),
            marker: None,
            ignored: AtomicBool::new(false),
        }
    }
}

/// What took decoding, as it is kept on disk.
#[derive(Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
enum Stored {
    /// A sound.
    Audio {
        /// How long it runs.
        seconds: f64,
        /// How many channels it has.
        channels: u32,
        /// Its sample rate.
        sample_rate: u32,
    },
    /// A clip.
    Video {
        /// Its width.
        width: u32,
        /// Its height.
        height: u32,
        /// How long it runs.
        seconds: f64,
    },
}

impl Stored {
    /// `facts` as kept on disk; `None` for facts that took no decoding.
    fn of(facts: &FileFacts) -> Option<Self> {
        match *facts {
            FileFacts::Audio {
                seconds,
                channels,
                sample_rate,
            } => Some(Self::Audio {
                seconds,
                channels,
                sample_rate,
            }),
            FileFacts::Video {
                width,
                height,
                seconds,
            } => Some(Self::Video {
                width,
                height,
                seconds,
            }),
            _ => None,
        }
    }

    /// The facts it keeps.
    fn facts(self) -> FileFacts {
        match self {
            Self::Audio {
                seconds,
                channels,
                sample_rate,
            } => FileFacts::Audio {
                seconds,
                channels,
                sample_rate,
            },
            Self::Video {
                width,
                height,
                seconds,
            } => FileFacts::Video {
                width,
                height,
                seconds,
            },
        }
    }
}

/// Whether a file of the type `mime` takes decoding to measure (a sound, a
/// video): what is kept on disk.
fn decodes(mime: &str) -> bool {
    matches!(mime.split('/').next(), Some("audio" | "video"))
}

/// The name of the file the facts of `key` are kept in.
fn file_name((sha256, mime): &Key) -> String {
    let mime: String = mime
        .chars()
        .map(|c| match c.is_ascii_alphanumeric() || c == '-' {
            true => c,
            false => '_',
        })
        .collect();
    format!("{sha256}.{mime}.json")
}

/// What each project keeps, by its root, for every reader of it in the
/// process.
static SHARED: OnceLock<Mutex<HashMap<PathBuf, Arc<Kept>>>> = OnceLock::new();

/// [`SHARED`], locked.
fn shared() -> MutexGuard<'static, HashMap<PathBuf, Arc<Kept>>> {
    SHARED
        .get_or_init(Mutex::default)
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
}

impl Kept {
    /// What the project at `root` keeps, shared by every reader of it in
    /// the process; one of its own, in memory only, for a project not on
    /// disk.
    pub fn for_root(root: Option<&Path>) -> Arc<Self> {
        let Some(root) = root else {
            return Arc::default();
        };
        let mut shared = shared();
        let kept = shared
            .entry(root.to_path_buf())
            .or_insert_with(|| Arc::new(Self::on_disk(root)));
        Arc::clone(kept)
    }

    /// Have every reader of the project at `root` in this process keep
    /// what it measures in memory alone, from now on: nothing is written
    /// to the project's `.polywright/`, and nothing kept there is read.
    /// For a tool that only looks at a project (the panel renderer), which
    /// must leave it as it found it: drawing a live run's project for an
    /// audit wrote a `local/measured-v1/` file into it for each sound.
    pub fn only_in_memory(root: &Path) {
        shared().insert(root.to_path_buf(), Arc::default());
    }

    /// A new one for the project at `root`, keeping what took decoding in
    /// its `.polywright/` ([`MEASURED_DIR`]) too, and reading what is kept
    /// there; nothing is written while the project has no `.polywright/`.
    pub fn on_disk(root: &Path) -> Self {
        Self {
            marker: Some(root.join(crate::MARKER_DIR)),
            ..Self::default()
        }
    }

    /// It, measuring with `measure` instead of [`super::facts`].
    pub fn measuring_with(
        self,
        measure: impl Fn(&[u8], &str) -> Measured + Send + Sync + 'static,
    ) -> Self {
        Self {
            measure: Box::new(measure),
            ..self
        }
    }

    /// The facts of the file whose content hashes to `sha256`, read as
    /// `mime`: as kept, else measured from the bytes `read` gives and kept.
    /// `None` when the bytes can't be read, or don't hash to `sha256` (the
    /// file changed under the read): nothing is known, and nothing kept.
    /// `Err` with why when measuring failed, kept neither.
    pub fn facts(
        &self,
        sha256: &str,
        mime: &str,
        read: Box<dyn FnOnce() -> Option<Vec<u8>> + '_>,
    ) -> Option<Measured> {
        let key = (sha256.to_owned(), mime.to_owned());
        let kept = self.lock().facts.get(&key).cloned();
        if let Some(kept) = kept {
            return Some(Ok(FileFacts::clone(&kept)));
        }
        if let Some(stored) = self.stored(&key) {
            self.keep(key, stored.clone());
            return Some(Ok(stored));
        }
        let bytes = read()?;
        if sha256_hex(&bytes) != sha256 {
            return None;
        }
        let measured = (self.measure)(&bytes, mime);
        self.measures.fetch_add(1, Ordering::Relaxed);
        if let Ok(facts) = &measured {
            self.store(&key, facts);
            self.keep(key, facts.clone());
        }
        Some(measured)
    }

    /// How many files it has measured.
    pub fn measures(&self) -> usize {
        self.measures.load(Ordering::Relaxed)
    }

    /// Keep `facts` under `key` in memory, letting the oldest go when it
    /// holds its most.
    fn keep(&self, key: Key, facts: FileFacts) {
        let mut held = self.lock();
        if held.order.len() >= MAX_KEPT
            && let Some(oldest) = held.order.pop_front()
        {
            held.facts.remove(&oldest);
        }
        held.order.push_back(key.clone());
        held.facts.insert(key, Arc::new(facts));
    }

    /// The folder what took decoding is kept in, for one on disk.
    fn dir(&self) -> Option<PathBuf> {
        self.marker.as_ref().map(|marker| marker.join(MEASURED_DIR))
    }

    /// What the file of `key` was kept on disk as: `None` for a type that
    /// takes no decoding, for none kept, or for one that doesn't read (it
    /// is measured again).
    fn stored(&self, key: &Key) -> Option<FileFacts> {
        let dir = self.dir().filter(|_| decodes(&key.1))?;
        let text = std::fs::read(dir.join(file_name(key))).ok()?;
        let stored: Stored = serde_json::from_slice(&text).ok()?;
        Some(stored.facts())
    }

    /// Keep `facts` of `key` on disk, written whole or not at all, when
    /// they took decoding and the project has its `.polywright/`, its
    /// `local/` kept out of version control first
    /// ([`crate::backend::ignore_local`], once). A write that fails, or an
    /// ignore rule that can't be written, is said in the log, and nothing
    /// more: it is a cache, and the facts stay in memory.
    fn store(&self, key: &Key, facts: &FileFacts) {
        let (Some(dir), Some(stored)) = (self.dir(), Stored::of(facts)) else {
            return;
        };
        let Some(marker) = self.marker.as_ref().filter(|marker| marker.is_dir()) else {
            return;
        };
        // Kept out of the project's version control before anything is
        // written there, by the one rule every writer of local files keeps:
        // once for this one, with no lock held over the file's work.
        if !self.ignored.load(Ordering::Acquire) {
            if let Err(error) = crate::backend::ignore_local(marker) {
                let dir = marker.display();
                tracing::warn!(
                    %error,
                    %dir,
                    "couldn't keep local files out of version control, so what a file measured as stays in memory"
                );
                return;
            }
            self.ignored.store(true, Ordering::Release);
        }
        // Facts of numbers always serialize.
        let text = serde_json::to_vec(&stored).unwrap_or_default();
        let path = dir.join(file_name(key));
        let written = std::fs::create_dir_all(&dir)
            .and_then(|()| tempfile::NamedTempFile::new_in(&dir))
            .and_then(|mut file| std::io::Write::write_all(&mut file, &text).map(|()| file))
            .and_then(|file| file.persist(&path).map(drop).map_err(|failed| failed.error));
        if let Err(error) = written {
            let dir = dir.display();
            tracing::warn!(%error, %dir, "couldn't keep what a file measured as");
        }
    }

    /// What is kept in memory, locked.
    fn lock(&self) -> MutexGuard<'_, Held> {
        self.held.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

#[cfg(test)]
mod tests;
