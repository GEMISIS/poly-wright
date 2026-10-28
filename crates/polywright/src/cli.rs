//! The command line, declared with clap's derive API.
//!
//! | Command | Behaviour |
//! |---|---|
//! | `polywright [--foreground] [--debug-ui] [--exit-after-frames N]` | Open the start page, where you create a project or open a folder |
//! | `polywright open [DIR] [--foreground] [--debug-ui] [--exit-after-frames N]` | Open `DIR` (the current directory by default) |
//! | `polywright new <DIR> [--cli] [--foreground] [--debug-ui] [--exit-after-frames N]` | Create `DIR` if needed and open it on the Project Creator (in the terminal with `--cli`) |
//! | `polywright chat [DIR]` | Talk to the Project Agent in the terminal ([`crate::chat`]) |
//! | `polywright info [DIR] [--json]` | Print a project summary without a window |
//! | `polywright setup [DIR] [--json]` | Print what PolyWright needs and what is missing ([`crate::setup`]) |
//! | `polywright key [--share] < FILE` | Store the model API key read from stdin ([`crate::key`]) |
//! | `polywright sandbox reset` | Start the dev sandbox over: stop its Leviath daemon, delete its key, remove its folders ([`crate::profile`]) |
//! | `polywright surface-test [--size WxH] [--frames N] [--echo] [--limits] [--profile NAME] [--png FILE] -- <ARGV>` | Check an app's live view client against the protocol ([`crate::surface_test`]) |
//!
//! Two commands are hidden, for the task runner to start:
//! `polywright panel-check-mcp --work DIR --project DIR [--storage WHERE]`
//! serves the panel builders' check over MCP on stdin and stdout
//! ([`polywright_project_agent::panel_check`]), and `polywright models-mcp
//! --desk DIR` serves the agent creator's model tools
//! ([`polywright_project_agent::model_tools`]).
//!
//! A window command returns at once, like `code .`: it checks its arguments,
//! starts the window as a process of its own ([`crate::detach`]) and leaves
//! the terminal free. `--foreground` (or `--wait`) keeps the window attached
//! to the terminal until it closes instead, as `--exit-after-frames` does.
//!
//! `--log <FILTER>` and `--foreground` are accepted anywhere; the terminal
//! commands always run in the foreground. The window flags may also be given
//! with no command at all (`polywright --debug-ui`), but never alongside
//! another command. `--debug-ui` exists in development builds only: a release
//! build hides it from `--help` and refuses it (see [`command`]).
//!
//! `--sandbox` (or `POLYWRIGHT_SANDBOX=1`) runs PolyWright in the one dev
//! sandbox, a clean install that never touches the real one and keeps its
//! state between runs ([`crate::profile`]). It is global and goes on to the
//! windows PolyWright starts. Without it PolyWright uses the normal per-user
//! settings. A release build hides `--sandbox` and the `sandbox` command from
//! `--help` but still accepts them, so a packaged build can be tried in the
//! sandbox too.
//!
//! Two flags are hidden, for the windows PolyWright starts itself:
//! `--new-project`, given with no command, opens the start page with its New
//! project form showing (File > New Project in a project window), and
//! [`DETACHED_FLAG`] marks the window's own process, which logs to a file and
//! never detaches again.

use std::path::PathBuf;

use clap::{Args, CommandFactory, FromArgMatches, Parser, Subcommand};

use crate::surface_test::ViewSize;

/// The hidden flag that marks a window's own process: the one a terminal
/// command or a running window started. It opens its window in the
/// foreground, since it is already on its own, and logs to the log file.
pub const DETACHED_FLAG: &str = "--detached";

/// Shown after the options in `--help`.
const AFTER_HELP: &str = "\
With no command, PolyWright opens its start page, where you create a project or
open a folder. To open the current directory directly, run `polywright open`.

A window opens on its own and the command returns at once, leaving the
terminal free; the window writes its log to polywright.log in
~/Library/Logs/PolyWright on macOS, and in the logs folder of PolyWright's data
folder elsewhere. With --foreground (or --wait), the command waits for the
window to close and logs here instead. `polywright new DIR --cli` runs the
Project Creator interview in the terminal, so the new-project flow can be
scripted and its questions and messages can be read without opening a window;
`polywright new --help` says how.

The log filter is taken from --log, then the POLYWRIGHT_LOG environment
variable, then a default that shows warnings and PolyWright's own info lines.";

/// Shown after the options in `polywright new --help`.
const NEW_HELP: &str = "\
With --cli, the interview runs in this terminal and reads its answers from
stdin, so it can be scripted. It takes the commands `polywright chat` does
(`polywright chat --help` lists them), among them those that answer a model
request a setup step is waiting on:
  /requests                 list the open model requests
  /research [N] [key]       let PolyWright search the web for a model (a
                            one-way door); key reads a Brave Search key from
                            the next line
  /connect [N]              connect the provider offered, with its key from
                            the next line when it takes one (or /signin [N],
                            which prints the page to sign in at)
  /script approve|decline [N]
                            run, or refuse, the provider script found (a
                            one-way door), with its key from the next line
  /decline [N]  /dismiss [N]
                            say no to what it asks, or drop it
Keys are read only from piped input, never the terminal. Each setup step
prints as it moves on, and a summary once setting up is over. Then a blank
line, /quit or the end of the input leaves, and a message keeps going with the
Project Agent; input that ends while setting up is under way waits for it.";

/// Shown after the options in `polywright key --help`.
const KEY_HELP: &str = "\
The key is read from stdin, which must be a pipe or a file, never the
terminal, so it is not echoed: `polywright key < key.txt`.

The key is always stored as PolyWright's own, and PolyWright reads its own key
from then on. With --share, it is also given to Leviath through Leviath's own
settings (`lev serve --allow-admin`, briefly), so specialists can use it
whichever credential store Leviath keeps its keys in.";

/// Shown after the options in `polywright surface-test --help`.
const SURFACE_TEST_HELP: &str = "\
The app is started with the live view protocol's variables (PIPEUI_VIEW,
PIPEUI_VIEW_TOKEN, PIPEUI_VIEW_SIZE) under a test host, which checks the
handshake, frames, a resize, hiding and showing, input and, with --limits, the
largest frame. The report names the first problem and how to fix it; the
command succeeds only when every check passes:
`polywright surface-test --echo -- cargo run -p my-sketch`.

--profile file (the default) checks the core every client needs. Name this
platform's GPU profile (iosurface on macOS, dmabuf on Linux, dxgi on Windows)
to check that the app is welcomed on it and draws through it.";

/// PolyWright's command line.
#[derive(Debug, Clone, PartialEq, Eq, Parser)]
#[command(name = "polywright", bin_name = "polywright", version, about, long_about = None, after_help = AFTER_HELP)]
pub struct Cli {
    /// Log filter, such as "debug" or "polywright_ui=trace"; overrides
    /// POLYWRIGHT_LOG
    #[arg(long, global = true, value_name = "FILTER", display_order = 100)]
    pub log: Option<String>,

    /// Keep the window attached to this terminal until it closes, instead of
    /// returning at once
    #[arg(long, visible_alias = "wait", global = true, display_order = 101)]
    pub foreground: bool,

    /// Marks the window's own process; PolyWright passes it to the windows it
    /// starts. Never detaches again, and logs to the log file.
    #[arg(long = "detached", hide = true, global = true)]
    pub detached: bool,

    /// Run in the dev sandbox: a clean install that never touches the real
    /// one and keeps its state between runs; also POLYWRIGHT_SANDBOX=1.
    /// `polywright sandbox reset` starts it over
    #[arg(long, global = true, display_order = 102)]
    pub sandbox: bool,

    /// Window options for opening the start page when no command is given.
    #[command(flatten)]
    pub window: WindowArgs,

    /// Open the start page with the New project form showing. Only without a
    /// command; PolyWright passes it to the windows it starts itself.
    #[arg(long, hide = true)]
    pub new_project: bool,

    /// What to do. With none, PolyWright opens the start page.
    #[command(subcommand)]
    pub command: Option<CliCommand>,
}

impl Cli {
    /// The window options of the command given, or `None` for a command
    /// that opens no window.
    pub fn window_options(&self) -> Option<WindowArgs> {
        match &self.command {
            None => Some(self.window),
            Some(CliCommand::Open(args)) => Some(args.window),
            Some(CliCommand::New(args)) => Some(args.window),
            Some(_) => None,
        }
    }

    /// Parse `args` (the program name first) as [`command`] for
    /// `dev_build` declares them.
    pub fn parse_for(args: Vec<std::ffi::OsString>, dev_build: bool) -> Result<Self, clap::Error> {
        let matches = command(dev_build).try_get_matches_from(args)?;
        Ok(Self::from_arg_matches(&matches).expect("the matches come from this command"))
    }
}

/// The command line as a build offers it: a development build (`dev_build`)
/// lists `--debug-ui`, `--sandbox` and the `sandbox` command, and a release
/// build hides them, wherever they appear (it still accepts the sandbox).
pub fn command(dev_build: bool) -> clap::Command {
    let hide = |arg: clap::Arg| arg.hide(!dev_build);
    Cli::command()
        .mut_arg("debug_ui", hide)
        .mut_arg("sandbox", hide)
        .mut_subcommand("open", |open| open.mut_arg("debug_ui", hide))
        .mut_subcommand("new", |new| new.mut_arg("debug_ui", hide))
        .mut_subcommand("sandbox", |sandbox| sandbox.hide(!dev_build))
}

/// The subcommands.
#[derive(Debug, Clone, PartialEq, Eq, Subcommand)]
pub enum CliCommand {
    /// Open a project folder in a window
    Open(OpenArgs),
    /// Start a new project: create the folder if needed and open the Project
    /// Creator's interview
    #[command(after_help = NEW_HELP)]
    New(NewArgs),
    /// Talk to the Project Agent in the terminal, without a window
    #[command(after_help = crate::chat::HELP)]
    Chat(ChatArgs),
    /// Print a project folder's summary without opening a window
    Info(InfoArgs),
    /// Print what PolyWright needs (API key, Leviath, git, project state) and
    /// what is missing
    Setup(SetupArgs),
    /// Store the model API key, read from stdin
    #[command(after_help = KEY_HELP)]
    Key(KeyArgs),
    /// Manage the dev sandbox that --sandbox runs in
    Sandbox(SandboxArgs),
    /// Check an app's live view client: run it under a test host and
    /// report what to fix
    #[command(name = "surface-test", after_help = SURFACE_TEST_HELP)]
    SurfaceTest(SurfaceTestArgs),
    /// Serve the panel builders' check over MCP on stdin and stdout, for
    /// the task runner to start
    #[command(name = "panel-check-mcp", hide = true)]
    PanelCheck(PanelCheckArgs),
    /// Serve the agent creator's model tools over MCP on stdin and stdout,
    /// for the task runner to start
    #[command(name = "models-mcp", hide = true)]
    ModelsMcp(ModelsMcpArgs),
    /// Serve the model store to an agent's run over MCP on stdin and
    /// stdout, for the task runner to start
    #[command(name = "context-mcp", hide = true)]
    ContextMcp(ContextMcpArgs),
}

/// Arguments to the hidden `polywright context-mcp`.
#[derive(Debug, Clone, PartialEq, Eq, Args)]
pub struct ContextMcpArgs {
    /// The project
    #[arg(long, value_name = "DIR")]
    pub project: PathBuf,

    /// The run, whose desk says what it may do
    #[arg(long, value_name = "RUN")]
    pub run: String,
}

/// Arguments to the hidden `polywright models-mcp`.
#[derive(Debug, Clone, PartialEq, Eq, Args)]
pub struct ModelsMcpArgs {
    /// The run's desk: the snapshot it reads, and where registrations go
    #[arg(long, value_name = "DIR")]
    pub desk: PathBuf,
}

/// Arguments to the hidden `polywright panel-check-mcp`.
#[derive(Debug, Clone, PartialEq, Eq, Args)]
pub struct PanelCheckArgs {
    /// The task's workspace, where its builders write
    #[arg(long, value_name = "DIR")]
    pub work: PathBuf,

    /// The project
    #[arg(long, value_name = "DIR")]
    pub project: PathBuf,

    /// Where the panels are kept: committed or local
    #[arg(long, value_name = "WHERE", default_value = "committed", value_parser = ["committed", "local"])]
    pub storage: String,
}

/// Options for the window, shared by `open`, `new` and the bare command
/// (which opens the start page).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Args)]
pub struct WindowArgs {
    /// Show the debug window from the first frame (development builds only)
    #[arg(long)]
    pub debug_ui: bool,

    /// Close the window by itself after N frames, for automation and
    /// debugging
    #[arg(long, value_name = "N")]
    pub exit_after_frames: Option<u64>,
}

impl WindowArgs {
    /// Whether any window option was given.
    pub fn any(self) -> bool {
        self.debug_ui || self.exit_after_frames.is_some()
    }
}

/// Arguments to `polywright open`.
#[derive(Debug, Clone, PartialEq, Eq, Args)]
pub struct OpenArgs {
    /// The project folder [default: the current directory]
    #[arg(value_name = "DIR")]
    pub dir: Option<PathBuf>,

    /// Window options.
    #[command(flatten)]
    pub window: WindowArgs,
}

/// Arguments to `polywright new`.
#[derive(Debug, Clone, PartialEq, Eq, Args)]
pub struct NewArgs {
    /// The new project's folder, created if it does not exist
    #[arg(value_name = "DIR")]
    pub dir: PathBuf,

    /// Run the Project Creator interview in this terminal instead of opening a window
    #[arg(long)]
    pub cli: bool,

    /// Window options.
    #[command(flatten)]
    pub window: WindowArgs,
}

/// Arguments to `polywright chat`.
#[derive(Debug, Clone, PartialEq, Eq, Args)]
pub struct ChatArgs {
    /// The project folder [default: the current directory]
    #[arg(value_name = "DIR")]
    pub dir: Option<PathBuf>,
}

/// Arguments to `polywright info`.
#[derive(Debug, Clone, PartialEq, Eq, Args)]
pub struct InfoArgs {
    /// The project folder [default: the current directory]
    #[arg(value_name = "DIR")]
    pub dir: Option<PathBuf>,

    /// Print the summary as JSON (the format is unstable before 1.0)
    #[arg(long)]
    pub json: bool,
}

/// Arguments to `polywright setup`.
#[derive(Debug, Clone, PartialEq, Eq, Args)]
pub struct SetupArgs {
    /// The project folder [default: the current directory]
    #[arg(value_name = "DIR")]
    pub dir: Option<PathBuf>,

    /// Print the report as JSON (the format is unstable before 1.0)
    #[arg(long)]
    pub json: bool,
}

/// Arguments to `polywright key`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Args)]
pub struct KeyArgs {
    /// Also give the key to Leviath, through its own settings, so
    /// specialists can use it (this changes your Leviath setup)
    #[arg(long)]
    pub share: bool,
}

/// Arguments to `polywright sandbox`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Args)]
pub struct SandboxArgs {
    /// What to do with the sandbox.
    #[command(subcommand)]
    pub action: SandboxAction,
}

/// What `polywright sandbox` does.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Subcommand)]
pub enum SandboxAction {
    /// Start the sandbox over: stop its Leviath daemon, delete its key and
    /// remove its folders, so the next --sandbox run is a first launch
    Reset,
}

/// Arguments to `polywright surface-test`.
#[derive(Debug, Clone, PartialEq, Eq, Args)]
pub struct SurfaceTestArgs {
    /// The view's size in pixels
    #[arg(long, value_name = "WxH", default_value = "800x600", value_parser = ViewSize::parse)]
    pub size: ViewSize,

    /// How many frames to wait for
    #[arg(long, value_name = "N", default_value_t = 120)]
    pub frames: u32,

    /// Check that the app emits each input back on an `echo` out port
    #[arg(long)]
    pub echo: bool,

    /// Also check the largest frame, 8192x8192
    #[arg(long)]
    pub limits: bool,

    /// How frames travel: file, or this platform's GPU profile
    #[arg(long, value_name = "NAME", default_value = "file", value_parser = crate::surface_test::PROFILES)]
    pub profile: String,

    /// Save the last frame as a PNG
    #[arg(long, value_name = "FILE")]
    pub png: Option<PathBuf>,

    /// The app's command and its arguments, after `--`
    #[arg(last = true, required = true, value_name = "ARGV")]
    pub argv: Vec<String>,
}
