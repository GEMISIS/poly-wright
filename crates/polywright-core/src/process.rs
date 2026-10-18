//! Starting child processes the same way on every OS.

use std::ffi::OsStr;
use std::process::{Command, Stdio};

/// Windows' `CREATE_NO_WINDOW` process creation flag: the child gets no
/// console window, so a git or lev call never flashes one over the app.
pub const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// A `Command` for `program` that never opens a console window on Windows
/// (`CREATE_NO_WINDOW`), with stdin closed. Every child PolyWright starts
/// (git, lev) goes through here; ast-grep bans `Command::new` elsewhere.
pub fn command(program: &OsStr) -> Command {
    let mut command = Command::new(program);
    command.stdin(Stdio::null());
    #[cfg(windows)]
    hide_console(&mut command);
    command
}

/// Start the child without a console window.
#[cfg(windows)]
fn hide_console(command: &mut Command) {
    use std::os::windows::process::CommandExt;
    command.creation_flags(CREATE_NO_WINDOW);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_command_runs_the_program() {
        let output = command(OsStr::new("git"))
            .arg("--version")
            .output()
            .unwrap();
        assert!(output.status.success(), "{output:?}");
        let stdout = String::from_utf8(output.stdout).unwrap();
        assert!(stdout.starts_with("git version "), "{stdout}");
    }

    #[test]
    fn the_child_reads_an_empty_stdin() {
        // With stdin inherited this would wait on the test runner's terminal;
        // closed, git hashes zero bytes: the well-known empty blob.
        let output = command(OsStr::new("git"))
            .args(["hash-object", "--stdin"])
            .output()
            .unwrap();
        assert!(output.status.success(), "{output:?}");
        assert_eq!(
            String::from_utf8(output.stdout).unwrap().trim(),
            "e69de29bb2d1d6434b8b29ae775ad8c2e48c5391"
        );
    }

    #[test]
    fn the_flag_is_windows_create_no_window() {
        assert_eq!(CREATE_NO_WINDOW, 0x0800_0000);
    }
}
