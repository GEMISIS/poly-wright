//! Git, only where the user wants it.
//!
//! Tasks no longer touch git: each works in a private workspace and its
//! changes land on their own ([`crate::landing`]). What is left here is what
//! the user asks for or agrees to: making a folder a repository (a one-way
//! door, only with their confirmation), committing each landed task when
//! they turn that on, and bringing in round 4's tasks, whose changes still
//! wait on a `polywright/<task>` branch in a git worktree.

use std::collections::BTreeSet;
use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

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
        /// The git subcommand, such as `commit`.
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
    /// Commit `paths` as they are in the project now, and nothing else, on
    /// the current branch with `message`: the user's "Commit each landed
    /// task to git". Paths git ignores are left out. Returns `false` when
    /// none of them changed.
    fn commit_paths(&self, paths: &[String], message: &str) -> Result<bool, VcsError>;
    /// The files a round 4 task's `branch` changed since `base`, the commit
    /// it started from; `None` (an older record) compares with where it
    /// diverged.
    fn changed_files(&self, base: Option<&str>, branch: &str)
    -> Result<Vec<ChangedFile>, VcsError>;
    /// The bytes of `path` at `rev` (a commit or branch), or `None` when it
    /// has no such file.
    fn show(&self, rev: &str, path: &str) -> Result<Option<Vec<u8>>, VcsError>;
    /// Remove a round 4 task's worktree, keeping its branch, which is the
    /// user's.
    fn remove_worktree(&self, worktree: &Path) -> Result<(), VcsError>;
}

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
    fn run_bytes(&self, name: &str, command: &mut Command) -> Result<Vec<u8>, VcsError> {
        self.output(command).and_then(|output| {
            if output.status.success() {
                Ok(output.stdout)
            } else {
                Err(failed(name, &output))
            }
        })
    }

    /// [`GitVcs::run_bytes`], as text.
    fn run(&self, name: &str, command: &mut Command) -> Result<String, VcsError> {
        self.run_bytes(name, command)
            .map(|stdout| String::from_utf8_lossy(&stdout).into_owned())
    }

    /// Ok when the project folder is a repository's root, otherwise
    /// [`VcsError::NotARepository`], or [`VcsError::Unavailable`] when git
    /// itself cannot run. A folder nested in another repository is reported
    /// as not a repository, so nothing is ever committed to the parent.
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

    /// The `-c` flags a commit in the project needs: none when the
    /// repository (or the user's git configuration) names who commits,
    /// otherwise PolyWright's own identity.
    fn identity(&self) -> &'static [&'static str] {
        let configured = ["user.name", "user.email"].into_iter().all(|key| {
            self.run(
                "config",
                self.git(&self.root).args(["config", "--get", key]),
            )
            .is_ok_and(|value| !value.trim().is_empty())
        });
        if configured { &[] } else { FALLBACK_IDENTITY }
    }

    /// A commit of PolyWright's own: it never signs or runs hooks, since a
    /// passphrase prompt or a project hook would stall it with no one
    /// watching.
    fn commit(&self) -> Command {
        let mut command = self.git(&self.root);
        command
            .args(self.identity())
            .args(["-c", "commit.gpgsign=false", "commit", "--no-verify"]);
        command
    }

    /// Of `paths`, the ones git ignores and does not track.
    fn ignored(&self, paths: &[String]) -> Result<BTreeSet<String>, VcsError> {
        if paths.is_empty() {
            return Ok(BTreeSet::new());
        }
        // check-ignore echoes each ignored path as it was given, one a line
        // (`-z` needs `--stdin`), and exits 1 when none is, 128 on an error.
        self.output(
            self.git(&self.root)
                .args(["-c", "core.quotePath=false", "check-ignore", "--"])
                .args(paths),
        )
        .and_then(|output| match output.status.code() {
            Some(0 | 1) => Ok(String::from_utf8_lossy(&output.stdout)
                .lines()
                .filter(|path| !path.is_empty())
                .map(str::to_string)
                .collect()),
            _ => Err(failed("check-ignore", &output)),
        })
    }

    /// Stage `paths` and commit them alone with `message`; `false` when
    /// they hold no change.
    fn commit_only(&self, paths: &[&String], message: &str) -> Result<bool, VcsError> {
        self.run(
            "add",
            self.git(&self.root).args(["add", "-A", "--"]).args(paths),
        )
        .and_then(|_| {
            self.run(
                "diff",
                self.git(&self.root)
                    .args(["diff", "--cached", "--name-only", "--"])
                    .args(paths),
            )
        })
        .and_then(|staged| match staged.trim().is_empty() {
            true => Ok(false),
            false => self
                .run(
                    "commit",
                    self.commit()
                        .args(["--only", "-m", message, "--"])
                        .args(paths),
                )
                .map(|_| true),
        })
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
            .and_then(|_| {
                self.run(
                    "commit",
                    self.commit()
                        .args(["--allow-empty", "-m", INITIAL_COMMIT_MESSAGE]),
                )
            })
            .map(drop)
    }

    /// `git add -A` and `git commit --only` on the paths git does not
    /// ignore, so whatever else the user has staged stays as it was.
    fn commit_paths(&self, paths: &[String], message: &str) -> Result<bool, VcsError> {
        self.require_repo()
            .and_then(|()| self.ignored(paths))
            .and_then(|ignored| {
                let paths: Vec<&String> = paths
                    .iter()
                    .filter(|path| !ignored.contains(*path))
                    .collect();
                match paths.is_empty() {
                    true => Ok(false),
                    false => self.commit_only(&paths, message),
                }
            })
    }

    /// `git diff --name-status` from where the branch started (or diverged
    /// from HEAD) to its tip. Renames and copies are reported under their
    /// new path as [`FileChange::Other`].
    fn changed_files(
        &self,
        base: Option<&str>,
        branch: &str,
    ) -> Result<Vec<ChangedFile>, VcsError> {
        self.require_repo()?;
        self.run(
            "diff",
            self.git(&self.root)
                .args(["diff", "--name-status", "-z", "--no-color", "--no-renames"])
                .arg(range(base, branch)),
        )
        .map(|listing| parse_name_status(&listing))
    }

    /// `git ls-tree` to see whether `rev` has `path`, then `git cat-file`
    /// for its bytes.
    fn show(&self, rev: &str, path: &str) -> Result<Option<Vec<u8>>, VcsError> {
        self.require_repo()
            .and_then(|()| {
                self.run(
                    "ls-tree",
                    self.git(&self.root)
                        .args([
                            "ls-tree",
                            "-z",
                            "--name-only",
                            "--end-of-options",
                            rev,
                            "--",
                        ])
                        .arg(path),
                )
            })
            .and_then(
                |listed| match listed.split('\0').any(|listed| listed == path) {
                    false => Ok(None),
                    true => self
                        .run_bytes(
                            "cat-file",
                            self.git(&self.root)
                                .args(["cat-file", "blob"])
                                .arg(format!("{rev}:{path}")),
                        )
                        .map(Some),
                },
            )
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

/// [`VcsError::Failed`] for the git subcommand `name`, with everything it
/// printed (stderr first), or its exit status when it printed nothing.
fn failed(name: &str, output: &Output) -> VcsError {
    let stderr = String::from_utf8_lossy(&output.stderr);
    let stdout = String::from_utf8_lossy(&output.stdout);
    let parts: Vec<&str> = [stderr.trim(), stdout.trim()]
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
