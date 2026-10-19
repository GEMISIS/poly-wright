//! Starting child processes the same way on every OS.

use std::ffi::OsStr;
use std::process::{Command, Stdio};

/// Windows' `CREATE_NO_WINDOW` process creation flag: the child gets no
/// console window, so a git or lev call never flashes one over the app.
pub const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// Windows' `DETACHED_PROCESS` process creation flag: the child has no
/// console at all, not even the one it was started from.
pub const DETACHED_PROCESS: u32 = 0x0000_0008;

/// Windows' `CREATE_NEW_PROCESS_GROUP` process creation flag: a Ctrl+C or
/// Ctrl+Break in the console it was started from never reaches the child.
pub const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;

/// The creation flags of a [`detached`] child on Windows.
pub const DETACHED_FLAGS: u32 = DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP;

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

/// A [`command`] for `program` that outlives the terminal it was started
/// from, for a window that should not hold that terminal.
///
/// Its stdin, stdout and stderr are all closed, so it never waits on the
/// terminal or writes to it once the terminal is gone. On Unix it leads a
/// process group of its own, so Ctrl-C in the terminal and the hang-up when
/// the terminal closes never reach it. On Windows it starts with
/// [`DETACHED_FLAGS`]: no console, and its own process group.
pub fn detached(program: &OsStr) -> Command {
    let mut command = command(program);
    command.stdout(Stdio::null()).stderr(Stdio::null());
    detach(&mut command);
    command
}

/// Start the child without a console window.
#[cfg(windows)]
fn hide_console(command: &mut Command) {
    use std::os::windows::process::CommandExt;
    command.creation_flags(CREATE_NO_WINDOW);
}

/// Start the child in a process group of its own.
#[cfg(unix)]
fn detach(command: &mut Command) {
    use std::os::unix::process::CommandExt;
    command.process_group(0);
}

/// Start the child with no console and in a process group of its own.
#[cfg(windows)]
fn detach(command: &mut Command) {
    use std::os::windows::process::CommandExt;
    command.creation_flags(DETACHED_FLAGS);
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

    #[test]
    fn a_detached_child_has_no_console_and_its_own_group_on_windows() {
        assert_eq!(DETACHED_PROCESS, 0x0000_0008);
        assert_eq!(CREATE_NEW_PROCESS_GROUP, 0x0000_0200);
        assert_eq!(DETACHED_FLAGS, 0x0000_0208);
    }

    #[test]
    fn a_detached_command_runs_the_program_with_its_output_closed() {
        let output = detached(OsStr::new("git"))
            .arg("--version")
            .output()
            .unwrap();
        assert!(output.status.success(), "{output:?}");
        assert!(output.stdout.is_empty(), "stdout goes nowhere");
        assert!(output.stderr.is_empty(), "stderr goes nowhere");
    }

    #[cfg(unix)]
    #[test]
    fn a_detached_child_leads_its_own_process_group() {
        // The shell prints its process id and its process group's id; a
        // group's leader is the process whose id the group has.
        let output = detached(OsStr::new("sh"))
            .args(["-c", "echo $$ $(ps -o pgid= -p $$)"])
            .stdout(Stdio::piped())
            .output()
            .unwrap();
        assert!(output.status.success(), "{output:?}");
        let text = String::from_utf8(output.stdout).unwrap();
        let ids: Vec<&str> = text.split_whitespace().collect();
        assert_eq!(ids.len(), 2, "{text}");
        assert_eq!(ids[0], ids[1], "the child leads its group: {text}");
    }
}
