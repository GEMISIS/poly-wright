//! Starting child processes the same way on every OS.

use std::ffi::OsStr;
use std::process::Command;

/// A `Command` for `program` that never opens a console window on Windows
/// (`CREATE_NO_WINDOW`), with stdin closed. Every child PolyWright starts
/// (git, lev) goes through here; ast-grep bans `Command::new` elsewhere.
pub fn command(program: &OsStr) -> Command {
    let _ = program;
    unimplemented!("work package A implements the process helper")
}
