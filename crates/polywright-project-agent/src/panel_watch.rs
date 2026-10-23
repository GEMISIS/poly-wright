//! Panels as the project changes: the project files each panel binds, read
//! on the worker and watched about once a second while the project is open;
//! the versions of them a running task's workspace holds, for the panel to
//! preview ("Being changed by …"); moving a panel (and the docs it binds)
//! between the project and this machine; and the list of those files
//! specialists keep current.
//!
//! The watcher is one loop on the async runtime, each look on a blocking
//! thread. It compares modification times and sizes, so a look that finds
//! nothing new reads no file, and it sends an event only for what changed:
//! [`Event::Workspace`] when the panels themselves did (a landed task, a
//! `git pull`, an edit by hand), [`Event::PanelFiles`] when a panel's files
//! did, and [`Event::PanelPending`] when a running task's versions did.
//!
//! A task's versions go as soon as the watcher hears it ended: it finished,
//! failed or was stopped, or its changes landed, were discarded or are
//! being settled. Its saved record can say otherwise for a while (it is
//! saved after the update that ends it is sent, or a late update saves it
//! again), so the watcher keeps the tasks it heard end, and while any
//! version shows, every look checks them again.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, SystemTime};

use polywright_backend::SpecialistDefinition;
use polywright_core::panel::{self, PanelStorage};
use polywright_core::panel_versions::ChangedBy;
use polywright_core::task::{FileChange, TaskDisposition, TaskRecord};
use polywright_core::worker::Event;
use polywright_core::workspace::{
    LOCAL_FILES, ViewSpec, WorkspaceManifest, moved_file, panel_file,
};
use polywright_core::{MARKER_DIR, TaskId};
use serde_json::Value;

use crate::panels::rebind;
use crate::service::{Service, no_such_view};

/// How often the watcher looks, in milliseconds.
pub(crate) const POLL_EVERY_MS: u64 = 1_000;

/// The largest file a panel shows, in bytes.
pub(crate) const MAX_FILE_BYTES: u64 = 1024 * 1024;

/// The specialist input that lists the files panels show.
pub(crate) const MAINTAINED: &str = "maintained";

/// The files a panel binds, as last read: their text, and the ones too
/// large to show with their sizes.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Files {
    /// Each file's text, by path.
    pub(crate) text: BTreeMap<String, String>,
    /// The files too large to show, by path, with their sizes in bytes.
    pub(crate) too_large: BTreeMap<String, u64>,
}

/// A file's modification time (when the system keeps one) and size, or
/// `None` when it is not there.
type Stamp = Option<(Option<SystemTime>, u64)>;

/// What the watcher knows of one panel since its last look.
#[derive(Debug, Clone)]
struct Seen {
    /// The panel's document, which says what it binds.
    doc: Value,
    /// The files it binds.
    bound: BTreeSet<String>,
    /// Their stamps, in the same order.
    stamps: Vec<Stamp>,
    /// What the UI was last sent.
    sent: Files,
}

/// A pending task's version of a panel's files, as last sent: the task's
/// title and the files.
type Version = (String, BTreeMap<String, String>);

/// What the watcher's looks keep between them.
#[derive(Debug, Default)]
struct Looks {
    /// The workspace the last look saw.
    workspace: Option<WorkspaceManifest>,
    /// Each panel, by id.
    panels: BTreeMap<String, Seen>,
    /// The pending versions sent, by panel and task.
    pending: BTreeMap<(String, TaskId), Version>,
    /// Whether a task was running at the last look, so the look after the
    /// last one ends checks the versions once more.
    running: bool,
}

/// The watcher's state, shared by the service.
#[derive(Debug, Default)]
pub(crate) struct Watch {
    /// Whether the watcher has started.
    started: AtomicBool,
    /// The watcher, once it has started: it ends once the service closes.
    watcher: Mutex<Option<tokio::task::JoinHandle<()>>>,
    /// Raised by every task update, so the next look checks the pending
    /// tasks again.
    tasks_changed: AtomicBool,
    /// The tasks heard to have ended, whatever their saved records say.
    ended: Mutex<BTreeSet<TaskId>>,
    /// The workspace the UI was last sent, by the watcher or anyone else.
    shown: Mutex<Option<WorkspaceManifest>>,
    /// What the looks keep; only a look holds it.
    looks: Mutex<Looks>,
}

impl Watch {
    /// Note what the UI is told that the watcher must know: the workspace
    /// it shows, and that a task changed.
    pub(crate) fn observe(&self, event: &Event) {
        match event {
            Event::Workspace(workspace) => *lock(&self.shown) = Some(workspace.clone()),
            Event::TaskUpdated(record) => {
                if ended(record) {
                    lock(&self.ended).insert(record.id.clone());
                }
                self.tasks_changed.store(true, Ordering::SeqCst);
            }
            _ => {}
        }
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Service {
    /// Start watching the panels' files, once: a look now, then one every
    /// [`POLL_EVERY_MS`] until PolyWright closes.
    pub(crate) fn watch_panels(self: &Arc<Self>) {
        if self.panels.started.swap(true, Ordering::SeqCst) {
            return;
        }
        let service = Arc::clone(self);
        let watcher = self.runtime.spawn(async move {
            while !service.closing.load(Ordering::SeqCst) {
                let looker = Arc::clone(&service);
                let _ = tokio::task::spawn_blocking(move || looker.look_at_panels()).await;
                let every = service.panel_poll_ms.load(Ordering::SeqCst);
                tokio::time::sleep(Duration::from_millis(every)).await;
            }
        });
        *lock(&self.panels.watcher) = Some(watcher);
    }

    /// One look: the workspace, each panel's files, and the pending tasks'
    /// versions of them, sending what changed.
    pub(crate) fn look_at_panels(&self) {
        let workspace = match self.store.load_workspace() {
            Ok(workspace) => workspace,
            Err(error) => {
                tracing::debug!(%error, "the panels' watcher could not read the workspace");
                return;
            }
        };
        let running = !self.state().tasks.is_empty();
        let mut looks = lock(&self.panels.looks);
        let shown = lock(&self.panels.shown).clone();
        if shown.as_ref() != Some(&workspace) {
            self.emit(Event::Workspace(workspace.clone()));
        }
        let mut again = looks.workspace.as_ref() != Some(&workspace);
        looks.workspace = Some(workspace.clone());
        let mut panels = BTreeMap::new();
        for view in workspace.views.iter().filter(|view| view.error.is_none()) {
            let seen = self.look_at(view, looks.panels.remove(&view.id));
            again |= seen.1;
            panels.insert(view.id.clone(), seen.0);
        }
        looks.panels = panels;
        // A running task's workspace changes without telling anyone, so
        // while one runs every look checks it, and once more after the last
        // one ends. A version shown is checked every look too, so it goes
        // even when its task's record says it ended only after the update
        // that told of it.
        let ran = std::mem::replace(&mut looks.running, running);
        let changed = self.panels.tasks_changed.swap(false, Ordering::SeqCst);
        if again | changed | running | ran | !looks.pending.is_empty() {
            self.pending_versions(&workspace, &mut looks);
        }
    }

    /// Look at `view`'s files, given what was `seen` last time, and send
    /// them when they changed. Returns what is seen now, and whether they
    /// changed.
    fn look_at(&self, view: &ViewSpec, seen: Option<Seen>) -> (Seen, bool) {
        let root = &self.project.root;
        let bound = match &seen {
            Some(seen) if seen.doc == view.doc => seen.bound.clone(),
            _ => crate::panels::bound_files(&view.doc),
        };
        let stamps: Vec<Stamp> = bound.iter().map(|path| stamp(root, path)).collect();
        let (sent, same) = match seen {
            Some(seen) => {
                let same = seen.bound == bound && seen.stamps == stamps;
                (seen.sent, same)
            }
            None => (Files::default(), false),
        };
        let files = if same {
            sent.clone()
        } else {
            read_files(root, &bound)
        };
        let changed = files != sent;
        if changed {
            self.emit(Event::PanelFiles {
                view: view.id.clone(),
                files: files.text.clone(),
                too_large: files.too_large.clone(),
            });
        }
        let seen = Seen {
            doc: view.doc.clone(),
            bound,
            stamps,
            sent: files,
        };
        (seen, changed)
    }

    /// Send each running task's version of the panels it changes or adds,
    /// when that is new, and clear the versions no task has any more.
    fn pending_versions(&self, workspace: &WorkspaceManifest, looks: &mut Looks) {
        let tasks = match self.store.load_tasks() {
            Ok(tasks) => tasks,
            Err(error) => {
                tracing::debug!(%error, "the panels' watcher could not read the tasks");
                return;
            }
        };
        let ended = lock(&self.panels.ended).clone();
        let mut now: BTreeMap<(String, TaskId), Version> = BTreeMap::new();
        let changing = tasks.iter().filter(|task| !ended.contains(&task.id));
        for task in changing.filter(|task| being_changed(task)) {
            let changed = self.workspace_changes(task, workspace);
            let local = self.local_panels(task);
            let panels = workspace
                .views
                .iter()
                .filter(|view| view.error.is_none())
                .map(|view| (view.id.clone(), Some(&view.doc)));
            let added: BTreeSet<String> = changed
                .keys()
                .filter_map(|path| added_panel(path, workspace))
                .chain(local.keys().cloned())
                .filter(|id| !workspace.views.iter().any(|view| view.id == *id))
                .collect();
            let added = added.into_iter().map(|id| (id, None));
            for (id, doc) in panels.chain(added).collect::<Vec<_>>() {
                if let Some(files) = self.task_version(task, &changed, &local, &id, doc) {
                    now.insert((id, task.id.clone()), (task.title.clone(), files));
                }
            }
        }
        for ((view, task), (title, files)) in &now {
            let key = (view.clone(), task.clone());
            if looks.pending.get(&key).map(|(_, sent)| sent) != Some(files) {
                self.emit(Event::PanelPending {
                    view: view.clone(),
                    task: task.clone(),
                    title: title.clone(),
                    files: files.clone(),
                });
            }
        }
        for ((view, task), (title, _)) in &looks.pending {
            if !now.contains_key(&(view.clone(), task.clone())) {
                self.emit(Event::PanelPending {
                    view: view.clone(),
                    task: task.clone(),
                    title: title.clone(),
                    files: BTreeMap::new(),
                });
            }
        }
        looks.pending = now;
    }

    /// What `task`'s workspace changed among the files panels show: each
    /// panel's file and the files it binds, panels the task adds, and the
    /// files those bind, each compared with the project's own copy.
    fn workspace_changes(
        &self,
        task: &TaskRecord,
        workspace: &WorkspaceManifest,
    ) -> BTreeMap<String, FileChange> {
        let mut paths = BTreeSet::new();
        for view in workspace.views.iter().filter(|view| view.error.is_none()) {
            paths.extend(crate::panels::bound_files(&view.doc));
            paths.insert(panel_file(&view.id));
        }
        let dir = panel::panels_dir(&task.workdir, PanelStorage::Committed);
        let added = std::fs::read_dir(dir).into_iter().flatten().flatten();
        for entry in added {
            let name = entry.file_name().to_string_lossy().into_owned();
            if let Some(id) = name.strip_suffix(".json") {
                let own = panel_file(id);
                let bound = read_text(&task.workdir, &own)
                    .and_then(|text| panel::from_json(&text).ok())
                    .map(|panel| crate::panels::bound_files(&panel.doc))
                    .unwrap_or_default();
                paths.insert(own);
                paths.extend(bound);
            }
        }
        paths
            .into_iter()
            .filter_map(|path| {
                let theirs =
                    resolve(&task.workdir, &path).and_then(|file| std::fs::read(file).ok());
                let ours =
                    resolve(&self.project.root, &path).and_then(|file| std::fs::read(file).ok());
                let change = match (&ours, &theirs) {
                    (ours, theirs) if ours == theirs => return None,
                    (None, _) => FileChange::Added,
                    (_, None) => FileChange::Deleted,
                    _ => FileChange::Modified,
                };
                Some((path, change))
            })
            .collect()
    }

    /// The panel `id`'s files as `task`, which changed `changed` and keeps
    /// the `local` panels on this machine, would leave them, when it changes
    /// the panel or one of them: what the task changed from its workspace,
    /// the rest from the project. The panel's own text goes under its
    /// committed file's path, wherever it is kept. `doc` is the panel's
    /// document now, or `None` for a panel the task adds.
    fn task_version(
        &self,
        task: &TaskRecord,
        changed: &BTreeMap<String, FileChange>,
        local: &BTreeMap<String, String>,
        id: &str,
        doc: Option<&Value>,
    ) -> Option<BTreeMap<String, String>> {
        let own = panel_file(id);
        let text = match changed.contains_key(&own) {
            true => read_text(&task.workdir, &own),
            false => local.get(id).cloned(),
        };
        let theirs = text
            .as_deref()
            .and_then(|text| panel::from_json(text).ok())
            .map(|panel| panel.doc);
        let bound = crate::panels::bound_files(theirs.as_ref().or(doc)?);
        if text.is_none() && !bound.iter().any(|path| changed.contains_key(path)) {
            return None;
        }
        let mut files = BTreeMap::new();
        for path in bound {
            let from = match changed.contains_key(&path) {
                true => &task.workdir,
                false => &self.project.root,
            };
            if let Some(text) = read_text(from, &path) {
                files.insert(path, text);
            }
        }
        if let Some(text) = text {
            files.insert(own, text);
        }
        Some(files)
    }

    /// MovePanel: keep the panel `id`'s file in `storage`, moving the bound
    /// `files` the user chose with it and binding them where they went.
    /// Moved files are put back when the panel cannot be saved.
    pub(crate) fn move_panel(&self, id: &str, storage: PanelStorage, files: &[String]) {
        let root = self.project.root.clone();
        let mut moved = Vec::new();
        let ids = [id.to_string()];
        let _changing = self.panel_change();
        self.before_panel_change(&ids);
        let saved = self.change_view(id, &mut |workspace| {
            let view = workspace
                .views
                .iter_mut()
                .find(|view| view.id == id)
                .ok_or_else(|| no_such_view(id))?;
            if view.error.is_some() {
                return Err(BROKEN_PANEL.to_string());
            }
            let bound = crate::panels::bound_files(&view.doc);
            let moves = plan_moves(&root, &bound, files, storage)?;
            move_files(&root, &moves)?;
            for (from, to) in &moves {
                rebind(&mut view.doc, from, to);
            }
            view.storage = storage;
            moved = moves;
            Ok(())
        });
        if saved {
            let summary = match storage {
                PanelStorage::Committed => "Moved into the project",
                PanelStorage::Local => "Moved to this machine only",
            };
            self.after_panel_change(&ids, ChangedBy::You, summary);
        } else {
            let back: Vec<(String, String)> = moved
                .into_iter()
                .rev()
                .map(|(from, to)| (to, from))
                .collect();
            // As far as it can: the refusal has told the user what failed.
            let _ = move_files(&root, &back);
        }
    }

    /// The panels `task` keeps on this machine: each local panel file in its
    /// workspace whose text the project's own copy does not have, by id.
    fn local_panels(&self, task: &TaskRecord) -> BTreeMap<String, String> {
        let dir = panel::panels_dir(&task.workdir, PanelStorage::Local);
        let names = std::fs::read_dir(dir).into_iter().flatten().flatten();
        let ids = names
            .filter_map(|entry| {
                let name = entry.file_name().to_string_lossy().into_owned();
                name.strip_suffix(".json").map(str::to_string)
            })
            .filter(|id| panel::valid_panel_id(id));
        ids.filter_map(|id| {
            let path = local_panel_file(&id);
            let theirs = read_text(&task.workdir, &path)?;
            let ours = read_text(&self.project.root, &path);
            (ours.as_deref() != Some(theirs.as_str())).then_some((id, theirs))
        })
        .collect()
    }

    /// Where new panels' files go: the project's choice, else the user's.
    pub(crate) fn panel_storage(&self) -> PanelStorage {
        self.manifest()
            .and_then(|manifest| manifest.panel_storage)
            .unwrap_or_else(|| self.user_settings().panel_storage)
    }

    /// The [`MAINTAINED`] input for a task of `definition`, when its graph
    /// takes one and a panel binds a file: each file, one per line, as
    /// `path — what it shows`.
    pub(crate) fn maintained(&self, definition: &SpecialistDefinition) -> Option<String> {
        let takes = definition.graph["inputs"]
            .as_array()
            .is_some_and(|inputs| inputs.iter().any(|input| input["name"] == MAINTAINED));
        if !takes {
            return None;
        }
        let lines: Vec<String> = self
            .maintained_files()
            .into_iter()
            .map(|(path, what)| format!("{path} — {}", what.join("; ")))
            .collect();
        (!lines.is_empty()).then(|| lines.join("\n"))
    }

    /// The files the project's working panels bind, each with the panels
    /// that show it, in words.
    pub(crate) fn maintained_files(&self) -> BTreeMap<String, Vec<String>> {
        let workspace = self.store.load_workspace().unwrap_or_default();
        let mut shown: BTreeMap<String, Vec<String>> = BTreeMap::new();
        for view in workspace.views.iter().filter(|view| view.error.is_none()) {
            let what = match view.description.trim() {
                "" => format!("the {} panel", view.title),
                description => format!("the {} panel: {description}", view.title),
            };
            for path in crate::panels::bound_files(&view.doc) {
                shown.entry(path).or_default().push(what.clone());
            }
        }
        shown
    }
}

/// Why a panel whose file is broken does not move.
pub(crate) const BROKEN_PANEL: &str =
    "This panel's file has an error. Fix it, or ask the Project Agent to, before moving the panel.";

/// Whether `task` is working on the project in its workspace now: running,
/// with nothing done with its changes yet, and not the conflict resolver,
/// whose workspace only settles files.
fn being_changed(task: &TaskRecord) -> bool {
    !ended(task) && task.resolves.is_none()
}

/// Whether `task` has ended: it succeeded, failed or was stopped, or its
/// changes landed, were discarded, undone or are being settled.
fn ended(task: &TaskRecord) -> bool {
    task.status.is_terminal() || task.disposition != TaskDisposition::Pending
}

/// The id of the panel a task adds with the file `path`, unless the
/// workspace has it already or the task deletes it.
fn added_panel(path: &str, workspace: &WorkspaceManifest) -> Option<String> {
    let name = path
        .strip_prefix(MARKER_DIR)?
        .strip_prefix("/panels/")?
        .strip_suffix(".json")?;
    let new = panel::valid_panel_id(name) && !workspace.views.iter().any(|view| view.id == name);
    new.then(|| name.to_string())
}

/// A local panel's file, relative to the project root.
fn local_panel_file(id: &str) -> String {
    format!("{LOCAL_FILES}panels/{id}.json")
}

/// `path`, relative to `root`, when it names a file inside it: plain names
/// only, no `..` and nothing absolute.
fn resolve(root: &Path, path: &str) -> Option<PathBuf> {
    let relative = Path::new(path);
    relative
        .components()
        .all(|part| matches!(part, Component::Normal(_)))
        .then(|| root.join(relative))
}

/// The modification time and size of `path` under `root`.
fn stamp(root: &Path, path: &str) -> Stamp {
    let metadata = std::fs::metadata(resolve(root, path)?).ok()?;
    Some((metadata.modified().ok(), metadata.len()))
}

/// What reading `path` under `root` came to.
enum Text {
    /// Its text.
    Read(String),
    /// It is too large to show; its size.
    TooLarge(u64),
}

/// Read `path` under `root`: `None` when it is not a file that can be read.
fn read(root: &Path, path: &str) -> Option<Text> {
    let file = resolve(root, path)?;
    let metadata = std::fs::metadata(&file)
        .ok()
        .filter(|meta| meta.is_file())?;
    if metadata.len() > MAX_FILE_BYTES {
        return Some(Text::TooLarge(metadata.len()));
    }
    let bytes = std::fs::read(&file).ok();
    bytes.map(|bytes| Text::Read(String::from_utf8_lossy(&bytes).into_owned()))
}

/// The text of `path` under `root`, when it can be shown.
fn read_text(root: &Path, path: &str) -> Option<String> {
    match read(root, path)? {
        Text::Read(text) => Some(text),
        Text::TooLarge(_) => None,
    }
}

/// Read every file of `paths` under `root`.
pub(crate) fn read_files(root: &Path, paths: &BTreeSet<String>) -> Files {
    let mut files = Files::default();
    for path in paths {
        match read(root, path) {
            Some(Text::Read(text)) => {
                files.text.insert(path.clone(), text);
            }
            Some(Text::TooLarge(size)) => {
                files.too_large.insert(path.clone(), size);
            }
            None => {}
        }
    }
    files
}

/// Where each of `files` goes with a panel moving to `storage`: each must be
/// one the panel binds (`bound`), one that moves, and there, and its new
/// place free.
fn plan_moves(
    root: &Path,
    bound: &BTreeSet<String>,
    files: &[String],
    storage: PanelStorage,
) -> Result<Vec<(String, String)>, String> {
    let mut moves = Vec::new();
    for file in files {
        if !bound.contains(file) {
            return Err(format!("{file} isn't one of this panel's files."));
        }
        let to = moved_file(file, storage).ok_or_else(|| {
            format!("{file} stays where it is: only files under docs/ or .polywright/ move with a panel.")
        })?;
        let source = resolve(root, file).filter(|path| path.is_file());
        if source.is_none() {
            return Err(format!("{file} isn't there to move."));
        }
        if resolve(root, &to).is_none_or(|path| path.exists()) {
            return Err(format!("{to} is there already. Move or remove it first."));
        }
        moves.push((file.clone(), to));
    }
    Ok(moves)
}

/// Move each file of `moves` under `root`, making folders as needed. When
/// one cannot move, the ones moved before it go back, and the error says
/// which.
fn move_files(root: &Path, moves: &[(String, String)]) -> Result<(), String> {
    for (done, (from, to)) in moves.iter().enumerate() {
        let target = root.join(to);
        let moved = std::fs::create_dir_all(target.parent().unwrap_or(root))
            .and_then(|()| std::fs::rename(root.join(from), &target));
        if let Err(error) = moved {
            for (back_from, back_to) in moves.iter().take(done).rev() {
                let _ = std::fs::rename(root.join(back_to), root.join(back_from));
            }
            return Err(format!("Couldn't move {from}: {error}."));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests;
