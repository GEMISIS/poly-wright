//! `cargo xtask bakeoff`: run the live model bake-off.
//!
//! ```text
//! cargo xtask bakeoff --dry-run              the task matrix and a cost estimate, offline
//! cargo xtask bakeoff --refresh-ids          rewrite tools/bakeoff/openrouter_ids.txt
//! cargo xtask bakeoff --roles fast,chat      only these roles
//! cargo xtask bakeoff --max-spend 25         stop once usage.cost totals 25 USD
//! ```
//!
//! The bake-off is `tools/bakeoff`, a crate outside the workspace with its own
//! lockfile and target directory: it talks HTTP to OpenRouter with the key in
//! `OPENROUTER_API_KEY` and spends real money, so none of it may reach the
//! app or its coverage gate. This command only checks the flags, then builds
//! and runs it in release.

use std::path::Path;

use anyhow::{Result, bail};

use crate::runner::{RealRunner, Runner};
use crate::workspace;

/// The bake-off's manifest, relative to the workspace root.
pub const MANIFEST: &str = "tools/bakeoff/Cargo.toml";

/// The flags the bake-off takes, each with one value.
pub const VALUE_FLAGS: &[&str] = &[
    "--roles",
    "--models",
    "--runs",
    "--max-spend",
    "--out",
    "--judge",
    "--jobs",
    "--timeout",
    "--check-timeout",
    "--keep",
    "--from-report",
    "--max-failure-rate",
];

/// The flags the bake-off takes alone.
pub const SWITCHES: &[&str] = &["--dry-run", "--no-cache", "--refresh-ids", "--help", "-h"];

/// What `cargo xtask bakeoff` was asked to do: its flags, checked and
/// passed through in order.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BakeoffMode {
    /// The flags and their values.
    pub flags: Vec<String>,
}

impl BakeoffMode {
    /// Parse the arguments after `cargo xtask bakeoff`.
    pub fn parse(args: &[String]) -> Result<Self> {
        let mut mode = Self::default();
        let mut rest = args.iter();
        while let Some(flag) = rest.next() {
            mode.flags.push(flag.clone());
            if SWITCHES.contains(&flag.as_str()) {
                continue;
            }
            if !VALUE_FLAGS.contains(&flag.as_str()) {
                bail!(
                    "unknown `bakeoff` argument `{flag}` (expected {} or {})",
                    VALUE_FLAGS.join(", "),
                    SWITCHES.join(", ")
                );
            }
            let Some(value) = rest.next() else {
                bail!("`{flag}` needs a value, e.g. `cargo xtask bakeoff {flag} <value>`");
            };
            mode.flags.push(value.clone());
        }
        Ok(mode)
    }
}

/// The `cargo` arguments that build and run the bake-off under `root`.
pub fn cargo_args(root: &Path, mode: &BakeoffMode) -> Vec<String> {
    let mut args = vec![
        "run".to_string(),
        "--release".to_string(),
        "--quiet".to_string(),
        "--manifest-path".to_string(),
        root.join(MANIFEST).display().to_string(),
        "--".to_string(),
    ];
    args.extend(mode.flags.iter().cloned());
    args
}

/// Run the bake-off for `mode`.
pub fn run(mode: BakeoffMode) -> Result<()> {
    run_with(&RealRunner, &workspace::workspace_root(), &mode)
}

/// Run the bake-off for `mode` through `runner`, from the workspace at
/// `root`.
pub fn run_with(runner: &dyn Runner, root: &Path, mode: &BakeoffMode) -> Result<()> {
    let args = cargo_args(root, mode);
    let refs: Vec<&str> = args.iter().map(String::as_str).collect();
    anyhow::ensure!(runner.cargo(&refs)?, "the bake-off failed; see above");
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
    fn no_arguments_run_it_in_release_with_nothing_more() {
        let mode = BakeoffMode::parse(&[]).unwrap();
        assert_eq!(mode, BakeoffMode::default());
        let root = Path::new("/repo");
        // Joined the platform's way: a backslash before the tail on Windows.
        let manifest = root.join(MANIFEST).display().to_string();
        assert_eq!(
            cargo_args(root, &mode),
            args(&[
                "run",
                "--release",
                "--quiet",
                "--manifest-path",
                &manifest,
                "--"
            ])
        );
        assert!(manifest.ends_with("tools/bakeoff/Cargo.toml"), "{manifest}");
    }

    #[test]
    fn flags_pass_through_in_order() {
        let given = args(&[
            "--roles",
            "fast,chat",
            "--dry-run",
            "--max-spend",
            "2.5",
            "--no-cache",
            "--out",
            "x",
            "--refresh-ids",
            "--check-timeout",
            "60",
            "--keep",
            "6",
            "--from-report",
            "r.json",
            "--max-failure-rate",
            "0.5",
            "-h",
        ]);
        let mode = BakeoffMode::parse(&given).unwrap();
        assert_eq!(mode.flags, given);
        assert_eq!(&cargo_args(Path::new("/repo"), &mode)[6..], &given[..]);
    }

    #[test]
    fn bad_arguments_are_named() {
        let err = BakeoffMode::parse(&args(&["--bogus"])).unwrap_err();
        assert!(err.to_string().contains("`--bogus`"), "{err}");
        let err = BakeoffMode::parse(&args(&["--judge"])).unwrap_err();
        assert!(err.to_string().contains("needs a value"), "{err}");
    }

    #[test]
    fn running_builds_and_runs_the_bakeoff_once() {
        let runner = MockRunner::new();
        run_with(&runner, Path::new("/repo"), &BakeoffMode::default()).unwrap();
        assert_eq!(
            runner.arg_lists(),
            vec![cargo_args(Path::new("/repo"), &BakeoffMode::default())]
        );
        assert_eq!(runner.calls.borrow()[0].program, "cargo");

        let failing = MockRunner::new().with_outcomes(vec![Ok(false)]);
        let err = run_with(&failing, Path::new("/repo"), &BakeoffMode::default()).unwrap_err();
        assert!(err.to_string().contains("bake-off failed"), "{err}");
    }
}
