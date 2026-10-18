//! Subprocess execution behind a trait.
//!
//! Every command that spawns `cargo` or `rust-lldb` takes a `&dyn Runner`, so
//! its tests inject a recording mock and never spawn anything. [`RealRunner`]
//! is the one implementation that touches the system.

use anyhow::{Context, Result};
use std::process::Command;

/// What the xtask commands need from the outside world, as one seam.
pub trait Runner {
    /// Run `cargo <args>` with inherited stdio, and say whether it succeeded.
    fn cargo(&self, args: &[&str]) -> Result<bool>;

    /// Run `cargo metadata --no-deps --format-version 1` and parse its JSON.
    fn cargo_metadata(&self) -> Result<serde_json::Value>;

    /// Run `program <args>` with inherited stdio and `env` added to the
    /// inherited environment, and say whether it succeeded.
    ///
    /// The general form of [`Runner::cargo`]: `cargo xtask debug` runs
    /// `rust-lldb` through it, with `RUST_BACKTRACE=1` for the debuggee.
    fn run(&self, program: &str, args: &[&str], env: &[(&str, &str)]) -> Result<bool>;
}

/// The [`Runner`] that spawns real processes.
#[derive(Debug, Clone, Copy, Default)]
pub struct RealRunner;

impl Runner for RealRunner {
    fn cargo(&self, args: &[&str]) -> Result<bool> {
        self.run("cargo", args, &[])
    }

    fn cargo_metadata(&self) -> Result<serde_json::Value> {
        let out = Command::new("cargo")
            .args(["metadata", "--no-deps", "--format-version", "1"])
            .output()
            .context("spawning `cargo metadata`: is cargo on PATH?")?;
        anyhow::ensure!(
            out.status.success(),
            "`cargo metadata` failed: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        );
        serde_json::from_slice(&out.stdout).context("parsing `cargo metadata` JSON")
    }

    fn run(&self, program: &str, args: &[&str], env: &[(&str, &str)]) -> Result<bool> {
        let status = Command::new(program)
            .args(args)
            .envs(env.iter().copied())
            .status()
            .with_context(|| format!("spawning `{program}`: is it installed and on PATH?"))?;
        Ok(status.success())
    }
}

/// A recording [`Runner`] for unit tests.
#[cfg(test)]
pub(crate) mod mock {
    use super::Runner;
    use anyhow::Result;
    use std::cell::RefCell;
    use std::collections::VecDeque;

    /// One recorded `cargo` or `run` invocation.
    #[derive(Debug, Clone, PartialEq, Eq)]
    pub(crate) struct Call {
        pub(crate) program: String,
        pub(crate) args: Vec<String>,
        pub(crate) env: Vec<(String, String)>,
    }

    /// Records every invocation and answers from a script.
    pub(crate) struct MockRunner {
        /// What successive `cargo`/`run` calls return, front first. Once the
        /// script runs out, every call succeeds.
        outcomes: RefCell<VecDeque<Result<bool, String>>>,
        /// What `cargo_metadata` returns; `None` makes it fail.
        metadata: Option<serde_json::Value>,
        /// Written to the path after `--output-path`, as `cargo llvm-cov
        /// report --json` would.
        report: Option<String>,
        pub(crate) calls: RefCell<Vec<Call>>,
    }

    impl MockRunner {
        /// A runner on which everything succeeds and the metadata is `{}`.
        pub(crate) fn new() -> Self {
            Self {
                outcomes: RefCell::new(VecDeque::new()),
                metadata: Some(serde_json::json!({})),
                report: None,
                calls: RefCell::new(Vec::new()),
            }
        }

        /// Script the results of the next calls; `Err` makes the call fail
        /// to spawn.
        pub(crate) fn with_outcomes(self, outcomes: Vec<Result<bool, String>>) -> Self {
            Self {
                outcomes: RefCell::new(outcomes.into()),
                ..self
            }
        }

        /// What `cargo_metadata` returns; `None` makes it fail.
        pub(crate) fn with_metadata(self, metadata: Option<serde_json::Value>) -> Self {
            Self { metadata, ..self }
        }

        /// The JSON a `--output-path` call writes.
        pub(crate) fn with_report(self, report: &str) -> Self {
            Self {
                report: Some(report.to_owned()),
                ..self
            }
        }

        /// The recorded calls' argument lists, in order.
        pub(crate) fn arg_lists(&self) -> Vec<Vec<String>> {
            self.calls.borrow().iter().map(|c| c.args.clone()).collect()
        }

        fn record(&self, program: &str, args: &[&str], env: &[(&str, &str)]) -> Result<bool> {
            self.calls.borrow_mut().push(Call {
                program: program.to_owned(),
                args: args.iter().map(|a| (*a).to_owned()).collect(),
                env: env
                    .iter()
                    .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
                    .collect(),
            });
            let path = args
                .iter()
                .position(|a| *a == "--output-path")
                .and_then(|at| args.get(at + 1));
            if let (Some(path), Some(report)) = (path, &self.report) {
                std::fs::write(path, report)?;
            }
            match self.outcomes.borrow_mut().pop_front() {
                Some(Err(message)) => Err(anyhow::anyhow!(message)),
                Some(Ok(ok)) => Ok(ok),
                None => Ok(true),
            }
        }
    }

    impl Runner for MockRunner {
        fn cargo(&self, args: &[&str]) -> Result<bool> {
            self.record("cargo", args, &[])
        }

        fn cargo_metadata(&self) -> Result<serde_json::Value> {
            self.metadata
                .clone()
                .ok_or_else(|| anyhow::anyhow!("simulated cargo metadata failure"))
        }

        fn run(&self, program: &str, args: &[&str], env: &[(&str, &str)]) -> Result<bool> {
            self.record(program, args, env)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::mock::{Call, MockRunner};
    use super::*;

    #[test]
    fn the_real_runner_reports_success_and_failure() {
        assert!(RealRunner.cargo(&["--version"]).unwrap());
        assert!(
            !RealRunner
                .run(
                    "cargo",
                    &["no-such-subcommand-xyz"],
                    &[("CARGO_TERM_COLOR", "never")]
                )
                .unwrap()
        );
    }

    #[test]
    fn the_real_runner_names_a_program_it_cannot_spawn() {
        let err = RealRunner
            .run("polywright-no-such-program-xyz", &[], &[])
            .unwrap_err();
        assert!(
            err.to_string().contains("polywright-no-such-program-xyz"),
            "{err}"
        );
    }

    #[test]
    fn the_real_runner_reads_the_workspace_metadata() {
        let meta = RealRunner.cargo_metadata().unwrap();
        assert!(meta["target_directory"].is_string(), "{meta}");
        assert!(meta["workspace_members"].is_array(), "{meta}");
    }

    #[test]
    fn the_mock_records_calls_and_follows_its_script() {
        let mock =
            MockRunner::new().with_outcomes(vec![Ok(false), Err("no such program".to_owned())]);
        assert!(!mock.cargo(&["build"]).unwrap());
        let err = mock.run("rust-lldb", &["--"], &[("K", "V")]).unwrap_err();
        assert_eq!(err.to_string(), "no such program");
        assert!(
            mock.cargo(&["test"]).unwrap(),
            "an exhausted script succeeds"
        );
        assert_eq!(
            mock.calls.borrow()[1],
            Call {
                program: "rust-lldb".to_owned(),
                args: vec!["--".to_owned()],
                env: vec![("K".to_owned(), "V".to_owned())],
            }
        );
        assert_eq!(
            mock.arg_lists(),
            vec![vec!["build"], vec!["--"], vec!["test"]]
        );
    }

    #[test]
    fn the_mock_metadata_can_fail() {
        assert_eq!(
            MockRunner::new().cargo_metadata().unwrap(),
            serde_json::json!({})
        );
        assert!(
            MockRunner::new()
                .with_metadata(None)
                .cargo_metadata()
                .is_err()
        );
    }

    #[test]
    fn the_mock_writes_its_report_to_the_output_path() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("report.json");
        let path = path.to_str().unwrap();
        let mock = MockRunner::new().with_report("{\"ok\": true}");
        mock.cargo(&["llvm-cov", "--output-path", path]).unwrap();
        assert_eq!(std::fs::read_to_string(path).unwrap(), "{\"ok\": true}");
        // A trailing `--output-path` with no value writes nothing.
        assert!(mock.cargo(&["--output-path"]).unwrap());
    }
}
