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

/// The folder of a task's workspace its agents keep what they make only to
/// check their own work (a throwaway script, a build's output), which never
/// lands: PolyWright removes it before the task's changes are gathered.
/// Live run 7's coder left `structural_checks.py` in the project's root.
pub const SCRATCH: &str = ".pw-scratch";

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
    /// Files left out because they hold the task workspace's own path: tool
    /// state generated in that copy, which works nowhere else. Nothing was
    /// written for them, and they stay in the workspace.
    #[serde(default)]
    pub left_out: Vec<String>,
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

    /// What `task` changed, as a unified diff with a `diff --git` line per
    /// file: what its landing did to the project once it has landed, and
    /// otherwise what its workspace changed against the copy it started
    /// from. History shows the first; a failed task's "See what it did" the
    /// second.
    ///
    /// Added after the seam was first frozen, with this default, so a
    /// lander written before it still builds.
    ///
    /// # Errors
    ///
    /// [`LandError::Missing`] when the task has neither, or
    /// [`LandError::Io`].
    fn diff(&self, task: &TaskId) -> Result<String, LandError> {
        Err(LandError::Missing {
            what: "landing".to_string(),
            task: task.0.clone(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A lander that has nothing: every call finds nothing to do.
    struct Empty;

    impl Lander for Empty {
        fn open(&self, task: &TaskId) -> Result<Workspace, LandError> {
            Ok(Workspace {
                task: task.clone(),
                dir: PathBuf::from("/w"),
            })
        }
        fn find(&self, _task: &TaskId) -> Option<Workspace> {
            None
        }
        fn changes(&self, _workspace: &Workspace) -> Result<Vec<FileChange>, LandError> {
            Ok(Vec::new())
        }
        fn revert(&self, _workspace: &Workspace, _paths: &[String]) -> Result<(), LandError> {
            Ok(())
        }
        fn land(
            &self,
            _workspace: &Workspace,
            _paths: Option<&[String]>,
        ) -> Result<Landing, LandError> {
            Ok(Landing::default())
        }
        fn resolve(
            &self,
            _workspace: &Workspace,
            path: &str,
            _contents: Option<&[u8]>,
        ) -> Result<Landing, LandError> {
            Err(LandError::Refused(path.to_string()))
        }
        fn undo(&self, task: &TaskId) -> Result<Landing, LandError> {
            Err(LandError::Missing {
                what: "landing".to_string(),
                task: task.0.clone(),
            })
        }
        fn close(&self, _workspace: &Workspace) -> Result<(), LandError> {
            Ok(())
        }
        fn history(&self) -> Result<Vec<LandRecord>, LandError> {
            Ok(Vec::new())
        }
    }

    #[test]
    fn a_lander_without_its_own_diff_has_none_to_show() {
        let lander = Empty;
        let task = TaskId("task_1".to_string());
        let workspace = lander.open(&task).unwrap();
        assert_eq!(lander.find(&task), None);
        assert_eq!(lander.changes(&workspace), Ok(Vec::new()));
        assert_eq!(lander.revert(&workspace, &[]), Ok(()));
        assert_eq!(lander.land(&workspace, None), Ok(Landing::default()));
        assert_eq!(
            lander.resolve(&workspace, ".git/config", None),
            Err(LandError::Refused(".git/config".to_string()))
        );
        assert!(lander.undo(&task).is_err());
        assert_eq!(lander.close(&workspace), Ok(()));
        assert_eq!(lander.history(), Ok(Vec::new()));
        let missing = lander.diff(&task).unwrap_err();
        assert_eq!(missing.to_string(), "no landing for task task_1");
    }

    #[test]
    fn errors_say_what_failed_in_words() {
        let io = LandError::Io {
            action: "write".to_string(),
            path: "src/app.js".to_string(),
            message: "disk full".to_string(),
        };
        assert_eq!(io.to_string(), "couldn't write src/app.js: disk full");
        let refused = LandError::Refused(".git/HEAD".to_string());
        assert_eq!(
            refused.to_string(),
            ".git/HEAD is not a project file landing can change"
        );
    }

    #[test]
    fn landing_types_round_trip() {
        let record = LandRecord {
            task: TaskId("task_1".to_string()),
            at: DateTime::from_timestamp(1_700_000_000, 0).unwrap(),
            files: vec![
                FileChange::Added("a".to_string()),
                FileChange::Modified("b".to_string()),
                FileChange::Deleted("c".to_string()),
            ],
            undone: false,
        };
        let json = serde_json::to_string(&record).unwrap();
        assert_eq!(serde_json::from_str::<LandRecord>(&json).unwrap(), record);
        let landing = Landing {
            landed: vec!["a".to_string()],
            merged: vec!["b".to_string()],
            conflicts: vec![Conflict {
                path: "c".to_string(),
                base: None,
                ours: Some("x\n".to_string()),
                theirs: Some("y\n".to_string()),
                marked: None,
                binary: false,
            }],
            left_out: vec!["build/cache".to_string()],
        };
        let json = serde_json::to_string(&landing).unwrap();
        assert_eq!(serde_json::from_str::<Landing>(&json).unwrap(), landing);
        // A landing written before files were left out reads with none.
        let old: Landing =
            serde_json::from_str(r#"{"landed":[],"merged":[],"conflicts":[]}"#).unwrap();
        assert!(old.left_out.is_empty());
        let workspace = Workspace {
            task: TaskId("task_1".to_string()),
            dir: PathBuf::from("/w/task_1"),
        };
        let json = serde_json::to_string(&workspace).unwrap();
        assert_eq!(serde_json::from_str::<Workspace>(&json).unwrap(), workspace);
    }
}
