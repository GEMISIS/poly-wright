//! Starting child processes the same way on every OS.

use std::ffi::OsStr;
use std::process::{Command, Stdio};
use std::time::Duration;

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

/// How long [`kill_group`] waits after asking a process group to stop
/// before it kills what is left.
pub const KILL_AFTER: Duration = Duration::from_secs(3);

/// Start `command`'s child in a process group of its own, so
/// [`kill_group`] stops it and everything it starts (a test runner's
/// workers, a deploy tool's children), and a Ctrl-C in the terminal
/// PolyWright was started from never reaches it. On Unix the child leads a
/// new group; on Windows it starts with `CREATE_NEW_PROCESS_GROUP`, still
/// without a console window.
pub fn group(command: &mut Command) -> &mut Command {
    lead_group(command);
    command
}

/// Stop the process group `pid` leads (one started with [`group`]): ask it
/// to stop now (SIGTERM), and kill whatever is left after [`KILL_AFTER`]
/// (SIGKILL). On Windows it ends the whole process tree at once
/// (`taskkill /T /F`). Never waits: the kill comes from a thread of its
/// own.
pub fn kill_group(pid: u32) {
    kill_group_after(pid, KILL_AFTER);
}

/// [`kill_group`], killing what is left after `grace` rather than
/// [`KILL_AFTER`].
#[cfg(unix)]
pub fn kill_group_after(pid: u32, grace: Duration) {
    let group = format!("-{pid}");
    if !signal("-15", &group) {
        // Nothing is there to stop: it has ended already.
        return;
    }
    let kill = move || {
        std::thread::sleep(grace);
        if signal("-0", &group) {
            signal("-9", &group);
        }
    };
    std::thread::Builder::new()
        .name("polywright-kill".to_string())
        .spawn(kill)
        .expect("the OS refused to start a thread to stop a command");
}

/// [`kill_group`]: Windows ends the whole tree at once, so there is no
/// grace period.
#[cfg(windows)]
pub fn kill_group_after(pid: u32, _grace: Duration) {
    let _ = command(OsStr::new("taskkill"))
        .args(["/T", "/F", "/PID", &pid.to_string()])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
}

/// Send `signal` (such as `-15`) to the process or group `target` with
/// `kill`; whether it was delivered (for `-0`, whether it is there).
#[cfg(unix)]
fn signal(signal: &str, target: &str) -> bool {
    command(OsStr::new("kill"))
        .args([signal, "--", target])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|status| status.success())
}

/// Make the child lead a process group of its own.
#[cfg(unix)]
fn lead_group(command: &mut Command) {
    use std::os::unix::process::CommandExt;
    command.process_group(0);
}

/// Start the child in a process group of its own, without a console window.
#[cfg(windows)]
fn lead_group(command: &mut Command) {
    use std::os::windows::process::CommandExt;
    command.creation_flags(CREATE_NO_WINDOW | CREATE_NEW_PROCESS_GROUP);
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

    #[cfg(unix)]
    #[test]
    fn a_grouped_child_leads_its_own_process_group() {
        let output = group(&mut command(OsStr::new("sh")))
            .args(["-c", "echo $$ $(ps -o pgid= -p $$)"])
            .output()
            .unwrap();
        let text = String::from_utf8(output.stdout).unwrap();
        let ids: Vec<&str> = text.split_whitespace().collect();
        assert_eq!(ids.len(), 2, "{text}");
        assert_eq!(ids[0], ids[1], "the child leads its group: {text}");
    }

    /// Wait for `child` to end.
    #[cfg(unix)]
    fn ends(child: &mut std::process::Child) {
        polywright_testkit::wait_until("the child ends", &mut || {
            child.try_wait().unwrap().is_some()
        });
    }

    #[cfg(unix)]
    #[test]
    fn killing_a_group_stops_the_child_and_what_it_started() {
        let mut child = group(&mut command(OsStr::new("sh")))
            .args(["-c", "sleep 30 & sleep 30; wait"])
            .spawn()
            .unwrap();
        // Let the shell start its sleeps.
        std::thread::sleep(Duration::from_millis(200));
        kill_group(child.id());
        ends(&mut child);
        // Its background sleep went too: the group is empty.
        std::thread::sleep(Duration::from_millis(100));
        assert!(!signal("-0", &format!("-{}", child.id())));
    }

    #[cfg(unix)]
    #[test]
    fn a_group_that_ignores_sigterm_is_killed_after_the_grace_period() {
        let mut child = group(&mut command(OsStr::new("sh")))
            .args(["-c", "trap '' TERM; while :; do sleep 0.05; done"])
            .spawn()
            .unwrap();
        std::thread::sleep(Duration::from_millis(200));
        kill_group_after(child.id(), Duration::from_millis(300));
        std::thread::sleep(Duration::from_millis(100));
        assert!(child.try_wait().unwrap().is_none(), "SIGTERM is ignored");
        ends(&mut child);
    }

    #[cfg(unix)]
    #[test]
    fn killing_a_group_that_is_gone_does_nothing() {
        let mut child = group(&mut command(OsStr::new("true"))).spawn().unwrap();
        child.wait().unwrap();
        kill_group(child.id());
        assert!(!signal("-0", &format!("-{}", child.id())));
    }

    #[test]
    fn the_grace_period_is_three_seconds() {
        assert_eq!(KILL_AFTER, Duration::from_secs(3));
    }
}
