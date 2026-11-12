//! [`run_from`]: the whole program, with its I/O passed in through [`Host`].

use std::ffi::OsString;
use std::fmt;
use std::io::{BufRead, Write};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Instant, SystemTime};

use anyhow::Context;
use clap::error::ErrorKind;
use polywright_core::profile::{BaseDirs, Profile};
use polywright_core::recents::{self, RecentsStore};
use polywright_core::{Project, Repaint, WorkerLink};
use polywright_project_agent::model_tools;
use polywright_ui::LaunchConfig;

use crate::chat::{BundleReporter, Session, StdinKeyboard};
use crate::cli::{
    self, ChatArgs, Cli, CliCommand, ContextMcpArgs, InfoArgs, KeyArgs, ModelsMcpArgs, NewArgs,
    SandboxAction, SetupArgs, SurfaceTestArgs, WindowArgs,
};
use crate::headless::ServiceRequest;
use crate::logging::{self, LogSource, LogSpec, LogTarget};
use crate::profile::SandboxTools;
use crate::report::ReportParts;
use crate::surface_test::{self, SpawnApp};
use crate::{Env, detach, headless, info, key, profile, setup};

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
/// [`logging::install_for`], a launcher that opens the audio device and runs
/// eframe, [`detach::spawn`] on this program, and a service starter backed by the real store, git, credentials,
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
    /// Whether stdout is a terminal: `chat` streams a reply there as it is
    /// written, and elsewhere prints it once, whole, when it ends.
    pub stdout_is_terminal: bool,
    /// Whether PolyWright was started from a terminal: any of stdin, stdout
    /// and stderr is one ([`detach::from_terminal`]). Opened from Finder,
    /// the Start Menu or a desktop entry, none is, and a window then opens in
    /// this process, with no detaching, and logs to the log file.
    pub from_terminal: bool,
    /// The working directory and environment variables.
    pub env: &'a dyn Env,
    /// The user's own folders, which every location is decided from
    /// ([`Profile`]). The binary passes [`BaseDirs::system`].
    pub dirs: BaseDirs,
    /// The operating system, as [`std::env::consts::OS`] names it.
    pub os: &'static str,
    /// Installs the process-wide log subscriber, writing where the target
    /// says. Called once, before any command runs.
    pub install_logging: &'a dyn Fn(&LogSpec, &LogTarget) -> anyhow::Result<()>,
    /// Where the window's own process, `chat` and `new --cli` log in a
    /// profile: [`logging::profile_log_file`]. `None` keeps their log on
    /// stderr ([`logging::target`]).
    pub log_file: &'a dyn Fn(&Profile) -> Option<PathBuf>,
    /// Opens the window and returns when it closes.
    pub launch_gui: &'a dyn Fn(LaunchConfig) -> anyhow::Result<()>,
    /// Starts this program again with these arguments as a process of its
    /// own, for a window that leaves the terminal free, and returns at once.
    pub detach: &'a dyn Fn(&[OsString]) -> anyhow::Result<()>,
    /// Whether this is a development build, which offers `--debug-ui` and
    /// the debug window. The binary passes `cfg!(debug_assertions)`.
    pub dev_build: bool,
    /// The recent projects in a profile: every project `open` and `new`
    /// open is recorded there, as it is when a window opens one from the
    /// start page.
    pub recents: &'a dyn Fn(&Profile) -> Arc<dyn RecentsStore>,
    /// Stops the sandbox's Leviath daemon and deletes its keychain item, for
    /// `sandbox reset`.
    pub sandbox_tools: &'a dyn SandboxTools,
    /// Starts the service for a headless command and returns its link.
    pub run_service: &'a dyn Fn(ServiceRequest) -> WorkerLink,
    /// What bug reports are made from in a profile, for `chat`'s
    /// `/report send`, as the launcher makes them for the window.
    pub report_parts: &'a dyn Fn(&Profile) -> ReportParts,
    /// Waits a little for the service to have news; see
    /// [`crate::headless`].
    pub wait: &'a dyn Fn(),
    /// Ends a `wait` in progress early, from another thread: `chat` calls it
    /// after each line typed. The binary rings the doorbell `wait` waits on.
    pub wake: Repaint,
    /// Starts the app `surface-test` checks. The binary passes
    /// [`surface_test::spawn_app`].
    pub spawn_app: &'a SpawnApp,
}

/// What a headless command needs to reach the service.
struct Services<'a> {
    run: &'a dyn Fn(ServiceRequest) -> WorkerLink,
    wait: &'a dyn Fn(),
    /// What bug reports are made from.
    report: &'a dyn Fn(&Profile) -> ReportParts,
    /// The profile the service runs in.
    profile: Profile,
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
            profile: self.profile.clone(),
        });
        Ok((project, link))
    }

    /// What `chat` makes bug reports about `project` with.
    fn reporter(&self, project: &Project) -> BundleReporter {
        BundleReporter {
            parts: (self.report)(&self.profile),
            project: project.root.clone(),
        }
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
        stdout_is_terminal,
        from_terminal,
        env,
        dirs,
        os,
        install_logging,
        log_file,
        launch_gui,
        detach: spawn_detached,
        dev_build,
        recents,
        sandbox_tools,
        run_service,
        report_parts,
        wait,
        wake,
        spawn_app,
    } = host;
    let args = detach::without_process_serial(args);
    let child_args = detach::child_args(&args);

    let cli = match parse(args, dev_build) {
        Ok(cli) => cli,
        Err(e) => return report_clap(&e, out, err),
    };
    // `sandbox reset` works on the sandbox whether or not `--sandbox` was given.
    let in_sandbox = cli.sandbox || matches!(cli.command, Some(CliCommand::Sandbox(_)));
    let profile = match profile::resolve(in_sandbox, env, dirs) {
        Ok(profile) => profile,
        Err(e) => return report(&e, err),
    };
    let services = Services {
        run: run_service,
        wait,
        report: report_parts,
        profile: profile.clone(),
    };
    // A window started with no terminal is on its own already, as the
    // window's own process is: it opens here and logs to the file.
    let alone = detach::on_its_own(cli.detached, from_terminal, cli.window_options().is_some());
    let gui = Gui {
        launched_at,
        launch: launch_gui,
        recents: recents(&profile),
        detach: spawn_detached,
        child_args,
        foreground: cli.foreground,
        detached: alone,
        dev_build,
        profile: profile.clone(),
    };
    let talks = match &cli.command {
        Some(CliCommand::Chat(_)) => true,
        Some(CliCommand::New(args)) => args.cli,
        _ => false,
    };
    // `new --cli` opens no window, though `new` can: it is a conversation.
    let target = logging::target(alone && !talks, talks, log_file(&profile));
    let spec = match logging::resolve(cli.log.as_deref(), env.var(logging::ENV_VAR)) {
        Ok(spec) => spec,
        Err(e) => {
            let _ = writeln!(err, "error: {e}");
            return EXIT_USAGE;
        }
    };
    match (install_logging(&spec, &target), &target) {
        (Err(e), _) => {
            let _ = writeln!(err, "warning: logging is disabled: {e:#}");
        }
        // Asked for lines, a conversation says where they go, once: its
        // terminal shows none of them.
        (Ok(()), LogTarget::File(path)) if talks && spec.source != LogSource::Default => {
            let _ = writeln!(err, "log: {}", path.display());
        }
        (Ok(()), _) => {}
    }
    // Field values are computed first: see CONTRIBUTING's note on tracing fields.
    let source = spec.source.label();
    let filter = &spec.filter;
    tracing::debug!(%filter, source, "logging configured");
    if let Some(sandbox) = profile.as_sandbox() {
        let root = sandbox.root().display();
        tracing::info!(%root, "running in the sandbox");
    }
    let is_sandbox_command = matches!(cli.command, Some(CliCommand::Sandbox(_)));
    if !is_sandbox_command && let Err(e) = prepare(&profile, os) {
        return report(&e, err);
    }

    let result = match cli.command {
        Some(CliCommand::Info(args)) => run_info(args, env, out),
        Some(CliCommand::Open(args)) => run_open(args.dir, args.window, false, env, &gui),
        Some(CliCommand::New(args)) if args.cli => {
            let typing = Typing {
                stdin,
                terminal: stdin_is_terminal,
                out_terminal: stdout_is_terminal,
                wake,
            };
            run_new_chat(args, env, &services, typing, out)
        }
        Some(CliCommand::New(args)) => run_new(args, env, &gui),
        Some(CliCommand::Chat(args)) => {
            let typing = Typing {
                stdin,
                terminal: stdin_is_terminal,
                out_terminal: stdout_is_terminal,
                wake,
            };
            run_chat(args, env, &services, typing, out)
        }
        Some(CliCommand::Setup(args)) => run_setup(args, env, &services, out, err),
        Some(CliCommand::Key(args)) => {
            run_key(args, env, &services, stdin, stdin_is_terminal, out, err)
        }
        Some(CliCommand::Sandbox(args)) => match args.action {
            SandboxAction::Reset => profile::reset(&profile, os, sandbox_tools, out),
        },
        Some(CliCommand::SurfaceTest(args)) => run_surface_test(args, spawn_app, out),
        Some(CliCommand::ModelsMcp(args)) => run_models_mcp(args, stdin, out),
        Some(CliCommand::ContextMcp(args)) => run_context_mcp(args, stdin, out),
        None => run_start(cli.window, cli.new_project, &gui),
    };
    match result {
        Ok(()) => EXIT_OK,
        Err(e) => report(&e, err),
    }
}

/// Print `e` as one `error:` line and return its exit code: [`EXIT_USAGE`]
/// for a [`UsageError`], otherwise [`EXIT_FAILURE`].
fn report(e: &anyhow::Error, err: &mut dyn Write) -> u8 {
    let _ = writeln!(err, "error: {e:#}");
    if e.is::<UsageError>() {
        EXIT_USAGE
    } else {
        EXIT_FAILURE
    }
}

/// Make the sandbox's folders before anything is saved in them; the real
/// installation needs nothing.
fn prepare(profile: &Profile, os: &str) -> anyhow::Result<()> {
    match profile.as_sandbox() {
        Some(sandbox) => sandbox.prepare(os).with_context(|| {
            format!(
                "could not make the sandbox's folders in {}",
                sandbox.root().display()
            )
        }),
        None => Ok(()),
    }
}

/// Parse `args` as `dev_build`'s command line ([`cli::command`]), refusing
/// window options placed before a subcommand, and `--debug-ui` in a release
/// build.
///
/// `--log` is global, so it works before or after a subcommand. clap's
/// `args_conflicts_with_subcommands` would also reject `polywright --log debug
/// info`, because it counts every argument; the check is therefore made here,
/// for the window options only, and reported as clap's own conflict error.
fn parse(args: Vec<OsString>, dev_build: bool) -> Result<Cli, clap::Error> {
    let cli = Cli::parse_for(args, dev_build)?;
    let command = || cli::command(dev_build);
    if cli.command.is_some() && cli.window.any() {
        return Err(command().error(
            ErrorKind::ArgumentConflict,
            "window options such as --exit-after-frames apply only to opening a window; \
             put them after `open` or `new`",
        ));
    }
    if !dev_build && cli.window_options().is_some_and(|window| window.debug_ui) {
        return Err(command().error(
            ErrorKind::UnknownArgument,
            "--debug-ui is only in development builds; this is a release build",
        ));
    }
    if cli.command.is_some() && cli.new_project {
        return Err(command().error(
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

/// Check an app's live view client.
fn run_surface_test(
    args: SurfaceTestArgs,
    spawn: &SpawnApp,
    out: &mut dyn Write,
) -> anyhow::Result<()> {
    let request = surface_test::Request {
        size: args.size,
        frames: args.frames,
        echo: args.echo,
        limits: args.limits,
        profile: args.profile,
        png: args.png,
        argv: args.argv,
    };
    surface_test::run(&request, spawn, out)
}

/// Serve the agent creator's model tools over MCP until stdin ends.
fn run_models_mcp(
    args: ModelsMcpArgs,
    stdin: Box<dyn BufRead + Send>,
    out: &mut dyn Write,
) -> anyhow::Result<()> {
    let desk = model_tools::ModelDesk { dir: args.desk };
    let wait = model_tools::REGISTER_WAIT;
    Ok(model_tools::serve(&desk, wait, stdin, out)?)
}

/// Serve the model store to an agent's run over MCP until stdin ends.
fn run_context_mcp(
    args: ContextMcpArgs,
    stdin: Box<dyn BufRead + Send>,
    out: &mut dyn Write,
) -> anyhow::Result<()> {
    let site = polywright_project_agent::context_mcp::ContextSite {
        project: args.project,
        run: args.run,
    };
    Ok(polywright_project_agent::context_mcp::serve(
        &site, stdin, out,
    )?)
}

/// What `chat` reads from, and whether its output is a terminal.
struct Typing {
    stdin: Box<dyn BufRead + Send>,
    terminal: bool,
    out_terminal: bool,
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
    let reporter = services.reporter(&project);
    let mut keyboard = StdinKeyboard::spawn(typing.stdin, typing.wake);
    Session::new(&link, &mut keyboard, typing.terminal, out, services.wait)
        .whole_replies(!typing.out_terminal)
        .reporter(&reporter)
        .run()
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
    if args.forget {
        let entry = key::key_provider(&args.provider)?;
        let (_, link) = services.start(None, env)?;
        return key::forget(entry, &link, services.wait, out, err);
    }
    let secret = key::read_key(&mut *stdin, stdin_is_terminal)?;
    let entry = key::provider(&args.provider)?;
    let (_, link) = services.start(None, env)?;
    key::run(secret, entry, &link, services.wait, out, err)
}

/// What opening a window needs: when the process started, how to open the
/// window here or in a process of its own, and where to record the project
/// it opens.
struct Gui<'a> {
    launched_at: Instant,
    launch: &'a dyn Fn(LaunchConfig) -> anyhow::Result<()>,
    recents: Arc<dyn RecentsStore>,
    /// Starts the window's own process.
    detach: &'a dyn Fn(&[OsString]) -> anyhow::Result<()>,
    /// The arguments for the window's own process.
    child_args: Vec<OsString>,
    /// `--foreground`: hold the terminal until the window closes.
    foreground: bool,
    /// Whether this is the window's own process.
    detached: bool,
    /// Whether this is a development build.
    dev_build: bool,
    /// Where everything is kept.
    profile: Profile,
}

impl Gui<'_> {
    /// Whether a window with `window`'s options opens in this process.
    fn attached(&self, window: WindowArgs) -> bool {
        detach::stays_attached(self.foreground, window.exit_after_frames, self.detached)
    }

    /// The window's configuration, from its options.
    fn config(&self, project: Option<Project>, window: WindowArgs, creator: bool) -> LaunchConfig {
        LaunchConfig {
            project,
            debug_ui: window.debug_ui,
            exit_after_frames: window.exit_after_frames,
            launched_at: self.launched_at,
            creator,
            dev_build: self.dev_build,
            profile: self.profile.clone(),
        }
    }

    /// Open the window: here, returning when it closes, or in a process of
    /// its own, returning at once.
    fn open(&self, config: LaunchConfig, window: WindowArgs) -> anyhow::Result<()> {
        if self.attached(window) {
            (self.launch)(config).context("could not open the window")
        } else {
            tracing::debug!("starting the window in a process of its own");
            (self.detach)(&self.child_args).context("could not open the window")
        }
    }
}

/// The bare command: open the start page. `new_project` opens it with the
/// New project form already showing.
fn run_start(window: WindowArgs, new_project: bool, gui: &Gui<'_>) -> anyhow::Result<()> {
    if gui.attached(window) {
        tracing::info!("opening the start page");
    }
    gui.open(gui.config(None, window, new_project), window)
}

/// `new`: create the folder if it is missing, then open it on the Project
/// Creator.
fn run_new(args: NewArgs, env: &dyn Env, gui: &Gui<'_>) -> anyhow::Result<()> {
    std::fs::create_dir_all(&args.dir)
        .with_context(|| format!("could not create {}", args.dir.display()))?;
    run_open(Some(args.dir), args.window, true, env, gui)
}

/// `new --cli`: create the destination and run the same Project Creator
/// interview as the window, with its messages and questions printed here.
fn run_new_chat(
    args: NewArgs,
    env: &dyn Env,
    services: &Services<'_>,
    typing: Typing,
    out: &mut dyn Write,
) -> anyhow::Result<()> {
    // One way out for both: a folder that can be made opens as a project.
    let (project, link) = std::fs::create_dir_all(&args.dir)
        .with_context(|| format!("could not create {}", args.dir.display()))
        .and_then(|()| services.start(Some(args.dir.clone()), env))?;
    headless::write_text(
        out,
        &format!(
            "PolyWright new project: {} ({})\n",
            project.name,
            project.root.display()
        ),
    )?;
    let reporter = services.reporter(&project);
    let mut keyboard = StdinKeyboard::spawn(typing.stdin, typing.wake);
    Session::new_project(&link, &mut keyboard, typing.terminal, out, services.wait)
        .whole_replies(!typing.out_terminal)
        .reporter(&reporter)
        .run()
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
    // The window's own process records the project as it opens it.
    if gui.attached(window) {
        let root = project.root.display();
        let name = &project.name;
        tracing::info!(project = %name, %root, "opening the window");
        if let Err(error) = recents::touch(&*gui.recents, &project, SystemTime::now()) {
            tracing::warn!(%error, "the project could not be added to the recent projects");
        }
    }
    gui.open(gui.config(Some(project), window, creator), window)
}

#[cfg(test)]
#[path = "run_tests.rs"]
mod tests;
