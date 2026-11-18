//! A [`Lander`] for tests: workspaces are empty folders, what a task
//! changed is scripted, and every call is recorded.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};

use polywright_core::TaskId;
use polywright_core::clock::Timestamp;
use polywright_core::landing::{FileChange, LandError, LandRecord, Lander, Landing, Workspace};

/// A [`Lander`] that plays scripted landings.
///
/// Each workspace is a real, empty folder under its root, so code that
/// writes into a workspace can. What a task changed starts as
/// [`FakeLander::with_changes`] for every new workspace, or what
/// [`FakeLander::set_changes`] says for one; [`Lander::revert`] takes paths
/// off it, and landing lands it, unless [`FakeLander::script_land`] queued
/// what the next landing comes to. Any operation named with
/// [`FakeLander::fail`] fails with [`LandError::Io`].
pub struct FakeLander {
    root: PathBuf,
    state: Mutex<State>,
}

#[derive(Default)]
struct State {
    calls: Vec<String>,
    fail: BTreeSet<String>,
    default: Vec<FileChange>,
    changes: BTreeMap<TaskId, Vec<FileChange>>,
    open: BTreeSet<TaskId>,
    lands: VecDeque<Landing>,
    undos: VecDeque<Landing>,
    history: Vec<LandRecord>,
    resolved: Vec<(TaskId, String, Option<Vec<u8>>)>,
}

/// The path a change is to.
fn path_of(change: &FileChange) -> &str {
    match change {
        FileChange::Added(path) | FileChange::Modified(path) | FileChange::Deleted(path) => path,
    }
}

impl FakeLander {
    /// A lander whose workspaces are folders under `root`.
    pub fn new(root: &Path) -> Self {
        Self {
            root: root.to_path_buf(),
            state: Mutex::new(State::default()),
        }
    }

    /// Every new workspace starts out having changed `changes`.
    pub fn with_changes(self, changes: Vec<FileChange>) -> Self {
        self.state().default = changes;
        self
    }

    /// `task`'s workspace has changed `changes`.
    pub fn set_changes(&self, task: &TaskId, changes: Vec<FileChange>) {
        self.state().changes.insert(task.clone(), changes);
    }

    /// The next landing, of whichever task, comes to `landing`. Landings
    /// queue in order.
    pub fn script_land(&self, landing: Landing) {
        self.state().lands.push_back(landing);
    }

    /// The next undo comes to `landing`.
    pub fn script_undo(&self, landing: Landing) {
        self.state().undos.push_back(landing);
    }

    /// Make the operation `op` (`open`, `changes`, `revert`, `land`,
    /// `resolve`, `undo`, `close`, `history`, `diff`) fail.
    pub fn fail(&self, op: &str) {
        self.state().fail.insert(op.to_string());
    }

    /// Let `op` succeed again.
    pub fn clear(&self, op: &str) {
        self.state().fail.remove(op);
    }

    /// Every call so far, such as `land task_1` or `revert task_1 a.js`.
    pub fn calls(&self) -> Vec<String> {
        self.state().calls.clone()
    }

    /// Every resolution landed: the task, the path, and the contents.
    pub fn resolved(&self) -> Vec<(TaskId, String, Option<Vec<u8>>)> {
        self.state().resolved.clone()
    }

    /// The tasks with an open workspace.
    pub fn open_workspaces(&self) -> Vec<TaskId> {
        self.state().open.iter().cloned().collect()
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Record `call`, and fail when `op` should.
    fn call(&self, op: &str, call: String) -> Result<MutexGuard<'_, State>, LandError> {
        let mut state = self.state();
        state.calls.push(call);
        match state.fail.contains(op) {
            true => Err(LandError::Io {
                action: op.to_string(),
                path: "a test path".to_string(),
                message: "a test failure".to_string(),
            }),
            false => Ok(state),
        }
    }
}

/// Why there is no workspace for `task`.
fn missing(what: &str, task: &TaskId) -> LandError {
    LandError::Missing {
        what: what.to_string(),
        task: task.0.clone(),
    }
}

impl State {
    /// `workspace`'s task, when its workspace is open.
    fn require(&self, workspace: &Workspace) -> Result<(), LandError> {
        match self.open.contains(&workspace.task) {
            true => Ok(()),
            false => Err(missing("workspace", &workspace.task)),
        }
    }

    /// Note `landed` as landed by `task`, taking them off its changes.
    fn record(&mut self, task: &TaskId, landed: &[String]) {
        if let Some(changes) = self.changes.get_mut(task) {
            changes.retain(|change| !landed.iter().any(|path| path == path_of(change)));
        }
        if landed.is_empty() {
            return;
        }
        let files = landed.iter().map(|path| FileChange::Modified(path.clone()));
        match self.history.iter_mut().find(|record| record.task == *task) {
            Some(record) => {
                record.files.extend(files);
                record.at = Timestamp::now();
            }
            None => self.history.push(LandRecord {
                task: task.clone(),
                at: Timestamp::now(),
                files: files.collect(),
                undone: false,
            }),
        }
    }
}

impl Lander for FakeLander {
    fn open(&self, task: &TaskId) -> Result<Workspace, LandError> {
        let dir = self.root.join(&task.0);
        let mut state = self.call("open", format!("open {}", task.0))?;
        std::fs::create_dir_all(&dir).map_err(|error| LandError::Io {
            action: "copy".to_string(),
            path: dir.display().to_string(),
            message: error.to_string(),
        })?;
        state.open.insert(task.clone());
        let default = state.default.clone();
        state.changes.entry(task.clone()).or_insert(default);
        Ok(Workspace {
            task: task.clone(),
            dir,
        })
    }

    fn find(&self, task: &TaskId) -> Option<Workspace> {
        self.state().open.contains(task).then(|| Workspace {
            task: task.clone(),
            dir: self.root.join(&task.0),
        })
    }

    fn changes(&self, workspace: &Workspace) -> Result<Vec<FileChange>, LandError> {
        let task = &workspace.task;
        let state = self.call("changes", format!("changes {}", task.0))?;
        state.require(workspace)?;
        let mut changes = state.changes.get(task).cloned().unwrap_or_default();
        changes.sort_by(|a, b| path_of(a).cmp(path_of(b)));
        Ok(changes)
    }

    fn revert(&self, workspace: &Workspace, paths: &[String]) -> Result<(), LandError> {
        let task = &workspace.task;
        let call = format!("revert {} {}", task.0, paths.join(" "));
        let mut state = self.call("revert", call)?;
        state.require(workspace)?;
        if let Some(changes) = state.changes.get_mut(task) {
            changes.retain(|change| !paths.iter().any(|path| path == path_of(change)));
        }
        Ok(())
    }

    fn land(&self, workspace: &Workspace, paths: Option<&[String]>) -> Result<Landing, LandError> {
        let task = &workspace.task;
        let call = match paths {
            Some(paths) => format!("land {} {}", task.0, paths.join(" ")),
            None => format!("land {}", task.0),
        };
        let mut state = self.call("land", call)?;
        state.require(workspace)?;
        let landing = match state.lands.pop_front() {
            Some(landing) => landing,
            None => {
                let changes = state.changes.get(task).cloned().unwrap_or_default();
                let landed = changes
                    .iter()
                    .map(|change| path_of(change).to_string())
                    .filter(|path| paths.is_none_or(|paths| paths.contains(path)))
                    .collect();
                Landing {
                    landed,
                    ..Landing::default()
                }
            }
        };
        let done: Vec<String> = landing
            .landed
            .iter()
            .chain(&landing.merged)
            .cloned()
            .collect();
        state.record(task, &done);
        Ok(landing)
    }

    fn resolve(
        &self,
        workspace: &Workspace,
        path: &str,
        contents: Option<&[u8]>,
    ) -> Result<Landing, LandError> {
        let task = &workspace.task;
        let mut state = self.call("resolve", format!("resolve {} {path}", task.0))?;
        let contents = contents.map(<[u8]>::to_vec);
        state
            .resolved
            .push((task.clone(), path.to_string(), contents));
        state.record(task, &[path.to_string()]);
        Ok(Landing {
            merged: vec![path.to_string()],
            ..Landing::default()
        })
    }

    fn undo(&self, task: &TaskId) -> Result<Landing, LandError> {
        let mut state = self.call("undo", format!("undo {}", task.0))?;
        let State { history, undos, .. } = &mut *state;
        let record = history
            .iter_mut()
            .find(|record| record.task == *task && !record.undone)
            .ok_or_else(|| missing("landing", task))?;
        let landing = undos.pop_front().unwrap_or_else(|| Landing {
            landed: record
                .files
                .iter()
                .map(|change| path_of(change).to_string())
                .collect(),
            ..Landing::default()
        });
        record.undone = landing.conflicts.is_empty();
        Ok(landing)
    }

    fn close(&self, workspace: &Workspace) -> Result<(), LandError> {
        let task = &workspace.task;
        let mut state = self.call("close", format!("close {}", task.0))?;
        state.open.remove(task);
        let _ = std::fs::remove_dir_all(&workspace.dir);
        Ok(())
    }

    fn history(&self) -> Result<Vec<LandRecord>, LandError> {
        let state = self.call("history", "history".to_string())?;
        Ok(state.history.iter().rev().cloned().collect())
    }

    fn diff(&self, task: &TaskId) -> Result<String, LandError> {
        let state = self.call("diff", format!("diff {}", task.0))?;
        let known =
            state.open.contains(task) || state.history.iter().any(|record| record.task == *task);
        match known {
            true => Ok(format!("diff --git a/{0} b/{0}\n", task.0)),
            false => Err(missing("landing", task)),
        }
    }
}

#[cfg(test)]
mod tests;
