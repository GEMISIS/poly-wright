//! `cargo xtask debug`: build `polywright` and run it under `rust-lldb`, for
//! humans at a terminal and for agents that cannot drive an IDE debugger.
//!
//! ```text
//! cargo xtask debug [--batch] [--deps-debuginfo] [-- <polywright args>]
//! ```
//!
//! - Interactive (the default): `rust-lldb -- <bin> <args>` with the terminal
//!   attached, ready for `breakpoint set` and `run`.
//! - `--batch`: no prompt. Every Rust panic stops at a breakpoint that prints
//!   every thread's backtrace and continues; a crash (a signal) prints them
//!   too, then quits. lldb exits with the program's own exit status (1 after a
//!   crash), so a script or CI job can tell a clean run from a failed one.
//!   The program runs with `RUST_BACKTRACE=1`.
//! - `--deps-debuginfo`: build dependencies with full debug info as well (the
//!   dev profile keeps line tables only), for stepping into egui or winit.
//!
//! # Batch output
//!
//! Under `--batch`, xtask's stdout carries the program's stdout and nothing
//! else, so `cargo xtask debug --batch -- info <dir> --json` parses as JSON.
//! lldb launches the program with its stdout and stderr in files under the
//! target directory ([`BatchLogs`]: `target/xtask-debug/stdout.log` and
//! `stderr.log`). lldb's own transcript, backtraces included, streams to
//! xtask's stderr while it runs. Once lldb exits, the program's stderr follows
//! on xtask's stderr between `[xtask debug]` delimiter lines, and its stdout
//! is copied to xtask's stdout byte for byte.
//!
//! The panic breakpoint is a function regex, `rust_panic$`, rather than a
//! name: Rust 1.97 exports std's panic entry point as `__rustc::rust_panic`
//! (older toolchains used a plain `rust_panic`), and the regex matches both
//! without matching `__rust_panic_cleanup`.
//!
//! The program always runs with [`FOREGROUND`] first, so a window command
//! opens its window in the process lldb launched instead of handing it to a
//! process of its own, which the debugger would never see. The terminal
//! commands ignore it.
//!
//! rustup does not ship `rust-lldb` for Windows, so there the command stops
//! with a message instead.

use anyhow::{Context, Result, bail};
use std::io::Write;
use std::path::{Path, PathBuf};

use crate::runner::{RealRunner, Runner};

/// The debugger front end: lldb with Rust's pretty-printers loaded.
pub const LLDB: &str = "rust-lldb";

/// The package and binary that get debugged.
pub const BINARY: &str = "polywright";

/// The flag that keeps a `polywright` window in the process that was
/// started, where the debugger is, rather than in a process of its own.
pub const FOREGROUND: &str = "--foreground";

/// Sets a breakpoint on every Rust panic that prints all threads' backtraces
/// and then lets the panic carry on, so a panic a thread recovers from is
/// reported without ending the session.
pub const PANIC_BREAKPOINT: &str = r#"breakpoint set --func-regex rust_panic$ --command "thread backtrace all" --auto-continue true"#;

/// Quits lldb with the exit status of the program it just ran, so `--batch`
/// fails when the program does. lldb's own exit status is otherwise 0.
pub const QUIT_WITH_EXIT_STATUS: &str = r#"script lldb.debugger.HandleCommand("quit %d" % lldb.debugger.GetSelectedTarget().GetProcess().GetExitStatus())"#;

/// The environment `--batch` gives the program (lldb passes its own
/// environment on to the process it launches).
pub const BATCH_ENV: &[(&str, &str)] = &[("RUST_BACKTRACE", "1")];

/// The directory under the target directory that holds `--batch`'s logs.
pub const LOG_DIR: &str = "xtask-debug";

/// What `cargo xtask debug` was asked to do.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DebugMode {
    /// Run non-interactively and print backtraces on a panic or crash.
    pub batch: bool,
    /// Build dependencies with full debug info too.
    pub deps_debuginfo: bool,
    /// The arguments for `polywright`, everything after `--`.
    pub args: Vec<String>,
}

impl DebugMode {
    /// Parse the arguments following `cargo xtask debug`.
    pub fn parse(args: &[String]) -> Result<Self> {
        let (flags, program_args) = match args.iter().position(|a| a == "--") {
            Some(at) => (&args[..at], &args[at + 1..]),
            None => (args, &[][..]),
        };
        let mut mode = Self {
            args: program_args.to_vec(),
            ..Self::default()
        };
        for flag in flags {
            match flag.as_str() {
                "--batch" => mode.batch = true,
                "--deps-debuginfo" => mode.deps_debuginfo = true,
                other => bail!(
                    "unknown `debug` argument `{other}` (expected `--batch`, \
                     `--deps-debuginfo`, or `-- <polywright args>`)"
                ),
            }
        }
        Ok(mode)
    }
}

/// Where a `--batch` run sends the program's output.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BatchLogs {
    /// The directory holding both files, `<target>/xtask-debug`.
    pub dir: PathBuf,
    /// The program's stdout.
    pub stdout: PathBuf,
    /// The program's stderr.
    pub stderr: PathBuf,
}

impl BatchLogs {
    /// The log files under the target directory `target_dir`.
    pub fn under(target_dir: &Path) -> Self {
        let dir = target_dir.join(LOG_DIR);
        Self {
            stdout: dir.join("stdout.log"),
            stderr: dir.join("stderr.log"),
            dir,
        }
    }

    /// Create the directory and empty both files, so a run that never starts
    /// the program cannot replay the previous run's output.
    pub fn reset(&self) -> Result<()> {
        std::fs::create_dir_all(&self.dir)
            .with_context(|| format!("creating {}", self.dir.display()))?;
        for path in [&self.stdout, &self.stderr] {
            std::fs::write(path, b"").with_context(|| format!("emptying {}", path.display()))?;
        }
        Ok(())
    }

    /// The lldb command that launches the program with its stdout and stderr
    /// in these files, and its arguments from the `rust-lldb -- <bin> <args>`
    /// command line.
    pub fn launch_command(&self) -> String {
        format!(
            "process launch -o {} -e {}",
            lldb_quote(&self.stdout),
            lldb_quote(&self.stderr)
        )
    }
}

/// `path` as one double-quoted lldb command argument, with `"` and `\`
/// escaped, so a target directory with spaces in it survives.
pub fn lldb_quote(path: &Path) -> String {
    let text = path.to_string_lossy();
    let mut quoted = String::with_capacity(text.len() + 2);
    quoted.push('"');
    for ch in text.chars() {
        if ch == '"' || ch == '\\' {
            quoted.push('\\');
        }
        quoted.push(ch);
    }
    quoted.push('"');
    quoted
}

/// The `cargo` arguments that build the binary.
pub fn build_args(deps_debuginfo: bool) -> Vec<&'static str> {
    let mut args = vec!["build", "-p", BINARY, "--bin", BINARY];
    if deps_debuginfo {
        args.extend(["--config", r#"profile.dev.package."*".debug="full""#]);
    }
    args
}

/// The target directory, from `cargo metadata` JSON.
pub fn target_dir(meta: &serde_json::Value) -> Result<PathBuf> {
    let Some(target) = meta["target_directory"].as_str() else {
        bail!("`cargo metadata` did not report a target_directory");
    };
    Ok(PathBuf::from(target))
}

/// Where the dev build puts the binary, from `cargo metadata` JSON.
pub fn binary_path(meta: &serde_json::Value, exe_suffix: &str) -> Result<PathBuf> {
    Ok(target_dir(meta)?
        .join("debug")
        .join(format!("{BINARY}{exe_suffix}")))
}

/// `rust-lldb` arguments for an interactive session: the program, with
/// [`FOREGROUND`] before `args`.
pub fn lldb_interactive_args(bin: &str, args: &[String]) -> Vec<String> {
    let mut out = vec!["--".to_owned(), bin.to_owned(), FOREGROUND.to_owned()];
    out.extend(args.iter().cloned());
    out
}

/// `rust-lldb` arguments for a `--batch` run: break on panics and print every
/// backtrace, launch with the program's output in `logs`, print every
/// backtrace if the program crashes, and quit with the program's exit status
/// (1 after a crash). The program gets [`FOREGROUND`] before `args`.
pub fn lldb_batch_args(bin: &str, args: &[String], logs: &BatchLogs) -> Vec<String> {
    let mut out: Vec<String> = [
        "--batch",
        "-o",
        PANIC_BREAKPOINT,
        "-o",
        &logs.launch_command(),
        "-o",
        QUIT_WITH_EXIT_STATUS,
        "-k",
        "thread backtrace all",
        "-k",
        "quit 1",
        "--",
        bin,
        FOREGROUND,
    ]
    .map(str::to_owned)
    .to_vec();
    out.extend(args.iter().cloned());
    out
}

/// A delimiter line in `--batch`'s stderr.
pub fn banner(title: &str) -> String {
    format!("[xtask debug] ===== {title} =====")
}

/// After lldb exits: write the program's stderr to `err` between delimiters,
/// then its stdout to `out`, byte for byte.
pub fn replay(logs: &BatchLogs, out: &mut dyn Write, err: &mut dyn Write) -> Result<()> {
    let stderr = read_log(&logs.stderr)?;
    let stdout = read_log(&logs.stdout)?;
    writeln!(
        err,
        "{}",
        banner(&format!("{BINARY} stderr ({})", logs.stderr.display()))
    )?;
    err.write_all(&stderr)?;
    if stderr.last().is_some_and(|last| *last != b'\n') {
        writeln!(err)?;
    }
    writeln!(
        err,
        "{}",
        banner(&format!(
            "end of {BINARY} stderr; its stdout ({}) is on stdout",
            logs.stdout.display()
        ))
    )?;
    err.flush()?;
    out.write_all(&stdout)?;
    out.flush()?;
    Ok(())
}

/// Read one of the program's log files, naming it in the error.
fn read_log(path: &Path) -> Result<Vec<u8>> {
    std::fs::read(path).with_context(|| format!("reading {}", path.display()))
}

/// What the exit code of a `--batch` lldb means: it quits with the program's
/// own status, or 1 after a crash.
pub fn batch_outcome(code: Option<i32>) -> Result<()> {
    match code {
        Some(0) => Ok(()),
        Some(code) => bail!(
            "{BINARY} exited with status {code} under {LLDB} (1 after a crash; the transcript \
             and any backtraces are on stderr above)"
        ),
        None => bail!("{LLDB} was ended by a signal before {BINARY} finished"),
    }
}

/// Stop with an explanation on a platform without `rust-lldb`.
///
/// `os` is `std::env::consts::OS`, passed in so both answers are testable on
/// any machine.
pub fn ensure_supported(os: &str) -> Result<()> {
    if os == "windows" {
        bail!(
            "cargo xtask debug needs rust-lldb, which rustup does not ship for Windows. \
             Debug target\\debug\\{BINARY}.exe with the Visual Studio debugger or WinDbg, \
             or run this on macOS or Linux."
        );
    }
    Ok(())
}

/// Build and debug with the real runner on this machine's OS, on the real
/// stdout and stderr.
pub fn run(mode: DebugMode) -> Result<()> {
    run_with(
        &RealRunner,
        mode,
        std::env::consts::OS,
        &mut std::io::stdout().lock(),
        &mut std::io::stderr().lock(),
    )
}

/// Build and debug with `runner`, as if on `os`. Under `--batch`, the
/// program's stdout goes to `out` and everything else to `err` (after lldb's
/// live transcript, which the runner sends to the real stderr).
pub fn run_with(
    runner: &dyn Runner,
    mode: DebugMode,
    os: &str,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> Result<()> {
    ensure_supported(os)?;
    let build = build_args(mode.deps_debuginfo);
    anyhow::ensure!(runner.cargo(&build)?, "`cargo {}` failed", build.join(" "));
    let meta = runner.cargo_metadata()?;
    let bin = binary_path(&meta, std::env::consts::EXE_SUFFIX)?;
    let bin = bin.to_string_lossy();
    if !mode.batch {
        let args = lldb_interactive_args(&bin, &mode.args);
        let refs: Vec<&str> = args.iter().map(String::as_str).collect();
        anyhow::ensure!(runner.run(LLDB, &refs, &[])?, "{LLDB} exited non-zero");
        return Ok(());
    }
    run_batch(runner, &bin, &mode.args, &target_dir(&meta)?, out, err)
}

/// Run the built binary `bin` with `args` under `rust-lldb --batch`, its
/// output logged under `target_dir` and replayed: its stdout to `out`, and
/// its stderr to `err` after lldb's transcript. Fails with the program's exit
/// status.
pub fn run_batch(
    runner: &dyn Runner,
    bin: &str,
    args: &[String],
    target_dir: &Path,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> Result<()> {
    let logs = BatchLogs::under(target_dir);
    logs.reset()?;
    let args = lldb_batch_args(bin, args, &logs);
    let refs: Vec<&str> = args.iter().map(String::as_str).collect();
    writeln!(
        err,
        "{}",
        banner(&format!("{LLDB} transcript, with any backtraces"))
    )?;
    err.flush()?;
    let code = runner.run_to_stderr(LLDB, &refs, BATCH_ENV)?;
    replay(&logs, out, err)?;
    batch_outcome(code)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::runner::mock::MockRunner;

    fn args(items: &[&str]) -> Vec<String> {
        items.iter().map(|s| (*s).to_owned()).collect()
    }

    fn meta() -> serde_json::Value {
        serde_json::json!({ "target_directory": "/w/target" })
    }

    /// Metadata whose target directory is a fresh temp directory.
    fn temp_target() -> (tempfile::TempDir, serde_json::Value) {
        let dir = tempfile::tempdir().unwrap();
        let meta = serde_json::json!({ "target_directory": dir.path().to_str().unwrap() });
        (dir, meta)
    }

    fn batch(program_args: &[&str]) -> DebugMode {
        DebugMode {
            batch: true,
            deps_debuginfo: false,
            args: args(program_args),
        }
    }

    /// Run `mode` on `mock` as if on macOS, returning the result and what
    /// went to stdout and stderr.
    fn run_captured(mock: &MockRunner, mode: DebugMode) -> (Result<()>, Vec<u8>, String) {
        let (mut out, mut err) = (Vec::new(), Vec::new());
        let result = run_with(mock, mode, "macos", &mut out, &mut err);
        (result, out, String::from_utf8(err).unwrap())
    }

    #[test]
    fn parse_defaults_to_an_interactive_session_with_no_args() {
        assert_eq!(DebugMode::parse(&[]).unwrap(), DebugMode::default());
    }

    #[test]
    fn parse_reads_flags_and_passes_everything_after_the_separator() {
        assert_eq!(
            DebugMode::parse(&args(&[
                "--batch",
                "--deps-debuginfo",
                "--",
                "info",
                ".",
                "--batch"
            ]))
            .unwrap(),
            DebugMode {
                batch: true,
                deps_debuginfo: true,
                args: args(&["info", ".", "--batch"]),
            }
        );
        assert_eq!(
            DebugMode::parse(&args(&["--"])).unwrap(),
            DebugMode::default()
        );
    }

    #[test]
    fn parse_rejects_an_unknown_flag_or_a_bare_program_argument() {
        let err = DebugMode::parse(&args(&["--release"])).unwrap_err();
        assert!(err.to_string().contains("`--release`"), "{err}");
        assert!(DebugMode::parse(&args(&["info", "--"])).is_err());
    }

    #[test]
    fn the_build_adds_dependency_debuginfo_only_when_asked() {
        assert_eq!(
            build_args(false),
            vec!["build", "-p", "polywright", "--bin", "polywright"]
        );
        assert_eq!(
            build_args(true),
            vec![
                "build",
                "-p",
                "polywright",
                "--bin",
                "polywright",
                "--config",
                "profile.dev.package.\"*\".debug=\"full\"",
            ]
        );
    }

    #[test]
    fn the_binary_is_in_the_dev_profile_directory() {
        assert_eq!(
            binary_path(&meta(), "").unwrap(),
            PathBuf::from("/w/target/debug/polywright")
        );
        assert_eq!(
            binary_path(&meta(), ".exe").unwrap(),
            PathBuf::from("/w/target/debug/polywright.exe")
        );
        let err = binary_path(&serde_json::json!({}), "").unwrap_err();
        assert!(err.to_string().contains("target_directory"), "{err}");
    }

    #[test]
    fn the_logs_live_under_the_target_directory() {
        assert_eq!(
            BatchLogs::under(Path::new("/w/target")),
            BatchLogs {
                dir: PathBuf::from("/w/target/xtask-debug"),
                stdout: PathBuf::from("/w/target/xtask-debug/stdout.log"),
                stderr: PathBuf::from("/w/target/xtask-debug/stderr.log"),
            }
        );
    }

    #[test]
    fn lldb_quoting_escapes_quotes_and_backslashes() {
        assert_eq!(lldb_quote(Path::new("/w/my target")), "\"/w/my target\"");
        assert_eq!(lldb_quote(Path::new("/w/a\"b\\c")), "\"/w/a\\\"b\\\\c\"");
    }

    #[test]
    fn the_launch_command_redirects_both_streams() {
        // Built with `Path::join`, so the expected paths use the OS's own
        // separator, as the real ones do.
        let target = Path::new("/w/my target");
        let logs = BatchLogs::under(target);
        assert_eq!(logs.stdout, target.join("xtask-debug").join("stdout.log"));
        assert_eq!(logs.stderr, target.join("xtask-debug").join("stderr.log"));
        assert_eq!(
            logs.launch_command(),
            format!(
                "process launch -o {} -e {}",
                lldb_quote(&logs.stdout),
                lldb_quote(&logs.stderr)
            )
        );
    }

    #[test]
    fn reset_creates_the_directory_and_empties_stale_logs() {
        let dir = tempfile::tempdir().unwrap();
        let logs = BatchLogs::under(dir.path());
        logs.reset().unwrap();
        std::fs::write(&logs.stdout, "stale").unwrap();
        logs.reset().unwrap();
        assert_eq!(std::fs::read(&logs.stdout).unwrap(), b"");
        assert_eq!(std::fs::read(&logs.stderr).unwrap(), b"");
    }

    #[test]
    fn reset_fails_when_the_directory_or_a_file_cannot_be_made() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("target");
        std::fs::write(&file, "a file, not a directory").unwrap();
        let err = BatchLogs::under(&file).reset().unwrap_err();
        assert!(err.to_string().starts_with("creating "), "{err}");

        let logs = BatchLogs::under(dir.path());
        std::fs::create_dir_all(&logs.stdout).unwrap();
        let err = logs.reset().unwrap_err();
        assert!(err.to_string().starts_with("emptying "), "{err}");
    }

    #[test]
    fn interactive_args_pass_the_program_and_its_arguments_in_the_foreground() {
        assert_eq!(
            lldb_interactive_args("/bin/pw", &args(&["open", "."])),
            args(&["--", "/bin/pw", "--foreground", "open", "."])
        );
    }

    #[test]
    fn batch_args_break_on_panics_redirect_output_report_crashes_and_quit() {
        let logs = BatchLogs::under(Path::new("/w/target"));
        assert_eq!(
            lldb_batch_args("/bin/pw", &args(&["info", "."]), &logs),
            args(&[
                "--batch",
                "-o",
                "breakpoint set --func-regex rust_panic$ --command \"thread backtrace all\" --auto-continue true",
                "-o",
                &logs.launch_command(),
                "-o",
                "script lldb.debugger.HandleCommand(\"quit %d\" % lldb.debugger.GetSelectedTarget().GetProcess().GetExitStatus())",
                "-k",
                "thread backtrace all",
                "-k",
                "quit 1",
                "--",
                "/bin/pw",
                "--foreground",
                "info",
                ".",
            ])
        );
    }

    #[test]
    fn replay_puts_stdout_alone_on_stdout_and_delimits_stderr() {
        let dir = tempfile::tempdir().unwrap();
        let logs = BatchLogs::under(dir.path());
        logs.reset().unwrap();
        std::fs::write(&logs.stdout, b"{\"ok\": true}\n\xff").unwrap();
        std::fs::write(&logs.stderr, "warning: no newline").unwrap();
        let (mut out, mut err) = (Vec::new(), Vec::new());
        replay(&logs, &mut out, &mut err).unwrap();
        assert_eq!(out, b"{\"ok\": true}\n\xff", "stdout is copied unmodified");
        let err = String::from_utf8(err).unwrap();
        let lines: Vec<&str> = err.lines().collect();
        assert_eq!(lines.len(), 3, "{err}");
        assert!(
            lines[0].starts_with("[xtask debug] ===== polywright stderr ("),
            "{err}"
        );
        assert_eq!(lines[1], "warning: no newline");
        assert!(
            lines[2].starts_with("[xtask debug] ===== end of polywright stderr"),
            "{err}"
        );
    }

    #[test]
    fn replay_adds_no_blank_line_after_stderr_that_ends_cleanly() {
        let dir = tempfile::tempdir().unwrap();
        let logs = BatchLogs::under(dir.path());
        logs.reset().unwrap();
        let (mut out, mut err) = (Vec::new(), Vec::new());
        replay(&logs, &mut out, &mut err).unwrap();
        assert!(out.is_empty());
        assert_eq!(String::from_utf8(err.clone()).unwrap().lines().count(), 2);

        std::fs::write(&logs.stderr, "line\n").unwrap();
        err.clear();
        replay(&logs, &mut out, &mut err).unwrap();
        let err = String::from_utf8(err).unwrap();
        assert_eq!(err.lines().nth(1), Some("line"), "{err}");
        assert_eq!(err.lines().count(), 3, "{err}");
    }

    #[test]
    fn replay_fails_on_a_missing_log() {
        let dir = tempfile::tempdir().unwrap();
        let logs = BatchLogs::under(dir.path());
        let err = replay(&logs, &mut Vec::new(), &mut Vec::new()).unwrap_err();
        assert!(err.to_string().contains("stderr.log"), "{err}");
        std::fs::create_dir_all(&logs.dir).unwrap();
        std::fs::write(&logs.stderr, "").unwrap();
        let err = replay(&logs, &mut Vec::new(), &mut Vec::new()).unwrap_err();
        assert!(err.to_string().contains("stdout.log"), "{err}");
    }

    #[test]
    fn the_batch_outcome_is_the_program_status() {
        assert!(batch_outcome(Some(0)).is_ok());
        let failed = batch_outcome(Some(3)).unwrap_err().to_string();
        assert!(failed.contains("exited with status 3"), "{failed}");
        let signalled = batch_outcome(None).unwrap_err().to_string();
        assert!(signalled.contains("ended by a signal"), "{signalled}");
    }

    #[test]
    fn windows_is_refused_with_an_explanation() {
        let err = ensure_supported("windows").unwrap_err();
        assert!(err.to_string().contains("rust-lldb"), "{err}");
        assert!(ensure_supported("macos").is_ok());
        assert!(ensure_supported("linux").is_ok());
    }

    #[test]
    fn windows_stops_before_building() {
        let mock = MockRunner::new().with_metadata(Some(meta()));
        let (mut out, mut err) = (Vec::new(), Vec::new());
        assert!(run_with(&mock, DebugMode::default(), "windows", &mut out, &mut err).is_err());
        assert!(mock.calls.borrow().is_empty());
    }

    #[test]
    fn a_batch_run_keeps_stdout_for_the_program_alone() {
        let (dir, meta) = temp_target();
        let logs = BatchLogs::under(dir.path());
        let mock = MockRunner::new()
            .with_metadata(Some(meta.clone()))
            .with_writes(vec![
                (logs.stdout.clone(), b"{\"name\": \"todo-web\"}\n".to_vec()),
                (logs.stderr.clone(), b"a warning\n".to_vec()),
            ]);
        let (result, out, err) = run_captured(&mock, batch(&["info", "."]));
        result.unwrap();
        assert_eq!(out, b"{\"name\": \"todo-web\"}\n");
        assert!(
            err.starts_with("[xtask debug] ===== rust-lldb transcript"),
            "{err}"
        );
        assert!(err.contains("\na warning\n"), "{err}");

        let calls = mock.calls.borrow();
        assert_eq!(calls.len(), 2);
        assert_eq!(calls[0].program, "cargo");
        assert_eq!(calls[0].args, build_args(false));
        assert_eq!(calls[1].program, LLDB);
        let bin = binary_path(&meta, std::env::consts::EXE_SUFFIX).unwrap();
        assert_eq!(
            calls[1].args,
            lldb_batch_args(&bin.to_string_lossy(), &args(&["info", "."]), &logs)
        );
        assert_eq!(
            calls[1].env,
            vec![("RUST_BACKTRACE".to_owned(), "1".to_owned())]
        );
    }

    #[test]
    fn a_failing_batch_run_still_replays_the_program_output_then_fails() {
        let (dir, meta) = temp_target();
        let logs = BatchLogs::under(dir.path());
        let mock = MockRunner::new()
            .with_metadata(Some(meta))
            .with_exit_codes(vec![Ok(Some(0)), Ok(Some(1))])
            .with_writes(vec![(
                logs.stderr.clone(),
                b"error: no such folder\n".to_vec(),
            )]);
        let (result, out, err) = run_captured(&mock, batch(&["info", "/missing"]));
        let failure = result.unwrap_err().to_string();
        assert!(failure.contains("exited with status 1"), "{failure}");
        assert!(out.is_empty());
        assert!(err.contains("error: no such folder"), "{err}");
    }

    #[test]
    fn a_batch_run_never_replays_the_previous_run() {
        let (dir, meta) = temp_target();
        let logs = BatchLogs::under(dir.path());
        logs.reset().unwrap();
        std::fs::write(&logs.stdout, "stale").unwrap();
        let mock = MockRunner::new().with_metadata(Some(meta));
        let (result, out, _) = run_captured(&mock, batch(&[]));
        result.unwrap();
        assert!(out.is_empty(), "{out:?}");
    }

    #[test]
    fn a_batch_run_fails_cleanly_without_somewhere_to_log() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("target");
        std::fs::write(&file, "not a directory").unwrap();
        let meta = serde_json::json!({ "target_directory": file.to_str().unwrap() });
        let mock = MockRunner::new().with_metadata(Some(meta));
        let (result, _, _) = run_captured(&mock, batch(&[]));
        assert!(result.unwrap_err().to_string().starts_with("creating "));
        assert_eq!(mock.calls.borrow().len(), 1, "lldb never starts");
    }

    #[test]
    fn a_batch_run_whose_debugger_cannot_start_fails() {
        let (_dir, meta) = temp_target();
        let spawn = MockRunner::new()
            .with_metadata(Some(meta))
            .with_outcomes(vec![Ok(true), Err("no rust-lldb".to_owned())]);
        let (result, _, _) = run_captured(&spawn, batch(&[]));
        assert_eq!(result.unwrap_err().to_string(), "no rust-lldb");
    }

    /// A writer that refuses every write, like a closed pipe.
    struct Refuses;

    impl Write for Refuses {
        fn write(&mut self, _: &[u8]) -> std::io::Result<usize> {
            Err(std::io::Error::other("refused"))
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }

    #[test]
    fn a_batch_run_fails_when_its_output_cannot_be_written() {
        assert!(Refuses.flush().is_ok());
        let (_dir, meta) = temp_target();
        let mock = MockRunner::new().with_metadata(Some(meta));
        let closed_stderr = run_with(&mock, batch(&[]), "macos", &mut Vec::new(), &mut Refuses);
        assert_eq!(closed_stderr.unwrap_err().to_string(), "refused");
        assert_eq!(mock.calls.borrow().len(), 1, "lldb never starts");

        let (dir, meta) = temp_target();
        let logs = BatchLogs::under(dir.path());
        let mock = MockRunner::new()
            .with_metadata(Some(meta))
            .with_writes(vec![(logs.stdout.clone(), b"{}".to_vec())]);
        let closed_stdout = run_with(&mock, batch(&[]), "macos", &mut Refuses, &mut Vec::new());
        assert_eq!(closed_stdout.unwrap_err().to_string(), "refused");
        let replayed = replay(&logs, &mut Vec::new(), &mut Refuses);
        assert_eq!(replayed.unwrap_err().to_string(), "refused");
    }

    #[test]
    fn an_interactive_run_inherits_the_environment_untouched() {
        let mock = MockRunner::new().with_metadata(Some(meta()));
        let mode = DebugMode {
            deps_debuginfo: true,
            ..DebugMode::default()
        };
        let (result, out, err) = run_captured(&mock, mode);
        result.unwrap();
        assert!(out.is_empty() && err.is_empty(), "{err}");
        let calls = mock.calls.borrow();
        assert_eq!(calls[0].args, build_args(true));
        assert_eq!(calls[1].args.first().map(String::as_str), Some("--"));
        assert!(calls[1].env.is_empty());
    }

    #[test]
    fn a_failed_build_never_starts_the_debugger() {
        let mock = MockRunner::new()
            .with_metadata(Some(meta()))
            .with_outcomes(vec![Ok(false)]);
        let (result, _, _) = run_captured(&mock, DebugMode::default());
        let err = result.unwrap_err();
        assert!(
            err.to_string()
                .contains("`cargo build -p polywright --bin polywright` failed"),
            "{err}"
        );
        assert_eq!(mock.calls.borrow().len(), 1);
    }

    #[test]
    fn a_failing_interactive_debugger_fails_the_command() {
        let mock = MockRunner::new()
            .with_metadata(Some(meta()))
            .with_outcomes(vec![Ok(true), Ok(false)]);
        let (result, _, _) = run_captured(&mock, DebugMode::default());
        let err = result.unwrap_err();
        assert!(
            err.to_string().contains("rust-lldb exited non-zero"),
            "{err}"
        );

        let spawn = MockRunner::new()
            .with_metadata(Some(meta()))
            .with_outcomes(vec![Ok(true), Err("no rust-lldb".to_owned())]);
        assert!(run_captured(&spawn, DebugMode::default()).0.is_err());
    }

    #[test]
    fn missing_metadata_fails_after_the_build() {
        let mock = MockRunner::new().with_metadata(None);
        assert!(run_captured(&mock, DebugMode::default()).0.is_err());
        let no_target = MockRunner::new();
        assert!(run_captured(&no_target, DebugMode::default()).0.is_err());
        let build_spawn = MockRunner::new().with_outcomes(vec![Err("no cargo".to_owned())]);
        assert!(run_captured(&build_spawn, DebugMode::default()).0.is_err());
    }
}
