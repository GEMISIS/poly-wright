//! `cargo xtask linux-test`: the Linux leg of the app view crates
//! ([`PACKAGES`]), run in a container from any OS with Docker.
//!
//! ```text
//! cargo xtask linux-test                 build the image, test, then gate each package at 100%
//! cargo xtask linux-test --no-coverage   build the image and test
//! ```
//!
//! The image ([`DOCKERFILE_DIR`]) holds rust-toolchain.toml's Rust,
//! cargo-llvm-cov and Mesa's lavapipe, so wgpu has a Vulkan adapter
//! without a GPU. The workspace is mounted at `/work`; builds go to the
//! [`TARGET_VOLUME`] volume and the registry to [`CARGO_VOLUME`], so the
//! host's `target/` is never touched and reruns are incremental. Coverage
//! is `cargo xtask coverage --package <pkg>` inside the container, the same
//! gate CI runs, with `CARGO_INCREMENTAL=0`.

use std::path::Path;

use anyhow::{Result, bail};

use crate::runner::{RealRunner, Runner};
use crate::workspace;

/// The image's tag.
pub const IMAGE: &str = "polywright-linux-test";

/// Where its Dockerfile is, relative to the workspace root.
pub const DOCKERFILE_DIR: &str = "tools/linux-test";

/// The packages tested.
pub const PACKAGES: &[&str] = &["pipeui-surface", "pipeui-sys"];

/// The volume builds go to.
pub const TARGET_VOLUME: &str = "polywright-linux-target";

/// The volume cargo's registry goes to.
pub const CARGO_VOLUME: &str = "polywright-linux-cargo";

/// What `cargo xtask linux-test` was asked to do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LinuxTestMode {
    /// Test, then gate coverage.
    Full,
    /// Test only.
    NoCoverage,
}

impl LinuxTestMode {
    /// Parse the arguments after `cargo xtask linux-test`.
    pub fn parse(args: &[String]) -> Result<Self> {
        match args {
            [] => Ok(Self::Full),
            [flag] if flag == "--no-coverage" => Ok(Self::NoCoverage),
            _ => bail!(
                "unknown `linux-test` arguments `{}` (expected nothing or `--no-coverage`)",
                args.join(" ")
            ),
        }
    }
}

/// `docker run` in the image with the workspace at `root` mounted, then
/// `command`.
pub fn run_args(root: &Path, command: &[&str]) -> Vec<String> {
    let mut args: Vec<String> = [
        "run",
        "--rm",
        "-v",
        &format!("{}:/work", root.display()),
        "-v",
        &format!("{TARGET_VOLUME}:/target"),
        "-v",
        &format!("{CARGO_VOLUME}:/usr/local/cargo/registry"),
        "-e",
        "CARGO_TARGET_DIR=/target",
        "-e",
        "CARGO_INCREMENTAL=0",
        "-e",
        "CARGO_TERM_COLOR=always",
        "-w",
        "/work",
        IMAGE,
    ]
    .map(str::to_owned)
    .to_vec();
    args.extend(command.iter().map(|part| (*part).to_owned()));
    args
}

/// Every `docker` invocation `mode` makes, in order.
pub fn steps(root: &Path, mode: LinuxTestMode) -> Vec<Vec<String>> {
    let dockerfile = root.join(DOCKERFILE_DIR).display().to_string();
    let mut test = vec!["cargo", "test", "--all-features"];
    for package in PACKAGES {
        test.extend(["-p", package]);
    }
    let mut steps = vec![
        ["build", "-t", IMAGE, &dockerfile]
            .map(str::to_owned)
            .to_vec(),
        run_args(root, &test),
    ];
    if mode == LinuxTestMode::Full {
        for package in PACKAGES {
            let gate = ["cargo", "xtask", "coverage", "--package", package];
            steps.push(run_args(root, &gate));
        }
    }
    steps
}

/// Run `mode` with real Docker, from the workspace root.
pub fn run(mode: LinuxTestMode) -> Result<()> {
    run_with(&RealRunner, &workspace::workspace_root(), mode)
}

/// Run `mode` through `runner`, stopping at the first failing step.
pub fn run_with(runner: &dyn Runner, root: &Path, mode: LinuxTestMode) -> Result<()> {
    for step in steps(root, mode) {
        let refs: Vec<&str> = step.iter().map(String::as_str).collect();
        if !runner.run("docker", &refs, &[])? {
            bail!(
                "`docker {}` failed; see above (is Docker running?)",
                step.join(" ")
            );
        }
    }
    println!(
        "[linux-test] {} passed on Linux{}",
        PACKAGES.join(" and "),
        if mode == LinuxTestMode::Full {
            ", each at 100%"
        } else {
            ""
        }
    );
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
    fn the_arguments_choose_whether_to_gate_coverage() {
        assert_eq!(LinuxTestMode::parse(&[]).unwrap(), LinuxTestMode::Full);
        assert_eq!(
            LinuxTestMode::parse(&args(&["--no-coverage"])).unwrap(),
            LinuxTestMode::NoCoverage
        );
        let err = LinuxTestMode::parse(&args(&["--bogus"])).unwrap_err();
        assert!(err.to_string().contains("--bogus"), "{err}");
    }

    #[test]
    fn it_builds_the_image_tests_then_gates_each_package_in_the_container() {
        let root = Path::new("/repo");
        let runner = MockRunner::new();
        run_with(&runner, root, LinuxTestMode::Full).unwrap();
        let calls = runner.arg_lists();
        assert_eq!(calls.len(), 2 + PACKAGES.len());
        assert_eq!(
            calls[0],
            args(&["build", "-t", IMAGE, "/repo/tools/linux-test"])
        );
        assert!(calls[1].contains(&"/repo:/work".to_owned()));
        assert!(calls[1].ends_with(&args(&[
            "cargo",
            "test",
            "--all-features",
            "-p",
            "pipeui-surface",
            "-p",
            "pipeui-sys"
        ])));
        assert!(calls[3].ends_with(&args(&["coverage", "--package", "pipeui-sys"])));
        assert!(calls[3].contains(&"CARGO_INCREMENTAL=0".to_owned()));

        let runner = MockRunner::new();
        run_with(&runner, root, LinuxTestMode::NoCoverage).unwrap();
        assert_eq!(runner.arg_lists().len(), 2);
    }

    #[test]
    fn a_failing_step_stops_the_run() {
        let runner = MockRunner::new().with_outcomes(vec![Ok(true), Ok(false)]);
        let err = run_with(&runner, Path::new("/repo"), LinuxTestMode::Full).unwrap_err();
        assert!(err.to_string().contains("cargo test"), "{err}");
        assert_eq!(runner.arg_lists().len(), 2);
    }
}
