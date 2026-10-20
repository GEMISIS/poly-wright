//! The generated workspace: each view's spec, its local data copy and the
//! tree drawn from it with the project files it binds, and the versions of
//! those files that running tasks are leaving in their workspaces, which a
//! view can preview in place of its own.
//!
//! A task's versions go as soon as the shell hears the task ended, and a
//! preview of one returns to the view's own version, noting "Updated by"
//! the task when its changes land. The user can dismiss a view's pill for
//! the session, until a task changes the view again.

use std::collections::{BTreeMap, BTreeSet};

use polywright_a2ui::{Node, Surface};
use polywright_core::TaskId;
use polywright_core::panel::{self, PanelStorage};
use polywright_core::task::{TaskDisposition, TaskRecord, TaskStatus};
use polywright_core::workspace::{ViewSpec, WorkspaceManifest, panel_file};

use crate::a2ui_bridge::{self, EditValue};

/// No files: what a view that binds none, or whose files have not been
/// read yet, draws with.
static NO_FILES: BTreeMap<String, String> = BTreeMap::new();

/// A view that drew: its data and its tree.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Drawn {
    /// The validated view with the local copy of its data.
    pub(crate) surface: Surface,
    /// The tree drawn from it.
    pub(crate) tree: Node,
    /// Why the last edit could not be written, if it could not.
    pub(crate) edit_error: Option<String>,
}

/// One generated view.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct GeneratedView {
    /// The view as the workspace stores it.
    pub(crate) spec: ViewSpec,
    /// What to draw, or why it cannot be drawn: its file is broken, or its
    /// document is not a valid view.
    pub(crate) drawn: Result<Drawn, String>,
}

impl GeneratedView {
    /// Validate `spec` and draw it with the bound `files`.
    pub(crate) fn new(spec: ViewSpec, files: &BTreeMap<String, String>) -> Self {
        let drawn = match &spec.error {
            Some(error) => Err(error.clone()),
            None => a2ui_bridge::build(&spec, files).map(|(surface, tree)| Drawn {
                surface,
                tree,
                edit_error: None,
            }),
        };
        Self { spec, drawn }
    }
}

/// The project files a view binds, as the worker last read them.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct ViewFiles {
    /// Each file's text, by path.
    pub(crate) text: BTreeMap<String, String>,
    /// The files too large to show, by path, with their sizes in bytes.
    pub(crate) too_large: BTreeMap<String, u64>,
}

/// A running task's version of a view's files, in its workspace.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct TaskVersion {
    /// The task.
    pub(crate) task: TaskId,
    /// Its title, such as "Add auth".
    pub(crate) title: String,
    /// The view's files as the task would leave them, with the view's own
    /// file when the task changes it.
    pub(crate) files: BTreeMap<String, String>,
}

/// A view showing a task's version in place of its own.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Preview {
    /// The task.
    pub(crate) task: TaskId,
    /// The view as the task's version draws it.
    pub(crate) view: GeneratedView,
    /// The files it draws with.
    pub(crate) files: BTreeMap<String, String>,
}

/// What the shell knows about the generated workspace.
#[derive(Debug, Default)]
pub(crate) struct Workspace {
    /// The views, in display order.
    pub(crate) views: Vec<GeneratedView>,
    /// Whether the workspace was asked for and has not arrived.
    pub(crate) loading: bool,
    /// Views the user accepted, removed or moved, until the workspace
    /// changes.
    pub(crate) pending: BTreeSet<String>,
    /// The last action each view sent to the Project Agent.
    pub(crate) sent_actions: BTreeMap<String, String>,
    /// Why the last command about a view was refused, until the user sends
    /// another about it.
    pub(crate) refusals: BTreeMap<String, String>,
    /// Views whose content changed since the user last looked at them.
    pub(crate) changed: BTreeSet<String>,
    /// Views new to the workspace since the user last looked at them:
    /// landed by a task, or arrived from the project's files.
    pub(crate) fresh: BTreeSet<String>,
    /// The project files each view binds, by view id.
    pub(crate) files: BTreeMap<String, ViewFiles>,
    /// The versions running tasks are leaving, by view id, in the order
    /// they arrived. A view a task adds has versions before it is in the
    /// workspace.
    pub(crate) versions: BTreeMap<String, Vec<TaskVersion>>,
    /// The views previewing a task's version, by view id.
    pub(crate) previews: BTreeMap<String, Preview>,
    /// The tasks the shell knows have ended, each with whether it
    /// succeeded: their versions never show.
    pub(crate) ended: BTreeMap<TaskId, bool>,
    /// The versions whose pill the user dismissed, by view and task, as
    /// they were then: a newer version shows again.
    pub(crate) dismissed: BTreeMap<(String, TaskId), BTreeMap<String, String>>,
    /// The views a finished task's preview returned to their own version:
    /// the task's title, and when, for "Updated by".
    pub(crate) updated_by: BTreeMap<String, (String, f64)>,
    /// The views whose preview ended with its version before its task was
    /// heard to end: the task and its title.
    left: BTreeMap<String, (TaskId, String)>,
    /// Whether a workspace has arrived before, so views new in a later one
    /// count as changed.
    seen: bool,
}

impl Workspace {
    /// The view `id`, if the workspace has it.
    pub(crate) fn get(&self, id: &str) -> Option<&GeneratedView> {
        self.views.iter().find(|view| view.spec.id == id)
    }

    /// What the view `id` draws: the task's version it previews, else its
    /// own.
    pub(crate) fn shown(&self, id: &str) -> Option<&GeneratedView> {
        match self.previews.get(id) {
            Some(preview) => Some(&preview.view),
            None => self.get(id),
        }
    }

    /// The text of the files the view `id` binds.
    fn text(&self, id: &str) -> &BTreeMap<String, String> {
        self.files.get(id).map_or(&NO_FILES, |files| &files.text)
    }

    /// The workspace arrived. A view whose spec is unchanged keeps its local
    /// data, so edits survive a reload. A view new since the last workspace
    /// is marked new, and one whose content changed (not just renamed, moved
    /// or kept) is marked changed, until the user looks at it. Previews
    /// follow the views they preview.
    pub(crate) fn loaded(&mut self, manifest: WorkspaceManifest) {
        let mut old = std::mem::take(&mut self.views);
        for spec in &manifest.views {
            let before = old.iter().find(|view| view.spec.id == spec.id);
            match before {
                None if self.seen => {
                    self.fresh.insert(spec.id.clone());
                }
                Some(view) if view.spec.a2ui != spec.a2ui => {
                    self.changed.insert(spec.id.clone());
                }
                _ => {}
            }
        }
        let shown = |id: &String| manifest.views.iter().any(|spec| &spec.id == id);
        self.changed.retain(shown);
        self.fresh.retain(shown);
        self.files
            .retain(|id, _| manifest.views.iter().any(|spec| &spec.id == id));
        self.seen = true;
        let mut views = Vec::with_capacity(manifest.views.len());
        for spec in manifest.views {
            views.push(match old.iter().position(|view| view.spec == spec) {
                Some(index) => old.swap_remove(index),
                None => {
                    let files = self.text(&spec.id);
                    GeneratedView::new(spec, files)
                }
            });
        }
        self.views = views;
        self.loading = false;
        self.pending.clear();
        let previewed: Vec<(String, TaskId)> = self
            .previews
            .iter()
            .map(|(id, preview)| (id.clone(), preview.task.clone()))
            .collect();
        for (id, task) in previewed {
            self.preview(&id, &task);
        }
    }

    /// A task landed the panels `views`: they are new until the user looks
    /// at them.
    pub(crate) fn arrived(&mut self, views: &[String]) {
        self.fresh.extend(views.iter().cloned());
    }

    /// The worker read the files the view `id` binds: draw it again with
    /// them, from its document, as a change of its content.
    pub(crate) fn files_read(
        &mut self,
        id: String,
        text: BTreeMap<String, String>,
        too_large: BTreeMap<String, u64>,
    ) {
        if let Some(view) = self.views.iter_mut().find(|view| view.spec.id == id) {
            *view = GeneratedView::new(view.spec.clone(), &text);
        }
        self.files.insert(id, ViewFiles { text, too_large });
    }

    /// A running task's version of the view `id`'s files: kept, or with no
    /// `files`, gone (the task ended). A task known to have ended keeps
    /// none. A preview of it shows the new version, or ends; a dismissed
    /// pill shows again when the version is new.
    pub(crate) fn task_version(
        &mut self,
        id: String,
        task: TaskId,
        title: String,
        files: BTreeMap<String, String>,
    ) {
        let files = match self.ended.contains_key(&task) {
            true => BTreeMap::new(),
            false => files,
        };
        let key = (id.clone(), task.clone());
        if self.dismissed.get(&key).is_some_and(|seen| *seen != files) {
            self.dismissed.remove(&key);
        }
        let versions = self.versions.entry(id.clone()).or_default();
        versions.retain(|version| version.task != task);
        let gone = files.is_empty();
        if !gone {
            versions.push(TaskVersion {
                task: task.clone(),
                title: title.clone(),
                files,
            });
        }
        if versions.is_empty() {
            self.versions.remove(&id);
        }
        if self
            .previews
            .get(&id)
            .is_some_and(|preview| preview.task == task)
        {
            self.preview(&id, &task);
            if gone {
                self.left.insert(id, (task, title));
            }
        }
    }

    /// The versions of the view `id` its pill shows: not dismissed, and of
    /// tasks not known to have ended.
    pub(crate) fn pills(&self, id: &str) -> Vec<&TaskVersion> {
        let versions = self.versions.get(id).into_iter().flatten();
        versions
            .filter(|version| !self.ended.contains_key(&version.task))
            .filter(|version| {
                let key = (id.to_string(), version.task.clone());
                self.dismissed.get(&key) != Some(&version.files)
            })
            .collect()
    }

    /// Dismiss the view `id`'s pill, until a task changes the view again,
    /// and end its preview of one of them.
    pub(crate) fn dismiss(&mut self, id: &str) {
        let shown: Vec<(TaskId, BTreeMap<String, String>)> = self
            .pills(id)
            .into_iter()
            .map(|version| (version.task.clone(), version.files.clone()))
            .collect();
        for (task, files) in shown {
            if self
                .previews
                .get(id)
                .is_some_and(|preview| preview.task == task)
            {
                self.previews.remove(id);
            }
            self.dismissed.insert((id.to_string(), task), files);
        }
    }

    /// `record` changed, at `now`: once it has ended, its versions go, and
    /// a view previewing one shows its own again, "Updated by" the task
    /// when it succeeded.
    pub(crate) fn task_changed(&mut self, record: &TaskRecord, now: f64) {
        let ended = record.status.is_terminal() || record.disposition != TaskDisposition::Pending;
        if !ended || self.ended.contains_key(&record.id) {
            return;
        }
        let succeeded = record.status == TaskStatus::Succeeded;
        self.ended.insert(record.id.clone(), succeeded);
        let task = &record.id;
        for versions in self.versions.values_mut() {
            versions.retain(|version| &version.task != task);
        }
        self.versions.retain(|_, versions| !versions.is_empty());
        self.dismissed.retain(|(_, dismissed), _| dismissed != task);
        let previewed = self
            .previews
            .iter()
            .filter(|(_, preview)| &preview.task == task);
        let left = self.left.iter().filter(|(_, (left, _))| left == task);
        let returned: Vec<String> = (previewed.map(|(id, _)| id.clone()))
            .chain(left.map(|(id, _)| id.clone()))
            .collect();
        self.previews.retain(|_, preview| &preview.task != task);
        self.left.retain(|_, (left, _)| left != task);
        if succeeded {
            for id in returned {
                self.updated_by.insert(id, (record.title.clone(), now));
            }
        }
    }

    /// Show the version `task` would leave of the view `id`, in its place:
    /// the task's own panel file when it changes it, else the view's, drawn
    /// with the task's files. Without that version, the view shows its own.
    pub(crate) fn preview(&mut self, id: &str, task: &TaskId) {
        let version = self
            .versions
            .get(id)
            .and_then(|versions| versions.iter().find(|version| &version.task == task));
        let shown = version.and_then(|version| {
            let view = self.drawn_from(id, version)?;
            Some(Preview {
                task: task.clone(),
                view,
                files: version.files.clone(),
            })
        });
        match shown {
            Some(preview) => self.previews.insert(id.to_string(), preview),
            None => self.previews.remove(id),
        };
    }

    /// Show the view `id`'s own version again.
    pub(crate) fn back_to_current(&mut self, id: &str) {
        self.previews.remove(id);
        self.left.remove(id);
    }

    /// The view `id` as `version` draws it, kept where the view is kept; a
    /// view the task adds is drawn from its file alone.
    fn drawn_from(&self, id: &str, version: &TaskVersion) -> Option<GeneratedView> {
        let current = self.get(id).map(|view| &view.spec);
        let (accepted, storage) = current.map_or((true, PanelStorage::Committed), |spec| {
            (spec.accepted, spec.storage)
        });
        let spec = match version.files.get(&panel_file(id)) {
            Some(text) => match panel::from_json(text) {
                Ok(panel) => ViewSpec::from_panel(panel, storage, accepted),
                Err(error) => ViewSpec::broken(id, storage, &error, accepted),
            },
            None => current?.clone(),
        };
        Some(GeneratedView::new(spec, &version.files))
    }

    /// Write `value` at `path` in the data of what the view `id` shows, or
    /// in `file`, its own state file, and draw it again. Returns the file's
    /// new text to write back, when it changed one.
    pub(crate) fn apply_edit(
        &mut self,
        id: &str,
        file: Option<&str>,
        path: &str,
        value: EditValue,
    ) -> Option<String> {
        if let Some(file) = file {
            return self.edit_file(id, file, path, value);
        }
        let (view, files) = match self.previews.get_mut(id) {
            Some(preview) => (Some(&mut preview.view), &preview.files),
            None => (
                self.views.iter_mut().find(|view| view.spec.id == id),
                self.files.get(id).map_or(&NO_FILES, |files| &files.text),
            ),
        };
        if let Some(drawn) = view.and_then(|view| view.drawn.as_mut().ok()) {
            match a2ui_bridge::edit(&mut drawn.surface, path, value, files) {
                Ok(tree) => {
                    drawn.tree = tree;
                    drawn.edit_error = None;
                }
                Err(message) => drawn.edit_error = Some(message),
            }
        }
        None
    }

    /// Write `value` at `pointer` in `file`, the view `id`'s own state file,
    /// as it shows now (not a preview), and draw it again. Returns the
    /// file's new text. A file outside the view's own folder is refused.
    fn edit_file(
        &mut self,
        id: &str,
        file: &str,
        pointer: &str,
        value: EditValue,
    ) -> Option<String> {
        let view = self.views.iter_mut().find(|view| view.spec.id == id)?;
        let drawn = view.drawn.as_mut().ok()?;
        if !polywright_a2ui::web::is_panel_state(file, id) {
            drawn.edit_error = Some(format!(
                "A panel writes back only JSON in its own folder, .polywright/panels/{id}/; \
                 {file} isn't."
            ));
            return None;
        }
        let files = &mut self.files.entry(id.to_owned()).or_default().text;
        match a2ui_bridge::edit_file(&drawn.surface, file, pointer, value, files) {
            Ok((tree, text)) => {
                drawn.tree = tree;
                drawn.edit_error = None;
                Some(text)
            }
            Err(message) => {
                drawn.edit_error = Some(message);
                None
            }
        }
    }

    /// A command about the view `id` was refused: an accept, remove or
    /// move waits no more, an action was not sent after all, and the reason
    /// shows instead.
    pub(crate) fn refused(&mut self, id: String, message: String) {
        self.pending.remove(&id);
        self.sent_actions.remove(&id);
        self.refusals.insert(id, message);
    }

    /// Forget everything waiting on the worker, which has stopped.
    pub(crate) fn worker_stopped(&mut self) {
        self.loading = false;
        self.pending.clear();
    }
}

#[cfg(test)]
mod tests;
