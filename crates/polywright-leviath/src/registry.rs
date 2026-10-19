//! The sidecars PolyWright started, written down so one left behind is
//! stopped later.
//!
//! `lev serve` does not exit with its parent (Leviath gap G6): a PolyWright
//! that crashes, or is killed, leaves its sidecar running. So each sidecar is
//! written down at `<local data dir>/dev.polywright.app/sidecars/<serve
//! pid>.json` from the moment it starts until it is seen to exit. Before a
//! sidecar starts, the entries whose owner has died are swept: the serve
//! process is killed, but only while its command line is still a PolyWright
//! sidecar's (`lev serve ... --name pw-...`), since its pid may by now belong
//! to something else. The user's daemon never matches.
//!
//! Processes are looked up and killed with the system's own tools, through
//! the [`Spawner`] seam: `ps` and `kill` on Unix; on Windows, PowerShell's
//! `Win32_Process` (`tasklist` shows no command line) and `taskkill`.

use std::ffi::OsStr;
use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use polywright_core::settings::CONFIG_DIR_NAME;
use serde::{Deserialize, Serialize};

use crate::host::{Host, data_local_dir};
use crate::spawn::{ProcessOutput, ProcessSpec, Spawner};

/// One sidecar, as written down.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Entry {
    /// The PolyWright process that started it.
    pub owner_pid: u32,
    /// The `lev serve` process.
    pub serve_pid: u32,
    /// The port it listens on, once it does.
    pub port: Option<u16>,
    /// When it started, in seconds since the Unix epoch.
    pub started_at: u64,
}

/// Where the entries live: where the host says ([`Host::sidecars`], a
/// sandbox profile's own folder), else `<local data dir>/dev.polywright.app/
/// sidecars` when the machine has a local data directory.
pub fn dir(host: &dyn Host) -> Option<PathBuf> {
    match host.sidecars() {
        Some(dir) => Some(dir),
        None => data_local_dir(host).map(|dir| dir.join(CONFIG_DIR_NAME).join("sidecars")),
    }
}

/// Now, in seconds since the Unix epoch.
pub fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_secs())
}

/// The port in a sidecar's URL, such as `http://127.0.0.1:53124`.
pub fn port_of(url: &str) -> Option<u16> {
    url.trim_end_matches('/').rsplit_once(':')?.1.parse().ok()
}

/// Write `entry` down in `dir`, replacing an earlier entry for the same
/// process, and return where. Written whole, then renamed into place, so a
/// sweep never reads half an entry.
pub fn save(dir: &Path, entry: &Entry) -> io::Result<PathBuf> {
    std::fs::create_dir_all(dir)?;
    let path = dir.join(format!("{}.json", entry.serve_pid));
    let partial = dir.join(format!("{}.json.partial", entry.serve_pid));
    std::fs::write(&partial, serde_json::to_vec(entry).unwrap_or_default())?;
    std::fs::rename(&partial, &path)?;
    Ok(path)
}

/// Remove the entry at `path`; one already gone is fine.
pub fn remove(path: &Path) {
    let _ = std::fs::remove_file(path);
}

/// What the machine says about one process.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Proc {
    /// It runs, with this command line (empty when it cannot be read).
    Alive(String),
    /// No such process.
    Gone,
    /// The machine could not be asked.
    Unknown,
}

/// Look process `pid` up.
pub async fn process(pid: u32, host: &dyn Host, spawner: &dyn Spawner, timeout: Duration) -> Proc {
    let pid = pid.to_string();
    match host.os() {
        "windows" => {
            let script = format!(
                "$p = Get-CimInstance Win32_Process -Filter 'ProcessId={pid}'; if ($p) {{ \
                 'alive:' + $p.CommandLine }} else {{ 'gone' }}"
            );
            let spec = ProcessSpec::new(
                OsStr::new("powershell"),
                &["-NoProfile", "-NonInteractive", "-Command", &script],
            );
            read_cim(spawner.output(&spec, timeout).await)
        }
        _ => {
            let spec = ProcessSpec::new(OsStr::new("ps"), &["-o", "command=", "-p", &pid]);
            read_ps(spawner.output(&spec, timeout).await)
        }
    }
}

/// What `ps -o command= -p <pid>` says: it fails when there is no such
/// process.
fn read_ps(output: io::Result<ProcessOutput>) -> Proc {
    match output {
        Ok(output) if output.success => Proc::Alive(output.stdout.trim().to_string()),
        Ok(_) => Proc::Gone,
        Err(_) => Proc::Unknown,
    }
}

/// What the `Win32_Process` lookup says: `alive:<command line>` or `gone`.
fn read_cim(output: io::Result<ProcessOutput>) -> Proc {
    let answer = match output {
        Ok(output) if output.success => output.stdout.trim().to_string(),
        _ => return Proc::Unknown,
    };
    match (answer.as_str(), answer.strip_prefix("alive:")) {
        ("gone", _) => Proc::Gone,
        (_, Some(line)) => Proc::Alive(line.trim().to_string()),
        (_, None) => Proc::Unknown,
    }
}

/// Kill process `pid` outright; whether that worked.
pub async fn kill(pid: u32, host: &dyn Host, spawner: &dyn Spawner, timeout: Duration) -> bool {
    let pid = pid.to_string();
    let spec = match host.os() {
        "windows" => ProcessSpec::new(OsStr::new("taskkill"), &["/PID", &pid, "/T", "/F"]),
        _ => ProcessSpec::new(OsStr::new("kill"), &["-KILL", &pid]),
    };
    spawner
        .output(&spec, timeout)
        .await
        .is_ok_and(|output| output.success)
}

/// Whether `command_line` is a sidecar PolyWright starts: `lev serve` named
/// `pw-...`.
pub fn is_sidecar(command_line: &str) -> bool {
    let line = command_line.replace('"', "").to_ascii_lowercase();
    (line.contains("lev serve") || line.contains("lev.exe serve")) && line.contains("--name pw-")
}

/// Stop the sidecars in `dir` whose owner has died, and drop their entries.
/// Entries are swept in name order, whatever order the filesystem lists them.
pub async fn sweep(dir: &Path, host: &dyn Host, spawner: &dyn Spawner, timeout: Duration) {
    let Ok(listing) = std::fs::read_dir(dir) else {
        return;
    };
    let mut paths: Vec<PathBuf> = listing
        .filter_map(Result::ok)
        .map(|item| item.path())
        .filter(|path| path.extension() == Some(OsStr::new("json")))
        .collect();
    paths.sort();
    for path in paths {
        sweep_one(&path, host, spawner, timeout).await;
    }
}

/// Sweep the entry at `path`.
async fn sweep_one(path: &Path, host: &dyn Host, spawner: &dyn Spawner, timeout: Duration) {
    let entry = std::fs::read_to_string(path)
        .ok()
        .and_then(|text| serde_json::from_str::<Entry>(&text).ok());
    let Some(entry) = entry else {
        // Not an entry this build can read, so nothing it could act on.
        remove(path);
        return;
    };
    let owner = entry.owner_pid;
    if owner == host.pid() || process(owner, host, spawner, timeout).await != Proc::Gone {
        return;
    }
    let serve_pid = entry.serve_pid;
    let stopped = match process(serve_pid, host, spawner, timeout).await {
        Proc::Alive(line) if is_sidecar(&line) => {
            tracing::info!(
                serve_pid,
                owner,
                "stopping a sidecar a closed PolyWright left running"
            );
            kill(serve_pid, host, spawner, timeout).await
        }
        Proc::Alive(_) | Proc::Gone => true,
        Proc::Unknown => false,
    };
    if stopped {
        remove(path);
    }
}

#[cfg(test)]
#[path = "registry_tests.rs"]
mod tests;
