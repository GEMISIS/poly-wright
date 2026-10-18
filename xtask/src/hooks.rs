//! `cargo xtask hooks`: install the pre-commit hook where git runs it.
//!
//! ```text
//! cargo xtask hooks           install .cargo-husky/hooks/pre-commit
//! cargo xtask hooks --check   fail if the installed hook is missing or differs
//! ```
//!
//! cargo-husky (an xtask dev-dependency) installs the same hook when xtask's
//! tests are first built, but it looks for `.git` upward from the build output
//! directory. With a `CARGO_TARGET_DIR` outside the repository it finds
//! nothing, and in a git worktree `.git` is a file and the hooks git runs live
//! in the main repository, so it silently installs nothing. This command asks
//! git instead: `git rev-parse --git-path hooks` names the directory git
//! really runs hooks from, in a plain clone, a worktree, or under
//! `core.hooksPath`.
//!
//! Installing is idempotent: a hook that already matches, and is executable,
//! is left alone. A copy cargo-husky installed (the same script with its
//! two-line version header) counts as matching. A pre-commit hook that is
//! neither PolyWright's nor cargo-husky's is somebody's own, and is never
//! overwritten.

use anyhow::{Context, Result, bail};
use std::path::{Path, PathBuf};

use crate::runner::{RealRunner, Runner};

/// The hook script, relative to the workspace root.
pub const HOOK_SOURCE: &str = ".cargo-husky/hooks/pre-commit";

/// The hook's file name in the hooks directory.
pub const HOOK_NAME: &str = "pre-commit";

/// A line every version of PolyWright's hook carries, so an older copy is
/// recognised as ours and updated.
pub const HOOK_MARKER: &str = "PolyWright's pre-commit hook";

/// The line cargo-husky adds to every hook it installs.
pub const HUSKY_MARKER: &str = "This hook was set by cargo-husky";

/// What `cargo xtask hooks` was asked to do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HooksMode {
    /// Install or update the hook.
    Install,
    /// Check the installed hook without writing anything.
    Check,
}

impl HooksMode {
    /// Parse the arguments after `cargo xtask hooks`.
    pub fn parse(args: &[String]) -> Result<Self> {
        match args {
            [] => Ok(Self::Install),
            [flag] if flag == "--check" => Ok(Self::Check),
            _ => bail!(
                "unknown `hooks` arguments `{}` (expected nothing or `--check`)",
                args.join(" ")
            ),
        }
    }
}

/// The state of the installed hook, compared with [`HOOK_SOURCE`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HookState {
    /// It matches and is executable.
    Current,
    /// There is no pre-commit hook.
    Missing,
    /// It is an older or edited copy of PolyWright's hook.
    Stale,
    /// It matches but git cannot run it.
    NotExecutable,
    /// It is somebody else's pre-commit hook.
    Foreign,
}

impl HookState {
    /// What this state means, for a message that names the hook's path.
    pub fn describe(self) -> &'static str {
        match self {
            Self::Current => "matches .cargo-husky/hooks/pre-commit",
            Self::Missing => "is not installed",
            Self::Stale => "differs from .cargo-husky/hooks/pre-commit",
            Self::NotExecutable => "is not executable, so git skips it",
            Self::Foreign => "is not PolyWright's hook",
        }
    }

    /// What to do about this state.
    pub fn remedy(self) -> &'static str {
        match self {
            Self::Foreign => {
                "move it aside (for example to pre-commit.local) and run `cargo xtask hooks`; \
                 it is never overwritten"
            }
            _ => "run `cargo xtask hooks`",
        }
    }
}

/// The installed hook's path and state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HookStatus {
    /// Where git looks for the pre-commit hook.
    pub path: PathBuf,
    /// How it compares with [`HOOK_SOURCE`].
    pub state: HookState,
}

impl HookStatus {
    /// What is wrong and what to do about it, naming the hook's path.
    pub fn problem(&self) -> String {
        format!(
            "the pre-commit hook at {} {}; {}",
            self.path.display(),
            self.state.describe(),
            self.state.remedy()
        )
    }
}

/// The directory git runs hooks from, for the checkout at `root`.
///
/// git prints it relative to `root` in a plain clone (`.git/hooks`) and
/// absolute in a worktree, so it is joined onto `root`.
pub fn hooks_dir(runner: &dyn Runner, root: &Path) -> Result<PathBuf> {
    let root_arg = root.to_string_lossy();
    let reported = runner
        .capture(
            "git",
            &["-C", &root_arg, "rev-parse", "--git-path", "hooks"],
        )
        .context("finding the git hooks directory: is this a git checkout, with git on PATH?")?;
    let reported = reported.trim();
    anyhow::ensure!(
        !reported.is_empty(),
        "`git rev-parse --git-path hooks` printed nothing"
    );
    Ok(root.join(reported))
}

/// The script's lines with cargo-husky's version header removed: it adds a
/// `#` line and a `# This hook was set by cargo-husky ...` line after the
/// shebang. Comparing lines also ignores CRLF line endings.
pub fn script_lines(script: &str) -> Vec<&str> {
    let mut lines: Vec<&str> = script.lines().collect();
    let husky_header =
        lines.get(1) == Some(&"#") && lines.get(2).is_some_and(|line| line.contains(HUSKY_MARKER));
    if husky_header {
        lines.drain(1..3);
    }
    lines
}

/// How the hook at `installed` (its bytes, or `None` if there is none)
/// compares with `source`. `executable` is whether git can run it.
pub fn state(installed: Option<&[u8]>, executable: bool, source: &str) -> HookState {
    let Some(installed) = installed else {
        return HookState::Missing;
    };
    let installed = String::from_utf8_lossy(installed);
    if script_lines(&installed) == script_lines(source) {
        if executable {
            HookState::Current
        } else {
            HookState::NotExecutable
        }
    } else if installed.contains(HOOK_MARKER) || installed.contains(HUSKY_MARKER) {
        HookState::Stale
    } else {
        HookState::Foreign
    }
}

/// Read the hook at `path`: its bytes, or `None` if there is no file.
fn read_installed(path: &Path) -> Result<Option<Vec<u8>>> {
    match std::fs::read(path) {
        Ok(bytes) => Ok(Some(bytes)),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(err) => Err(err).with_context(|| format!("reading {}", path.display())),
    }
}

/// Whether git can run the file at `path`: on Unix, an execute bit is set.
#[cfg(unix)]
pub fn is_executable(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    std::fs::metadata(path).is_ok_and(|meta| meta.permissions().mode() & 0o111 != 0)
}

/// Whether git can run the file at `path`: on Windows, git runs any hook
/// through its own shell, so any file will do.
#[cfg(not(unix))]
pub fn is_executable(path: &Path) -> bool {
    path.is_file()
}

/// Make the file at `path` executable (`rwxr-xr-x`).
#[cfg(unix)]
fn make_executable(path: &Path) -> Result<()> {
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755))
        .with_context(|| format!("making {} executable", path.display()))
}

/// Windows has no execute bit to set.
#[cfg(not(unix))]
fn make_executable(_path: &Path) -> Result<()> {
    Ok(())
}

/// Read the hook source under `root`.
fn read_source(root: &Path) -> Result<String> {
    crate::workspace::read(root, HOOK_SOURCE)
}

/// The installed hook's path and state, for the checkout at `root`.
pub fn status(runner: &dyn Runner, root: &Path) -> Result<HookStatus> {
    let source = read_source(root)?;
    let path = hooks_dir(runner, root)?.join(HOOK_NAME);
    let installed = read_installed(&path)?;
    let state = state(installed.as_deref(), is_executable(&path), &source);
    Ok(HookStatus { path, state })
}

/// Install the hook for the checkout at `root`, unless it is already current.
///
/// Returns the status found before installing: [`HookState::Current`] means
/// nothing was written.
pub fn install(runner: &dyn Runner, root: &Path) -> Result<HookStatus> {
    let found = status(runner, root)?;
    match found.state {
        HookState::Current => return Ok(found),
        HookState::Foreign => bail!("{}", found.problem()),
        HookState::Missing | HookState::Stale | HookState::NotExecutable => {}
    }
    let dir = found.path.parent().unwrap_or(root);
    std::fs::create_dir_all(dir).with_context(|| format!("creating {}", dir.display()))?;
    std::fs::write(&found.path, read_source(root)?)
        .with_context(|| format!("writing {}", found.path.display()))?;
    make_executable(&found.path)?;
    Ok(found)
}

/// The warning `cargo xtask structure` prints when the hook is not current,
/// or `None` when it is.
pub fn stale_warning(runner: &dyn Runner, root: &Path) -> Option<String> {
    match status(runner, root) {
        Ok(found) if found.state == HookState::Current => None,
        Ok(found) => Some(found.problem()),
        Err(err) => Some(format!(
            "could not check the pre-commit hook ({err:#}); run `cargo xtask hooks`"
        )),
    }
}

/// Run `mode` against the working directory, which must be the workspace
/// root of a git checkout.
pub fn run(mode: HooksMode) -> Result<()> {
    run_in(&RealRunner, Path::new("."), mode)
}

/// Run `mode` for the checkout at `root`, printing what happened.
pub fn run_in(runner: &dyn Runner, root: &Path, mode: HooksMode) -> Result<()> {
    let found = match mode {
        HooksMode::Check => status(runner, root)?,
        HooksMode::Install => install(runner, root)?,
    };
    match (mode, found.state) {
        (HooksMode::Check, HookState::Current) => {
            println!("hooks: {} {}", found.path.display(), found.state.describe());
        }
        (HooksMode::Check, _) => bail!("{}", found.problem()),
        (HooksMode::Install, HookState::Current) => {
            println!("hooks: {} is already up to date", found.path.display());
        }
        (HooksMode::Install, _) => {
            println!("hooks: installed {HOOK_SOURCE} as {}", found.path.display());
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::runner::mock::MockRunner;

    const SOURCE: &str = "#!/usr/bin/env bash\n# PolyWright's pre-commit hook. v2\nset -e\n";

    fn args(items: &[&str]) -> Vec<String> {
        items.iter().map(|s| (*s).to_owned()).collect()
    }

    /// A checkout with the hook source in it.
    fn checkout() -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join(HOOK_SOURCE);
        std::fs::create_dir_all(source.parent().unwrap()).unwrap();
        std::fs::write(source, SOURCE).unwrap();
        dir
    }

    /// A runner on which git reports `hooks` as the hooks directory, `times`
    /// times.
    fn git_says(hooks: &str, times: usize) -> MockRunner {
        MockRunner::new().with_captures(vec![Ok(format!("{hooks}\n")); times])
    }

    /// The hook the way cargo-husky installs `source`.
    fn husky_copy(source: &str) -> String {
        let mut lines: Vec<&str> = source.lines().collect();
        lines.insert(1, "#");
        lines.insert(
            2,
            "# This hook was set by cargo-husky v1.5.0: https://example.invalid",
        );
        lines.join("\n") + "\n"
    }

    #[test]
    fn mode_parses_its_forms() {
        assert_eq!(HooksMode::parse(&[]).unwrap(), HooksMode::Install);
        assert_eq!(
            HooksMode::parse(&args(&["--check"])).unwrap(),
            HooksMode::Check
        );
        let err = HooksMode::parse(&args(&["--force"])).unwrap_err();
        assert!(err.to_string().contains("`--force`"), "{err}");
    }

    #[test]
    fn the_real_hook_source_carries_the_marker() {
        let source = read_source(&crate::workspace::workspace_root()).unwrap();
        assert!(source.starts_with("#!"), "{source}");
        assert!(source.contains(HOOK_MARKER));
        assert!(!source.contains(HUSKY_MARKER));
    }

    #[test]
    fn the_hooks_dir_is_asked_of_git_and_joined_onto_the_root() {
        let mock = git_says(".git/hooks", 1);
        let root = Path::new("/w");
        assert_eq!(
            hooks_dir(&mock, root).unwrap(),
            PathBuf::from("/w/.git/hooks")
        );
        assert_eq!(
            mock.calls.borrow()[0].args,
            args(&["-C", "/w", "rev-parse", "--git-path", "hooks"])
        );
        // A worktree's answer is absolute, in the main repository.
        let worktree = git_says("/main/.git/hooks", 1);
        assert_eq!(
            hooks_dir(&worktree, root).unwrap(),
            PathBuf::from("/main/.git/hooks")
        );
    }

    #[test]
    fn the_hooks_dir_fails_outside_git_or_on_an_empty_answer() {
        let not_git = MockRunner::new().with_captures(vec![Err("not a git repository".to_owned())]);
        let err = hooks_dir(&not_git, Path::new(".")).unwrap_err();
        assert!(
            format!("{err:#}").contains("not a git repository"),
            "{err:#}"
        );
        let empty = git_says("  ", 1);
        let err = hooks_dir(&empty, Path::new(".")).unwrap_err();
        assert!(err.to_string().contains("printed nothing"), "{err}");
    }

    #[test]
    fn script_lines_drops_only_a_cargo_husky_header() {
        assert_eq!(script_lines(&husky_copy(SOURCE)), script_lines(SOURCE));
        assert_eq!(script_lines("a\r\nb\r\n"), vec!["a", "b"]);
        // A `#` line alone, or a husky line out of place, is kept.
        assert_eq!(script_lines("#!/bin/sh\n#\nset -e\n").len(), 3);
        assert_eq!(
            script_lines("#!/bin/sh\n# x\n# This hook was set by cargo-husky\n").len(),
            3
        );
        assert_eq!(script_lines("#!/bin/sh\n#\n").len(), 2);
    }

    #[test]
    fn state_tells_every_case_apart() {
        let current = SOURCE.as_bytes();
        assert_eq!(state(None, false, SOURCE), HookState::Missing);
        assert_eq!(state(Some(current), true, SOURCE), HookState::Current);
        assert_eq!(
            state(Some(current), false, SOURCE),
            HookState::NotExecutable
        );
        let husky = husky_copy(SOURCE);
        assert_eq!(
            state(Some(husky.as_bytes()), true, SOURCE),
            HookState::Current
        );
        let older = "#!/usr/bin/env bash\n# PolyWright's pre-commit hook. v1\n";
        assert_eq!(
            state(Some(older.as_bytes()), true, SOURCE),
            HookState::Stale
        );
        let older_husky = husky_copy(older);
        assert_eq!(
            state(Some(older_husky.as_bytes()), true, SOURCE),
            HookState::Stale
        );
        let husky_default = "#!/bin/sh\n#\n# This hook was set by cargo-husky v1.5.0\ncargo test\n";
        assert_eq!(
            state(Some(husky_default.as_bytes()), true, SOURCE),
            HookState::Stale
        );
        let theirs = b"#!/bin/sh\nmake lint\n";
        assert_eq!(state(Some(theirs), true, SOURCE), HookState::Foreign);
        for found in [
            HookState::Current,
            HookState::Missing,
            HookState::Stale,
            HookState::NotExecutable,
            HookState::Foreign,
        ] {
            assert!(!found.describe().is_empty());
            assert!(found.remedy().contains("cargo xtask hooks"));
        }
    }

    #[test]
    fn install_writes_an_executable_copy_then_leaves_it_alone() {
        let dir = checkout();
        let mock = git_says(".git/hooks", 3);
        let hook = dir.path().join(".git/hooks/pre-commit");

        let first = install(&mock, dir.path()).unwrap();
        assert_eq!(first.state, HookState::Missing);
        assert_eq!(first.path, hook);
        assert_eq!(std::fs::read_to_string(&hook).unwrap(), SOURCE);
        assert!(is_executable(&hook));

        let second = install(&mock, dir.path()).unwrap();
        assert_eq!(second.state, HookState::Current);
        assert_eq!(std::fs::read_to_string(&hook).unwrap(), SOURCE);
        assert_eq!(status(&mock, dir.path()).unwrap().state, HookState::Current);
    }

    #[test]
    fn install_updates_a_stale_hook_and_restores_the_execute_bit() {
        let dir = checkout();
        let hooks = dir.path().join("hooks");
        std::fs::create_dir_all(&hooks).unwrap();
        let hook = hooks.join(HOOK_NAME);
        std::fs::write(
            &hook,
            husky_copy("#!/bin/sh\n# PolyWright's pre-commit hook. v1\n"),
        )
        .unwrap();
        let mock = git_says(hooks.to_str().unwrap(), 2);
        assert_eq!(install(&mock, dir.path()).unwrap().state, HookState::Stale);
        assert_eq!(std::fs::read_to_string(&hook).unwrap(), SOURCE);
        assert!(is_executable(&hook));
        assert_eq!(
            install(&mock, dir.path()).unwrap().state,
            HookState::Current
        );
    }

    #[cfg(unix)]
    #[test]
    fn install_makes_a_matching_but_unrunnable_hook_executable() {
        use std::os::unix::fs::PermissionsExt;
        let dir = checkout();
        let hooks = dir.path().join("hooks");
        std::fs::create_dir_all(&hooks).unwrap();
        let hook = hooks.join(HOOK_NAME);
        std::fs::write(&hook, SOURCE).unwrap();
        std::fs::set_permissions(&hook, std::fs::Permissions::from_mode(0o644)).unwrap();
        let mock = git_says(hooks.to_str().unwrap(), 1);
        assert_eq!(
            install(&mock, dir.path()).unwrap().state,
            HookState::NotExecutable
        );
        assert!(is_executable(&hook));
    }

    #[test]
    fn install_never_overwrites_somebody_elses_hook() {
        let dir = checkout();
        let hooks = dir.path().join("hooks");
        std::fs::create_dir_all(&hooks).unwrap();
        let hook = hooks.join(HOOK_NAME);
        std::fs::write(&hook, "#!/bin/sh\nmake lint\n").unwrap();
        let mock = git_says(hooks.to_str().unwrap(), 1);
        let err = install(&mock, dir.path()).unwrap_err();
        assert!(err.to_string().contains("not PolyWright's hook"), "{err}");
        assert!(err.to_string().contains("move it aside"), "{err}");
        assert_eq!(
            std::fs::read_to_string(&hook).unwrap(),
            "#!/bin/sh\nmake lint\n"
        );
    }

    #[test]
    fn install_fails_without_a_source_a_git_answer_or_a_readable_hook() {
        let empty = tempfile::tempdir().unwrap();
        let err = install(&git_says(".git/hooks", 1), empty.path()).unwrap_err();
        assert!(err.to_string().contains(HOOK_SOURCE), "{err}");

        let dir = checkout();
        assert!(install(&MockRunner::new(), dir.path()).is_err());

        // The hook path is a directory: it cannot be read as a file.
        std::fs::create_dir_all(dir.path().join("hooks/pre-commit")).unwrap();
        let err = install(&git_says("hooks", 1), dir.path()).unwrap_err();
        assert!(err.to_string().starts_with("reading "), "{err}");
    }

    /// Dangling symlinks read as missing but cannot be written through.
    #[cfg(unix)]
    #[test]
    fn install_fails_when_the_hooks_dir_or_hook_cannot_be_written() {
        let dir = checkout();
        let nowhere = dir.path().join("nowhere/at/all");
        std::os::unix::fs::symlink(&nowhere, dir.path().join("dangling-dir")).unwrap();
        let err = install(&git_says("dangling-dir", 1), dir.path()).unwrap_err();
        assert!(err.to_string().starts_with("creating "), "{err}");

        let hooks = dir.path().join("hooks");
        std::fs::create_dir_all(&hooks).unwrap();
        std::os::unix::fs::symlink(&nowhere, hooks.join(HOOK_NAME)).unwrap();
        let err = install(&git_says("hooks", 1), dir.path()).unwrap_err();
        assert!(err.to_string().starts_with("writing "), "{err}");
    }

    #[test]
    fn stale_warning_is_silent_only_for_a_current_hook() {
        let dir = checkout();
        let hooks = dir.path().join("hooks");
        let mock = git_says(hooks.to_str().unwrap(), 3);
        let missing = stale_warning(&mock, dir.path()).unwrap();
        assert!(missing.contains("is not installed"), "{missing}");
        assert!(missing.ends_with("run `cargo xtask hooks`"), "{missing}");
        install(&mock, dir.path()).unwrap();
        assert_eq!(stale_warning(&mock, dir.path()), None);
        let failed = stale_warning(&mock, dir.path()).unwrap();
        assert!(failed.contains("could not check"), "{failed}");
    }

    #[test]
    fn run_in_installs_reports_and_checks() {
        let dir = checkout();
        let mock = git_says(".git/hooks", 4);
        assert!(run_in(&mock, dir.path(), HooksMode::Check).is_err());
        run_in(&mock, dir.path(), HooksMode::Install).unwrap();
        run_in(&mock, dir.path(), HooksMode::Install).unwrap();
        run_in(&mock, dir.path(), HooksMode::Check).unwrap();
        assert!(run_in(&mock, dir.path(), HooksMode::Check).is_err());
        assert!(run_in(&MockRunner::new(), dir.path(), HooksMode::Install).is_err());
    }
}
