//! The generated workspace: each panel as the workspace stores it (the
//! pipeui panels themselves run on the worker, see [`super::pipe`]), the
//! project files each one binds, and the versions of a panel that running
//! tasks are leaving in their workspaces, which its pill names.
//!
//! A task's versions go as soon as the shell hears the task ended. The
//! user can dismiss a panel's pill for the session, until a task changes
//! the panel again.

use std::collections::{BTreeMap, BTreeSet};

use polywright_core::TaskId;
use polywright_core::task::{TaskDisposition, TaskRecord};
use polywright_core::workspace::{ViewSpec, WorkspaceManifest};

/// One generated panel.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct GeneratedView {
    /// The panel as the workspace stores it.
    pub(crate) spec: ViewSpec,
}

impl GeneratedView {
    /// The panel `spec`.
    pub(crate) fn new(spec: ViewSpec) -> Self {
        Self { spec }
    }

    /// Whether its file is broken.
    pub(crate) fn broken(&self) -> bool {
        self.spec.error.is_some()
    }
}

/// The project files a panel binds, as the worker last read them.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct ViewFiles {
    /// Each file's text, by path.
    pub(crate) text: BTreeMap<String, String>,
    /// The files too large to read, by path, with their sizes in bytes.
    pub(crate) too_large: BTreeMap<String, u64>,
}

/// A running task's version of a panel's files, in its workspace.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct TaskVersion {
    /// The task.
    pub(crate) task: TaskId,
    /// Its title, such as "Add auth".
    pub(crate) title: String,
    /// The panel's files as the task would leave them, with the panel's own
    /// file when the task changes it.
    pub(crate) files: BTreeMap<String, String>,
}

/// What the shell knows about the generated workspace.
#[derive(Debug, Default)]
pub(crate) struct Workspace {
    /// The panels, in display order.
    pub(crate) views: Vec<GeneratedView>,
    /// Whether the workspace was asked for and has not arrived.
    pub(crate) loading: bool,
    /// Panels the user accepted, removed or moved, until the workspace
    /// changes.
    pub(crate) pending: BTreeSet<String>,
    /// Why the last command about a panel was refused, until the user
    /// sends another about it.
    pub(crate) refusals: BTreeMap<String, String>,
    /// Panels whose content changed since the user last looked at them.
    pub(crate) changed: BTreeSet<String>,
    /// Panels new to the workspace since the user last looked at them:
    /// landed by a task, or arrived from the project's files.
    pub(crate) fresh: BTreeSet<String>,
    /// The project files each panel binds, by panel id.
    pub(crate) files: BTreeMap<String, ViewFiles>,
    /// The versions running tasks are leaving, by panel id, in the order
    /// they arrived. A panel a task adds has versions before it is in the
    /// workspace.
    pub(crate) versions: BTreeMap<String, Vec<TaskVersion>>,
    /// The tasks the shell knows have ended: their versions never show.
    pub(crate) ended: BTreeSet<TaskId>,
    /// The versions whose pill the user dismissed, by panel and task, as
    /// they were then: a newer version shows again.
    pub(crate) dismissed: BTreeMap<(String, TaskId), BTreeMap<String, String>>,
    /// Whether a workspace has arrived before, so panels new in a later one
    /// count as changed.
    seen: bool,
}

impl Workspace {
    /// The panel `id`, if the workspace has it.
    pub(crate) fn get(&self, id: &str) -> Option<&GeneratedView> {
        self.views.iter().find(|view| view.spec.id == id)
    }

    /// The workspace arrived. A panel new since the last workspace is
    /// marked new, and one whose content changed (not just renamed, moved
    /// or kept) is marked changed, until the user looks at it.
    pub(crate) fn loaded(&mut self, manifest: WorkspaceManifest) {
        for spec in &manifest.views {
            let before = self.get(&spec.id);
            match before {
                None if self.seen => {
                    self.fresh.insert(spec.id.clone());
                }
                Some(view) if view.spec.doc != spec.doc => {
                    self.changed.insert(spec.id.clone());
                }
                _ => {}
            }
        }
        let shown = |id: &String| manifest.views.iter().any(|spec| &spec.id == id);
        self.changed.retain(shown);
        self.fresh.retain(shown);
        self.files.retain(|id, _| shown(id));
        self.seen = true;
        self.views = manifest.views.into_iter().map(GeneratedView::new).collect();
        self.loading = false;
        self.pending.clear();
    }

    /// A task landed the panels `views`: they are new until the user looks
    /// at them.
    pub(crate) fn arrived(&mut self, views: &[String]) {
        self.fresh.extend(views.iter().cloned());
    }

    /// The worker read the files the panel `id` binds.
    pub(crate) fn files_read(
        &mut self,
        id: String,
        text: BTreeMap<String, String>,
        too_large: BTreeMap<String, u64>,
    ) {
        self.files.insert(id, ViewFiles { text, too_large });
    }

    /// A running task's version of the panel `id`'s files: kept, or with no
    /// `files`, gone (the task ended). A task known to have ended keeps
    /// none. A dismissed pill shows again when the version is new.
    pub(crate) fn task_version(
        &mut self,
        id: String,
        task: TaskId,
        title: String,
        files: BTreeMap<String, String>,
    ) {
        let files = match self.ended.contains(&task) {
            true => BTreeMap::new(),
            false => files,
        };
        let key = (id.clone(), task.clone());
        if self.dismissed.get(&key).is_some_and(|seen| *seen != files) {
            self.dismissed.remove(&key);
        }
        let versions = self.versions.entry(id.clone()).or_default();
        versions.retain(|version| version.task != task);
        if !files.is_empty() {
            versions.push(TaskVersion { task, title, files });
        }
        if versions.is_empty() {
            self.versions.remove(&id);
        }
    }

    /// The versions of the panel `id` its pill shows: not dismissed, and of
    /// tasks not known to have ended.
    pub(crate) fn pills(&self, id: &str) -> Vec<&TaskVersion> {
        let versions = self.versions.get(id).into_iter().flatten();
        versions
            .filter(|version| !self.ended.contains(&version.task))
            .filter(|version| {
                let key = (id.to_string(), version.task.clone());
                self.dismissed.get(&key) != Some(&version.files)
            })
            .collect()
    }

    /// Dismiss the panel `id`'s pill, until a task changes the panel again.
    pub(crate) fn dismiss(&mut self, id: &str) {
        let shown: Vec<(TaskId, BTreeMap<String, String>)> = self
            .pills(id)
            .into_iter()
            .map(|version| (version.task.clone(), version.files.clone()))
            .collect();
        for (task, files) in shown {
            self.dismissed.insert((id.to_string(), task), files);
        }
    }

    /// `record` changed: once it has ended, its versions go.
    pub(crate) fn task_changed(&mut self, record: &TaskRecord) {
        let ended = record.status.is_terminal() || record.disposition != TaskDisposition::Pending;
        if !ended || !self.ended.insert(record.id.clone()) {
            return;
        }
        let task = &record.id;
        for versions in self.versions.values_mut() {
            versions.retain(|version| &version.task != task);
        }
        self.versions.retain(|_, versions| !versions.is_empty());
        self.dismissed.retain(|(_, dismissed), _| dismissed != task);
    }

    /// A command about the panel `id` was refused: an accept, remove or
    /// move waits no more, and the reason shows instead.
    pub(crate) fn refused(&mut self, id: String, message: String) {
        self.pending.remove(&id);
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
