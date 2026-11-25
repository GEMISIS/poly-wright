//! `cargo xtask render`: draw every panel of a real project, for an audit.
//!
//! ```text
//! cargo xtask render PROJECT                       every panel at 1200x800 and 1400x900,
//!                                                  into target/render/
//! cargo xtask render PROJECT --out DIR             write the PNGs and listings into DIR
//! cargo xtask render PROJECT --sizes 1200x800      one window size (or several, with commas)
//! cargo xtask render PROJECT --panel NAME          one panel only
//! cargo xtask render PROJECT --item KIND/ID        with that item picked, where a panel
//!                                                  picks one of its kind
//! cargo xtask render PROJECT --arranged            each panel kept as an arrangement as
//!                                                  it compiles now, not as it was saved
//! ```
//!
//! The tool is `tools/render`, a crate outside the workspace with its own
//! lockfile and target directory, as the gallery is: it renders through
//! egui_kittest's `wgpu` feature, which needs a GPU and must never reach
//! the workspace's headless UI tests. The panels are laid out by the
//! workspace's `polywright-render`, whose tests draw the same way without
//! the pixels. This command only builds and runs the tool.

use std::path::{Path, PathBuf};

use anyhow::{Result, bail};

use crate::runner::{RealRunner, Runner};
use crate::workspace;

/// The tool's manifest, relative to the workspace root.
pub const MANIFEST: &str = "tools/render/Cargo.toml";

/// Where the files go by default, relative to the workspace root.
pub const DEFAULT_OUT: &str = "target/render";

/// The flags the tool takes, each with one value.
pub const VALUE_FLAGS: &[&str] = &["--out", "--sizes", "--panel", "--item"];

/// The flags the tool takes with no value.
pub const SWITCHES: &[&str] = &["--arranged"];

/// What `cargo xtask render` was asked to draw.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RenderMode {
    /// The project folder.
    pub project: PathBuf,
    /// Where to write the files, or `None` for [`DEFAULT_OUT`].
    pub out: Option<PathBuf>,
    /// Every other flag, passed through to the tool in order.
    pub flags: Vec<String>,
}

impl RenderMode {
    /// Parse the arguments after `cargo xtask render`.
    pub fn parse(args: &[String]) -> Result<Self> {
        let mut mode = Self::default();
        let mut project = None;
        let mut rest = args.iter();
        while let Some(arg) = rest.next() {
            if !arg.starts_with("--") {
                if project.is_some() {
                    bail!("`render` draws one project at a time; `{arg}` is a second");
                }
                project = Some(PathBuf::from(arg));
                continue;
            }
            if SWITCHES.contains(&arg.as_str()) {
                mode.flags.push(arg.clone());
                continue;
            }
            if !VALUE_FLAGS.contains(&arg.as_str()) {
                bail!(
                    "unknown `render` argument `{arg}` (expected {}, {})",
                    VALUE_FLAGS.join(", "),
                    SWITCHES.join(", ")
                );
            }
            let Some(value) = rest.next() else {
                bail!("`{arg}` needs a value, e.g. `cargo xtask render <project> {arg} <value>`");
            };
            if arg == "--out" {
                mode.out = Some(PathBuf::from(value));
            } else {
                mode.flags.push(arg.clone());
                mode.flags.push(value.clone());
            }
        }
        let Some(project) = project else {
            bail!("which project? `cargo xtask render <project> [--sizes WxH,..] [--out DIR]`");
        };
        mode.project = project;
        Ok(mode)
    }
}

/// The `cargo` arguments that build and run the tool under `root`.
pub fn cargo_args(root: &Path, mode: &RenderMode) -> Vec<String> {
    let out = mode.out.clone().unwrap_or_else(|| root.join(DEFAULT_OUT));
    let mut args = vec![
        "run".to_string(),
        "--quiet".to_string(),
        "--manifest-path".to_string(),
        root.join(MANIFEST).display().to_string(),
        "--".to_string(),
        mode.project.display().to_string(),
        "--out".to_string(),
        out.display().to_string(),
    ];
    args.extend(mode.flags.iter().cloned());
    args
}

/// Draw the project for `mode`.
pub fn run(mode: RenderMode) -> Result<()> {
    run_with(&RealRunner, &workspace::workspace_root(), &mode)
}

/// Draw the project for `mode` through `runner`, from the workspace at
/// `root`.
pub fn run_with(runner: &dyn Runner, root: &Path, mode: &RenderMode) -> Result<()> {
    let args = cargo_args(root, mode);
    let refs: Vec<&str> = args.iter().map(String::as_str).collect();
    anyhow::ensure!(runner.cargo(&refs)?, "the render failed; see above");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::runner::mock::MockRunner;

    fn args(items: &[&str]) -> Vec<String> {
        items.iter().map(|s| (*s).to_owned()).collect()
    }

    #[test]
    fn a_project_alone_draws_everything_into_the_default_folder() {
        let mode = RenderMode::parse(&args(&["hop"])).unwrap();
        assert_eq!(
            mode,
            RenderMode {
                project: PathBuf::from("hop"),
                out: None,
                flags: Vec::new(),
            }
        );
        let root = Path::new("/repo");
        // Joined the platform's way: a backslash before the tail on Windows.
        let manifest = root.join(MANIFEST).display().to_string();
        let out = root.join(DEFAULT_OUT).display().to_string();
        assert_eq!(
            cargo_args(root, &mode),
            args(&[
                "run",
                "--quiet",
                "--manifest-path",
                &manifest,
                "--",
                "hop",
                "--out",
                &out,
            ])
        );
        assert!(manifest.ends_with("tools/render/Cargo.toml"), "{manifest}");
        assert!(out.ends_with("target/render"), "{out}");
    }

    #[test]
    fn flags_pass_through_and_out_replaces_the_default() {
        let mode = RenderMode::parse(&args(&[
            "--sizes",
            "1200x800",
            "hop",
            "--out",
            "shots",
            "--panel",
            "level-maps",
            "--arranged",
            "--item",
            "level/cave",
        ]))
        .unwrap();
        assert_eq!(mode.project, PathBuf::from("hop"));
        assert_eq!(mode.out, Some(PathBuf::from("shots")));
        let built = cargo_args(Path::new("/repo"), &mode);
        assert_eq!(
            &built[5..],
            &args(&[
                "hop",
                "--out",
                "shots",
                "--sizes",
                "1200x800",
                "--panel",
                "level-maps",
                "--arranged",
                "--item",
                "level/cave"
            ])[..]
        );
    }

    #[test]
    fn bad_arguments_are_named() {
        let err = RenderMode::parse(&args(&[])).unwrap_err();
        assert!(err.to_string().contains("which project"), "{err}");
        let err = RenderMode::parse(&args(&["hop", "other"])).unwrap_err();
        assert!(err.to_string().contains("`other`"), "{err}");
        let err = RenderMode::parse(&args(&["hop", "--bogus"])).unwrap_err();
        assert!(err.to_string().contains("`--bogus`"), "{err}");
        let err = RenderMode::parse(&args(&["hop", "--sizes"])).unwrap_err();
        assert!(err.to_string().contains("needs a value"), "{err}");
    }

    #[test]
    fn running_builds_and_runs_the_tool_once() {
        let runner = MockRunner::new();
        let mode = RenderMode::parse(&args(&["hop"])).unwrap();
        run_with(&runner, Path::new("/repo"), &mode).unwrap();
        assert_eq!(
            runner.arg_lists(),
            vec![cargo_args(Path::new("/repo"), &mode)]
        );
        assert_eq!(runner.calls.borrow()[0].program, "cargo");

        let failing = MockRunner::new().with_outcomes(vec![Ok(false)]);
        let err = run_with(&failing, Path::new("/repo"), &mode).unwrap_err();
        assert!(err.to_string().contains("render failed"), "{err}");
    }
}
