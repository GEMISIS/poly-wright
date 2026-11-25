//! What the launcher asks the operating system to do, as data.
//!
//! Starting a window and showing a folder in the file manager both come down
//! to "run this program with these arguments". The arguments for each
//! operating system live in a table that is tested for all of them, so no
//! platform-specific branch is left for one CI runner to cover.

use std::ffi::{OsStr, OsString};
use std::io;
use std::path::Path;
use std::process::Child;
use std::sync::{Mutex, PoisonError};

use polywright_core::WindowRequest;
use polywright_core::profile::Profile;

use crate::cli::DETACHED_FLAG;

/// Starts programs without waiting for them. A seam, so the launcher's tests
/// start nothing.
pub trait Spawner: Send + Sync {
    /// Start `program` with `args` and return without waiting for it.
    fn spawn(&self, program: &OsStr, args: &[OsString]) -> io::Result<()>;
}

/// Starts real programs, through [`polywright_core::process::detached`].
///
/// A started program is detached: its stdin is closed, its output is
/// dropped, it has a process group of its own, and it keeps running if
/// PolyWright exits. The spawner keeps each
/// [`Child`] only until it has exited, so a finished window never lingers as a
/// zombie process.
#[derive(Default)]
pub struct SystemSpawner {
    running: Mutex<Vec<Child>>,
}

impl Spawner for SystemSpawner {
    fn spawn(&self, program: &OsStr, args: &[OsString]) -> io::Result<()> {
        let child = polywright_core::process::detached(program)
            .args(args)
            .spawn()?;
        let mut running = self.running.lock().unwrap_or_else(PoisonError::into_inner);
        running.retain_mut(|child| child.try_wait().is_ok_and(|status| status.is_none()));
        running.push(child);
        Ok(())
    }
}

/// The window flag that opens the start page with the New project form open.
pub const NEW_PROJECT_FLAG: &str = "--new-project";

/// The command-line arguments that make a new PolyWright process open the
/// window `request` asks for, in `profile`. They start with [`DETACHED_FLAG`]:
/// the new process is already on its own, so it opens its window itself and
/// logs to the log file. The sandbox's flag follows, so the new window
/// stays in the sandbox.
pub fn window_args(request: &WindowRequest, profile: &Profile) -> Vec<OsString> {
    let mut args = vec![OsString::from(DETACHED_FLAG)];
    args.extend(profile.args().into_iter().map(OsString::from));
    match request {
        WindowRequest::Start => {}
        WindowRequest::Project(dir) => {
            args.extend([OsString::from("open"), dir.clone().into_os_string()]);
        }
        WindowRequest::NewProject => args.push(OsString::from(NEW_PROJECT_FLAG)),
    }
    args
}

/// A program and its arguments.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Invocation {
    /// The program to run, found on the `PATH`.
    pub program: &'static str,
    /// Its arguments.
    pub args: Vec<OsString>,
}

/// How one operating system's file manager is asked to show a path.
struct Revealer {
    /// The value of [`std::env::consts::OS`] it applies to.
    os: &'static str,
    /// The program.
    program: &'static str,
    /// An argument that goes before the path, or empty for none.
    flag: &'static str,
    /// Whether the flag and the path are one argument (`/select,C:\work`)
    /// rather than two (`-R /work`).
    joined: bool,
    /// Whether to show the path's parent folder instead of the path itself,
    /// for file managers that can only open a folder.
    parent: bool,
}

/// Finder selects the folder; Explorer selects it in its parent; elsewhere
/// the folder's parent is opened, which any `xdg-open` handler can do.
const REVEALERS: [Revealer; 3] = [
    Revealer {
        os: "macos",
        program: "open",
        flag: "-R",
        joined: false,
        parent: false,
    },
    Revealer {
        os: "windows",
        program: "explorer",
        flag: "/select,",
        joined: true,
        parent: false,
    },
    Revealer {
        os: "linux",
        program: "xdg-open",
        flag: "",
        joined: false,
        parent: true,
    },
];

/// The index of the revealer used for any OS not in the table: the Linux one.
const FALLBACK_REVEALER: usize = 2;

/// How to show `path` in the file manager of the operating system named `os`
/// (a value of [`std::env::consts::OS`]). An unknown system gets the Linux
/// command, which is what every other desktop Unix uses.
pub fn reveal_invocation(os: &str, path: &Path) -> Invocation {
    let revealer = REVEALERS
        .iter()
        .find(|revealer| revealer.os == os)
        .unwrap_or(&REVEALERS[FALLBACK_REVEALER]);
    let target = if revealer.parent {
        path.parent().unwrap_or(path)
    } else {
        path
    };
    let mut args = Vec::new();
    if revealer.joined {
        let mut joined = OsString::from(revealer.flag);
        joined.push(target);
        args.push(joined);
    } else {
        if !revealer.flag.is_empty() {
            args.push(OsString::from(revealer.flag));
        }
        args.push(target.as_os_str().to_os_string());
    }
    Invocation {
        program: revealer.program,
        args,
    }
}

/// The program that opens a file with the app its type is set to open
/// with, by the value of [`std::env::consts::OS`]: Finder's `open`,
/// Explorer, and elsewhere `xdg-open`.
const OPENERS: [(&str, &str); 3] = [
    ("macos", "open"),
    ("windows", "explorer"),
    ("linux", "xdg-open"),
];

/// File name endings a system runs when asked to open them: programs,
/// installers, scripts and shortcuts, on any of the systems PolyWright
/// runs on. In lowercase, sorted.
const RUNS: [&str; 46] = [
    "action",
    "app",
    "appimage",
    "applescript",
    "application",
    "appref-ms",
    "bat",
    "bin",
    "cmd",
    "com",
    "command",
    "cpl",
    "desktop",
    "dmg",
    "exe",
    "gadget",
    "hta",
    "inetloc",
    "jar",
    "js",
    "jse",
    "lnk",
    "mpkg",
    "msc",
    "msi",
    "msp",
    "pif",
    "pkg",
    "ps1",
    "psm1",
    "reg",
    "run",
    "scpt",
    "scptd",
    "scr",
    "sh",
    "terminal",
    "tool",
    "url",
    "vbe",
    "vbs",
    "webloc",
    "workflow",
    "wsf",
    "wsh",
    "zsh",
];

/// Whether asking the system to open the file at `path` could run it
/// rather than show it: its name ends as a program's, a script's or a
/// shortcut's does, or has no ending at all (a Unix program
/// has none). Judged by the name alone, so it errs towards yes.
pub fn runs_when_opened(path: &Path) -> bool {
    let ending = path.extension().and_then(|ending| ending.to_str());
    ending.is_none_or(|ending| RUNS.contains(&ending.to_ascii_lowercase().as_str()))
}

/// How to open the file at `path` with the app its type opens with, on
/// the operating system named `os` (a value of [`std::env::consts::OS`]).
/// An unknown system gets the Linux command.
pub fn open_invocation(os: &str, path: &Path) -> Invocation {
    let program = OPENERS
        .iter()
        .find(|(known, _)| *known == os)
        .map_or("xdg-open", |(_, program)| *program);
    Invocation {
        program,
        args: vec![path.as_os_str().to_os_string()],
    }
}

#[cfg(test)]
mod tests;
