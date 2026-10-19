//! Landing: how a task's changes reach the project.
//!
//! A task works in a private workspace, a copy of the project taken when it
//! starts, so a half-finished or stopped task never leaves the project's files
//! half-changed and the user can keep working meanwhile. When the task
//! finishes, its changes land in the project on their own. A file only the
//! task changed is copied over, a file both changed is merged line by line,
//! and what cannot merge is a [`Conflict`] for the conflict-resolution agent.
//! Every landing is recorded so it can be undone.
//!
//! None of this touches the project's own version control: no branches, no
//! commits, no `.git` at all unless the user asks for commits. The workspaces
//! and the history live in PolyWright's data folder, never in the project.
//!
//! [`Lander`] is the seam; the implementation runs on the worker, never on the
//! UI thread.

use std::path::PathBuf;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use crate::ids::TaskId;

/// A task's private workspace: a copy of the project as it was when the task
/// started, which the task's agents change.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Workspace {
    /// The task it belongs to.
    pub task: TaskId,
    /// The folder the task's agents work in.
    pub dir: PathBuf,
}

/// One file a task changed in its workspace, by its path relative to the
/// project root, with `/` separators.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub enum FileChange {
    /// A new file.
    Added(String),
    /// A changed file.
    Modified(String),
    /// A removed file.
    Deleted(String),
}

/// A file the task and the project both changed, in ways that do not merge.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Conflict {
    /// The file, relative to the project root.
    pub path: String,
    /// The file as the task's workspace started with it; `None` when it did
    /// not exist then.
    pub base: Option<String>,
    /// The file in the project now; `None` when it was removed.
    pub ours: Option<String>,
    /// The file as the task left it; `None` when the task removed it.
    pub theirs: Option<String>,
    /// A line merge with conflict markers, when the file is text.
    pub marked: Option<String>,
    /// Whether the file is binary, so only a whole version can win.
    pub binary: bool,
}

/// What a landing did.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Landing {
    /// Files copied over as the task left them, because only the task changed
    /// them.
    pub landed: Vec<String>,
    /// Files the task and the project both changed, merged cleanly.
    pub merged: Vec<String>,
    /// Files that did not merge. Nothing was written for them.
    pub conflicts: Vec<Conflict>,
}

/// One landed task, for the History list and for undo.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LandRecord {
    /// The task.
    pub task: TaskId,
    /// When it landed.
    pub at: DateTime<Utc>,
    /// The files it changed in the project.
    pub files: Vec<FileChange>,
    /// Whether it has been undone.
    pub undone: bool,
}

/// Why landing could not do something.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum LandError {
    /// Reading or writing a file failed.
    #[error("couldn't {action} {path}: {message}")]
    Io {
        /// What was being done: "copy", "read", "write", "remove".
        action: String,
        /// The file or folder.
        path: String,
        /// What went wrong.
        message: String,
    },
    /// The task has no workspace, or no landing to undo.
    #[error("no {what} for task {task}")]
    Missing {
        /// "workspace" or "landing".
        what: String,
        /// The task.
        task: String,
    },
    /// A path is outside the project or names something landing never
    /// touches (`.git/`, PolyWright's own state).
    #[error("{0} is not a project file landing can change")]
    Refused(String),
}

/// How a project's tasks get workspaces and land their changes.
pub trait Lander: Send + Sync {
    /// Make a private workspace for `task`: a copy of the project as it is
    /// now, leaving out what the project's ignore files leave out, `.git`,
    /// and PolyWright's own state.
    ///
    /// # Errors
    ///
    /// [`LandError::Io`] when the copy fails.
    fn open(&self, task: &TaskId) -> Result<Workspace, LandError>;

    /// The workspace `task` already has, if any: after a restart, a task
    /// still running picks its workspace back up.
    fn find(&self, task: &TaskId) -> Option<Workspace>;

    /// The files the task changed in `workspace`, against the copy it started
    /// from, sorted by path.
    ///
    /// # Errors
    ///
    /// [`LandError::Io`] or [`LandError::Missing`].
    fn changes(&self, workspace: &Workspace) -> Result<Vec<FileChange>, LandError>;

    /// Put `paths` in `workspace` back as it started: a changed or removed
    /// file is restored, a new one removed. The write fence uses this.
    ///
    /// # Errors
    ///
    /// [`LandError::Io`], [`LandError::Missing`] or [`LandError::Refused`].
    fn revert(&self, workspace: &Workspace, paths: &[String]) -> Result<(), LandError>;

    /// Land the task's changes in the project: every change, or only `paths`
    /// (a panel landing as its builder finishes). Landed paths are recorded
    /// for undo; a later call lands what is left.
    ///
    /// # Errors
    ///
    /// [`LandError::Io`], [`LandError::Missing`] or [`LandError::Refused`].
    fn land(&self, workspace: &Workspace, paths: Option<&[String]>) -> Result<Landing, LandError>;

    /// Land a conflict's resolution: `path` with `contents`, or removed when
    /// `contents` is `None`. Recorded with the task's landing.
    ///
    /// # Errors
    ///
    /// [`LandError::Io`], [`LandError::Missing`] or [`LandError::Refused`].
    fn resolve(
        &self,
        workspace: &Workspace,
        path: &str,
        contents: Option<&[u8]>,
    ) -> Result<Landing, LandError>;

    /// Undo `task`'s landing. A file nobody changed since puts back as it
    /// was; one changed since is merged back, and what does not merge is a
    /// conflict.
    ///
    /// # Errors
    ///
    /// [`LandError::Io`] or [`LandError::Missing`].
    fn undo(&self, task: &TaskId) -> Result<Landing, LandError>;

    /// Remove `workspace`, for a task that finished landing or was stopped.
    ///
    /// # Errors
    ///
    /// [`LandError::Io`].
    fn close(&self, workspace: &Workspace) -> Result<(), LandError>;

    /// Every landed task, newest first.
    ///
    /// # Errors
    ///
    /// [`LandError::Io`] when the history cannot be read.
    fn history(&self) -> Result<Vec<LandRecord>, LandError>;
}
