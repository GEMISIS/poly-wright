//! [`run_from`]: the whole program, with its I/O passed in through [`Host`].

use std::ffi::OsString;
use std::io::Write;
use std::path::PathBuf;
use std::time::Instant;

use anyhow::Context;
use clap::error::ErrorKind;
use clap::{CommandFactory, Parser};
use polywright_core::Project;
use polywright_ui::LaunchConfig;

use crate::cli::{Cli, CliCommand, InfoArgs, WindowArgs};
use crate::logging::{self, LogSpec};
use crate::{Env, info};

/// The exit code for success.
pub const EXIT_OK: u8 = 0;

/// The exit code for a command that failed: a missing folder, or a window
/// that could not open.
pub const EXIT_FAILURE: u8 = 1;

/// The exit code for a command line that was refused: a usage error or an
/// invalid log filter.
pub const EXIT_USAGE: u8 = 2;

/// Everything [`run_from`] needs from the outside world.
///
/// The binary passes the real process streams, [`SystemEnv`](crate::SystemEnv),
/// [`logging::install`] and a launcher that opens the audio device and runs
/// eframe. Tests pass in-memory writers and fakes.
pub struct Host<'a> {
    /// Where normal output goes: stdout.
    pub out: &'a mut dyn Write,
    /// Where errors and warnings go: stderr.
    pub err: &'a mut dyn Write,
    /// The working directory and environment variables.
    pub env: &'a dyn Env,
    /// Installs the process-wide log subscriber. Called once, before any
    /// command runs.
    pub install_logging: &'a dyn Fn(&LogSpec) -> anyhow::Result<()>,
    /// Opens the window and returns when it closes.
    pub launch_gui: &'a dyn Fn(LaunchConfig) -> anyhow::Result<()>,
}

/// Run PolyWright on `args` (the program name first, as from
/// [`std::env::args_os`]) and return the process exit code: [`EXIT_OK`],
/// [`EXIT_FAILURE`] or [`EXIT_USAGE`].
///
/// Help, version and usage errors are printed the way clap formats them, to
/// `out` or `err` as clap directs. Every other failure is one `error:` line on
/// `err`.
pub fn run_from(args: Vec<OsString>, host: Host<'_>) -> u8 {
    let launched_at = Instant::now();
    let Host {
        out,
        err,
        env,
        install_logging,
        launch_gui,
    } = host;

    let cli = match parse(args) {
        Ok(cli) => cli,
        Err(e) => return report_clap(&e, out, err),
    };
    let spec = match logging::resolve(cli.log.as_deref(), env.var(logging::ENV_VAR)) {
        Ok(spec) => spec,
        Err(e) => {
            let _ = writeln!(err, "error: {e}");
            return EXIT_USAGE;
        }
    };
    if let Err(e) = install_logging(&spec) {
        let _ = writeln!(err, "warning: logging is disabled: {e:#}");
    }
    // Field values are computed first: see CONTRIBUTING's note on tracing fields.
    let source = spec.source.label();
    tracing::debug!(filter = %spec.filter, source, "logging configured");

    let result = match cli.command {
        Some(CliCommand::Info(args)) => run_info(args, env, out),
        Some(CliCommand::Open(args)) => {
            run_open(args.dir, args.window, launched_at, env, launch_gui)
        }
        None => run_open(None, cli.window, launched_at, env, launch_gui),
    };
    match result {
        Ok(()) => EXIT_OK,
        Err(e) => {
            let _ = writeln!(err, "error: {e:#}");
            EXIT_FAILURE
        }
    }
}

/// Parse `args`, refusing window options placed before a subcommand.
///
/// `--log` is global, so it works before or after a subcommand. clap's
/// `args_conflicts_with_subcommands` would also reject `polywright --log debug
/// info`, because it counts every argument; the check is therefore made here,
/// for the window options only, and reported as clap's own conflict error.
fn parse(args: Vec<OsString>) -> Result<Cli, clap::Error> {
    let cli = Cli::try_parse_from(args)?;
    if cli.command.is_some() && cli.window.any() {
        return Err(Cli::command().error(
            ErrorKind::ArgumentConflict,
            "--debug-ui and --exit-after-frames apply only to opening a window; \
             put them after `open`",
        ));
    }
    Ok(cli)
}

/// Print a clap error (or help, or the version) where clap says it belongs,
/// and return its exit code.
fn report_clap(e: &clap::Error, out: &mut dyn Write, err: &mut dyn Write) -> u8 {
    let stream: &mut dyn Write = if e.use_stderr() { err } else { out };
    let _ = write!(stream, "{}", e.render());
    u8::try_from(e.exit_code()).unwrap_or(EXIT_USAGE)
}

/// The folder a command works on: the one given, or the working directory.
fn project_dir(dir: Option<PathBuf>, env: &dyn Env) -> anyhow::Result<PathBuf> {
    match dir {
        Some(dir) => Ok(dir),
        None => env
            .current_dir()
            .context("could not read the current directory"),
    }
}

fn run_info(args: InfoArgs, env: &dyn Env, out: &mut dyn Write) -> anyhow::Result<()> {
    let dir = project_dir(args.dir, env)?;
    info::run(&dir, args.json, out)
}

fn run_open(
    dir: Option<PathBuf>,
    window: WindowArgs,
    launched_at: Instant,
    env: &dyn Env,
    launch_gui: &dyn Fn(LaunchConfig) -> anyhow::Result<()>,
) -> anyhow::Result<()> {
    let dir = project_dir(dir, env)?;
    let project = Project::open(&dir)?;
    let root = project.root.display();
    tracing::info!(project = %project.name, %root, "opening the window");
    launch_gui(LaunchConfig {
        project,
        debug_ui: window.debug_ui,
        exit_after_frames: window.exit_after_frames,
        launched_at,
        creator: false,
    })
    .context("could not open the window")
}

#[cfg(test)]
#[path = "run_tests.rs"]
mod tests;
