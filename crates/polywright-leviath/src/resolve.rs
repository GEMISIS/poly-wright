//! Which `lev` to run.
//!
//! Any `lev` of a build other than the running daemon's replaces that daemon
//! the moment it talks to it (Leviath gap G5), restarting the user's agents.
//! So the daemon's own executable comes first; then whatever the user's login
//! shell finds, since a GUI app's `PATH` is not the terminal's; then plain
//! `lev` on this process's `PATH`.

use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::time::Duration;

use crate::host::{Host, data_dir};
use crate::spawn::{ProcessSpec, Spawner};

/// The `lev` to run: `configured` when given, otherwise the running daemon's
/// own executable, then the login shell's `lev`, then `lev` on `PATH`.
pub async fn lev_path(
    configured: Option<&Path>,
    host: &dyn Host,
    spawner: &dyn Spawner,
    timeout: Duration,
) -> PathBuf {
    if let Some(path) = configured {
        return path.to_path_buf();
    }
    if let Some(path) = daemon_exe(host, spawner, timeout).await {
        return path;
    }
    if let Some(path) = login_shell_lev(host, spawner, timeout).await {
        return path;
    }
    PathBuf::from("lev")
}

/// The executable of the daemon `~/.leviath/daemon.pid` names, while that
/// process is alive and the file it ran from still exists.
async fn daemon_exe(host: &dyn Host, spawner: &dyn Spawner, timeout: Duration) -> Option<PathBuf> {
    let pid_file = data_dir(host)?.join("daemon.pid");
    let pid: u32 = host.read_to_string(&pid_file).ok()?.trim().parse().ok()?;
    let exe = match host.os() {
        "macos" => macos_exe(spawner, pid, timeout).await?,
        "linux" => linux_exe(host, pid)?,
        _ => return None,
    };
    usable(host, exe)
}

/// What `ps` says process `pid` runs, or `None` when no such process lives.
async fn macos_exe(spawner: &dyn Spawner, pid: u32, timeout: Duration) -> Option<PathBuf> {
    let pid = pid.to_string();
    let spec = ProcessSpec::new(OsStr::new("/bin/ps"), &["-o", "comm=", "-p", &pid]);
    let output = spawner.output(&spec, timeout).await.ok()?;
    output.success.then(|| PathBuf::from(output.stdout.trim()))
}

/// Where `/proc/<pid>/exe` points, without the ` (deleted)` Linux adds once
/// the file it ran from was replaced.
fn linux_exe(host: &dyn Host, pid: u32) -> Option<PathBuf> {
    let link = host
        .read_link(&PathBuf::from(format!("/proc/{pid}/exe")))
        .ok()?;
    let text = link.to_string_lossy();
    Some(PathBuf::from(
        text.strip_suffix(" (deleted)").unwrap_or(&text),
    ))
}

/// The `lev` the user's login shell finds: what a terminal would run.
async fn login_shell_lev(
    host: &dyn Host,
    spawner: &dyn Spawner,
    timeout: Duration,
) -> Option<PathBuf> {
    let shell = host.var("SHELL")?;
    let mut spec = ProcessSpec::new(&shell, &["-l", "-c", "command -v lev"]);
    spec.cwd = host.home_dir();
    let output = spawner.output(&spec, timeout).await.ok()?;
    // A login shell's profile may print a banner first: the answer is the
    // last line that names an absolute path.
    let found = output
        .stdout
        .lines()
        .map(str::trim)
        .rfind(|line| Path::new(line).is_absolute())
        .map(PathBuf::from);
    usable(host, found.filter(|_| output.success)?)
}

/// `path`, if it is an absolute path to a file that exists.
fn usable(host: &dyn Host, path: PathBuf) -> Option<PathBuf> {
    (path.is_absolute() && host.is_file(&path)).then_some(path)
}

#[cfg(test)]
#[path = "resolve_tests.rs"]
mod tests;
