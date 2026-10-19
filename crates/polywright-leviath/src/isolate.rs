//! Running every `lev` in the sandbox's own Leviath home.
//!
//! A sandbox gets its own daemon, config and file credential store by
//! running Leviath with `LEVIATH_HOME` set to the sandbox's folder.
//! [`LeviathParts::isolated`] wraps the parts' [`Host`] and [`Spawner`] so
//! that holds for everything the adapter does: every child process it starts
//! (preflight, `lev serve` sidecars, settings servers, `lev daemon start` and
//! `stop`) gets `LEVIATH_HOME`, and every read of Leviath's data directory
//! (the daemon's pid file) looks there too. The user's own daemon is never
//! contacted. The same `lev` from `PATH` is used. The sidecars it starts are
//! written down in the sandbox's own registry ([`Isolation::sidecars`]), so
//! it never sweeps or records the real installation's.
//!
//! A sandbox can also keep the environment's API keys away from Leviath
//! ([`Isolation::remove`]), so a key exported in the user's shell does not
//! make the sandbox look set up.

use std::ffi::OsString;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use polywright_backend::BoxFuture;

use crate::LeviathParts;
use crate::host::Host;
use crate::spawn::{ProcessOutput, ProcessSpec, SpawnedChild, Spawner};

/// The variable that names Leviath's home.
pub const LEVIATH_HOME: &str = "LEVIATH_HOME";

/// What a sandbox changes about every `lev` it runs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Isolation {
    /// The sandbox's `LEVIATH_HOME`.
    pub home: PathBuf,
    /// Variables kept from every child, such as the environment's API keys.
    pub remove: Vec<OsString>,
    /// The sandbox's own sidecar registry.
    pub sidecars: PathBuf,
}

impl LeviathParts {
    /// These parts, running every `lev` in `isolation`'s home, or unchanged
    /// for `None` (the real installation).
    pub fn isolated(self, isolation: Option<Isolation>) -> Self {
        let Some(isolation) = isolation else {
            return self;
        };
        let home = isolation.home.clone().into_os_string();
        Self {
            host: Arc::new(IsolatedHost {
                inner: self.host,
                home,
                sidecars: isolation.sidecars.clone(),
            }),
            spawner: Arc::new(IsolatedSpawner {
                inner: self.spawner,
                isolation,
            }),
            timings: self.timings,
        }
    }
}

/// A [`Host`] whose `LEVIATH_HOME` and sidecar registry are the sandbox's.
struct IsolatedHost {
    inner: Arc<dyn Host>,
    home: OsString,
    sidecars: PathBuf,
}

impl Host for IsolatedHost {
    fn os(&self) -> &'static str {
        self.inner.os()
    }

    fn var(&self, name: &str) -> Option<OsString> {
        match name {
            LEVIATH_HOME => Some(self.home.clone()),
            _ => self.inner.var(name),
        }
    }

    fn home_dir(&self) -> Option<PathBuf> {
        self.inner.home_dir()
    }

    fn read_to_string(&self, path: &Path) -> io::Result<String> {
        self.inner.read_to_string(path)
    }

    fn read_link(&self, path: &Path) -> io::Result<PathBuf> {
        self.inner.read_link(path)
    }

    fn is_file(&self, path: &Path) -> bool {
        self.inner.is_file(path)
    }

    fn random(&self, buf: &mut [u8]) -> Result<(), String> {
        self.inner.random(buf)
    }

    fn pid(&self) -> u32 {
        self.inner.pid()
    }

    fn make_dir(&self, path: &Path) -> io::Result<()> {
        self.inner.make_dir(path)
    }

    fn sidecars(&self) -> Option<PathBuf> {
        Some(self.sidecars.clone())
    }
}

/// A [`Spawner`] that starts every child in the sandbox's Leviath home.
struct IsolatedSpawner {
    inner: Arc<dyn Spawner>,
    isolation: Isolation,
}

impl IsolatedSpawner {
    /// `spec` with `LEVIATH_HOME` set and the kept-away variables removed,
    /// except one the spec sets itself (a sidecar's token).
    fn isolate(&self, spec: &ProcessSpec) -> ProcessSpec {
        let mut spec = spec.clone();
        spec.env.retain(|(name, _)| name != LEVIATH_HOME);
        spec.env.push((
            LEVIATH_HOME.into(),
            self.isolation.home.clone().into_os_string(),
        ));
        let removed: Vec<OsString> = self
            .isolation
            .remove
            .iter()
            .filter(|name| spec.env.iter().all(|(set, _)| set != *name))
            .cloned()
            .collect();
        spec.env_remove.extend(removed);
        spec
    }
}

impl Spawner for IsolatedSpawner {
    fn output<'a>(
        &'a self,
        spec: &'a ProcessSpec,
        timeout: Duration,
    ) -> BoxFuture<'a, io::Result<ProcessOutput>> {
        let spec = self.isolate(spec);
        Box::pin(async move { self.inner.output(&spec, timeout).await })
    }

    fn spawn(&self, spec: &ProcessSpec) -> io::Result<SpawnedChild> {
        self.inner.spawn(&self.isolate(spec))
    }
}

#[cfg(test)]
#[path = "isolate_tests.rs"]
mod tests;
