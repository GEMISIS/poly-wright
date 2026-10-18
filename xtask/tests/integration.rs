//! Integration tests for the `xtask` binary: spawn it and check its exit
//! codes and output, end to end through `main` and `dispatch`.

use std::ffi::OsStr;
use std::path::Path;
use std::process::Command;

/// Run the compiled `xtask` from `dir` and return (success, stdout, stderr).
fn run_xtask_in(dir: &Path, args: &[&str]) -> (bool, String, String) {
    run_xtask_with(dir, args, &[])
}

/// [`run_xtask_in`] with `env` added to the environment.
fn run_xtask_with(dir: &Path, args: &[&str], env: &[(&str, &OsStr)]) -> (bool, String, String) {
    let output = Command::new(env!("CARGO_BIN_EXE_xtask"))
        .args(args)
        .envs(env.iter().copied())
        .current_dir(dir)
        .output()
        .expect("spawning the xtask binary");
    (
        output.status.success(),
        String::from_utf8_lossy(&output.stdout).into_owned(),
        String::from_utf8_lossy(&output.stderr).into_owned(),
    )
}

/// The workspace root: xtask's parent directory.
fn workspace_root() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("xtask sits under the workspace root")
}

#[test]
fn help_lists_every_command() {
    for spelling in [&[][..], &["help"], &["--help"], &["-h"]] {
        let (ok, stdout, _) = run_xtask_in(workspace_root(), spelling);
        assert!(ok, "{spelling:?} should exit 0");
        assert!(stdout.contains("Usage: cargo xtask"), "{stdout}");
        for command in ["coverage", "structure", "version", "debug", "hooks", "demo"] {
            assert!(stdout.contains(command), "{command} missing from {stdout}");
        }
    }
}

#[test]
fn an_unknown_command_exits_nonzero_and_names_itself() {
    let (ok, _, stderr) = run_xtask_in(workspace_root(), &["frobnicate"]);
    assert!(!ok, "an unknown command should fail");
    assert!(stderr.contains("unknown command `frobnicate`"), "{stderr}");
}

#[test]
fn a_bad_argument_exits_nonzero() {
    let (ok, _, stderr) = run_xtask_in(workspace_root(), &["structure", "--bogus"]);
    assert!(!ok);
    assert!(stderr.contains("--bogus"), "{stderr}");
}

#[test]
fn structure_passes_on_the_real_workspace() {
    let (ok, stdout, stderr) = run_xtask_in(workspace_root(), &["structure"]);
    assert!(ok, "structure failed on the real tree:\n{stdout}\n{stderr}");
    assert!(stdout.starts_with("structure: "), "{stdout}");
}

#[test]
fn structure_list_prints_every_counted_file() {
    let (ok, stdout, _) = run_xtask_in(workspace_root(), &["structure", "--list"]);
    assert!(ok);
    assert!(stdout.contains("xtask/src/structure.rs"), "{stdout}");
    assert!(
        !stdout.contains("xtask/tests/integration.rs"),
        "test files are not counted: {stdout}"
    );
}

#[test]
fn structure_outside_a_workspace_fails_clearly() {
    let dir = tempfile::tempdir().expect("creating a tempdir");
    let (ok, _, stderr) = run_xtask_in(dir.path(), &["structure"]);
    assert!(!ok, "structure should fail where there is no workspace");
    assert!(stderr.contains("crates"), "{stderr}");
}

/// A scratch git setup that sees no user or system configuration, so a global
/// `core.hooksPath` cannot send a test's hook into the real hooks directory.
struct Git {
    _tmp: tempfile::TempDir,
    root: std::path::PathBuf,
    config: std::path::PathBuf,
}

impl Git {
    fn new() -> Self {
        let tmp = tempfile::tempdir().expect("creating a tempdir");
        let root = tmp.path().to_path_buf();
        let config = root.join("gitconfig");
        std::fs::write(&config, "").expect("writing an empty git config");
        Self {
            _tmp: tmp,
            root,
            config,
        }
    }

    /// The environment that isolates git, for git and for xtask.
    fn env(&self) -> [(&'static str, &OsStr); 3] {
        [
            ("GIT_CONFIG_GLOBAL", self.config.as_os_str()),
            ("GIT_CONFIG_NOSYSTEM", OsStr::new("1")),
            ("GIT_CEILING_DIRECTORIES", self.root.as_os_str()),
        ]
    }

    /// Run `git <args>` in `dir`, which must succeed.
    fn run(&self, dir: &Path, args: &[&str]) {
        let status = Command::new("git")
            .args([
                "-c",
                "user.name=xtask",
                "-c",
                "user.email=xtask@example.invalid",
            ])
            .args([
                "-c",
                "commit.gpgsign=false",
                "-c",
                "init.defaultBranch=main",
            ])
            .args(args)
            .envs(self.env())
            .current_dir(dir)
            .status()
            .expect("spawning git");
        assert!(status.success(), "git {args:?} failed in {}", dir.display());
    }

    /// Copy the real hook source into `checkout`, and return its bytes.
    fn add_hook_source(checkout: &Path) -> Vec<u8> {
        let source = std::fs::read(workspace_root().join(".cargo-husky/hooks/pre-commit"))
            .expect("reading the hook source");
        let dir = checkout.join(".cargo-husky/hooks");
        std::fs::create_dir_all(&dir).expect("creating .cargo-husky/hooks");
        std::fs::write(dir.join("pre-commit"), &source).expect("copying the hook source");
        source
    }
}

#[cfg(unix)]
fn assert_executable(path: &Path) {
    use std::os::unix::fs::PermissionsExt;
    let mode = std::fs::metadata(path)
        .expect("reading the hook")
        .permissions()
        .mode();
    assert_eq!(mode & 0o777, 0o755, "{}", path.display());
}

#[cfg(not(unix))]
fn assert_executable(path: &Path) {
    assert!(path.is_file(), "{}", path.display());
}

/// The case cargo-husky misses: in a worktree `.git` is a file, and git runs
/// the main repository's hooks. `cargo xtask hooks` asks git where they are.
#[test]
fn hooks_installs_into_the_main_repository_from_a_worktree() {
    let git = Git::new();
    let repo = git.root.join("repo");
    std::fs::create_dir(&repo).expect("creating the repo dir");
    git.run(&repo, &["init", "-q"]);
    git.run(&repo, &["commit", "-q", "--allow-empty", "-m", "init"]);
    let worktree = git.root.join("worktree");
    let worktree_arg = worktree.to_str().expect("a UTF-8 temp path");
    git.run(&repo, &["worktree", "add", "-q", worktree_arg]);
    assert!(
        worktree.join(".git").is_file(),
        "a worktree's .git is a file"
    );
    let source = Git::add_hook_source(&worktree);
    let env = git.env();
    let xtask = |args: &[&str]| run_xtask_with(&worktree, args, &env);

    let (ok, _, stderr) = xtask(&["hooks", "--check"]);
    assert!(!ok, "nothing is installed yet");
    assert!(stderr.contains("is not installed"), "{stderr}");

    let (ok, stdout, stderr) = xtask(&["hooks"]);
    assert!(ok, "{stderr}");
    assert!(stdout.starts_with("hooks: installed"), "{stdout}");
    let installed = repo.join(".git/hooks/pre-commit");
    assert_eq!(
        std::fs::read(&installed).expect("the installed hook"),
        source
    );
    assert_executable(&installed);

    let (ok, stdout, _) = xtask(&["hooks"]);
    assert!(ok);
    assert!(stdout.contains("already up to date"), "{stdout}");
    let (ok, stdout, stderr) = xtask(&["hooks", "--check"]);
    assert!(ok, "{stdout}{stderr}");
}

#[test]
fn hooks_outside_a_git_checkout_fails_clearly() {
    let git = Git::new();
    Git::add_hook_source(&git.root);
    let (ok, _, stderr) = run_xtask_with(&git.root, &["hooks"], &git.env());
    assert!(!ok, "hooks should fail where there is no git checkout");
    assert!(stderr.contains("git hooks directory"), "{stderr}");
}

/// `git <args>` in `dir` under the isolated config, returning its stdout.
fn git_output(git: &Git, dir: &Path, args: &[&str]) -> String {
    let output = Command::new("git")
        .args(args)
        .envs(git.env())
        .current_dir(dir)
        .output()
        .expect("spawning git");
    assert!(output.status.success(), "git {args:?} failed");
    String::from_utf8_lossy(&output.stdout).into_owned()
}

/// The demo copy, committed by real git with no identity configured: the
/// fallback author goes in through `-c`, and the copy is a clean repository.
#[test]
fn demo_copies_the_sample_into_a_committed_repository() {
    let git = Git::new();
    let dir = git.root.join("demo").join("todo-web");
    let dir_arg = dir.to_str().expect("a UTF-8 temp path");
    let identity = [
        "GIT_AUTHOR_NAME",
        "GIT_AUTHOR_EMAIL",
        "GIT_COMMITTER_NAME",
        "GIT_COMMITTER_EMAIL",
        "EMAIL",
    ];
    let mut command = Command::new(env!("CARGO_BIN_EXE_xtask"));
    command
        .args(["demo", "--dir", dir_arg])
        .envs(git.env())
        .current_dir(workspace_root());
    for var in identity {
        command.env_remove(var);
    }
    let output = command.output().expect("spawning the xtask binary");
    let (stdout, stderr) = (
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr),
    );
    assert!(output.status.success(), "{stdout}\n{stderr}");

    for file in [
        "index.html",
        "app.js",
        "todo.js",
        "todo.test.js",
        "package.json",
        "README.md",
    ] {
        assert!(dir.join(file).is_file(), "{file} was not copied");
    }
    assert_eq!(
        git_output(&git, &dir, &["log", "--format=%an <%ae>|%s"]).trim(),
        "PolyWright <polywright@localhost>|Initial commit: the todo-web sample"
    );
    assert_eq!(git_output(&git, &dir, &["status", "--porcelain"]), "");
    assert!(
        stdout.contains(&format!("cargo run -p polywright -- open {dir_arg}")),
        "{stdout}"
    );
    assert!(
        stdout.contains(&format!("cargo run -p polywright -- chat {dir_arg}")),
        "{stdout}"
    );

    // A second run into the same folder is refused.
    let (ok, _, stderr) = run_xtask_with(workspace_root(), &["demo", "--dir", dir_arg], &git.env());
    assert!(!ok);
    assert!(stderr.contains("is not empty"), "{stderr}");
}

#[test]
fn hooks_rejects_an_unknown_argument() {
    let (ok, _, stderr) = run_xtask_in(workspace_root(), &["hooks", "--bogus"]);
    assert!(!ok);
    assert!(stderr.contains("--bogus"), "{stderr}");
}
