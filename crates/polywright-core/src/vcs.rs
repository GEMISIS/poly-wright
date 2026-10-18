//! Git, which makes specialist work a two-way door: every task works on its
//! own branch in its own worktree, so applying or discarding it is one step.

use std::path::{Path, PathBuf};

use crate::TaskId;
use crate::task::ChangedFile;

/// Why a git operation failed.
#[derive(Debug, thiserror::Error)]
pub enum VcsError {
    /// The project is not a git repository.
    #[error("this project is not a git repository")]
    NotARepository,
    /// git is not installed or could not be started.
    #[error("could not run git: {0}")]
    Unavailable(String),
    /// git ran and refused.
    #[error("git {command} failed: {stderr}")]
    Failed {
        /// The git subcommand, such as `worktree add`.
        command: String,
        /// What git said.
        stderr: String,
    },
}

/// The version-control operations PolyWright needs.
pub trait Vcs: Send + Sync {
    /// Whether the project is a git repository.
    fn is_repo(&self) -> bool;
    /// Make the project a git repository with an initial commit of what is
    /// there. A one-way door: callers must have the user's confirmation.
    fn init(&self) -> Result<(), VcsError>;
    /// Create `worktree` on a new branch `polywright/<task>` from the current
    /// commit, and return the branch name.
    fn create_task_worktree(&self, task: &TaskId, worktree: &Path) -> Result<String, VcsError>;
    /// Commit everything in `worktree` with `message`. Returns `false` when
    /// there was nothing to commit.
    fn commit_task(&self, worktree: &Path, message: &str) -> Result<bool, VcsError>;
    /// The files the task's branch changed relative to where it started.
    fn changed_files(&self, branch: &str) -> Result<Vec<ChangedFile>, VcsError>;
    /// The task branch's changes as a unified diff.
    fn diff(&self, branch: &str) -> Result<String, VcsError>;
    /// Merge the task branch into the project's current branch.
    fn apply(&self, branch: &str) -> Result<(), VcsError>;
    /// Remove the task's worktree and branch.
    fn discard(&self, branch: &str, worktree: &Path) -> Result<(), VcsError>;
}

/// [`Vcs`] backed by the `git` command line.
pub struct GitVcs {
    root: PathBuf,
}

impl GitVcs {
    /// git for the project at `root`.
    pub fn new(root: &Path) -> Self {
        Self {
            root: root.to_path_buf(),
        }
    }

    /// The project root.
    pub fn root(&self) -> &Path {
        &self.root
    }
}

impl Vcs for GitVcs {
    fn is_repo(&self) -> bool {
        unimplemented!("work package A implements git")
    }
    fn init(&self) -> Result<(), VcsError> {
        unimplemented!("work package A implements git")
    }
    fn create_task_worktree(&self, task: &TaskId, worktree: &Path) -> Result<String, VcsError> {
        let _ = (task, worktree);
        unimplemented!("work package A implements git")
    }
    fn commit_task(&self, worktree: &Path, message: &str) -> Result<bool, VcsError> {
        let _ = (worktree, message);
        unimplemented!("work package A implements git")
    }
    fn changed_files(&self, branch: &str) -> Result<Vec<ChangedFile>, VcsError> {
        let _ = branch;
        unimplemented!("work package A implements git")
    }
    fn diff(&self, branch: &str) -> Result<String, VcsError> {
        let _ = branch;
        unimplemented!("work package A implements git")
    }
    fn apply(&self, branch: &str) -> Result<(), VcsError> {
        let _ = branch;
        unimplemented!("work package A implements git")
    }
    fn discard(&self, branch: &str, worktree: &Path) -> Result<(), VcsError> {
        let _ = (branch, worktree);
        unimplemented!("work package A implements git")
    }
}
