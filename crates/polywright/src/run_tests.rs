use std::cell::RefCell;
use std::io;
use std::path::Path;

use polywright_testkit::{TempProject, tracing_guard};

use super::*;
use crate::logging::{DEFAULT_FILTER, LogSource};

/// An environment with a chosen working directory (or none: it was deleted)
/// and a chosen `POLYWRIGHT_LOG`.
#[derive(Default)]
struct FakeEnv {
    cwd: Option<PathBuf>,
    log: Option<String>,
}

impl FakeEnv {
    fn at(cwd: &Path) -> Self {
        Self {
            cwd: Some(cwd.to_path_buf()),
            log: None,
        }
    }
}

impl Env for FakeEnv {
    fn current_dir(&self) -> io::Result<PathBuf> {
        self.cwd
            .clone()
            .ok_or_else(|| io::Error::other("the directory was deleted"))
    }

    fn var(&self, key: &str) -> Option<String> {
        assert_eq!(key, logging::ENV_VAR, "only POLYWRIGHT_LOG is read");
        self.log.clone()
    }
}

/// A writer that refuses every write, like a closed pipe.
struct ClosedPipe;

impl Write for ClosedPipe {
    fn write(&mut self, _buf: &[u8]) -> io::Result<usize> {
        Err(io::Error::from(io::ErrorKind::BrokenPipe))
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// How the seams behave in one run.
#[derive(Default)]
struct Seams {
    install_fails: bool,
    launch_fails: bool,
}

/// What one run did.
struct Outcome {
    code: u8,
    out: String,
    err: String,
    installs: Vec<LogSpec>,
    launches: Vec<LaunchConfig>,
}

fn args(list: &[&str]) -> Vec<OsString> {
    std::iter::once("polywright")
        .chain(list.iter().copied())
        .map(OsString::from)
        .collect()
}

fn run_seams(list: &[&str], env: &FakeEnv, seams: &Seams, out: &mut dyn Write) -> Outcome {
    let _trace = tracing_guard();
    let installs = RefCell::new(Vec::new());
    let launches = RefCell::new(Vec::new());
    let install = |spec: &LogSpec| {
        installs.borrow_mut().push(spec.clone());
        if seams.install_fails {
            anyhow::bail!("a global subscriber is already set");
        }
        Ok(())
    };
    let launch = |config: LaunchConfig| {
        launches.borrow_mut().push(config);
        if seams.launch_fails {
            anyhow::bail!("no display");
        }
        Ok(())
    };
    let mut captured = Vec::new();
    let mut err = Vec::new();
    let mut tee = Tee {
        inner: out,
        copy: &mut captured,
    };
    let code = run_from(
        args(list),
        Host {
            out: &mut tee,
            err: &mut err,
            env,
            install_logging: &install,
            launch_gui: &launch,
        },
    );
    Outcome {
        code,
        out: String::from_utf8(captured).unwrap(),
        err: String::from_utf8(err).unwrap(),
        installs: installs.into_inner(),
        launches: launches.into_inner(),
    }
}

/// Forwards to `inner` and keeps a copy of whatever it accepted.
struct Tee<'a, 'b> {
    inner: &'a mut dyn Write,
    copy: &'b mut Vec<u8>,
}

impl Write for Tee<'_, '_> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        let written = self.inner.write(buf)?;
        self.copy.extend_from_slice(&buf[..written]);
        Ok(written)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.inner.flush()
    }
}

fn run_in(list: &[&str], env: &FakeEnv) -> Outcome {
    run_seams(list, env, &Seams::default(), &mut io::sink())
}

fn run(list: &[&str]) -> Outcome {
    run_in(list, &FakeEnv::default())
}

fn path_arg(path: &Path) -> &str {
    path.to_str().expect("temp paths are Unicode")
}

#[test]
fn help_goes_to_stdout_and_succeeds() {
    let outcome = run(&["--help"]);
    assert_eq!(outcome.code, EXIT_OK);
    assert!(outcome.out.contains("Usage: polywright"), "{}", outcome.out);
    assert!(outcome.out.contains("open"), "{}", outcome.out);
    assert!(outcome.out.contains("POLYWRIGHT_LOG"), "{}", outcome.out);
    assert_eq!(outcome.err, "");
    assert!(outcome.installs.is_empty(), "help never installs logging");
}

#[test]
fn version_goes_to_stdout_and_succeeds() {
    let outcome = run(&["-V"]);
    assert_eq!(outcome.code, EXIT_OK);
    assert_eq!(
        outcome.out,
        format!("polywright {}\n", env!("CARGO_PKG_VERSION"))
    );
}

#[test]
fn an_unknown_flag_is_a_usage_error_on_stderr() {
    let outcome = run(&["--nope"]);
    assert_eq!(outcome.code, EXIT_USAGE);
    assert_eq!(outcome.out, "");
    assert!(
        outcome
            .err
            .starts_with("error: unexpected argument '--nope'"),
        "{}",
        outcome.err
    );
}

#[test]
fn an_invalid_log_flag_is_a_usage_error() {
    let outcome = run(&["--log", "polywright=loud", "info", "."]);
    assert_eq!(outcome.code, EXIT_USAGE);
    assert!(
        outcome
            .err
            .starts_with("error: invalid log filter \"polywright=loud\" from --log: "),
        "{}",
        outcome.err
    );
    assert!(outcome.installs.is_empty());
}

#[test]
fn an_invalid_environment_filter_is_a_usage_error() {
    let env = FakeEnv {
        log: Some("polywright=loud".to_string()),
        ..FakeEnv::default()
    };
    let outcome = run_in(&["info", "."], &env);
    assert_eq!(outcome.code, EXIT_USAGE);
    assert!(
        outcome.err.contains("from POLYWRIGHT_LOG"),
        "{}",
        outcome.err
    );
}

#[test]
fn the_log_flag_works_before_and_after_a_subcommand() {
    let temp = TempProject::named("demo");
    let dir = path_arg(temp.path());
    for list in [
        ["--log", "debug", "info", dir],
        ["info", dir, "--log", "debug"],
    ] {
        let outcome = run(&list);
        assert_eq!(outcome.code, EXIT_OK, "{list:?}: {}", outcome.err);
        assert_eq!(
            outcome.installs,
            [LogSpec {
                filter: "debug".to_string(),
                source: LogSource::Flag,
            }]
        );
    }
}

#[test]
fn the_environment_filter_applies_without_the_flag() {
    let temp = TempProject::named("demo");
    let env = FakeEnv {
        log: Some("trace".to_string()),
        ..FakeEnv::default()
    };
    let outcome = run_in(&["info", path_arg(temp.path())], &env);
    assert_eq!(outcome.code, EXIT_OK);
    assert_eq!(outcome.installs[0].source, LogSource::Env);
}

#[test]
fn a_failed_logging_install_warns_and_carries_on() {
    let temp = TempProject::named("demo");
    let seams = Seams {
        install_fails: true,
        ..Seams::default()
    };
    let outcome = run_seams(
        &["info", path_arg(temp.path())],
        &FakeEnv::default(),
        &seams,
        &mut io::sink(),
    );
    assert_eq!(outcome.code, EXIT_OK);
    assert_eq!(
        outcome.err,
        "warning: logging is disabled: a global subscriber is already set\n"
    );
    assert_eq!(outcome.installs[0].filter, DEFAULT_FILTER);
    assert!(outcome.out.starts_with("demo\n"), "{}", outcome.out);
}

#[test]
fn window_options_before_a_subcommand_are_refused() {
    for list in [
        ["--debug-ui", "info", "."].as_slice(),
        ["--exit-after-frames", "3", "open", "."].as_slice(),
    ] {
        let outcome = run(list);
        assert_eq!(outcome.code, EXIT_USAGE, "{list:?}");
        assert!(
            outcome.err.starts_with(
                "error: --debug-ui and --exit-after-frames apply only to opening a window"
            ),
            "{list:?}: {}",
            outcome.err
        );
        assert!(outcome.launches.is_empty());
    }
}

#[test]
fn window_options_after_info_are_unknown() {
    let outcome = run(&["info", "--debug-ui"]);
    assert_eq!(outcome.code, EXIT_USAGE);
    assert!(
        outcome
            .err
            .starts_with("error: unexpected argument '--debug-ui'"),
        "{}",
        outcome.err
    );
}

#[test]
fn info_prints_a_summary_of_the_given_folder() {
    let temp = TempProject::named("demo")
        .with_file("index.html", "")
        .with_dir("src");
    let outcome = run(&["info", path_arg(temp.path())]);
    assert_eq!(outcome.code, EXIT_OK, "{}", outcome.err);
    assert!(outcome.out.starts_with("demo\n"), "{}", outcome.out);
    assert!(
        outcome.out.contains("    src/\n    index.html\n"),
        "{}",
        outcome.out
    );
    assert_eq!(outcome.err, "");
    assert!(outcome.launches.is_empty(), "info never opens a window");
}

#[test]
fn info_json_is_parseable() {
    let temp = TempProject::named("demo").with_file("index.html", "");
    let outcome = run(&["info", path_arg(temp.path()), "--json"]);
    assert_eq!(outcome.code, EXIT_OK, "{}", outcome.err);
    let value: serde_json::Value = serde_json::from_str(&outcome.out).unwrap();
    assert_eq!(value["name"], "demo");
    assert_eq!(value["entries"][0]["name"], "index.html");
}

#[test]
fn info_defaults_to_the_working_directory() {
    let temp = TempProject::named("here");
    let outcome = run_in(&["info"], &FakeEnv::at(temp.path()));
    assert_eq!(outcome.code, EXIT_OK, "{}", outcome.err);
    assert!(outcome.out.starts_with("here\n"), "{}", outcome.out);
}

#[test]
fn info_fails_without_a_working_directory() {
    let outcome = run(&["info"]);
    assert_eq!(outcome.code, EXIT_FAILURE);
    assert_eq!(
        outcome.err,
        "error: could not read the current directory: the directory was deleted\n"
    );
}

#[test]
fn info_fails_on_a_missing_folder() {
    let temp = TempProject::new();
    let missing = temp.path().join("missing");
    let outcome = run(&["info", path_arg(&missing)]);
    assert_eq!(outcome.code, EXIT_FAILURE);
    assert!(outcome.err.starts_with("error: "), "{}", outcome.err);
    assert!(outcome.err.ends_with("does not exist\n"), "{}", outcome.err);
    assert_eq!(outcome.out, "");
}

#[test]
fn info_fails_when_stdout_is_closed() {
    let temp = TempProject::named("demo");
    let outcome = run_seams(
        &["info", path_arg(temp.path())],
        &FakeEnv::default(),
        &Seams::default(),
        &mut ClosedPipe,
    );
    assert_eq!(outcome.code, EXIT_FAILURE);
    assert!(
        outcome
            .err
            .starts_with("error: could not write the summary: "),
        "{}",
        outcome.err
    );
}

#[test]
fn the_bare_command_opens_the_working_directory_with_its_window_options() {
    let temp = TempProject::named("here");
    let before = Instant::now();
    let outcome = run_in(
        &["--debug-ui", "--exit-after-frames", "5"],
        &FakeEnv::at(temp.path()),
    );
    assert_eq!(outcome.code, EXIT_OK, "{}", outcome.err);
    assert_eq!(outcome.launches.len(), 1);
    let config = &outcome.launches[0];
    assert_eq!(config.project, Project::open(temp.path()).unwrap());
    assert!(config.debug_ui);
    assert_eq!(config.exit_after_frames, Some(5));
    assert!(config.launched_at >= before);
    assert!(config.launched_at <= Instant::now());
}

#[test]
fn open_launches_the_given_folder_with_default_options() {
    let temp = TempProject::named("demo");
    let outcome = run(&["open", path_arg(temp.path())]);
    assert_eq!(outcome.code, EXIT_OK, "{}", outcome.err);
    let config = &outcome.launches[0];
    assert_eq!(config.project.name, "demo");
    assert!(!config.debug_ui);
    assert_eq!(config.exit_after_frames, None);
    assert_eq!(outcome.out, "");
    assert_eq!(outcome.err, "");
}

#[test]
fn open_takes_its_own_window_options() {
    let temp = TempProject::named("demo");
    let outcome = run(&["open", path_arg(temp.path()), "--debug-ui"]);
    assert_eq!(outcome.code, EXIT_OK, "{}", outcome.err);
    assert!(outcome.launches[0].debug_ui);
}

#[test]
fn open_fails_on_a_missing_folder_without_launching() {
    let temp = TempProject::new();
    let missing = temp.path().join("missing");
    let outcome = run(&["open", path_arg(&missing)]);
    assert_eq!(outcome.code, EXIT_FAILURE);
    assert!(outcome.err.ends_with("does not exist\n"), "{}", outcome.err);
    assert!(outcome.launches.is_empty());
}

#[test]
fn the_bare_command_fails_without_a_working_directory() {
    let outcome = run(&[]);
    assert_eq!(outcome.code, EXIT_FAILURE);
    assert!(
        outcome
            .err
            .starts_with("error: could not read the current directory"),
        "{}",
        outcome.err
    );
    assert!(outcome.launches.is_empty());
}

#[test]
fn a_window_that_cannot_open_is_a_failure() {
    let temp = TempProject::named("demo");
    let seams = Seams {
        launch_fails: true,
        ..Seams::default()
    };
    let outcome = run_seams(
        &["open", path_arg(temp.path())],
        &FakeEnv::default(),
        &seams,
        &mut io::sink(),
    );
    assert_eq!(outcome.code, EXIT_FAILURE);
    assert_eq!(
        outcome.err,
        "error: could not open the window: no display\n"
    );
    assert_eq!(outcome.launches.len(), 1);
}
