//! Git, which makes specialist work a two-way door: every task works on its
//! own branch in its own worktree, so applying or discarding it is one step.

use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

use crate::TaskId;
use crate::process;
use crate::task::{ChangedFile, FileChange};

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

/// Every task branch is `polywright/<task id>`.
pub const BRANCH_PREFIX: &str = "polywright/";

/// The message of the commit [`Vcs::init`] makes.
pub const INITIAL_COMMIT_MESSAGE: &str = "Initial commit (PolyWright)";

/// The author and committer name PolyWright commits under in a repository
/// with no identity of its own.
pub const FALLBACK_NAME: &str = "PolyWright";

/// The email that goes with [`FALLBACK_NAME`].
pub const FALLBACK_EMAIL: &str = "polywright@localhost";

/// The `-c` flags that set [`FALLBACK_NAME`] and [`FALLBACK_EMAIL`] for one
/// command, leaving the repository's configuration untouched.
const FALLBACK_IDENTITY: &[&str] = &[
    "-c",
    "user.name=PolyWright",
    "-c",
    "user.email=polywright@localhost",
];

/// Added to a failed merge's error: whatever git printed, PolyWright backed
/// out of the merge.
pub const MERGE_NOT_APPLIED: &str = "The changes were not applied; the project is unchanged.";

/// [`Vcs`] backed by the `git` command line.
///
/// Every command runs through [`process::command`] with `-C <dir>`, so no
/// console window opens on Windows and git never reads PolyWright's stdin.
pub struct GitVcs {
    root: PathBuf,
    program: OsString,
    envs: Vec<(OsString, OsString)>,
}

impl GitVcs {
    /// git for the project at `root`.
    pub fn new(root: &Path) -> Self {
        Self::with_program(root, OsString::from("git"))
    }

    /// git for the project at `root`, run as `program` instead of the `git`
    /// on PATH: a specific installation, or (in tests) one that is missing.
    pub fn with_program(root: &Path, program: OsString) -> Self {
        Self {
            root: root.to_path_buf(),
            program,
            envs: Vec::new(),
        }
    }

    /// Also set the environment variable `key` to `value` for every git
    /// command, such as `GIT_CONFIG_NOSYSTEM`. PolyWright's own environment
    /// is left alone.
    pub fn with_env(mut self, key: &str, value: &OsStr) -> Self {
        self.envs.push((OsString::from(key), value.to_os_string()));
        self
    }

    /// The project root.
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// The git program this runs.
    pub fn program(&self) -> &OsStr {
        &self.program
    }

    /// A git command that runs in `dir`.
    fn git(&self, dir: &Path) -> Command {
        let mut command = process::command(&self.program);
        command.arg("-C").arg(dir);
        for (key, value) in &self.envs {
            command.env(key, value);
        }
        command
    }

    /// Start `command` and wait for it. Failing to start is
    /// [`VcsError::Unavailable`]; how it exited is the caller's to judge.
    fn output(&self, command: &mut Command) -> Result<Output, VcsError> {
        command.output().map_err(|error| {
            VcsError::Unavailable(format!("{}: {error}", self.program.to_string_lossy()))
        })
    }

    /// Run `command` (the git subcommand `name`) and return its stdout, or
    /// [`VcsError::Failed`] with what it printed when it exits unsuccessfully.
    fn run(&self, name: &str, command: &mut Command) -> Result<String, VcsError> {
        self.output(command).and_then(|output| {
            if output.status.success() {
                Ok(String::from_utf8_lossy(&output.stdout).into_owned())
            } else {
                Err(failed(name, &output, ""))
            }
        })
    }

    /// Whether the project root is inside a git work tree: `Ok`, or
    /// [`VcsError::NotARepository`], or [`VcsError::Unavailable`] when git
    /// itself cannot run.
    fn require_repo(&self) -> Result<(), VcsError> {
        let inside = self.run(
            "rev-parse",
            self.git(&self.root)
                .args(["rev-parse", "--is-inside-work-tree"]),
        );
        match inside {
            Ok(answer) if answer.trim() == "true" => Ok(()),
            Err(VcsError::Unavailable(reason)) => Err(VcsError::Unavailable(reason)),
            _ => Err(VcsError::NotARepository),
        }
    }

    /// The `-c` flags a commit in `dir` needs: none when the repository (or
    /// the user's git configuration) names who commits, otherwise
    /// PolyWright's own identity.
    fn identity(&self, dir: &Path) -> &'static [&'static str] {
        let configured = ["user.name", "user.email"].into_iter().all(|key| {
            self.run("config", self.git(dir).args(["config", "--get", key]))
                .is_ok_and(|value| !value.trim().is_empty())
        });
        if configured { &[] } else { FALLBACK_IDENTITY }
    }

    /// Commit what is staged in `dir`. `--allow-empty` lets [`Vcs::init`]
    /// commit an empty folder; a task commit only runs with staged changes.
    fn commit(&self, dir: &Path, message: &str) -> Result<String, VcsError> {
        let identity = self.identity(dir);
        // PolyWright's own commits (a task's branch, the initial commit) never
        // sign or run hooks: a passphrase prompt or a project hook would stall
        // the task with no one watching. Applying a task, which merges into the
        // user's branch, still honours their configuration.
        self.run(
            "commit",
            self.git(dir)
                .args(identity)
                .args([
                    "-c",
                    "commit.gpgsign=false",
                    "commit",
                    "--no-verify",
                    "--allow-empty",
                    "-m",
                ])
                .arg(message),
        )
    }

    /// Back out of a merge that stopped on a conflict. When git refused to
    /// start the merge there is nothing to abort, and that refusal is ignored.
    fn abort_merge(&self) {
        let _ = self.run(
            "merge --abort",
            self.git(&self.root).args(["merge", "--abort"]),
        );
    }
}

impl Vcs for GitVcs {
    fn is_repo(&self) -> bool {
        self.require_repo().is_ok()
    }

    /// `git init`, `git add -A`, and a first commit. Does nothing when the
    /// project is already inside a repository, so it can never sweep a
    /// user's uncommitted work into a commit.
    fn init(&self) -> Result<(), VcsError> {
        if self.is_repo() {
            return Ok(());
        }
        self.run("init", self.git(&self.root).arg("init"))
            .and_then(|_| self.run("add", self.git(&self.root).args(["add", "-A"])))
            .and_then(|_| self.commit(&self.root, INITIAL_COMMIT_MESSAGE))
            .map(drop)
    }

    fn create_task_worktree(&self, task: &TaskId, worktree: &Path) -> Result<String, VcsError> {
        self.require_repo()?;
        let branch = format!("{BRANCH_PREFIX}{}", task.0);
        self.run(
            "worktree add",
            self.git(&self.root)
                .args(["worktree", "add", "-b"])
                .arg(&branch)
                .arg("--end-of-options")
                .arg(worktree)
                .arg("HEAD"),
        )
        .map(|_| branch)
    }

    fn commit_task(&self, worktree: &Path, message: &str) -> Result<bool, VcsError> {
        self.run("add", self.git(worktree).args(["add", "-A"]))
            .and_then(|_| {
                self.run(
                    "diff",
                    self.git(worktree).args(["diff", "--cached", "--name-only"]),
                )
            })
            .and_then(|staged| {
                if staged.trim().is_empty() {
                    Ok(false)
                } else {
                    self.commit(worktree, message).map(|_| true)
                }
            })
    }

    /// `git diff --name-status` from where the branch and the project's
    /// current HEAD diverged to the branch's tip. Renames and copies are
    /// reported under their new path as [`FileChange::Other`].
    fn changed_files(&self, branch: &str) -> Result<Vec<ChangedFile>, VcsError> {
        self.require_repo()?;
        self.run(
            "diff",
            self.git(&self.root)
                .args(["diff", "--name-status", "-z", "--no-color"])
                .arg(since_divergence(branch)),
        )
        .map(|listing| parse_name_status(&listing))
    }

    fn diff(&self, branch: &str) -> Result<String, VcsError> {
        self.require_repo()?;
        self.run(
            "diff",
            self.git(&self.root)
                .args(["diff", "--no-color", "--no-ext-diff"])
                .arg(since_divergence(branch)),
        )
    }

    /// `git merge --no-ff --no-edit <branch>`. When the merge fails, whether
    /// git refused to start it over uncommitted changes it would overwrite or
    /// it stopped on a conflict, the project is left as it was and the error
    /// carries what git said.
    fn apply(&self, branch: &str) -> Result<(), VcsError> {
        self.require_repo()?;
        self.output(
            self.git(&self.root)
                .args(["merge", "--no-ff", "--no-edit", "--end-of-options"])
                .arg(branch),
        )
        .and_then(|output| {
            if output.status.success() {
                Ok(())
            } else {
                self.abort_merge();
                Err(failed("merge", &output, MERGE_NOT_APPLIED))
            }
        })
    }

    /// Removes the worktree (or, when it was already deleted by hand, prunes
    /// git's record of it) and then deletes the branch.
    fn discard(&self, branch: &str, worktree: &Path) -> Result<(), VcsError> {
        self.require_repo()?;
        let mut remove = self.git(&self.root);
        if worktree.exists() {
            remove
                .args(["worktree", "remove", "--force", "--end-of-options"])
                .arg(worktree);
        } else {
            remove.args(["worktree", "prune"]);
        }
        self.run("worktree remove", &mut remove)
            .and_then(|_| {
                self.run(
                    "branch -D",
                    self.git(&self.root)
                        .args(["branch", "-D", "--end-of-options", branch]),
                )
            })
            .map(drop)
    }
}

/// The three-dot range from where `branch` and HEAD diverged to `branch`.
fn since_divergence(branch: &str) -> String {
    format!("HEAD...{branch}")
}

/// [`VcsError::Failed`] for the git subcommand `name`, with everything it
/// printed (stderr first) and then `note`, or its exit status when it printed
/// nothing.
fn failed(name: &str, output: &Output, note: &str) -> VcsError {
    let stderr = String::from_utf8_lossy(&output.stderr);
    let stdout = String::from_utf8_lossy(&output.stdout);
    let parts: Vec<&str> = [stderr.trim(), stdout.trim(), note]
        .into_iter()
        .filter(|part| !part.is_empty())
        .collect();
    let stderr = if parts.is_empty() {
        output.status.to_string()
    } else {
        parts.join("\n")
    };
    VcsError::Failed {
        command: name.to_string(),
        stderr,
    }
}

/// Parse `git diff --name-status -z`: a status token, then one path, or two
/// (old and new) for a rename or copy.
fn parse_name_status(listing: &str) -> Vec<ChangedFile> {
    let mut tokens = listing.split('\0').filter(|token| !token.is_empty());
    let mut files = Vec::new();
    while let Some(status) = tokens.next() {
        if status.starts_with('R') || status.starts_with('C') {
            tokens.next();
        }
        let Some(path) = tokens.next() else {
            break;
        };
        files.push(ChangedFile {
            path: path.to_string(),
            change: change_of(status),
        });
    }
    files
}

fn change_of(status: &str) -> FileChange {
    match status.chars().next() {
        Some('A') => FileChange::Added,
        Some('M') => FileChange::Modified,
        Some('D') => FileChange::Deleted,
        _ => FileChange::Other,
    }
}

#[cfg(test)]
mod tests;
