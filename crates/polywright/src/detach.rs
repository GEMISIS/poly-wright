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

use std::ffi::{OsStr, OsString};
use std::io;
use std::path::Path;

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
    fn a_spawned_program_runs_on_its_own() {
        spawn(Path::new("git"), &args(&["--version"])).unwrap();
    }

    #[test]
    fn a_program_that_cannot_start_is_an_error() {
        let error = spawn(Path::new("polywright-no-such-program"), &[]).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::NotFound);
    }
}
