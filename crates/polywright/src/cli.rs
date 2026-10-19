//! The command line, declared with clap's derive API.
//!
//! | Command | Behaviour |
//! |---|---|
//! | `polywright [--foreground] [--debug-ui] [--exit-after-frames N]` | Open the start page, where you create a project or open a folder |
//! | `polywright open [DIR] [--foreground] [--debug-ui] [--exit-after-frames N]` | Open `DIR` (the current directory by default) |
//! | `polywright new <DIR> [--foreground] [--debug-ui] [--exit-after-frames N]` | Create `DIR` if needed and open it on the Project Creator |
//! | `polywright chat [DIR]` | Talk to the Project Agent in the terminal ([`crate::chat`]) |
//! | `polywright info [DIR] [--json]` | Print a project summary without a window |
//! | `polywright setup [DIR] [--json]` | Print what PolyWright needs and what is missing ([`crate::setup`]) |
//! | `polywright key [--share] < FILE` | Store the model API key read from stdin ([`crate::key`]) |
//! | `polywright --profile NAME profile [--reset]` | Show, or remove, a sandbox profile ([`crate::profile`]) |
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
//! `--profile <NAME>` (or `POLYWRIGHT_PROFILE`) runs PolyWright in a sandbox
//! profile, a clean install that never touches the real one, and
//! `--profile-env` lets it use API keys from the environment
//! ([`crate::profile`]). Both are global and go on to the windows PolyWright
//! starts. A release build hides them, and the `profile` command, from
//! `--help` but still accepts them, so a packaged build can be tried in a
//! sandbox too.
//!
//! Two flags are hidden, for the windows PolyWright starts itself:
//! `--new-project`, given with no command, opens the start page with its New
//! project form showing (File > New Project in a project window), and
//! [`DETACHED_FLAG`] marks the window's own process, which logs to a file and
//! never detaches again.

use std::path::PathBuf;

use clap::{Args, CommandFactory, FromArgMatches, Parser, Subcommand};
use polywright_core::profile::{NameError, ProfileName};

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
window to close and logs here instead.

The log filter is taken from --log, then the POLYWRIGHT_LOG environment
variable, then a default that shows warnings and PolyWright's own info lines.";

/// Shown after the options in `polywright key --help`.
const KEY_HELP: &str = "\
The key is read from stdin, which must be a pipe or a file, never the
terminal, so it is not echoed: `polywright key < key.txt`.

The key is always stored as PolyWright's own, and PolyWright reads its own key
from then on. With --share, it is also given to Leviath through Leviath's own
settings (`lev serve --allow-admin`, briefly), so specialists can use it
whichever credential store Leviath keeps its keys in.";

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

    /// Run in the sandbox profile NAME: a clean install that never touches
    /// the real one (lowercase letters, digits and dashes); also
    /// POLYWRIGHT_PROFILE
    #[arg(long, global = true, value_name = "NAME", value_parser = profile_name, display_order = 102)]
    pub profile: Option<ProfileName>,

    /// In a sandbox profile, use API keys from the environment too
    #[arg(long = "profile-env", global = true, display_order = 103)]
    pub profile_env: bool,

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

/// `text` as a profile name, for clap.
fn profile_name(text: &str) -> Result<ProfileName, NameError> {
    ProfileName::parse(text)
}

/// The command line as a build offers it: a development build (`dev_build`)
/// lists `--debug-ui` and the sandbox profile options, and a release build
/// hides them, wherever they appear (it still accepts the profile options).
pub fn command(dev_build: bool) -> clap::Command {
    let hide = |arg: clap::Arg| arg.hide(!dev_build);
    Cli::command()
        .mut_arg("debug_ui", hide)
        .mut_arg("profile", hide)
        .mut_arg("profile_env", hide)
        .mut_subcommand("open", |open| open.mut_arg("debug_ui", hide))
        .mut_subcommand("new", |new| new.mut_arg("debug_ui", hide))
        .mut_subcommand("profile", |profile| profile.hide(!dev_build))
}

/// The subcommands.
#[derive(Debug, Clone, PartialEq, Eq, Subcommand)]
pub enum CliCommand {
    /// Open a project folder in a window
    Open(OpenArgs),
    /// Start a new project: create the folder if needed and open the Project
    /// Creator's interview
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
    /// Show where a sandbox profile keeps things, or remove it with --reset
    /// (give --profile NAME)
    Profile(ProfileArgs),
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

/// Arguments to `polywright profile`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Args)]
pub struct ProfileArgs {
    /// Stop the profile's Leviath daemon, delete its keychain item and
    /// remove its folders, so the next run is a first launch
    #[arg(long)]
    pub reset: bool,
}
