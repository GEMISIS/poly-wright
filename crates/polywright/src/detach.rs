//! Opening the window without holding the terminal, the way `code .` does.
//!
//! A window command checks its arguments in the terminal, so a missing folder
//! or a bad flag is still reported there with its exit code. It then starts
//! the same program again as a process of its own, with [`DETACHED_FLAG`]
//! in front of its arguments, and returns. That process opens the window in
//! the foreground, since it is already on its own, and logs to the log file
//! (see [`crate::logging::log_file`]).
//!
//! The window stays attached to the terminal instead with `--foreground`,
//! with `--exit-after-frames` (automation waits for it), and in the window's
//! own process.
//!
//! Opened with no terminal at all, from Finder, the Start Menu or a desktop
//! entry, PolyWright is already on its own: the window opens in this
//! process, as in the window's own process ([`on_its_own`]). On Windows,
//! `polywright.exe` is a console program, so the CLI's output reaches the
//! terminal it was started from; the Start Menu therefore runs
//! `polywright-app.exe`, a GUI program with no console, which starts
//! `polywright.exe` with no console either ([`launch_app`]).

use std::ffi::{OsStr, OsString};
use std::io;
use std::path::{Path, PathBuf};

pub use crate::cli::DETACHED_FLAG;

/// Whether the window opens in this process, holding the terminal until it
/// closes: when asked to (`foreground`), when automation counts its frames
/// (`exit_after_frames`), and in the window's own process (`detached`).
pub fn stays_attached(foreground: bool, exit_after_frames: Option<u64>, detached: bool) -> bool {
    foreground || exit_after_frames.is_some() || detached
}

/// The arguments for the window's own process: this command's own `args`
/// (the program name first, as from [`std::env::args_os`]) after
/// [`DETACHED_FLAG`]. The flag goes first, so a `--` among the arguments
/// cannot turn it into a folder name.
pub fn child_args(args: &[OsString]) -> Vec<OsString> {
    std::iter::once(OsString::from(DETACHED_FLAG))
        .chain(args.iter().skip(1).cloned())
        .collect()
}

/// Whether PolyWright was started from a terminal: when any of stdin,
/// stdout and stderr is one. Finder, the Start Menu and a desktop entry
/// start it with none.
pub fn from_terminal(stdin: bool, stdout: bool, stderr: bool) -> bool {
    stdin || stdout || stderr
}

/// Whether this process is on its own, so a window opens right here and
/// logs to the log file: the window's own process (`detached`), and a
/// command that opens a window (`opens_window`) started with no terminal.
pub fn on_its_own(detached: bool, from_terminal: bool, opens_window: bool) -> bool {
    detached || (!from_terminal && opens_window)
}

/// `args` without the `-psn_…` process serial number that older macOS
/// versions add when Finder opens an app.
pub fn without_process_serial(args: Vec<OsString>) -> Vec<OsString> {
    let mut args = args.into_iter();
    let program = args.next();
    program
        .into_iter()
        .chain(args.filter(|arg| !arg.to_string_lossy().starts_with("-psn_")))
        .collect()
}

/// The app beside the Windows launcher at `launcher`: `polywright` with
/// the platform's executable suffix (`exe_suffix`), in the same folder.
pub fn app_beside(launcher: &Path, exe_suffix: &str) -> PathBuf {
    launcher.with_file_name(format!("polywright{exe_suffix}"))
}

/// What the Windows launcher does: start the app beside it (`launcher`,
/// its own path) as a window's own process, with no console, passing on
/// `args`.
pub fn launch_app(launcher: io::Result<PathBuf>, args: &[OsString]) -> io::Result<()> {
    let app = app_beside(&launcher?, std::env::consts::EXE_SUFFIX);
    let mut all = vec![OsString::from(DETACHED_FLAG)];
    all.extend(args.iter().cloned());
    spawn(&app, &all)
}

/// Start `program` with `args` as a process of its own, through
/// [`polywright_core::process::detached`], and return without waiting for
/// it. The child is not kept: this process exits next, and the child goes on
/// without it.
pub fn spawn(program: &Path, args: &[OsString]) -> io::Result<()> {
    polywright_core::process::detached(OsStr::new(program))
        .args(args)
        .spawn()
        .map(drop)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(list: &[&str]) -> Vec<OsString> {
        list.iter().map(OsString::from).collect()
    }

    #[test]
    fn the_window_detaches_unless_something_keeps_it() {
        assert!(!stays_attached(false, None, false));
        assert!(stays_attached(true, None, false), "--foreground");
        assert!(
            stays_attached(false, Some(120), false),
            "--exit-after-frames"
        );
        assert!(
            stays_attached(false, None, true),
            "the window's own process"
        );
    }

    #[test]
    fn the_child_runs_the_same_command_marked_as_detached() {
        assert_eq!(
            child_args(&args(&[
                "polywright",
                "open",
                "/work/todo-web",
                "--log",
                "debug"
            ])),
            args(&["--detached", "open", "/work/todo-web", "--log", "debug"])
        );
        assert_eq!(child_args(&args(&["polywright"])), args(&["--detached"]));
        assert_eq!(child_args(&[]), args(&["--detached"]));
    }

    #[test]
    fn the_marker_goes_before_a_separator() {
        assert_eq!(
            child_args(&args(&["polywright", "open", "--", "-odd"])),
            args(&["--detached", "open", "--", "-odd"])
        );
    }

    #[test]
    fn any_terminal_stream_means_a_terminal_started_it() {
        assert!(!from_terminal(false, false, false));
        assert!(from_terminal(true, false, false));
        assert!(from_terminal(false, true, false));
        assert!(from_terminal(false, false, true));
    }

    #[test]
    fn a_window_with_no_terminal_is_on_its_own() {
        assert!(on_its_own(true, true, true), "the window's own process");
        assert!(on_its_own(false, false, true), "opened from the desktop");
        assert!(
            !on_its_own(false, false, false),
            "a terminal command with its streams redirected"
        );
        assert!(!on_its_own(false, true, true), "opened from a terminal");
    }

    #[test]
    fn finder_s_process_serial_number_is_dropped() {
        assert_eq!(
            without_process_serial(args(&["polywright", "-psn_0_12345", "--foreground"])),
            args(&["polywright", "--foreground"])
        );
        assert_eq!(
            without_process_serial(args(&["-psn_0_1"])),
            args(&["-psn_0_1"]),
            "the program name stays"
        );
        assert_eq!(without_process_serial(Vec::new()), args(&[]));
    }

    #[test]
    fn the_launcher_starts_the_app_beside_it() {
        assert_eq!(
            app_beside(Path::new("/p/polywright-app.exe"), ".exe"),
            Path::new("/p/polywright.exe")
        );
        assert_eq!(
            app_beside(Path::new("/p/polywright-app"), ""),
            Path::new("/p/polywright")
        );
        let missing = launch_app(Err(io::Error::other("no path")), &[]).unwrap_err();
        assert_eq!(missing.to_string(), "no path");
        let dir = std::env::temp_dir().join("polywright-no-such-dir");
        let error = launch_app(Ok(dir.join("polywright-app")), &args(&["open"])).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::NotFound);
    }

    #[test]
    fn a_spawned_program_runs_on_its_own() {
        spawn(Path::new("git"), &args(&["--version"])).unwrap();
    }

    #[test]
    fn a_program_that_cannot_start_is_an_error() {
        let error = spawn(Path::new("polywright-no-such-program"), &[]).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::NotFound);
    }
}
