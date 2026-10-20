//! Real host ports over std, for standalone hosts (`std-ports` feature):
//! a [`StdFs`] rooted at a project folder (atomic writes, hash bases), a
//! polling [`PollingWatcher`], a [`JsonStateStore`] over JSON files, a
//! [`SystemClock`], a [`ThreadSpawner`], and a [`StdRunner`] that starts
//! commands through a host-supplied factory. A host with its own fencing,
//! watcher or process policy (PolyWright) implements the [`crate::host`]
//! traits itself instead.

mod runner;
mod state;

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

pub use runner::{CommandFactory, StdRunner};
pub use state::JsonStateStore;

use crate::host::{
    Base, ChangeKind, ChangeSink, Clock, FileChange, FileSystem, PortError, PortErrorKind, Spawner,
    Subscription, Watcher, WriteError,
};
use crate::mime::Mime;
use crate::path::{ProjectPath, glob_matches};
use crate::payload::ContentHash;
use crate::wellknown::FileRef;

/// Folders a listing never enters.
const SKIPPED: [&str; 2] = [".git", "node_modules"];

/// `error` as a port error.
pub(crate) fn port_error(error: &io::Error) -> PortError {
    let kind = match error.kind() {
        io::ErrorKind::NotFound => PortErrorKind::NotFound,
        io::ErrorKind::PermissionDenied => PortErrorKind::Denied,
        _ => PortErrorKind::Io,
    };
    PortError::new(kind, error.to_string())
}

/// Read `path`: `None` when it doesn't exist.
pub(crate) fn read_file(path: &Path) -> Result<Option<Vec<u8>>, PortError> {
    match fs::read(path) {
        Ok(data) => Ok(Some(data)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(port_error(&error)),
    }
}

/// Write `data` to `target` atomically: into a temporary file beside it,
/// then renamed over it. Creates the folders on the way.
pub(crate) fn write_atomic(target: &Path, data: &[u8]) -> Result<(), PortError> {
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let dir = target.parent().unwrap_or(Path::new("."));
    let name = target.file_name().unwrap_or_default().to_string_lossy();
    let unique = COUNTER.fetch_add(1, Ordering::Relaxed);
    let temp = dir.join(format!(".{name}.{}-{unique}.tmp", std::process::id()));
    fs::create_dir_all(dir)
        .and_then(|()| fs::write(&temp, data))
        .and_then(|()| fs::rename(&temp, target))
        .map_err(|error| {
            let _ = fs::remove_file(&temp);
            port_error(&error)
        })
}

/// Every file under `dir` (skipping [`SKIPPED`] folders, and folders it
/// can't read), as `/`-separated paths after `prefix`, with their sizes and
/// modification times.
fn walk(dir: &Path, prefix: &str, out: &mut Vec<FileRef>) -> io::Result<()> {
    let entries = fs::read_dir(dir)?
        .flatten()
        .filter_map(|entry| entry.metadata().ok().map(|meta| (entry, meta)));
    for (entry, meta) in entries {
        let name = entry.file_name().to_string_lossy().into_owned();
        let path = format!("{prefix}{name}");
        if meta.is_dir() {
            if !SKIPPED.contains(&name.as_str()) {
                let _ = walk(&entry.path(), &format!("{path}/"), out);
            }
            continue;
        }
        let modified = meta
            .modified()
            .ok()
            .and_then(|at| at.duration_since(UNIX_EPOCH).ok())
            .map(|since| since.as_millis() as u64);
        out.push(FileRef {
            mime: Some(Mime::for_path(&path).to_string()),
            path,
            size: Some(meta.len()),
            modified_ms: modified,
            ..FileRef::default()
        });
    }
    Ok(())
}

/// The files under `root` matching any of `globs`, sorted by path.
fn matching(root: &Path, globs: &[String]) -> io::Result<Vec<FileRef>> {
    let mut all = Vec::new();
    walk(root, "", &mut all)?;
    all.retain(|file| globs.iter().any(|glob| glob_matches(glob, &file.path)));
    all.sort_by(|a, b| a.path.cmp(&b.path));
    Ok(all)
}

// ── Files ────────────────────────────────────────────────────────────────────

/// A project's files on disk, under one root. It checks no fence of its
/// own beyond the project path rules the engine already applied.
#[derive(Debug, Clone)]
pub struct StdFs {
    /// The project root.
    root: PathBuf,
}

impl StdFs {
    /// Files under `root`.
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }

    /// Where `path` is on disk.
    fn at(&self, path: &ProjectPath) -> PathBuf {
        self.root.join(path.as_str())
    }
}

impl FileSystem for StdFs {
    fn read(&self, path: &ProjectPath) -> Result<Option<Arc<[u8]>>, PortError> {
        Ok(read_file(&self.at(path))?.map(Arc::from))
    }

    fn write(
        &self,
        path: &ProjectPath,
        data: &[u8],
        base: Base,
    ) -> Result<ContentHash, WriteError> {
        let target = self.at(path);
        let current = read_file(&target)
            .map_err(WriteError::Port)?
            .map(|data| ContentHash::of(&data));
        let fits = match base {
            Base::Any => true,
            Base::Absent => current.is_none(),
            Base::Hash(hash) => current == Some(hash),
        };
        if !fits {
            return Err(WriteError::Conflict { current });
        }
        write_atomic(&target, data)
            .map(|()| ContentHash::of(data))
            .map_err(WriteError::Port)
    }

    fn list(&self, globs: &[String]) -> Result<Vec<FileRef>, PortError> {
        matching(&self.root, globs).map_err(|e| port_error(&e))
    }
}

// ── Watching ─────────────────────────────────────────────────────────────────

/// What a poll saw: each matching file's path and content hash.
type Seen = Vec<(String, ContentHash)>;

/// A watcher that rescans its globs every interval and reports what was
/// created, modified or removed (a rename shows as a removal and a
/// creation). One thread per watch.
#[derive(Debug, Clone)]
pub struct PollingWatcher {
    /// The project root.
    root: PathBuf,
    /// The time between scans.
    interval: Duration,
}

impl PollingWatcher {
    /// Watch files under `root`, scanning every `interval`.
    pub fn new(root: impl Into<PathBuf>, interval: Duration) -> Self {
        Self {
            root: root.into(),
            interval,
        }
    }
}

/// Every file under `root` matching `globs`, with its content's hash (a
/// file that can't be read is skipped).
fn scan(root: &Path, globs: &[String]) -> Seen {
    matching(root, globs)
        .unwrap_or_default()
        .into_iter()
        .filter_map(|file| {
            let data = fs::read(root.join(&file.path)).ok();
            data.map(|data| (file.path, ContentHash::of(&data)))
        })
        .collect()
}

/// The changes from `before` to `after` (both sorted by path).
fn diff(before: &Seen, after: &Seen) -> Vec<FileChange> {
    let find = |seen: &Seen, path: &str| seen.iter().find(|(p, _)| p == path).map(|(_, h)| *h);
    let mut changes = Vec::new();
    for (path, hash) in after {
        let kind = match find(before, path) {
            None => ChangeKind::Created,
            Some(old) if old != *hash => ChangeKind::Modified,
            Some(_) => continue,
        };
        changes.push((path.clone(), kind));
    }
    for (path, _) in before {
        if find(after, path).is_none() {
            changes.push((path.clone(), ChangeKind::Removed));
        }
    }
    changes
        .into_iter()
        .filter_map(|(path, kind)| {
            let path = ProjectPath::new(&path).ok();
            path.map(|path| FileChange { path, kind })
        })
        .collect()
}

/// A watch's handle: clearing the flag ends its thread at its next scan.
struct Polling(Arc<AtomicBool>);

impl Subscription for Polling {
    fn cancel(&self) {
        self.0.store(false, Ordering::SeqCst);
    }
}

impl Watcher for PollingWatcher {
    fn watch(
        &self,
        globs: &[String],
        sink: ChangeSink,
    ) -> Result<Box<dyn Subscription>, PortError> {
        let live = Arc::new(AtomicBool::new(true));
        let (root, globs, interval) = (self.root.clone(), globs.to_vec(), self.interval);
        let mut seen = scan(&root, &globs);
        let running = live.clone();
        std::thread::Builder::new()
            .name("pipeui-watch".to_owned())
            .spawn(move || {
                while running.load(Ordering::SeqCst) {
                    std::thread::sleep(interval);
                    let now = scan(&root, &globs);
                    let changes = diff(&seen, &now);
                    seen = now;
                    if !changes.is_empty() {
                        sink(changes);
                    }
                }
            })
            .expect("the OS starts a watch thread");
        Ok(Box::new(Polling(live)))
    }
}

// ── Time and threads ─────────────────────────────────────────────────────────

/// The system's clocks.
#[derive(Debug, Clone, Copy)]
pub struct SystemClock {
    /// What monotonic time counts from.
    origin: Instant,
}

impl SystemClock {
    /// A clock whose monotonic time starts now.
    pub fn new() -> Self {
        Self {
            origin: Instant::now(),
        }
    }
}

impl Default for SystemClock {
    fn default() -> Self {
        Self::new()
    }
}

impl Clock for SystemClock {
    fn now_ms(&self) -> u64 {
        self.origin.elapsed().as_millis() as u64
    }

    fn wall_ms(&self) -> u64 {
        let since = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default();
        since.as_millis() as u64
    }
}

/// Runs each job on a new named thread.
#[derive(Debug, Clone, Copy, Default)]
pub struct ThreadSpawner;

impl Spawner for ThreadSpawner {
    fn spawn(&self, name: &str, job: Box<dyn FnOnce() + Send>) {
        std::thread::Builder::new()
            .name(name.to_owned())
            .spawn(job)
            .expect("the OS starts a worker thread");
    }
}

#[cfg(test)]
mod tests;
