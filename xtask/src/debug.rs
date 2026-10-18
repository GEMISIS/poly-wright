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
//! The panic breakpoint is a function regex, `rust_panic$`, rather than a
//! name: Rust 1.97 exports std's panic entry point as `__rustc::rust_panic`
//! (older toolchains used a plain `rust_panic`), and the regex matches both
//! without matching `__rust_panic_cleanup`.
//!
//! rustup does not ship `rust-lldb` for Windows, so there the command stops
//! with a message instead.

use anyhow::{Result, bail};
use std::path::PathBuf;

use crate::runner::{RealRunner, Runner};

/// The debugger front end: lldb with Rust's pretty-printers loaded.
pub const LLDB: &str = "rust-lldb";

/// The package and binary that get debugged.
pub const BINARY: &str = "polywright";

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

/// The `cargo` arguments that build the binary.
pub fn build_args(deps_debuginfo: bool) -> Vec<&'static str> {
    let mut args = vec!["build", "-p", BINARY, "--bin", BINARY];
    if deps_debuginfo {
        args.extend(["--config", r#"profile.dev.package."*".debug="full""#]);
    }
    args
}

/// Where the dev build puts the binary, from `cargo metadata` JSON.
pub fn binary_path(meta: &serde_json::Value, exe_suffix: &str) -> Result<PathBuf> {
    let Some(target) = meta["target_directory"].as_str() else {
        bail!("`cargo metadata` did not report a target_directory");
    };
    Ok(PathBuf::from(target)
        .join("debug")
        .join(format!("{BINARY}{exe_suffix}")))
}

/// `rust-lldb` arguments for an interactive session.
pub fn lldb_interactive_args(bin: &str, args: &[String]) -> Vec<String> {
    let mut out = vec!["--".to_owned(), bin.to_owned()];
    out.extend(args.iter().cloned());
    out
}

/// `rust-lldb` arguments for a `--batch` run: break on panics and print every
/// backtrace, run, print every backtrace if the program crashes, and quit with
/// the program's exit status (1 after a crash).
pub fn lldb_batch_args(bin: &str, args: &[String]) -> Vec<String> {
    let mut out: Vec<String> = [
        "--batch",
        "-o",
        PANIC_BREAKPOINT,
        "-o",
        "run",
        "-o",
        QUIT_WITH_EXIT_STATUS,
        "-k",
        "thread backtrace all",
        "-k",
        "quit 1",
        "--",
        bin,
    ]
    .map(str::to_owned)
    .to_vec();
    out.extend(args.iter().cloned());
    out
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

/// Build and debug with the real runner on this machine's OS.
pub fn run(mode: DebugMode) -> Result<()> {
    run_with(&RealRunner, mode, std::env::consts::OS)
}

/// Build and debug with `runner`, as if on `os`.
pub fn run_with(runner: &dyn Runner, mode: DebugMode, os: &str) -> Result<()> {
    ensure_supported(os)?;
    let build = build_args(mode.deps_debuginfo);
    anyhow::ensure!(runner.cargo(&build)?, "`cargo {}` failed", build.join(" "));
    let bin = binary_path(&runner.cargo_metadata()?, std::env::consts::EXE_SUFFIX)?;
    let bin = bin.to_string_lossy();
    let (args, env) = if mode.batch {
        (lldb_batch_args(&bin, &mode.args), BATCH_ENV)
    } else {
        (lldb_interactive_args(&bin, &mode.args), &[][..])
    };
    let refs: Vec<&str> = args.iter().map(String::as_str).collect();
    anyhow::ensure!(
        runner.run(LLDB, &refs, env)?,
        "{LLDB} exited non-zero: under --batch that is the program's own exit status, or 1 \
         after a crash (the backtraces are above)"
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

    fn meta() -> serde_json::Value {
        serde_json::json!({ "target_directory": "/w/target" })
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
    fn interactive_args_pass_the_program_and_its_arguments() {
        assert_eq!(
            lldb_interactive_args("/bin/pw", &args(&["open", "."])),
            args(&["--", "/bin/pw", "open", "."])
        );
    }

    #[test]
    fn batch_args_break_on_panics_report_crashes_and_quit() {
        assert_eq!(
            lldb_batch_args("/bin/pw", &args(&["info", "."])),
            args(&[
                "--batch",
                "-o",
                "breakpoint set --func-regex rust_panic$ --command \"thread backtrace all\" --auto-continue true",
                "-o",
                "run",
                "-o",
                "script lldb.debugger.HandleCommand(\"quit %d\" % lldb.debugger.GetSelectedTarget().GetProcess().GetExitStatus())",
                "-k",
                "thread backtrace all",
                "-k",
                "quit 1",
                "--",
                "/bin/pw",
                "info",
                ".",
            ])
        );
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
        assert!(run_with(&mock, DebugMode::default(), "windows").is_err());
        assert!(mock.calls.borrow().is_empty());
    }

    #[test]
    fn a_batch_run_builds_then_runs_lldb_with_a_backtrace_env() {
        let mock = MockRunner::new().with_metadata(Some(meta()));
        let mode = DebugMode {
            batch: true,
            deps_debuginfo: false,
            args: args(&["info", "."]),
        };
        run_with(&mock, mode, "macos").unwrap();
        let calls = mock.calls.borrow();
        assert_eq!(calls.len(), 2);
        assert_eq!(calls[0].program, "cargo");
        assert_eq!(calls[0].args, build_args(false));
        assert_eq!(calls[1].program, LLDB);
        let bin = binary_path(&meta(), std::env::consts::EXE_SUFFIX).unwrap();
        assert_eq!(
            calls[1].args,
            lldb_batch_args(&bin.to_string_lossy(), &args(&["info", "."]))
        );
        assert_eq!(
            calls[1].env,
            vec![("RUST_BACKTRACE".to_owned(), "1".to_owned())]
        );
    }

    #[test]
    fn an_interactive_run_inherits_the_environment_untouched() {
        let mock = MockRunner::new().with_metadata(Some(meta()));
        let mode = DebugMode {
            deps_debuginfo: true,
            ..DebugMode::default()
        };
        run_with(&mock, mode, "linux").unwrap();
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
        let err = run_with(&mock, DebugMode::default(), "macos").unwrap_err();
        assert!(
            err.to_string()
                .contains("`cargo build -p polywright --bin polywright` failed"),
            "{err}"
        );
        assert_eq!(mock.calls.borrow().len(), 1);
    }

    #[test]
    fn a_failing_program_or_debugger_fails_the_command() {
        let mock = MockRunner::new()
            .with_metadata(Some(meta()))
            .with_outcomes(vec![Ok(true), Ok(false)]);
        let err = run_with(&mock, DebugMode::default(), "macos").unwrap_err();
        assert!(
            err.to_string().contains("rust-lldb exited non-zero"),
            "{err}"
        );

        let spawn = MockRunner::new()
            .with_metadata(Some(meta()))
            .with_outcomes(vec![Ok(true), Err("no rust-lldb".to_owned())]);
        assert!(run_with(&spawn, DebugMode::default(), "macos").is_err());
    }

    #[test]
    fn missing_metadata_fails_after_the_build() {
        let mock = MockRunner::new().with_metadata(None);
        assert!(run_with(&mock, DebugMode::default(), "macos").is_err());
        let no_target = MockRunner::new();
        assert!(run_with(&no_target, DebugMode::default(), "macos").is_err());
        let build_spawn = MockRunner::new().with_outcomes(vec![Err("no cargo".to_owned())]);
        assert!(run_with(&build_spawn, DebugMode::default(), "macos").is_err());
    }
}
