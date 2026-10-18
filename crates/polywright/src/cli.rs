//! The command line, declared with clap's derive API.
//!
//! | Command | Behaviour |
//! |---|---|
//! | `polywright` | Open the current directory |
//! | `polywright open [DIR] [--debug-ui] [--exit-after-frames N]` | Open `DIR` |
//! | `polywright info [DIR] [--json]` | Print a project summary without a window |
//!
//! `--log <FILTER>` is accepted anywhere. The window flags may also be given
//! with no command at all (`polywright --debug-ui`), but never alongside
//! `info`.

use std::path::PathBuf;

use clap::{Args, Parser, Subcommand};

/// Shown after the options in `--help`.
const AFTER_HELP: &str = "\
With no command, PolyWright opens the current directory in a window.

The log filter is taken from --log, then the POLYWRIGHT_LOG environment
variable, then a default that shows warnings and PolyWright's own info lines.";

/// PolyWright's command line.
#[derive(Debug, Clone, PartialEq, Eq, Parser)]
#[command(name = "polywright", version, about, long_about = None, after_help = AFTER_HELP)]
pub struct Cli {
    /// Log filter, such as "debug" or "polywright_ui=trace"; overrides
    /// POLYWRIGHT_LOG
    #[arg(long, global = true, value_name = "FILTER", display_order = 100)]
    pub log: Option<String>,

    /// Window options for opening the current directory when no command is
    /// given.
    #[command(flatten)]
    pub window: WindowArgs,

    /// What to do. With none, PolyWright opens the current directory.
    #[command(subcommand)]
    pub command: Option<CliCommand>,
}

/// The subcommands.
#[derive(Debug, Clone, PartialEq, Eq, Subcommand)]
pub enum CliCommand {
    /// Open a project folder in a window
    Open(OpenArgs),
    /// Print a project folder's summary without opening a window
    Info(InfoArgs),
}

/// Options for the window, shared by `open` and the bare command.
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
