//! Subprocess execution behind a trait.
//!
//! Every command that spawns `cargo`, `git` or `rust-lldb` takes a
//! `&dyn Runner`, so its tests inject a recording mock and never spawn
//! anything. [`RealRunner`] is the one implementation that touches the system.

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
    /// The general form of [`Runner::cargo`]: an interactive
    /// `cargo xtask debug` runs `rust-lldb` through it.
    fn run(&self, program: &str, args: &[&str], env: &[(&str, &str)]) -> Result<bool>;

    /// Run `program <args>` with `env` added and its stdout sent to this
    /// process's stderr, and return its exit code (`None` if a signal ended
    /// it).
    ///
    /// `cargo xtask debug --batch` runs `rust-lldb` through it, so lldb's
    /// transcript stays off stdout, which carries only the program's output.
    fn run_to_stderr(
        &self,
        program: &str,
        args: &[&str],
        env: &[(&str, &str)],
    ) -> Result<Option<i32>>;

    /// Run `program <args>` and return what it printed to stdout. A non-zero
    /// exit is an error that quotes its stderr.
    ///
    /// `cargo xtask hooks` asks git where the hooks directory is through it.
    fn capture(&self, program: &str, args: &[&str]) -> Result<String>;

    /// Run `program <args>` with inherited stdio and the variables named in
    /// `remove` taken out of the inherited environment, and say whether it
    /// succeeded.
    ///
    /// `cargo xtask sandbox` runs PolyWright through it without the API keys
    /// and tokens of the shell it was started from.
    fn run_scrubbed(&self, program: &str, args: &[&str], remove: &[String]) -> Result<bool>;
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
            .with_context(|| spawn_failure(program))?;
        Ok(status.success())
    }

    fn run_to_stderr(
        &self,
        program: &str,
        args: &[&str],
        env: &[(&str, &str)],
    ) -> Result<Option<i32>> {
        let status = Command::new(program)
            .args(args)
            .envs(env.iter().copied())
            .stdout(std::io::stderr())
            .status()
            .with_context(|| spawn_failure(program))?;
        Ok(status.code())
    }

    fn run_scrubbed(&self, program: &str, args: &[&str], remove: &[String]) -> Result<bool> {
        let mut command = Command::new(program);
        command.args(args);
        for name in remove {
            command.env_remove(name);
        }
        let status = command.status().with_context(|| spawn_failure(program))?;
        Ok(status.success())
    }

    fn capture(&self, program: &str, args: &[&str]) -> Result<String> {
        let out = Command::new(program)
            .args(args)
            .output()
            .with_context(|| spawn_failure(program))?;
        anyhow::ensure!(
            out.status.success(),
            "`{program} {}` failed: {}",
            args.join(" "),
            String::from_utf8_lossy(&out.stderr).trim()
        );
        Ok(String::from_utf8_lossy(&out.stdout).into_owned())
    }
}

/// The error context for a program that would not start.
fn spawn_failure(program: &str) -> String {
    format!("spawning `{program}`: is it installed and on PATH?")
}

/// A recording [`Runner`] for unit tests.
#[cfg(test)]
pub(crate) mod mock {
    use super::Runner;
    use anyhow::Result;
    use std::cell::RefCell;
    use std::collections::VecDeque;
    use std::path::PathBuf;

    /// One recorded `cargo`, `run`, `run_to_stderr` or `capture` invocation.
    #[derive(Debug, Clone, PartialEq, Eq)]
    pub(crate) struct Call {
        pub(crate) program: String,
        pub(crate) args: Vec<String>,
        pub(crate) env: Vec<(String, String)>,
        /// The variables taken out of the inherited environment.
        pub(crate) removed: Vec<String>,
    }

    /// Records every invocation and answers from a script.
    pub(crate) struct MockRunner {
        /// The exit codes successive `cargo`/`run`/`run_to_stderr` calls
        /// return, front first; `cargo` and `run` succeed on `Some(0)`. Once
        /// the script runs out, every call succeeds.
        outcomes: RefCell<VecDeque<Result<Option<i32>, String>>>,
        /// What successive `capture` calls print. Once the script runs out,
        /// `capture` fails.
        captures: RefCell<VecDeque<Result<String, String>>>,
        /// What `cargo_metadata` returns; `None` makes it fail.
        metadata: Option<serde_json::Value>,
        /// Written to the path after `--output-path`, as `cargo llvm-cov
        /// report --json` would.
        report: Option<String>,
        /// Files every `run_to_stderr` call writes, as a debuggee's
        /// redirected output would be.
        writes: Vec<(PathBuf, Vec<u8>)>,
        pub(crate) calls: RefCell<Vec<Call>>,
    }

    impl MockRunner {
        /// A runner on which everything succeeds and the metadata is `{}`.
        pub(crate) fn new() -> Self {
            Self {
                outcomes: RefCell::new(VecDeque::new()),
                captures: RefCell::new(VecDeque::new()),
                metadata: Some(serde_json::json!({})),
                report: None,
                writes: Vec::new(),
                calls: RefCell::new(Vec::new()),
            }
        }

        /// Script the results of the next calls; `Err` makes the call fail
        /// to spawn, and `Ok(false)` is exit code 1.
        pub(crate) fn with_outcomes(self, outcomes: Vec<Result<bool, String>>) -> Self {
            let codes = outcomes
                .into_iter()
                .map(|outcome| outcome.map(|ok| Some(if ok { 0 } else { 1 })))
                .collect();
            self.with_exit_codes(codes)
        }

        /// Script the exit codes of the next calls; `None` is a signal.
        pub(crate) fn with_exit_codes(self, codes: Vec<Result<Option<i32>, String>>) -> Self {
            Self {
                outcomes: RefCell::new(codes.into()),
                ..self
            }
        }

        /// Script what the next `capture` calls print; `Err` makes one fail.
        pub(crate) fn with_captures(self, captures: Vec<Result<String, String>>) -> Self {
            Self {
                captures: RefCell::new(captures.into()),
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

        /// Files each `run_to_stderr` call writes before it returns.
        pub(crate) fn with_writes(self, writes: Vec<(PathBuf, Vec<u8>)>) -> Self {
            Self { writes, ..self }
        }

        /// The recorded calls' argument lists, in order.
        pub(crate) fn arg_lists(&self) -> Vec<Vec<String>> {
            self.calls.borrow().iter().map(|c| c.args.clone()).collect()
        }

        fn push(&self, program: &str, args: &[&str], env: &[(&str, &str)]) {
            self.calls.borrow_mut().push(Call {
                program: program.to_owned(),
                args: args.iter().map(|a| (*a).to_owned()).collect(),
                env: env
                    .iter()
                    .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
                    .collect(),
                removed: Vec::new(),
            });
        }

        fn record(
            &self,
            program: &str,
            args: &[&str],
            env: &[(&str, &str)],
        ) -> Result<Option<i32>> {
            self.push(program, args, env);
            let path = args
                .iter()
                .position(|a| *a == "--output-path")
                .and_then(|at| args.get(at + 1));
            if let (Some(path), Some(report)) = (path, &self.report) {
                std::fs::write(path, report)?;
            }
            match self.outcomes.borrow_mut().pop_front() {
                Some(Err(message)) => Err(anyhow::anyhow!(message)),
                Some(Ok(code)) => Ok(code),
                None => Ok(Some(0)),
            }
        }
    }

    impl Runner for MockRunner {
        fn cargo(&self, args: &[&str]) -> Result<bool> {
            Ok(self.record("cargo", args, &[])? == Some(0))
        }

        fn cargo_metadata(&self) -> Result<serde_json::Value> {
            self.metadata
                .clone()
                .ok_or_else(|| anyhow::anyhow!("simulated cargo metadata failure"))
        }

        fn run(&self, program: &str, args: &[&str], env: &[(&str, &str)]) -> Result<bool> {
            Ok(self.record(program, args, env)? == Some(0))
        }

        fn run_to_stderr(
            &self,
            program: &str,
            args: &[&str],
            env: &[(&str, &str)],
        ) -> Result<Option<i32>> {
            for (path, contents) in &self.writes {
                std::fs::write(path, contents)?;
            }
            self.record(program, args, env)
        }

        fn run_scrubbed(&self, program: &str, args: &[&str], remove: &[String]) -> Result<bool> {
            let ran = self.record(program, args, &[])? == Some(0);
            if let Some(call) = self.calls.borrow_mut().last_mut() {
                call.removed = remove.to_vec();
            }
            Ok(ran)
        }

        fn capture(&self, program: &str, args: &[&str]) -> Result<String> {
            self.push(program, args, &[]);
            match self.captures.borrow_mut().pop_front() {
                Some(Ok(stdout)) => Ok(stdout),
                Some(Err(message)) => Err(anyhow::anyhow!(message)),
                None => Err(anyhow::anyhow!("no scripted output for `{program}`")),
            }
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
        let missing = "polywright-no-such-program-xyz";
        let run = RealRunner.run(missing, &[], &[]).unwrap_err();
        assert!(run.to_string().contains(missing), "{run}");
        let to_stderr = RealRunner.run_to_stderr(missing, &[], &[]).unwrap_err();
        assert!(to_stderr.to_string().contains(missing), "{to_stderr}");
        let capture = RealRunner.capture(missing, &[]).unwrap_err();
        assert!(capture.to_string().contains(missing), "{capture}");
    }

    #[test]
    fn the_real_runner_returns_the_exit_code_with_stdout_on_stderr() {
        assert_eq!(
            RealRunner
                .run_to_stderr("cargo", &["--version"], &[])
                .unwrap(),
            Some(0)
        );
        let failed = RealRunner
            .run_to_stderr(
                "cargo",
                &["no-such-subcommand-xyz"],
                &[("CARGO_TERM_COLOR", "never")],
            )
            .unwrap();
        assert!(failed.is_some_and(|code| code != 0), "{failed:?}");
    }

    #[test]
    fn the_real_runner_captures_stdout_and_quotes_stderr_on_failure() {
        let version = RealRunner.capture("cargo", &["--version"]).unwrap();
        assert!(version.starts_with("cargo "), "{version}");
        let err = RealRunner
            .capture("cargo", &["no-such-subcommand-xyz"])
            .unwrap_err()
            .to_string();
        assert!(
            err.contains("`cargo no-such-subcommand-xyz` failed"),
            "{err}"
        );
        assert!(err.contains("no-such-subcommand-xyz"), "{err}");
    }

    #[test]
    fn the_real_runner_runs_without_the_named_variables() {
        // Only the named variable goes; the rest of the environment, which
        // cargo needs, is inherited.
        let remove = vec!["POLYWRIGHT_XTASK_UNSET".to_owned()];
        assert!(
            RealRunner
                .run_scrubbed("cargo", &["--version"], &remove)
                .unwrap()
        );
        let missing = "polywright-no-such-program-xyz";
        let err = RealRunner.run_scrubbed(missing, &[], &[]).unwrap_err();
        assert!(err.to_string().contains(missing), "{err}");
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
                removed: Vec::new(),
            }
        );
        assert_eq!(
            mock.arg_lists(),
            vec![vec!["build"], vec!["--"], vec!["test"]]
        );
    }

    #[test]
    fn the_mock_returns_scripted_exit_codes_and_writes_its_files() {
        let dir = tempfile::tempdir().unwrap();
        let out = dir.path().join("out.log");
        let mock = MockRunner::new()
            .with_exit_codes(vec![Ok(Some(3)), Ok(None)])
            .with_writes(vec![(out.clone(), b"hello".to_vec())]);
        assert_eq!(mock.run_to_stderr("lldb", &["a"], &[]).unwrap(), Some(3));
        assert_eq!(std::fs::read(&out).unwrap(), b"hello");
        assert_eq!(mock.run_to_stderr("lldb", &["b"], &[]).unwrap(), None);
        assert_eq!(mock.run_to_stderr("lldb", &["c"], &[]).unwrap(), Some(0));
        assert!(
            !MockRunner::new()
                .with_exit_codes(vec![Ok(Some(2))])
                .run("x", &[], &[])
                .unwrap()
        );

        let blocked = MockRunner::new().with_writes(vec![(dir.path().to_path_buf(), Vec::new())]);
        assert!(blocked.run_to_stderr("lldb", &[], &[]).is_err());
    }

    #[test]
    fn the_mock_captures_from_its_script_then_fails() {
        let mock = MockRunner::new().with_captures(vec![
            Ok(".git/hooks\n".to_owned()),
            Err("not a git repository".to_owned()),
        ]);
        assert_eq!(mock.capture("git", &["rev-parse"]).unwrap(), ".git/hooks\n");
        let err = mock.capture("git", &["rev-parse"]).unwrap_err();
        assert_eq!(err.to_string(), "not a git repository");
        let err = mock.capture("git", &[]).unwrap_err();
        assert!(err.to_string().contains("no scripted output"), "{err}");
        assert_eq!(mock.calls.borrow()[0].program, "git");
        assert_eq!(mock.arg_lists().len(), 3);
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
