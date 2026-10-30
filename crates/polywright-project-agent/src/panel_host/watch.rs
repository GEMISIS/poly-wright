//! File change notifications for the panel host: one recursive watch on
//! the project root ([`Hub`]), through `notify`, debounced to [`DEBOUNCE`],
//! falling back to polling PolyWright's own folders every [`POLL_EVERY`]
//! where the OS gives no notifications.
//!
//! Each batch of changes is sorted into what the host cares about
//! ([`Seen`]): panels whose spec file changed (an edit by hand, a landed
//! task, a `git pull`), the workspace's order file, items' and kinds'
//! records changed behind the store's back, which the store re-reads and
//! announces on its change bus, tasks' and agents' records (which panels
//! read as items of the core kinds), and every other project file that changed
//! (for external edits to parts; polling sees only PolyWright's own
//! folders). Changes inside `.git`, `node_modules` and the rest of
//! `.polywright/` (where view state and the log are written) go nowhere,
//! nor, outside `.polywright/`, do build output and caches ([`Noise`]:
//! `target`, `dist`, `build`, `.venv`, `__pycache__`, `.next`, and what the
//! project's `.gitignore` ignores), so a build's churn reloads no web view
//! and rereads no item. Each path is told once per batch.
//!
//! The hub is the project's one watch: anything that needs to hear that a
//! path changed takes it from [`Seen`] through the [`OnSeen`] callback it
//! is started with ([`Hub::start`]).

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use ignore::gitignore::Gitignore;
use notify::RecursiveMode;
use notify_debouncer_full::{DebounceEventResult, Debouncer, RecommendedCache, new_debouncer};
use polywright_core::MARKER_DIR;
use polywright_core::kind;
use polywright_core::panel::valid_panel_id;
use polywright_core::project_file::{self, Stamp};
use polywright_core::store::{AGENTS_DIR, ITEMS_DIR, KINDS_DIR, TASKS_DIR, WORKSPACE_FILE};

/// How long changes settle before they are delivered.
pub(crate) const DEBOUNCE: Duration = Duration::from_millis(50);

/// How often the polling fallback looks.
pub(crate) const POLL_EVERY: Duration = Duration::from_millis(1_000);

/// What a batch of changes means to the panel host.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Seen {
    /// Panels whose spec file changed.
    pub(crate) panels: BTreeSet<String>,
    /// Whether the workspace's order file changed.
    pub(crate) workspace: bool,
    /// Items' and kinds' records that changed, relative to the root.
    pub(crate) records: Vec<PathBuf>,
    /// What PolyWright keeps itself and panels read as items of the core
    /// kinds (tasks, agents) that changed, by `kind/id`.
    pub(crate) core: Vec<String>,
    /// Every other project file that changed, relative to the root,
    /// `/`-separated.
    pub(crate) files: Vec<String>,
    /// Whether it is a poll's: polling sees only PolyWright's own folders,
    /// so the parts' files are checked by their fingerprints each time
    /// (see [`polywright_context::files::fingerprint`]).
    pub(crate) polled: bool,
}

impl Seen {
    /// Whether it holds nothing.
    fn is_empty(&self) -> bool {
        *self == Self::default()
    }
}

/// Where a hub reports what it [`Seen`].
pub(crate) type OnSeen = Arc<dyn Fn(Seen) + Send + Sync>;

/// Folders whose changes go nowhere outside `.polywright/`, wherever they
/// are: build output, caches and installed packages.
pub(crate) const BUILT_IN_IGNORED: [&str; 6] =
    ["target", "dist", "build", ".venv", "__pycache__", ".next"];

/// The project's ignore file, read again when it changes.
pub(crate) const GITIGNORE: &str = ".gitignore";

/// What changes go nowhere outside `.polywright/`: the
/// [`BUILT_IN_IGNORED`] folders and what the project's `.gitignore`
/// ignores.
#[derive(Debug)]
pub(crate) struct Noise {
    /// The project's `.gitignore`, as last read (empty when it has none).
    gitignore: Gitignore,
}

impl Noise {
    /// The noise of the project at `root`.
    pub(crate) fn of(root: &Path) -> Self {
        // A project with no .gitignore (or one that can't be read) ignores
        // only the built-in folders: what was read is kept either way.
        let (gitignore, _unread) = Gitignore::new(root.join(GITIGNORE));
        Self { gitignore }
    }

    /// Whether a change of `path` (relative, `/`-separated, outside
    /// `.polywright/`) goes nowhere.
    fn ignores(&self, path: &str) -> bool {
        path.split('/').any(|part| BUILT_IN_IGNORED.contains(&part))
            || self
                .gitignore
                .matched_path_or_any_parents(path, false)
                .is_ignore()
    }
}

/// What `path` (relative to the project root, `/`-separated) is to the
/// host, added to `seen`, unless `noise` ignores it.
pub(crate) fn classify(path: &str, noise: &Noise, seen: &mut Seen) {
    let parts: Vec<&str> = path.split('/').collect();
    let git = |part: &&str| part.eq_ignore_ascii_case(".git") || *part == "node_modules";
    if parts.iter().any(git) {
        return;
    }
    if parts.first() != Some(&MARKER_DIR) {
        if !noise.ignores(path) && !seen.files.iter().any(|known| known == path) {
            seen.files.push(path.to_owned());
        }
        return;
    }
    match parts.as_slice() {
        [_, file] if *file == WORKSPACE_FILE => seen.workspace = true,
        [_, dir, ..] if *dir == ITEMS_DIR || *dir == KINDS_DIR => {
            let record = PathBuf::from(path);
            if !seen.records.contains(&record) {
                seen.records.push(record);
            }
        }
        [_, dir, file] if *dir == TASKS_DIR || *dir == AGENTS_DIR => {
            let (kind, ext) = match *dir == TASKS_DIR {
                true => (kind::TASK, ".json"),
                false => (kind::AGENT, ".toml"),
            };
            if let Some(id) = file.strip_suffix(ext) {
                let key = format!("{kind}/{id}");
                if !seen.core.contains(&key) {
                    seen.core.push(key);
                }
            }
        }
        [_, "panels", file] | [_, "local", "panels", file] => {
            let id = file.strip_suffix(".yaml").unwrap_or_default();
            if valid_panel_id(id) {
                seen.panels.insert(id.to_owned());
            }
        }
        _ => {}
    }
}

/// `path` relative to `root`, `/`-separated; `None` outside it.
fn relative(root: &Path, path: &Path) -> Option<String> {
    let rest = path.strip_prefix(root).ok()?;
    let text = rest.to_string_lossy().replace('\\', "/");
    (!text.is_empty()).then_some(text)
}

/// What the hub's notification and polling threads share.
struct Shared {
    /// The project root, as the OS names it.
    root: PathBuf,
    /// Where what was seen goes.
    on_seen: OnSeen,
    /// Cleared when the hub stops.
    live: AtomicBool,
    /// What goes nowhere.
    noise: Mutex<Noise>,
}

impl Shared {
    /// Sort the changed `paths` (relative to the root) out and deliver them.
    fn deliver(&self, paths: Vec<String>, polled: bool) {
        if !self.live.load(Ordering::SeqCst) {
            return;
        }
        let mut noise = self.noise.lock().unwrap_or_else(PoisonError::into_inner);
        if paths.iter().any(|path| path == GITIGNORE) {
            *noise = Noise::of(&self.root);
        }
        let mut seen = Seen {
            polled,
            ..Seen::default()
        };
        for path in &paths {
            classify(path, &noise, &mut seen);
        }
        drop(noise);
        if !seen.is_empty() {
            (self.on_seen)(seen);
        }
    }
}

/// The debouncer's handler: what the OS's notifications said, delivered
/// through `shared`.
fn handler(shared: Arc<Shared>) -> impl FnMut(DebounceEventResult) + Send + 'static {
    move |result| notified(&shared, result)
}

/// What the OS's notifications said.
fn notified(shared: &Shared, result: DebounceEventResult) {
    match result {
        Ok(events) => {
            let paths = events
                .iter()
                .flat_map(|event| event.event.paths.iter())
                .filter_map(|path| relative(&shared.root, path));
            shared.deliver(paths.collect::<Vec<_>>(), false);
        }
        Err(errors) => tracing::debug!(?errors, "file notifications failed"),
    }
}

/// The project's one watch.
pub(crate) struct Hub {
    /// What the threads share.
    shared: Arc<Shared>,
    /// The OS notifications, while they run.
    debouncer: Mutex<Option<Debouncer<notify::RecommendedWatcher, RecommendedCache>>>,
}

impl Hub {
    /// Watch the project at `root`, reporting to `on_seen`: by polling
    /// every `poll` when it is given, otherwise by the OS's notifications,
    /// or by polling every [`POLL_EVERY`] where they can't start.
    pub(crate) fn start(root: &Path, on_seen: OnSeen, poll: Option<Duration>) -> Arc<Self> {
        let root = dunce::canonicalize(root).unwrap_or_else(|_| root.to_path_buf());
        let shared = Arc::new(Shared {
            noise: Mutex::new(Noise::of(&root)),
            root,
            on_seen,
            live: AtomicBool::new(true),
        });
        let hub = Arc::new(Self {
            shared,
            debouncer: Mutex::new(None),
        });
        let every = match poll {
            Some(every) => every,
            None => match hub.notify() {
                Ok(()) => return hub,
                Err(why) => {
                    tracing::info!(%why, "no file notifications here; panels poll instead");
                    POLL_EVERY
                }
            },
        };
        poll_loop(Arc::clone(&hub.shared), every);
        hub
    }

    /// Start the OS notifications.
    fn notify(&self) -> Result<(), String> {
        let handler = handler(Arc::clone(&self.shared));
        let root = &self.shared.root;
        let started = new_debouncer(DEBOUNCE, None, handler).and_then(|mut debouncer| {
            debouncer.watch(root, RecursiveMode::Recursive)?;
            Ok(debouncer)
        });
        let debouncer = started.map_err(|e| e.to_string())?;
        *self
            .debouncer
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = Some(debouncer);
        Ok(())
    }

    /// Stop watching: no more deliveries.
    pub(crate) fn stop(&self) {
        self.shared.live.store(false, Ordering::SeqCst);
        self.debouncer
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take();
    }
}

/// Every file polling looks at, with its stamp: the panels' spec files,
/// items', kinds', tasks' and agents' records, and the workspace's order
/// file.
fn polled(root: &Path) -> BTreeMap<String, Stamp> {
    let mut paths = vec![format!("{MARKER_DIR}/{WORKSPACE_FILE}")];
    for dir in [
        "panels",
        "local/panels",
        ITEMS_DIR,
        KINDS_DIR,
        TASKS_DIR,
        AGENTS_DIR,
    ] {
        let prefix = format!("{MARKER_DIR}/{dir}");
        walk(&root.join(&prefix), &prefix, &mut paths);
    }
    paths
        .into_iter()
        .map(|path| {
            let stamp = project_file::stamp(root, &path);
            (path, stamp)
        })
        .filter(|(_, stamp)| stamp.is_some())
        .collect()
}

/// Every file under `dir`, as `/`-separated paths after `prefix`.
fn walk(dir: &Path, prefix: &str, out: &mut Vec<String>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = format!("{prefix}/{}", entry.file_name().to_string_lossy());
        match entry.path().is_dir() {
            true => walk(&entry.path(), &path, out),
            false => out.push(path),
        }
    }
}

/// The paths that changed from `before` to `after`.
fn diff(before: &BTreeMap<String, Stamp>, after: &BTreeMap<String, Stamp>) -> Vec<String> {
    let changed = after
        .iter()
        .filter(|(path, stamp)| before.get(*path) != Some(stamp))
        .map(|(path, _)| path.clone());
    let gone = before
        .keys()
        .filter(|path| !after.contains_key(*path))
        .cloned();
    changed.chain(gone).collect()
}

/// Poll `shared`'s files every `every` until the hub stops.
fn poll_loop(shared: Arc<Shared>, every: Duration) {
    let mut seen = polled(&shared.root);
    let poll = move || {
        while shared.live.load(Ordering::SeqCst) {
            std::thread::sleep(every);
            let now = polled(&shared.root);
            shared.deliver(diff(&seen, &now), true);
            seen = now;
        }
    };
    std::thread::Builder::new()
        .name("panels-poll".to_owned())
        .spawn(poll)
        .expect("the OS refused to start the panels' polling thread");
}

#[cfg(test)]
mod tests;
