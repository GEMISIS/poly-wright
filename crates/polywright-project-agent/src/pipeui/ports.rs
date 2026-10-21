//! The pipeui host ports over PolyWright's fenced file access: project
//! files ([`PolyFs`]) behind the runtime [`Fence`], the blocking pool the
//! driver hands its jobs to ([`BlockingSpawner`]), and live app views,
//! not hosted yet ([`NoSurfaces`]).

use std::collections::BTreeMap;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError, RwLock};
use std::time::UNIX_EPOCH;

use pipeui_core::compile::{Compiled, NodeKind};
use pipeui_core::doc::{Sink, Source};
use pipeui_core::engine::RunId;
use pipeui_core::host::{
    Base, FileSystem, PortError, PortErrorKind, Spawner, SurfaceHost, SurfaceRequest, SurfaceSink,
    WriteError,
};
use pipeui_core::mime::Mime;
use pipeui_core::path::{ProjectPath, declares, glob_matches};
use pipeui_core::payload::{ContentHash, MAX_COLLECT, Payload};
use pipeui_core::wellknown::FileRef;
use polywright_core::files::write_atomic;
use polywright_core::{MARKER_DIR, project_file};
use tokio::runtime::Handle;

/// Folders a listing never enters: version control, dependencies, and
/// PolyWright's own state.
const SKIPPED: [&str; 3] = [".git", "node_modules", MARKER_DIR];

/// Whether `path` is in a folder PolyWright keeps for itself (its state in
/// `.polywright/`, in any letter case), which no panel reads or writes.
pub(crate) fn host_owned(path: &str) -> bool {
    path.split('/')
        .next()
        .is_some_and(|first| first.eq_ignore_ascii_case(MARKER_DIR))
}

/// The files panels declare: what they may read (their `file` and `files`
/// sources, and their file sinks, whose conflicts show the file) and what
/// they may write (the file sinks of accepted panels).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Declared {
    /// Paths and globs panels read.
    pub(crate) reads: Vec<String>,
    /// Paths panels write.
    pub(crate) writes: Vec<String>,
}

impl Declared {
    /// Add what `compiled` declares; its sinks write only when `live` (an
    /// accepted panel), since a preview never writes.
    pub(crate) fn add(&mut self, compiled: &Compiled, live: bool) {
        for node in compiled.nodes.values() {
            match &node.kind {
                NodeKind::Source(Source::File { path, .. }) => {
                    self.reads.push(path.as_str().to_owned());
                }
                NodeKind::Source(Source::Files { globs }) => self.reads.extend(globs.clone()),
                NodeKind::Sink(Sink::File { path, .. }) => {
                    self.reads.push(path.as_str().to_owned());
                    if live {
                        self.writes.push(path.as_str().to_owned());
                    }
                }
                _ => {}
            }
        }
    }
}

/// The runtime fence: a panel reads only files a running panel declares as
/// a source, writes only files an accepted panel declares as a file sink,
/// and never touches `.git` or `.polywright/`.
#[derive(Debug, Default)]
pub(crate) struct Fence {
    /// What the running panels declare.
    declared: RwLock<Declared>,
}

impl Fence {
    /// Replace what the running panels declare.
    pub(crate) fn set(&self, declared: Declared) {
        *self
            .declared
            .write()
            .unwrap_or_else(PoisonError::into_inner) = declared;
    }

    /// Whether a panel may read `path`.
    pub(crate) fn may_read(&self, path: &str) -> bool {
        let declared = self.declared.read().unwrap_or_else(PoisonError::into_inner);
        !host_owned(path) && declares(&declared.reads, path)
    }

    /// Whether a panel may write `path`.
    pub(crate) fn may_write(&self, path: &str) -> bool {
        let declared = self.declared.read().unwrap_or_else(PoisonError::into_inner);
        !host_owned(path) && declares(&declared.writes, path)
    }
}

/// `error` as a port error.
pub(crate) fn port_error(error: &io::Error) -> PortError {
    let kind = match error.kind() {
        io::ErrorKind::NotFound => PortErrorKind::NotFound,
        io::ErrorKind::PermissionDenied => PortErrorKind::Denied,
        _ => PortErrorKind::Io,
    };
    PortError::new(kind, error.to_string())
}

/// A refusal of `path`: not declared by a running panel, or PolyWright's.
fn denied(path: &str, what: &str) -> PortError {
    let message = match host_owned(path) {
        true => format!("{path} is in {MARKER_DIR}/, which belongs to PolyWright"),
        false => format!("no running panel declares {path} as a file it {what}"),
    };
    PortError::new(PortErrorKind::Denied, message)
}

/// Where `path` is written in the project at `root`, following links: its
/// real path when it is there, otherwise the path under the deepest folder
/// of it that is there. Refused when a link leads outside the project, into
/// `.git` or into PolyWright's own folder, or the file is a dangling link.
pub(crate) fn target(root: &Path, path: &str) -> Result<PathBuf, String> {
    let real_root =
        dunce::canonicalize(root).map_err(|e| format!("the project can't be read: {e}"))?;
    let mut existing = path;
    let mut rest = Vec::new();
    loop {
        if root.join(existing).symlink_metadata().is_ok() {
            let real = project_file::contained(root, existing)?;
            // A link may lead into .polywright/, which the path itself
            // does not name.
            let inside = real.strip_prefix(&real_root).unwrap_or(&real);
            if host_owned(&inside.to_string_lossy().replace('\\', "/")) {
                return Err(format!(
                    "{path} leads into {MARKER_DIR}/, which belongs to PolyWright"
                ));
            }
            return Ok(rest.iter().rev().fold(real, |at, part| at.join(part)));
        }
        match existing.rsplit_once('/') {
            Some((up, name)) => {
                rest.push(name);
                existing = up;
            }
            None => {
                rest.push(existing);
                return Ok(rest.iter().rev().fold(real_root, |at, part| at.join(part)));
            }
        }
    }
}

/// Every file under `dir` (skipping [`SKIPPED`] folders and folders it
/// can't read), as `/`-separated paths after `prefix`, with their sizes
/// and modification times.
pub(crate) fn walk(dir: &Path, prefix: &str, out: &mut Vec<FileRef>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    let entries = entries
        .flatten()
        .filter_map(|entry| entry.metadata().ok().map(|meta| (entry, meta)));
    for (entry, meta) in entries {
        let name = entry.file_name().to_string_lossy().into_owned();
        let path = format!("{prefix}{name}");
        if meta.is_dir() {
            if !SKIPPED.iter().any(|skip| name.eq_ignore_ascii_case(skip)) {
                walk(&entry.path(), &format!("{path}/"), out);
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
}

/// The files under `root` matching any of `globs`, sorted by path.
pub(crate) fn matching(root: &Path, globs: &[String]) -> Vec<FileRef> {
    let mut all = Vec::new();
    walk(root, "", &mut all);
    all.retain(|file| globs.iter().any(|glob| glob_matches(glob, &file.path)));
    all.sort_by(|a, b| a.path.cmp(&b.path));
    all
}

/// The project's files, as panels see them through the [`Fence`].
#[derive(Debug)]
pub(crate) struct PolyFs {
    /// The project root.
    root: PathBuf,
    /// What the running panels declare.
    fence: Arc<Fence>,
    /// Held across a write's check and the write, so two of this
    /// project's writes never interleave between them.
    writing: Mutex<()>,
}

impl PolyFs {
    /// Files in the project at `root`, behind `fence`.
    pub(crate) fn new(root: &Path, fence: Arc<Fence>) -> Self {
        Self {
            root: root.to_path_buf(),
            fence,
            writing: Mutex::new(()),
        }
    }
}

impl FileSystem for PolyFs {
    fn read(&self, path: &ProjectPath) -> Result<Option<Arc<[u8]>>, PortError> {
        let path = path.as_str();
        if !self.fence.may_read(path) {
            return Err(denied(path, "reads"));
        }
        target(&self.root, path).map_err(|why| PortError::new(PortErrorKind::Denied, why))?;
        project_file::read_bytes(&self.root, path, MAX_COLLECT as u64)
            .map(|bytes| bytes.map(Arc::from))
            .map_err(|why| PortError::new(PortErrorKind::Io, why))
    }

    fn write(
        &self,
        path: &ProjectPath,
        data: &[u8],
        base: Base,
    ) -> Result<ContentHash, WriteError> {
        let path = path.as_str();
        if !self.fence.may_write(path) {
            return Err(WriteError::Port(denied(path, "writes")));
        }
        let at = target(&self.root, path)
            .map_err(|why| WriteError::Port(PortError::new(PortErrorKind::Denied, why)))?;
        let _writing = self.writing.lock().unwrap_or_else(PoisonError::into_inner);
        let current = match std::fs::read(&at) {
            Ok(bytes) => Some(ContentHash::of(&bytes)),
            Err(error) if error.kind() == io::ErrorKind::NotFound => None,
            Err(error) => return Err(WriteError::Port(port_error(&error))),
        };
        let fits = match base {
            Base::Any => true,
            Base::Absent => current.is_none(),
            Base::Hash(hash) => current == Some(hash),
        };
        if !fits {
            return Err(WriteError::Conflict { current });
        }
        write_atomic(&at, data)
            .map(|()| ContentHash::of(data))
            .map_err(|error| WriteError::Port(port_error(&error)))
    }

    fn list(&self, globs: &[String]) -> Result<Vec<FileRef>, PortError> {
        let mut files = matching(&self.root, globs);
        files.retain(|file| self.fence.may_read(&file.path));
        Ok(files)
    }
}

/// Runs the driver's blocking jobs on the service's blocking pool.
#[derive(Debug, Clone)]
pub(crate) struct BlockingSpawner {
    /// The service's runtime.
    pub(crate) runtime: Handle,
}

impl Spawner for BlockingSpawner {
    fn spawn(&self, name: &str, job: Box<dyn FnOnce() + Send>) {
        tracing::trace!(name, "a pipeui job starts");
        self.runtime.spawn_blocking(job);
    }
}

/// What a command with `surface` reports until PolyWright hosts live
/// views: its run starts as usual, with no view.
pub(crate) const NO_LIVE_VIEWS: &str = "live views aren't available yet";

/// Live app views, not hosted yet: every session refuses to open (the
/// command shows [`NO_LIVE_VIEWS`]), and there is nothing to send or close.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct NoSurfaces;

impl SurfaceHost for NoSurfaces {
    fn open(
        &self,
        _request: &SurfaceRequest,
        _sink: SurfaceSink,
    ) -> Result<BTreeMap<String, String>, PortError> {
        Err(PortError::new(PortErrorKind::Unsupported, NO_LIVE_VIEWS))
    }

    fn send(&self, _run: RunId, _port: &str, _payload: &Payload) {}

    fn close(&self, _run: RunId) {}
}

#[cfg(test)]
mod tests;
