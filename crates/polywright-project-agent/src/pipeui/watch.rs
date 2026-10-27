//! File change notifications for pipeui: one recursive watch on the
//! project root ([`Hub`]), through `notify`, debounced to [`DEBOUNCE`] with
//! renames stitched into one event (so attached state follows its file),
//! falling back to polling the project's stamps every [`POLL_EVERY`] where
//! the OS gives no notifications.
//!
//! Each batch of changes goes three ways: to the panels' watches whose
//! globs match ([`Watcher`]); as the project files that changed, for web
//! surfaces' live reload; and as the panels whose file or folder changed
//! (or `workspace.toml`), so the driver reloads them. Items' records
//! (`.polywright/items/`) go only to PolyWright's own watches
//! ([`HubWatcher::watch_owned`], the `items` sources'). Changes inside
//! `.git`, `node_modules` and the rest of `.polywright/` (where panel
//! state is written) go nowhere.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use notify::event::{ModifyKind, RenameMode};
use notify::{EventKind, RecursiveMode};
use notify_debouncer_full::{
    DebounceEventResult, DebouncedEvent, Debouncer, RecommendedCache, new_debouncer,
};
use pipeui_core::host::{ChangeKind, ChangeSink, FileChange, PortError, Subscription, Watcher};
use pipeui_core::path::{ProjectPath, glob_matches};
use polywright_core::panel::{self, PanelStorage, valid_panel_id};
use polywright_core::project_file::{self, Stamp};
use polywright_core::store::ITEMS_DIR;

use super::ports::host_owned;

/// How long changes settle before they are delivered.
pub(crate) const DEBOUNCE: Duration = Duration::from_millis(50);

/// How often the polling fallback looks.
pub(crate) const POLL_EVERY: Duration = Duration::from_millis(1_000);

/// What a batch of changes means beyond the panels' own watches.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Seen {
    /// Project files that changed, for web surfaces' live reload.
    pub(crate) files: Vec<String>,
    /// Panels whose file or folder changed.
    pub(crate) panels: BTreeSet<String>,
    /// Whether `.polywright/workspace.toml` changed.
    pub(crate) workspace: bool,
}

/// Where a hub reports what it [`Seen`].
pub(crate) type OnSeen = Arc<dyn Fn(Seen) + Send + Sync>;

/// What one path is to the hub.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Class {
    /// Nothing anyone watches.
    Ignored,
    /// A panel's file or folder.
    Panel(String),
    /// The workspace's order and acceptance.
    Workspace,
    /// An item's record, which only PolyWright's own watches see.
    Item,
    /// A project file.
    File,
}

/// What `path` (relative to the project root) is to the hub.
fn classify(path: &str) -> Class {
    let parts: Vec<&str> = path.split('/').collect();
    if parts
        .iter()
        .any(|part| part.eq_ignore_ascii_case(".git") || *part == "node_modules")
    {
        return Class::Ignored;
    }
    if !host_owned(path) {
        return Class::File;
    }
    let file = match parts.as_slice() {
        [_, "workspace.toml"] => return Class::Workspace,
        [_, ITEMS_DIR, _, _] => return Class::Item,
        [_, "panels", file, ..] | [_, "local", "panels", file, ..] => *file,
        _ => return Class::Ignored,
    };
    let id = file.strip_suffix(".json").unwrap_or(file);
    match valid_panel_id(id) {
        true => Class::Panel(id.to_owned()),
        false => Class::Ignored,
    }
}

/// One change, by project path, before it is sorted out.
type Raw = (String, RawKind);

/// How a path changed.
#[derive(Debug, Clone, PartialEq, Eq)]
enum RawKind {
    /// It appeared.
    Created,
    /// Its content changed.
    Modified,
    /// It went away.
    Removed,
    /// It moved here from this path.
    Renamed(String),
}

/// `path` relative to `root`, `/`-separated; `None` outside it.
fn relative(root: &Path, path: &Path) -> Option<String> {
    let rest = path.strip_prefix(root).ok()?;
    let text = rest.to_string_lossy().replace('\\', "/");
    (!text.is_empty()).then_some(text)
}

/// The changes `events` describe, under `root`. A path an event names
/// without saying how it changed is created or modified when `exists` says
/// it is there, removed otherwise.
fn changes(root: &Path, events: &[DebouncedEvent], exists: &dyn Fn(&Path) -> bool) -> Vec<Raw> {
    let mut out = Vec::new();
    for event in events {
        let paths = &event.event.paths;
        let kind = event.event.kind;
        if let (EventKind::Modify(ModifyKind::Name(RenameMode::Both)), [from, to]) =
            (kind, paths.as_slice())
        {
            match (relative(root, from), relative(root, to)) {
                (Some(from), Some(to)) => out.push((to, RawKind::Renamed(from))),
                (None, Some(to)) => out.push((to, RawKind::Created)),
                (Some(from), None) => out.push((from, RawKind::Removed)),
                (None, None) => {}
            }
            continue;
        }
        for path in paths {
            let Some(at) = relative(root, path) else {
                continue;
            };
            let raw = match kind {
                EventKind::Access(_) => continue,
                EventKind::Create(_) => RawKind::Created,
                EventKind::Remove(_) => RawKind::Removed,
                EventKind::Modify(ModifyKind::Name(_)) if exists(path) => RawKind::Created,
                _ if exists(path) => RawKind::Modified,
                _ => RawKind::Removed,
            };
            out.push((at, raw));
        }
    }
    out
}

/// One panel watch.
struct Sub {
    /// What it watches.
    globs: Vec<String>,
    /// Where its changes go.
    sink: ChangeSink,
    /// Whether it is PolyWright's own (an `items` source's), which also
    /// sees items' records; a panel's never does.
    owned: bool,
}

/// What the hub's notification and polling threads share.
struct Shared {
    /// The project root, as the OS names it.
    root: PathBuf,
    /// The panels' watches, by id.
    subs: Mutex<BTreeMap<u64, Sub>>,
    /// The next watch's id.
    next: AtomicU64,
    /// Where what was seen goes.
    on_seen: OnSeen,
    /// Cleared when the hub stops.
    live: AtomicBool,
}

impl Shared {
    fn subs(&self) -> MutexGuard<'_, BTreeMap<u64, Sub>> {
        self.subs.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Sort `raw` out and deliver it.
    fn deliver(&self, raw: Vec<Raw>) {
        if raw.is_empty() || !self.live.load(Ordering::SeqCst) {
            return;
        }
        let mut seen = Seen::default();
        let mut changes = Vec::new();
        for (path, kind) in raw {
            let from = match &kind {
                RawKind::Renamed(from) => Some(from.clone()),
                _ => None,
            };
            for at in [Some(&path), from.as_ref()].into_iter().flatten() {
                match classify(at) {
                    Class::Panel(id) => {
                        seen.panels.insert(id);
                    }
                    Class::Workspace => seen.workspace = true,
                    Class::Ignored | Class::Item | Class::File => {}
                }
            }
            let item = classify(&path) == Class::Item;
            if !item && classify(&path) != Class::File {
                continue;
            }
            let Ok(project_path) = ProjectPath::new(&path) else {
                continue;
            };
            let kind = match kind {
                RawKind::Created => ChangeKind::Created,
                RawKind::Modified => ChangeKind::Modified,
                RawKind::Removed => ChangeKind::Removed,
                RawKind::Renamed(from) => match ProjectPath::new(&from) {
                    Ok(from) => ChangeKind::Renamed { from },
                    Err(_) => ChangeKind::Created,
                },
            };
            if !item {
                seen.files.push(path);
            }
            let change = FileChange {
                path: project_path,
                kind,
            };
            changes.push((change, item));
        }
        let deliveries: Vec<(ChangeSink, Vec<FileChange>)> = self
            .subs()
            .values()
            .filter_map(|sub| {
                let mine: Vec<FileChange> = changes
                    .iter()
                    .filter(|(change, item)| (sub.owned || !item) && watched(&sub.globs, change))
                    .map(|(change, _)| change.clone())
                    .collect();
                (!mine.is_empty()).then(|| (Arc::clone(&sub.sink), mine))
            })
            .collect();
        for (sink, mine) in deliveries {
            sink(mine);
        }
        if seen != Seen::default() {
            (self.on_seen)(seen);
        }
    }
}

/// Whether a watch of `globs` cares about `change`: its file, or where it
/// moved from, matches.
fn watched(globs: &[String], change: &FileChange) -> bool {
    let matches = |path: &str| globs.iter().any(|glob| glob_matches(glob, path));
    matches(change.path.as_str())
        || matches!(&change.kind, ChangeKind::Renamed { from } if matches(from.as_str()))
}

/// What the OS's notifications said.
fn notified(shared: &Shared, result: DebounceEventResult) {
    match result {
        Ok(events) => {
            let exists = |path: &Path| path.symlink_metadata().is_ok();
            shared.deliver(changes(&shared.root, &events, &exists));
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
            root,
            subs: Mutex::default(),
            next: AtomicU64::new(0),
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
                    tracing::info!(%why, "no file notifications here; pipeui polls instead");
                    POLL_EVERY
                }
            },
        };
        poll_loop(Arc::clone(&hub.shared), every);
        hub
    }

    /// Start the OS notifications.
    fn notify(&self) -> Result<(), String> {
        let shared = Arc::clone(&self.shared);
        let handler = move |result: DebounceEventResult| notified(&shared, result);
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

    /// A [`Watcher`] port over this hub.
    pub(crate) fn watcher(self: &Arc<Self>) -> HubWatcher {
        HubWatcher(Arc::clone(&self.shared))
    }
}

/// Every file polling looks at: the project's files (as the OS's
/// notifications would name them: the ones panels watch, and the pictures
/// and web files the window cares about), the panels' own files and
/// folders, and items' records.
fn polled(shared: &Shared) -> BTreeMap<String, Stamp> {
    let root = &shared.root;
    let mut files = Vec::new();
    super::ports::walk(root, "", &mut files);
    let mut paths: Vec<String> = files.into_iter().map(|file| file.path).collect();
    let panels = [PanelStorage::Committed, PanelStorage::Local]
        .map(|storage| panel::panels_dir(Path::new(""), storage));
    let items = Path::new(polywright_core::MARKER_DIR).join(ITEMS_DIR);
    for dir in panels.into_iter().chain([items]) {
        let prefix = format!("{}/", dir.to_string_lossy().replace('\\', "/"));
        let mut found = Vec::new();
        super::ports::walk(&root.join(&dir), &prefix, &mut found);
        paths.extend(found.into_iter().map(|file| file.path));
    }
    paths.push(format!("{}/workspace.toml", polywright_core::MARKER_DIR));
    paths
        .into_iter()
        .map(|path| {
            let stamp = project_file::stamp(root, &path);
            (path, stamp)
        })
        .filter(|(_, stamp)| stamp.is_some())
        .collect()
}

/// The changes from `before` to `after`.
fn diff(before: &BTreeMap<String, Stamp>, after: &BTreeMap<String, Stamp>) -> Vec<Raw> {
    let mut out = Vec::new();
    for (path, stamp) in after {
        match before.get(path) {
            None => out.push((path.clone(), RawKind::Created)),
            Some(old) if old != stamp => out.push((path.clone(), RawKind::Modified)),
            Some(_) => {}
        }
    }
    for path in before.keys().filter(|path| !after.contains_key(*path)) {
        out.push((path.clone(), RawKind::Removed));
    }
    out
}

/// Poll `shared`'s files every `every` until the hub stops.
fn poll_loop(shared: Arc<Shared>, every: Duration) {
    let mut seen = polled(&shared);
    let poll = move || {
        while shared.live.load(Ordering::SeqCst) {
            std::thread::sleep(every);
            let now = polled(&shared);
            shared.deliver(diff(&seen, &now));
            seen = now;
        }
    };
    std::thread::Builder::new()
        .name("pipeui-poll".to_owned())
        .spawn(poll)
        .expect("the OS refused to start pipeui's polling thread");
}

/// The [`Watcher`] port: panels' watches on the project's hub.
#[derive(Clone)]
pub(crate) struct HubWatcher(Arc<Shared>);

/// One panel watch's handle.
struct Watch {
    /// The hub.
    shared: Arc<Shared>,
    /// The watch.
    id: u64,
}

impl Subscription for Watch {
    fn cancel(&self) {
        self.shared.subs().remove(&self.id);
    }
}

impl HubWatcher {
    /// Deliver changes to files matching any of `globs` to `sink`, whose
    /// changes also take in items' records when it is `owned`.
    fn add(&self, globs: &[String], sink: ChangeSink, owned: bool) -> Box<dyn Subscription> {
        let id = self.0.next.fetch_add(1, Ordering::SeqCst);
        let sub = Sub {
            globs: globs.to_vec(),
            sink,
            owned,
        };
        self.0.subs().insert(id, sub);
        Box::new(Watch {
            shared: Arc::clone(&self.0),
            id,
        })
    }

    /// A watch of PolyWright's own, like a panel's but also seeing items'
    /// records (`.polywright/items/<kind>/<id>.yaml`), which a panel's
    /// never does: for the `items` sources.
    pub(crate) fn watch_owned(&self, globs: &[String], sink: ChangeSink) -> Box<dyn Subscription> {
        self.add(globs, sink, true)
    }
}

impl Watcher for HubWatcher {
    fn watch(
        &self,
        globs: &[String],
        sink: ChangeSink,
    ) -> Result<Box<dyn Subscription>, PortError> {
        Ok(self.add(globs, sink, false))
    }
}

#[cfg(test)]
mod tests;
