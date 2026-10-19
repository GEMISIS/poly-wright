//! `polywright-app`: the program the Windows Start Menu runs.
//!
//! `polywright.exe` is a console program, so its CLI prints in the terminal
//! it was started from; started from the Start Menu, Windows would open a
//! console window beside it. This one is a GUI program, so it gets no
//! console, and it starts `polywright.exe` beside it as a window's own
//! process with no console either (`polywright::detach::launch_app`), then
//! exits. It is built on every platform, where it does the same, but only
//! Windows installers ship it.
#![windows_subsystem = "windows"]

use std::ffi::OsString;
use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<OsString> = std::env::args_os().skip(1).collect();
    match polywright::detach::launch_app(std::env::current_exe(), &args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(_) => ExitCode::FAILURE,
    }
}
