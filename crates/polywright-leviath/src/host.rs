//! What the adapter reads from the machine it runs on, behind one seam.
//!
//! Finding `lev` reads environment variables, the daemon's pid file and, on
//! Linux, `/proc`; the sidecar's token needs random bytes; the sidecar
//! registry needs this process's id and the local data directory. Tests
//! replace all of it with a scripted [`Host`], so no test depends on the
//! machine running it.

use std::ffi::OsString;
use std::io;
use std::path::{Path, PathBuf};

/// The machine the adapter runs on.
pub trait Host: Send + Sync {
    /// The operating system, as `std::env::consts::OS` names it.
    fn os(&self) -> &'static str;
    /// An environment variable of this process.
    fn var(&self, name: &str) -> Option<OsString>;
    /// The user's home directory.
    fn home_dir(&self) -> Option<PathBuf>;
    /// A small text file, such as the daemon's pid file.
    fn read_to_string(&self, path: &Path) -> io::Result<String>;
    /// Where a symbolic link points, such as `/proc/<pid>/exe`.
    fn read_link(&self, path: &Path) -> io::Result<PathBuf>;
    /// Whether `path` is a file that exists.
    fn is_file(&self, path: &Path) -> bool;
    /// Fill `buf` with random bytes from the operating system.
    fn random(&self, buf: &mut [u8]) -> Result<(), String>;
    /// This process's id.
    fn pid(&self) -> u32;
    /// Make the folder `path`, and the folders above it, if they are not
    /// there yet.
    fn make_dir(&self, path: &Path) -> io::Result<()>;
    /// Where the sidecar registry goes instead of its usual place, such as a
    /// sandbox's own folder; `None` keeps the usual place.
    fn sidecars(&self) -> Option<PathBuf> {
        None
    }
}

/// The real machine.
#[derive(Debug, Clone, Copy, Default)]
pub struct SystemHost;

impl Host for SystemHost {
    fn os(&self) -> &'static str {
        std::env::consts::OS
    }

    fn var(&self, name: &str) -> Option<OsString> {
        std::env::var_os(name)
    }

    fn home_dir(&self) -> Option<PathBuf> {
        std::env::home_dir()
    }

    fn read_to_string(&self, path: &Path) -> io::Result<String> {
        std::fs::read_to_string(path)
    }

    fn read_link(&self, path: &Path) -> io::Result<PathBuf> {
        std::fs::read_link(path)
    }

    fn is_file(&self, path: &Path) -> bool {
        path.is_file()
    }

    fn random(&self, buf: &mut [u8]) -> Result<(), String> {
        getrandom::fill(buf).map_err(random_error)
    }

    fn pid(&self) -> u32 {
        std::process::id()
    }

    fn make_dir(&self, path: &Path) -> io::Result<()> {
        std::fs::create_dir_all(path)
    }
}

/// Why the operating system's random source failed, in words.
fn random_error(error: getrandom::Error) -> String {
    format!("the system's random number source failed: {error}")
}

/// Leviath's data directory: `$LEVIATH_HOME/.leviath` when that is set,
/// otherwise `~/.leviath`, the way Leviath itself resolves it.
pub fn data_dir(host: &dyn Host) -> Option<PathBuf> {
    host.var("LEVIATH_HOME")
        .map(PathBuf::from)
        .or_else(|| host.home_dir())
        .map(|home| home.join(".leviath"))
}

/// Where the user's applications keep local data, as `dirs::data_local_dir`
/// finds it: `~/Library/Application Support` on macOS, `%LOCALAPPDATA%` on
/// Windows, and elsewhere `$XDG_DATA_HOME` when it is absolute, otherwise
/// `~/.local/share`.
pub fn data_local_dir(host: &dyn Host) -> Option<PathBuf> {
    match host.os() {
        "macos" => host
            .home_dir()
            .map(|home| home.join("Library").join("Application Support")),
        "windows" => host.var("LOCALAPPDATA").map(PathBuf::from),
        _ => host
            .var("XDG_DATA_HOME")
            .map(PathBuf::from)
            .filter(|dir| dir.is_absolute())
            .or_else(|| {
                host.home_dir()
                    .map(|home| home.join(".local").join("share"))
            }),
    }
}

/// A fresh bearer token for one sidecar: 32 random bytes, as lowercase hex.
pub fn new_token(host: &dyn Host) -> Result<String, String> {
    let mut bytes = [0u8; 32];
    host.random(&mut bytes)?;
    Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
}

#[cfg(test)]
#[path = "host_tests.rs"]
mod tests;
