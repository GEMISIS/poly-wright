//! What the adapter reads from the machine it runs on, behind one seam.
//!
//! Finding `lev` reads environment variables, the daemon's pid file and, on
//! Linux, `/proc`; the sidecar's token needs random bytes. Tests replace
//! all of it with a scripted [`Host`], so no test depends on the machine
//! running it.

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
    /// Make the folder `path`, and the folders above it, if they are not
    /// there yet.
    fn make_dir(&self, path: &Path) -> io::Result<()>;
    /// Whether this is the dev sandbox's machine, whose `lev` runs in a
    /// Leviath home of its own ([`crate::isolate`]). The real machine is not.
    fn sandboxed(&self) -> bool {
        false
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

/// A fresh bearer token for one sidecar: 32 random bytes, as lowercase hex.
pub fn new_token(host: &dyn Host) -> Result<String, String> {
    let mut bytes = [0u8; 32];
    host.random(&mut bytes)?;
    Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
}

#[cfg(test)]
#[path = "host_tests.rs"]
mod tests;
