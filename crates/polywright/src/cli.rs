//! The command line, declared with clap's derive API.
//!
//! | Command | Behaviour |
//! |---|---|
//! | `polywright [--debug-ui] [--exit-after-frames N]` | Open the start page, where you create a project or open a folder |
//! | `polywright open [DIR] [--debug-ui] [--exit-after-frames N]` | Open `DIR` (the current directory by default) |
//! | `polywright new <DIR> [--debug-ui] [--exit-after-frames N]` | Create `DIR` if needed and open it on the Project Creator |
//! | `polywright chat [DIR]` | Talk to the Project Agent in the terminal ([`crate::chat`]) |
//! | `polywright info [DIR] [--json]` | Print a project summary without a window |
//! | `polywright setup [DIR] [--json]` | Print what PolyWright needs and what is missing ([`crate::setup`]) |
//! | `polywright key [--share] < FILE` | Store the model API key read from stdin ([`crate::key`]) |
//!
//! `--log <FILTER>` is accepted anywhere. The window flags may also be given
//! with no command at all (`polywright --debug-ui`), but never alongside
//! another command. A hidden `--new-project` flag, given with no command, opens
//! the start page with its New project form showing; a running window uses it
//! to start a window for File > New Project.

use std::path::PathBuf;

use clap::{Args, Parser, Subcommand};

/// Shown after the options in `--help`.
const AFTER_HELP: &str = "\
With no command, PolyWright opens its start page, where you create a project or
open a folder. To open the current directory directly, run `polywright open`.

The log filter is taken from --log, then the POLYWRIGHT_LOG environment
variable, then a default that shows warnings and PolyWright's own info lines.";

/// Shown after the options in `polywright key --help`.
const KEY_HELP: &str = "\
The key is read from stdin, which must be a pipe or a file, never the
terminal, so it is not echoed: `polywright key < key.txt`.

With --share, the key is stored for PolyWright and in Leviath's keychain item.
Leviath reads that item only when its config sets credential_store =
\"keychain\". Without --share, the key is PolyWright's own, and PolyWright
switches to reading its own key.";

/// PolyWright's command line.
#[derive(Debug, Clone, PartialEq, Eq, Parser)]
#[command(name = "polywright", bin_name = "polywright", version, about, long_about = None, after_help = AFTER_HELP)]
pub struct Cli {
    /// Log filter, such as "debug" or "polywright_ui=trace"; overrides
    /// POLYWRIGHT_LOG
    #[arg(long, global = true, value_name = "FILTER", display_order = 100)]
    pub log: Option<String>,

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
}

/// Options for the window, shared by `open`, `new` and the bare command
/// (which opens the start page).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Args)]
pub struct WindowArgs {
    /// Show the debug window from the first frame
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
    /// Also store the key in Leviath's keychain item, which Leviath reads
    /// when its credential_store is "keychain" (this changes your Leviath
    /// setup)
    #[arg(long)]
    pub share: bool,
}
