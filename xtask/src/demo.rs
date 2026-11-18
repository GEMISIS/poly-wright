//! `cargo xtask demo`: a fresh copy of `samples/todo-web` to try PolyWright
//! on.
//!
//! ```text
//! cargo xtask demo               copy into a new folder under the OS temp dir
//! cargo xtask demo --dir PATH    copy into PATH, which must be new or empty
//! ```
//!
//! The copy is made its own git repository with one commit, since specialist
//! tasks work on branches of it, and it is kept after the command exits. The
//! commit uses the user's git identity, or `PolyWright <polywright@localhost>`
//! (through `-c`, never written to any config) when none is configured. It is
//! never signed: the repository is a local scratch copy. The command ends by
//! printing how to open the copy in the window and in the terminal.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};

use crate::runner::{RealRunner, Runner};
use crate::workspace;

/// The sample, relative to the workspace root.
pub const SAMPLE: &str = "samples/todo-web";

/// The commit message of the copy's one commit.
pub const COMMIT_MESSAGE: &str = "Initial commit: the todo-web sample";

/// The identity used for each key git has no value for.
pub const FALLBACK_IDENTITY: [(&str, &str); 2] = [
    ("user.name", "PolyWright"),
    ("user.email", "polywright@localhost"),
];

/// Entries never copied: another repository's metadata, PolyWright's state,
/// and installed packages.
pub const SKIPPED: &[&str] = &[".git", ".polywright", "node_modules"];

/// Where `cargo xtask demo` puts the copy.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DemoMode {
    /// The folder to copy into, or `None` for a new one under the OS temp dir.
    pub dir: Option<PathBuf>,
}

impl DemoMode {
    /// Parse the arguments after `cargo xtask demo`.
    pub fn parse(args: &[String]) -> Result<Self> {
        match args {
            [] => Ok(Self::default()),
            [flag, dir] if flag == "--dir" => Ok(Self {
                dir: Some(PathBuf::from(dir)),
            }),
            [flag] if flag == "--dir" => {
                bail!("`--dir` needs a folder, e.g. `cargo xtask demo --dir ~/todo-demo`")
            }
            _ => bail!(
                "unknown `demo` arguments `{}` (expected nothing, or `--dir <PATH>`)",
                args.join(" ")
            ),
        }
    }
}

/// Make the copy for `mode` and print what to do next.
pub fn run(mode: DemoMode) -> Result<()> {
    let dir = match mode.dir {
        Some(dir) => dir,
        None => fresh_dir(&std::env::temp_dir(), &stamp())?,
    };
    print!(
        "{}",
        create(&RealRunner, &workspace::workspace_root(), &dir)?
    );
    Ok(())
}

/// The local time, for a folder name: `20261018-091500`.
pub fn stamp() -> String {
    let now = crate::version::local_now();
    format!(
        "{:04}{:02}{:02}-{:02}{:02}{:02}",
        now.year(),
        u8::from(now.month()),
        now.day(),
        now.hour(),
        now.minute(),
        now.second()
    )
}

/// A new folder under `temp`, `polywright-demo-<stamp>[-N]/todo-web`, whose
/// parent this call created, so the project is named `todo-web` and nothing
/// else can be in it.
pub fn fresh_dir(temp: &Path, stamp: &str) -> Result<PathBuf> {
    for attempt in 0..100 {
        let name = match attempt {
            0 => format!("polywright-demo-{stamp}"),
            n => format!("polywright-demo-{stamp}-{n}"),
        };
        let parent = temp.join(name);
        match std::fs::create_dir(&parent) {
            Ok(()) => return Ok(parent.join("todo-web")),
            Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(err) => {
                return Err(err).with_context(|| format!("creating {}", parent.display()));
            }
        }
    }
    bail!("every demo folder name under {} is taken", temp.display())
}

/// Copy the sample under `root` into `dir`, make `dir` a git repository with
/// one commit, and return what to print: what was done and what to run next.
///
/// Refuses a `dir` that already has something in it.
pub fn create(runner: &dyn Runner, root: &Path, dir: &Path) -> Result<String> {
    let sample = root.join(SAMPLE);
    anyhow::ensure!(
        sample.is_dir(),
        "{} is missing: run this from a PolyWright checkout",
        sample.display()
    );
    prepare(dir)?;
    let files = copy_tree(&sample, dir)?;
    git(runner, dir, &["init", "-q"])?;
    git(runner, dir, &["add", "-A"])?;
    let mut commit = missing_identity(runner, dir);
    commit.extend(
        [
            "-c",
            "commit.gpgsign=false",
            "commit",
            "-q",
            "-m",
            COMMIT_MESSAGE,
        ]
        .map(str::to_owned),
    );
    let commit: Vec<&str> = commit.iter().map(String::as_str).collect();
    git(runner, dir, &commit)?;
    Ok(next_steps(dir, files))
}

/// Create `dir`, or accept it if it exists and is empty.
fn prepare(dir: &Path) -> Result<()> {
    if dir.exists() {
        let mut entries =
            std::fs::read_dir(dir).with_context(|| format!("reading {}", dir.display()))?;
        anyhow::ensure!(
            entries.next().is_none(),
            "{} is not empty; choose a new folder",
            dir.display()
        );
        return Ok(());
    }
    std::fs::create_dir_all(dir).with_context(|| format!("creating {}", dir.display()))
}

/// Copy everything under `from` into `to` except [`SKIPPED`] entries, and
/// return how many files were copied.
pub fn copy_tree(from: &Path, to: &Path) -> Result<usize> {
    let mut entries: Vec<_> = std::fs::read_dir(from)
        .with_context(|| format!("reading {}", from.display()))?
        .collect::<std::io::Result<_>>()
        .with_context(|| format!("reading {}", from.display()))?;
    entries.sort_by_key(std::fs::DirEntry::file_name);
    let mut files = 0;
    for entry in entries {
        let name = entry.file_name();
        if SKIPPED.iter().any(|skipped| name == *skipped) {
            continue;
        }
        let (source, target) = (entry.path(), to.join(&name));
        if source.is_dir() {
            std::fs::create_dir_all(&target)
                .with_context(|| format!("creating {}", target.display()))?;
            files += copy_tree(&source, &target)?;
        } else {
            std::fs::copy(&source, &target)
                .with_context(|| format!("copying {} to {}", source.display(), target.display()))?;
            files += 1;
        }
    }
    Ok(files)
}

/// `-c key=value` for each [`FALLBACK_IDENTITY`] key the repository at `dir`
/// has no value for.
fn missing_identity(runner: &dyn Runner, dir: &Path) -> Vec<String> {
    let dir_arg = dir.to_string_lossy();
    let mut args = Vec::new();
    for (key, value) in FALLBACK_IDENTITY {
        let configured = runner
            .capture("git", &["-C", &dir_arg, "config", key])
            .is_ok_and(|found| !found.trim().is_empty());
        if !configured {
            args.push("-c".to_owned());
            args.push(format!("{key}={value}"));
        }
    }
    args
}

/// Run `git -C <dir> <args>`, which must succeed.
fn git(runner: &dyn Runner, dir: &Path, args: &[&str]) -> Result<()> {
    let dir_arg = dir.to_string_lossy();
    let mut full = vec!["-C", &dir_arg];
    full.extend_from_slice(args);
    if !runner.run("git", &full, &[])? {
        bail!("`git {}` failed in {}", args.join(" "), dir.display());
    }
    Ok(())
}

/// What the command prints once the copy is ready.
pub fn next_steps(dir: &Path, files: usize) -> String {
    let shown = shell_quote(&dir.to_string_lossy());
    format!(
        "demo: copied {SAMPLE} ({files} files) to {} and committed it\n\n\
         Next:\n  cargo run -p polywright -- open {shown}\n  cargo run -p polywright -- chat {shown}\n\n\
         The folder is kept; delete it when you are done.\n",
        dir.display()
    )
}

/// `text` as one shell word: unchanged when it is plainly safe, otherwise in
/// single quotes.
pub fn shell_quote(text: &str) -> String {
    let plain = !text.is_empty()
        && text
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "/\\._-:~+@%,".contains(c));
    if plain {
        text.to_owned()
    } else {
        format!("'{}'", text.replace('\'', r"'\''"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::runner::mock::MockRunner;

    fn args(items: &[&str]) -> Vec<String> {
        items.iter().map(|s| (*s).to_owned()).collect()
    }

    /// A checkout with a small sample in it, plus entries that are never copied.
    fn checkout() -> tempfile::TempDir {
        let root = tempfile::tempdir().unwrap();
        let sample = root.path().join(SAMPLE);
        for (path, text) in [
            ("index.html", "<!doctype html>"),
            ("src/todo.js", "export {};"),
            ("node_modules/left-pad/index.js", "x"),
            (".git/HEAD", "ref"),
            (".polywright/project.toml", "x"),
        ] {
            let file = sample.join(path);
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            std::fs::write(file, text).unwrap();
        }
        root
    }

    #[test]
    fn mode_parses_its_forms() {
        assert_eq!(DemoMode::parse(&[]).unwrap(), DemoMode::default());
        assert_eq!(
            DemoMode::parse(&args(&["--dir", "/tmp/x"])).unwrap(),
            DemoMode {
                dir: Some(PathBuf::from("/tmp/x"))
            }
        );
        let err = DemoMode::parse(&args(&["--dir"])).unwrap_err();
        assert!(err.to_string().contains("needs a folder"), "{err}");
        let err = DemoMode::parse(&args(&["--bogus"])).unwrap_err();
        assert!(err.to_string().contains("`--bogus`"), "{err}");
    }

    #[test]
    fn a_fresh_dir_is_new_and_named_todo_web() {
        let temp = tempfile::tempdir().unwrap();
        let first = fresh_dir(temp.path(), "20261018-091500").unwrap();
        assert_eq!(
            first,
            temp.path().join("polywright-demo-20261018-091500/todo-web")
        );
        assert!(first.parent().unwrap().is_dir());
        assert!(
            !first.exists(),
            "the project folder itself is left to create"
        );
        let second = fresh_dir(temp.path(), "20261018-091500").unwrap();
        assert_eq!(
            second,
            temp.path()
                .join("polywright-demo-20261018-091500-1/todo-web")
        );
    }

    #[test]
    fn a_fresh_dir_under_a_file_fails() {
        let temp = tempfile::tempdir().unwrap();
        let file = temp.path().join("file");
        std::fs::write(&file, "").unwrap();
        let err = fresh_dir(&file, "s").unwrap_err();
        assert!(format!("{err:#}").starts_with("creating "), "{err:#}");
    }

    #[test]
    fn the_stamp_is_a_date_and_time() {
        let stamp = stamp();
        assert_eq!(stamp.len(), 15, "{stamp}");
        assert_eq!(stamp.chars().nth(8), Some('-'));
    }

    #[test]
    fn create_copies_the_sample_and_commits_it_with_a_fallback_identity() {
        let root = checkout();
        let target = tempfile::tempdir().unwrap();
        let dir = target.path().join("todo-web");
        // git knows the user's name but not their email.
        let runner = MockRunner::new().with_captures(vec![
            Ok("Ada\n".to_owned()),
            Err("no user.email".to_owned()),
        ]);
        let text = create(&runner, root.path(), &dir).unwrap();

        assert_eq!(
            std::fs::read_to_string(dir.join("src/todo.js")).unwrap(),
            "export {};"
        );
        assert!(dir.join("index.html").is_file());
        for skipped in SKIPPED {
            assert!(!dir.join(skipped).exists(), "{skipped}");
        }
        let at = dir.to_string_lossy().into_owned();
        assert_eq!(
            runner.arg_lists(),
            vec![
                args(&["-C", &at, "init", "-q"]),
                args(&["-C", &at, "add", "-A"]),
                args(&["-C", &at, "config", "user.name"]),
                args(&["-C", &at, "config", "user.email"]),
                args(&[
                    "-C",
                    &at,
                    "-c",
                    "user.email=polywright@localhost",
                    "-c",
                    "commit.gpgsign=false",
                    "commit",
                    "-q",
                    "-m",
                    COMMIT_MESSAGE,
                ]),
            ]
        );
        assert!(
            text.starts_with(&format!(
                "demo: copied {SAMPLE} (2 files) to {}",
                dir.display()
            )),
            "{text}"
        );
        assert!(
            text.contains(&format!(
                "cargo run -p polywright -- chat {}",
                shell_quote(&at)
            )),
            "{text}"
        );
    }

    #[test]
    fn an_empty_existing_folder_is_used_and_a_configured_identity_kept() {
        let root = checkout();
        let target = tempfile::tempdir().unwrap();
        let runner = MockRunner::new().with_captures(vec![
            Ok("Ada\n".to_owned()),
            Ok("ada@example.invalid\n".to_owned()),
        ]);
        create(&runner, root.path(), target.path()).unwrap();
        let commit = runner.arg_lists().pop().unwrap();
        assert_eq!(commit[2..4], args(&["-c", "commit.gpgsign=false"]));
    }

    #[test]
    fn a_folder_with_something_in_it_is_refused() {
        let root = checkout();
        let target = tempfile::tempdir().unwrap();
        std::fs::write(target.path().join("keep.txt"), "mine").unwrap();
        let err = create(&MockRunner::new(), root.path(), target.path()).unwrap_err();
        assert!(
            err.to_string()
                .ends_with("is not empty; choose a new folder"),
            "{err}"
        );
    }

    #[test]
    fn a_checkout_without_the_sample_is_refused() {
        let root = tempfile::tempdir().unwrap();
        let err = create(&MockRunner::new(), root.path(), &root.path().join("x")).unwrap_err();
        assert!(
            err.to_string()
                .ends_with("run this from a PolyWright checkout"),
            "{err}"
        );
    }

    #[test]
    fn a_failing_git_step_names_itself() {
        let root = checkout();
        let target = tempfile::tempdir().unwrap();
        let runner = MockRunner::new().with_outcomes(vec![Ok(true), Ok(false)]);
        let err = create(&runner, root.path(), target.path()).unwrap_err();
        assert!(
            err.to_string().starts_with("`git add -A` failed in "),
            "{err}"
        );
    }

    #[test]
    fn unsafe_paths_are_quoted() {
        assert_eq!(
            shell_quote("/tmp/polywright-demo-1/todo-web"),
            "/tmp/polywright-demo-1/todo-web"
        );
        assert_eq!(shell_quote(r"C:\Temp\todo-web"), r"C:\Temp\todo-web");
        assert_eq!(shell_quote("/tmp/my demo"), "'/tmp/my demo'");
        assert_eq!(shell_quote("/tmp/it's"), r"'/tmp/it'\''s'");
        assert_eq!(shell_quote(""), "''");
    }
}
