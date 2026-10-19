//! `cargo xtask gallery`: render the screenshot gallery.
//!
//! ```text
//! cargo xtask gallery                    every scene, into target/gallery/
//! cargo xtask gallery --scene NAME       the scenes whose names start with NAME
//! cargo xtask gallery --out DIR          write the PNGs into DIR
//! cargo xtask gallery --theme dark       one theme only (dark or light)
//! cargo xtask gallery --size 960x620     one window size only
//! cargo xtask gallery --scale 2          render at 2x, as on a Retina display
//! cargo xtask gallery --list             print every scene's name
//! ```
//!
//! The gallery is `tools/gallery`, a crate outside the workspace with its own
//! lockfile and target directory: it renders through egui_kittest's `wgpu`
//! feature, which needs a GPU and must never reach the workspace's headless
//! UI tests. This command only builds and runs it.

use std::path::{Path, PathBuf};

use anyhow::{Result, bail};

use crate::runner::{RealRunner, Runner};
use crate::workspace;

/// The gallery's manifest, relative to the workspace root.
pub const MANIFEST: &str = "tools/gallery/Cargo.toml";

/// Where the PNGs go by default, relative to the workspace root.
pub const DEFAULT_OUT: &str = "target/gallery";

/// The flags the gallery takes, each with one value.
pub const VALUE_FLAGS: &[&str] = &["--scene", "--out", "--theme", "--size", "--scale"];

/// What `cargo xtask gallery` was asked to render.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct GalleryMode {
    /// Where to write the PNGs, or `None` for [`DEFAULT_OUT`].
    pub out: Option<PathBuf>,
    /// Every other flag, passed through to the gallery in order.
    pub flags: Vec<String>,
}

impl GalleryMode {
    /// Parse the arguments after `cargo xtask gallery`.
    pub fn parse(args: &[String]) -> Result<Self> {
        let mut mode = Self::default();
        let mut rest = args.iter();
        while let Some(flag) = rest.next() {
            if flag == "--list" {
                mode.flags.push(flag.clone());
                continue;
            }
            if !VALUE_FLAGS.contains(&flag.as_str()) {
                bail!(
                    "unknown `gallery` argument `{flag}` (expected {} or --list)",
                    VALUE_FLAGS.join(", ")
                );
            }
            let Some(value) = rest.next() else {
                bail!("`{flag}` needs a value, e.g. `cargo xtask gallery {flag} <value>`");
            };
            if flag == "--out" {
                mode.out = Some(PathBuf::from(value));
            } else {
                mode.flags.push(flag.clone());
                mode.flags.push(value.clone());
            }
        }
        Ok(mode)
    }
}

/// The `cargo` arguments that build and run the gallery under `root`.
pub fn cargo_args(root: &Path, mode: &GalleryMode) -> Vec<String> {
    let out = mode.out.clone().unwrap_or_else(|| root.join(DEFAULT_OUT));
    let mut args = vec![
        "run".to_string(),
        "--quiet".to_string(),
        "--manifest-path".to_string(),
        root.join(MANIFEST).display().to_string(),
        "--".to_string(),
        "--out".to_string(),
        out.display().to_string(),
    ];
    args.extend(mode.flags.iter().cloned());
    args
}

/// Render the gallery for `mode`.
pub fn run(mode: GalleryMode) -> Result<()> {
    run_with(&RealRunner, &workspace::workspace_root(), &mode)
}

/// Render the gallery for `mode` through `runner`, from the workspace at
/// `root`.
pub fn run_with(runner: &dyn Runner, root: &Path, mode: &GalleryMode) -> Result<()> {
    let args = cargo_args(root, mode);
    let refs: Vec<&str> = args.iter().map(String::as_str).collect();
    anyhow::ensure!(runner.cargo(&refs)?, "the gallery failed; see above");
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
    fn no_arguments_render_everything_into_the_default_folder() {
        let mode = GalleryMode::parse(&[]).unwrap();
        assert_eq!(mode, GalleryMode::default());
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
                "--out",
                &out,
            ])
        );
        assert!(manifest.ends_with("tools/gallery/Cargo.toml"), "{manifest}");
        assert!(out.ends_with("target/gallery"), "{out}");
    }

    #[test]
    fn flags_pass_through_and_out_replaces_the_default() {
        let mode = GalleryMode::parse(&args(&[
            "--scene", "drawer", "--out", "shots", "--theme", "dark", "--list",
        ]))
        .unwrap();
        assert_eq!(mode.out, Some(PathBuf::from("shots")));
        let built = cargo_args(Path::new("/repo"), &mode);
        assert_eq!(
            &built[5..],
            &args(&[
                "--out", "shots", "--scene", "drawer", "--theme", "dark", "--list"
            ])[..]
        );
    }

    #[test]
    fn bad_arguments_are_named() {
        let err = GalleryMode::parse(&args(&["--bogus"])).unwrap_err();
        assert!(err.to_string().contains("`--bogus`"), "{err}");
        let err = GalleryMode::parse(&args(&["--scene"])).unwrap_err();
        assert!(err.to_string().contains("needs a value"), "{err}");
    }

    #[test]
    fn running_builds_and_runs_the_gallery_once() {
        let runner = MockRunner::new();
        run_with(&runner, Path::new("/repo"), &GalleryMode::default()).unwrap();
        let lists = runner.arg_lists();
        assert_eq!(
            lists,
            vec![cargo_args(Path::new("/repo"), &GalleryMode::default())]
        );
        assert_eq!(runner.calls.borrow()[0].program, "cargo");

        let failing = MockRunner::new().with_outcomes(vec![Ok(false)]);
        let err = run_with(&failing, Path::new("/repo"), &GalleryMode::default()).unwrap_err();
        assert!(err.to_string().contains("gallery failed"), "{err}");
    }
}
