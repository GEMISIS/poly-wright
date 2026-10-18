//! [`run_from`]: the whole program, with its I/O passed in through [`Host`].

use std::ffi::OsString;
use std::fmt;
use std::io::{BufRead, Write};
use std::path::PathBuf;
use std::time::{Instant, SystemTime};

use anyhow::Context;
use clap::error::ErrorKind;
use clap::{CommandFactory, Parser};
use polywright_core::recents::{self, RecentsStore};
use polywright_core::{Project, Repaint, WorkerLink};
use polywright_ui::LaunchConfig;

use crate::chat::{Session, StdinKeyboard};
use crate::cli::{ChatArgs, Cli, CliCommand, InfoArgs, KeyArgs, NewArgs, SetupArgs, WindowArgs};
use crate::headless::ServiceRequest;
use crate::logging::{self, LogSpec};
use crate::{Env, headless, info, key, setup};

/// The exit code for success.
pub const EXIT_OK: u8 = 0;

/// The exit code for a command that failed: a missing folder, a window that
/// could not open, or a service that stopped.
pub const EXIT_FAILURE: u8 = 1;

/// The exit code for a command line that was refused: a usage error, an
/// invalid log filter, or input a command cannot take (see [`UsageError`]).
pub const EXIT_USAGE: u8 = 2;

/// A command that was used wrongly, beyond what clap checks, such as `key`
/// without a key on stdin. [`run_from`] exits with [`EXIT_USAGE`] for it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UsageError(pub String);

impl fmt::Display for UsageError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for UsageError {}

/// Everything [`run_from`] needs from the outside world.
///
/// The binary passes the real process streams, [`SystemEnv`](crate::SystemEnv),
/// [`logging::install`], a launcher that opens the audio device and runs
/// eframe, and a service starter backed by the real store, git, credentials,
/// Leviath and Meta's API, each service on a thread of
/// [`ServiceThreads`](crate::services::ServiceThreads) so the process can
/// wait for it to shut down once `run_from` returns. Tests pass in-memory
/// streams and fakes.
pub struct Host<'a> {
    /// Where normal output goes: stdout.
    pub out: &'a mut dyn Write,
    /// Where errors and warnings go: stderr.
    pub err: &'a mut dyn Write,
    /// Where `chat` reads lines and `key` reads the key: stdin. Owned, so
    /// `chat` can read it on a thread of its own while it waits on the
    /// service.
    pub stdin: Box<dyn BufRead + Send>,
    /// Whether stdin is a terminal: a typed key would be echoed there, and
    /// `chat` lets `/stop` and `/quit` act during a wait.
    pub stdin_is_terminal: bool,
    /// The working directory and environment variables.
    pub env: &'a dyn Env,
    /// Installs the process-wide log subscriber. Called once, before any
    /// command runs.
    pub install_logging: &'a dyn Fn(&LogSpec) -> anyhow::Result<()>,
    /// Opens the window and returns when it closes.
    pub launch_gui: &'a dyn Fn(LaunchConfig) -> anyhow::Result<()>,
    /// The recent projects: every project `open` and `new` open is recorded
    /// here, as it is when a window opens one from the start page.
    pub recents: &'a dyn RecentsStore,
    /// Starts the service for a headless command and returns its link.
    pub run_service: &'a dyn Fn(ServiceRequest) -> WorkerLink,
    /// Waits a little for the service to have news; see
    /// [`crate::headless`].
    pub wait: &'a dyn Fn(),
    /// Ends a `wait` in progress early, from another thread: `chat` calls it
    /// after each line typed. The binary rings the doorbell `wait` waits on.
    pub wake: Repaint,
}

/// What a headless command needs to reach the service.
struct Services<'a> {
    run: &'a dyn Fn(ServiceRequest) -> WorkerLink,
    wait: &'a dyn Fn(),
}

impl Services<'_> {
    /// Open `dir` (or the working directory) as a project and start the
    /// service on it.
    fn start(&self, dir: Option<PathBuf>, env: &dyn Env) -> anyhow::Result<(Project, WorkerLink)> {
        let project = Project::open(&project_dir(dir, env)?)?;
        let name = &project.name;
        tracing::debug!(%name, "starting the service");
        let link = (self.run)(ServiceRequest {
            project: project.clone(),
        });
        Ok((project, link))
    }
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
        stdin,
        stdin_is_terminal,
        env,
        install_logging,
        launch_gui,
        recents,
        run_service,
        wait,
        wake,
    } = host;
    let services = Services {
        run: run_service,
        wait,
    };
    let gui = Gui {
        launched_at,
        launch: launch_gui,
        recents,
    };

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
    let filter = &spec.filter;
    tracing::debug!(%filter, source, "logging configured");

    let result = match cli.command {
        Some(CliCommand::Info(args)) => run_info(args, env, out),
        Some(CliCommand::Open(args)) => run_open(args.dir, args.window, false, env, &gui),
        Some(CliCommand::New(args)) => run_new(args, env, &gui),
        Some(CliCommand::Chat(args)) => {
            let typing = Typing {
                stdin,
                terminal: stdin_is_terminal,
                wake,
            };
            run_chat(args, env, &services, typing, out)
        }
        Some(CliCommand::Setup(args)) => run_setup(args, env, &services, out, err),
        Some(CliCommand::Key(args)) => {
            run_key(args, env, &services, stdin, stdin_is_terminal, out, err)
        }
        None => run_start(cli.window, cli.new_project, &gui),
    };
    match result {
        Ok(()) => EXIT_OK,
        Err(e) => {
            let _ = writeln!(err, "error: {e:#}");
            if e.is::<UsageError>() {
                EXIT_USAGE
            } else {
                EXIT_FAILURE
            }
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
             put them after `open` or `new`",
        ));
    }
    if cli.command.is_some() && cli.new_project {
        return Err(Cli::command().error(
            ErrorKind::ArgumentConflict,
            "--new-project applies only to opening the start page; leave out the command",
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

/// What `chat` reads from.
struct Typing {
    stdin: Box<dyn BufRead + Send>,
    terminal: bool,
    wake: Repaint,
}

fn run_chat(
    args: ChatArgs,
    env: &dyn Env,
    services: &Services<'_>,
    typing: Typing,
    out: &mut dyn Write,
) -> anyhow::Result<()> {
    let (project, link) = services.start(args.dir, env)?;
    let title = format!(
        "PolyWright chat: {} ({})\n",
        project.name,
        project.root.display()
    );
    headless::write_text(out, &title)?;
    let mut keyboard = StdinKeyboard::spawn(typing.stdin, typing.wake);
    Session::new(&link, &mut keyboard, typing.terminal, out, services.wait).run()
}

fn run_setup(
    args: SetupArgs,
    env: &dyn Env,
    services: &Services<'_>,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> anyhow::Result<()> {
    let (project, link) = services.start(args.dir, env)?;
    setup::run(&project, args.json, &link, services.wait, out, err)
}

/// Read the key before anything else, so a missing one is refused without
/// starting the service.
fn run_key(
    args: KeyArgs,
    env: &dyn Env,
    services: &Services<'_>,
    mut stdin: Box<dyn BufRead + Send>,
    stdin_is_terminal: bool,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> anyhow::Result<()> {
    let secret = key::read_key(&mut *stdin, stdin_is_terminal)?;
    let (_, link) = services.start(None, env)?;
    key::run(secret, args.share, &link, services.wait, out, err)
}

/// What opening a window needs: when the process started, how to open the
/// window, and where to record the project it opens.
struct Gui<'a> {
    launched_at: Instant,
    launch: &'a dyn Fn(LaunchConfig) -> anyhow::Result<()>,
    recents: &'a dyn RecentsStore,
}

impl Gui<'_> {
    fn launch(&self, config: LaunchConfig) -> anyhow::Result<()> {
        (self.launch)(config).context("could not open the window")
    }
}

/// The bare command: open the start page. `new_project` opens it with the
/// New project form already showing.
fn run_start(window: WindowArgs, new_project: bool, gui: &Gui<'_>) -> anyhow::Result<()> {
    tracing::info!("opening the start page");
    gui.launch(LaunchConfig {
        project: None,
        debug_ui: window.debug_ui,
        exit_after_frames: window.exit_after_frames,
        launched_at: gui.launched_at,
        creator: new_project,
    })
}

/// `new`: create the folder if it is missing, then open it on the Project
/// Creator.
fn run_new(args: NewArgs, env: &dyn Env, gui: &Gui<'_>) -> anyhow::Result<()> {
    std::fs::create_dir_all(&args.dir)
        .with_context(|| format!("could not create {}", args.dir.display()))?;
    run_open(Some(args.dir), args.window, true, env, gui)
}

fn run_open(
    dir: Option<PathBuf>,
    window: WindowArgs,
    creator: bool,
    env: &dyn Env,
    gui: &Gui<'_>,
) -> anyhow::Result<()> {
    let dir = project_dir(dir, env)?;
    let project = Project::open(&dir)?;
    let root = project.root.display();
    let name = &project.name;
    tracing::info!(project = %name, %root, "opening the window");
    if let Err(error) = recents::touch(gui.recents, &project, SystemTime::now()) {
        tracing::warn!(%error, "the project could not be added to the recent projects");
    }
    gui.launch(LaunchConfig {
        project: Some(project),
        debug_ui: window.debug_ui,
        exit_after_frames: window.exit_after_frames,
        launched_at: gui.launched_at,
        creator,
    })
}

#[cfg(test)]
#[path = "run_tests.rs"]
mod tests;
