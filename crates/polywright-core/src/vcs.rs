//! Git, which makes specialist work a two-way door: every task works on its
//! own branch in its own worktree, so applying or discarding it is one step.

use std::collections::BTreeSet;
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
    /// Whether the project folder is the root of a git repository. A folder
    /// nested inside another repository is not: see [`Vcs::enclosing_repo`].
    fn is_repo(&self) -> bool;
    /// The root of the repository the project folder sits inside, when that
    /// is a parent folder rather than the project itself.
    fn enclosing_repo(&self) -> Option<PathBuf>;
    /// Make the project a git repository with an initial commit of what is
    /// there. A one-way door: callers must have the user's confirmation.
    fn init(&self) -> Result<(), VcsError>;
    /// Create `worktree` on a new branch `polywright/<task>` from the current
    /// commit, and return the branch and the commit it started from.
    fn create_task_worktree(&self, task: &TaskId, worktree: &Path) -> Result<TaskBranch, VcsError>;
    /// Commit everything in `worktree` with `message`. Returns `false` when
    /// there was nothing to commit.
    fn commit_task(&self, worktree: &Path, message: &str) -> Result<bool, VcsError>;
    /// The files the task's branch changed since `base`, the commit it
    /// started from; `None` (an old record) compares with where it diverged.
    fn changed_files(&self, base: Option<&str>, branch: &str)
    -> Result<Vec<ChangedFile>, VcsError>;
    /// The task branch's changes since `base` as a unified diff.
    fn diff(&self, base: Option<&str>, branch: &str) -> Result<String, VcsError>;
    /// Merge the task branch into the project's current branch.
    fn apply(&self, branch: &str) -> Result<(), VcsError>;
    /// Remove the task's worktree and branch.
    fn discard(&self, branch: &str, worktree: &Path) -> Result<(), VcsError>;
    /// Remove the task's worktree, keeping its branch (after it is applied,
    /// the merge holds its history).
    fn remove_worktree(&self, worktree: &Path) -> Result<(), VcsError>;
    /// The paths `worktree` changed since its last commit, relative to it:
    /// edited, deleted, and new files one by one.
    fn worktree_changes(&self, worktree: &Path) -> Result<Vec<String>, VcsError>;
    /// Put `paths` in `worktree` back as its last commit has them: an edited
    /// or deleted file is restored, and a new one removed.
    fn revert_paths(&self, worktree: &Path, paths: &[String]) -> Result<(), VcsError>;
}

/// A task's branch and where it started.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TaskBranch {
    /// The branch name, `polywright/<task id>`.
    pub name: String,
    /// The commit it started from.
    pub base: String,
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

/// Why [`Vcs::apply`] refuses a project whose HEAD is not on a branch: a
/// merge there would make a commit no branch holds.
pub const NOT_ON_A_BRANCH: &str = "the project is not on a branch (its HEAD is detached); check out a branch, then apply the task";

/// The operations that leave a marker in the git directory while they are
/// unfinished, and how [`Vcs::apply`] names them when it refuses to merge on
/// top of one.
const IN_PROGRESS: &[(&str, &str)] = &[
    ("MERGE_HEAD", "a merge"),
    ("CHERRY_PICK_HEAD", "a cherry-pick"),
    ("REVERT_HEAD", "a revert"),
    ("rebase-merge", "a rebase"),
    ("rebase-apply", "a rebase (or git am)"),
    ("BISECT_LOG", "a bisect"),
];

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

    /// Ok when the project folder is a repository's root, otherwise
    /// [`VcsError::NotARepository`], or [`VcsError::Unavailable`] when git
    /// itself cannot run. A folder nested in another repository is reported
    /// as not a repository, so a task never runs on (or merges into) the
    /// parent.
    fn require_repo(&self) -> Result<(), VcsError> {
        match self.toplevel() {
            Ok(Some(top)) if same_dir(&top, &self.root) => Ok(()),
            Err(VcsError::Unavailable(reason)) => Err(VcsError::Unavailable(reason)),
            _ => Err(VcsError::NotARepository),
        }
    }

    /// The root of the repository the project folder is in, if any.
    fn toplevel(&self) -> Result<Option<PathBuf>, VcsError> {
        match self.run(
            "rev-parse",
            self.git(&self.root).args(["rev-parse", "--show-toplevel"]),
        ) {
            Ok(top) => Ok(Some(PathBuf::from(top.trim()))),
            Err(VcsError::Unavailable(reason)) => Err(VcsError::Unavailable(reason)),
            Err(_) => Ok(None),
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

    /// Run git's `args` in `dir` on `paths`, unless there are none.
    fn on_paths(
        &self,
        dir: &Path,
        name: &str,
        args: &[&str],
        paths: &[&String],
    ) -> Result<(), VcsError> {
        match paths.is_empty() {
            true => Ok(()),
            false => self
                .run(name, self.git(dir).args(args).args(paths))
                .map(drop),
        }
    }

    /// Ok when a merge into the project's current branch is safe to start:
    /// no merge, cherry-pick, revert, rebase or bisect is unfinished, and
    /// HEAD is on a branch. Otherwise a [`VcsError::Failed`] for `merge` that
    /// says what to do first.
    fn ready_to_merge(&self) -> Result<(), VcsError> {
        let mut markers = self.git(&self.root);
        markers.arg("rev-parse");
        for (marker, _) in IN_PROGRESS {
            markers.args(["--git-path", marker]);
        }
        self.run("rev-parse", &mut markers)
            .and_then(|paths| {
                // Each path is relative to the project root (where git runs),
                // or absolute in a linked worktree; `join` handles both.
                let busy = paths
                    .lines()
                    .zip(IN_PROGRESS)
                    .find(|(path, _)| self.root.join(path).exists());
                match busy {
                    Some((_, (_, operation))) => Err(refusal(&format!(
                        "{operation} is in progress in the project; finish or abort it, \
                         then apply the task"
                    ))),
                    None => Ok(()),
                }
            })
            .and_then(|()| {
                self.run(
                    "symbolic-ref",
                    self.git(&self.root).args(["symbolic-ref", "-q", "HEAD"]),
                )
                .map(drop)
                .map_err(|_| refusal(NOT_ON_A_BRANCH))
            })
    }

    /// Whether the project has a merge in progress.
    fn merging(&self) -> bool {
        self.run(
            "rev-parse",
            self.git(&self.root)
                .args(["rev-parse", "-q", "--verify", "MERGE_HEAD"]),
        )
        .is_ok()
    }

    /// Back out of the merge [`Vcs::apply`] started, when it stopped on a
    /// conflict. When git refused to start the merge, no merge is in
    /// progress and nothing is aborted. [`GitVcs::ready_to_merge`] made sure
    /// no earlier merge was unfinished, so the only merge this can abort is
    /// PolyWright's own.
    fn abort_merge(&self) {
        if self.merging() {
            let _ = self.run(
                "merge --abort",
                self.git(&self.root).args(["merge", "--abort"]),
            );
        }
    }
}

impl Vcs for GitVcs {
    fn is_repo(&self) -> bool {
        self.require_repo().is_ok()
    }

    fn enclosing_repo(&self) -> Option<PathBuf> {
        match self.toplevel() {
            Ok(Some(top)) if !same_dir(&top, &self.root) => Some(top),
            _ => None,
        }
    }

    /// `git init`, `git add -A`, and a first commit. Does nothing when the
    /// project folder is already a repository's root, so it can never sweep
    /// a user's uncommitted work into a commit. A folder nested in another
    /// repository gets its own.
    fn init(&self) -> Result<(), VcsError> {
        if self.is_repo() {
            return Ok(());
        }
        self.run("init", self.git(&self.root).arg("init"))
            .and_then(|_| self.run("add", self.git(&self.root).args(["add", "-A"])))
            .and_then(|_| self.commit(&self.root, INITIAL_COMMIT_MESSAGE))
            .map(drop)
    }

    fn create_task_worktree(&self, task: &TaskId, worktree: &Path) -> Result<TaskBranch, VcsError> {
        self.require_repo()?;
        let name = format!("{BRANCH_PREFIX}{}", task.0);
        let base = self
            .run(
                "rev-parse",
                self.git(&self.root).args(["rev-parse", "HEAD"]),
            )?
            .trim()
            .to_string();
        self.run(
            "worktree add",
            self.git(&self.root)
                .args(["worktree", "add", "-b"])
                .arg(&name)
                .arg("--end-of-options")
                .arg(worktree)
                .arg(&base),
        )
        .map(|_| TaskBranch { name, base })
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
    fn changed_files(
        &self,
        base: Option<&str>,
        branch: &str,
    ) -> Result<Vec<ChangedFile>, VcsError> {
        self.require_repo()?;
        self.run(
            "diff",
            self.git(&self.root)
                .args(["diff", "--name-status", "-z", "--no-color"])
                .arg(range(base, branch)),
        )
        .map(|listing| parse_name_status(&listing))
    }

    fn diff(&self, base: Option<&str>, branch: &str) -> Result<String, VcsError> {
        self.require_repo()?;
        self.run(
            "diff",
            self.git(&self.root)
                .args(["diff", "--no-color", "--no-ext-diff"])
                .arg(range(base, branch)),
        )
    }

    /// `git merge --no-ff --no-edit <branch>`, refused unless HEAD is on a
    /// branch and no other operation (a merge, cherry-pick, revert, rebase or
    /// bisect) is unfinished. The merge commit falls back to PolyWright's
    /// identity as a task commit does, and otherwise honours the user's
    /// configuration (signing, hooks). When the merge fails, whether git
    /// refused to start it over uncommitted changes it would overwrite or it
    /// stopped on a conflict, the project is left as it was and the error
    /// carries what git said.
    fn apply(&self, branch: &str) -> Result<(), VcsError> {
        self.require_repo()?;
        self.ready_to_merge()
            .and_then(|()| {
                self.output(
                    self.git(&self.root)
                        .args(self.identity(&self.root))
                        .args(["merge", "--no-ff", "--no-edit", "--end-of-options"])
                        .arg(branch),
                )
            })
            .and_then(|output| {
                if output.status.success() {
                    Ok(())
                } else {
                    self.abort_merge();
                    Err(failed("merge", &output, MERGE_NOT_APPLIED))
                }
            })
    }

    /// Removes the worktree as [`Vcs::remove_worktree`] does, then deletes
    /// the branch.
    fn discard(&self, branch: &str, worktree: &Path) -> Result<(), VcsError> {
        self.remove_worktree(worktree)
            .and_then(|()| {
                self.run(
                    "branch -D",
                    self.git(&self.root)
                        .args(["branch", "-D", "--end-of-options", branch]),
                )
            })
            .map(drop)
    }

    /// `git worktree remove --force`, or, when the worktree was already
    /// deleted by hand, `git worktree prune` to drop git's record of it.
    fn remove_worktree(&self, worktree: &Path) -> Result<(), VcsError> {
        self.require_repo()?;
        let mut remove = self.git(&self.root);
        if worktree.exists() {
            remove
                .args(["worktree", "remove", "--force", "--end-of-options"])
                .arg(worktree);
        } else {
            remove.args(["worktree", "prune"]);
        }
        self.run("worktree remove", &mut remove).map(drop)
    }

    /// `git status --porcelain -z`, with new files listed one by one and a
    /// rename as a deletion and a new file.
    fn worktree_changes(&self, worktree: &Path) -> Result<Vec<String>, VcsError> {
        self.run(
            "status",
            self.git(worktree).args([
                "status",
                "--porcelain=v1",
                "-z",
                "--untracked-files=all",
                "--no-renames",
            ]),
        )
        .map(|listing| parse_status(&listing))
    }

    /// `git checkout HEAD --` for the paths the last commit has, and
    /// `git clean -f --` for the rest.
    fn revert_paths(&self, worktree: &Path, paths: &[String]) -> Result<(), VcsError> {
        let mut listed = self.git(worktree);
        listed.args(["ls-tree", "-r", "-z", "--name-only", "HEAD", "--"]);
        self.run("ls-tree", listed.args(paths))
            .and_then(|committed| {
                let committed: BTreeSet<&str> = committed.split('\0').collect();
                let (tracked, new): (Vec<&String>, Vec<&String>) = paths
                    .iter()
                    .partition(|path| committed.contains(path.as_str()));
                self.on_paths(worktree, "checkout", &["checkout", "HEAD", "--"], &tracked)
                    .and_then(|()| {
                        self.on_paths(worktree, "clean", &["clean", "-f", "-q", "--"], &new)
                    })
            })
    }
}

/// The commits to compare: from the task's recorded `base` when there is one
/// (still right after the branch is merged), otherwise from where the branch
/// diverged from HEAD.
fn range(base: Option<&str>, branch: &str) -> String {
    match base {
        Some(base) => format!("{base}..{branch}"),
        None => format!("HEAD...{branch}"),
    }
}

/// Whether `a` and `b` name the same directory, comparing canonical forms so
/// symlinks (macOS's /tmp, /var) and Windows path spellings agree.
fn same_dir(a: &Path, b: &Path) -> bool {
    match (dunce::canonicalize(a), dunce::canonicalize(b)) {
        (Ok(a), Ok(b)) => a == b,
        _ => a == b,
    }
}

/// Why [`Vcs::apply`] will not start a merge: a [`VcsError::Failed`] for
/// `merge` that gives `reason` and [`MERGE_NOT_APPLIED`].
fn refusal(reason: &str) -> VcsError {
    VcsError::Failed {
        command: "merge".to_string(),
        stderr: format!("{reason}.\n{MERGE_NOT_APPLIED}"),
    }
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

/// The paths in `git status --porcelain=v1 -z`: each entry is two status
/// letters, a space, and the path.
fn parse_status(listing: &str) -> Vec<String> {
    listing
        .split('\0')
        .filter_map(|entry| entry.get(3..))
        .filter(|path| !path.is_empty())
        .map(str::to_string)
        .collect()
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
