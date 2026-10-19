//! Leviath's own bug-report bundle, `lev rage`, for PolyWright's report.
//!
//! `lev rage --non-interactive` packs Leviath's logs and settings, with
//! every key removed, into a zip and prints its path. PolyWright asks for
//! two kinds: the setup diagnostics (`--about setup`), and one run's
//! (`--run <id> --no-blobs`, which leaves the run's stored media out). The
//! zip is written where PolyWright says (`-o`), which then unpacks it into
//! its own report through its redactor.
//!
//! It runs through the parts' [`Spawner`](crate::spawn::Spawner), so a
//! sandbox's `lev` runs in the sandbox's own Leviath home like every other.

use std::path::Path;

use crate::LeviathParts;
use crate::preflight::{lev_command, tail};
use crate::resolve;

/// Which of Leviath's bundles to make.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Rage {
    /// Its setup: keys (removed), providers, the daemon.
    Setup,
    /// One run, by its id, without its stored media.
    Run(String),
}

impl Rage {
    /// `lev`'s arguments for this bundle, written to `out`.
    pub fn args(&self, out: &Path) -> Vec<String> {
        let mut args = vec!["rage".to_string(), "--non-interactive".to_string()];
        match self {
            Self::Setup => args.extend(["--about".to_string(), "setup".to_string()]),
            Self::Run(run) => {
                args.extend(["--run".to_string(), run.clone(), "--no-blobs".to_string()]);
            }
        }
        args.extend(["-o".to_string(), out.to_string_lossy().into_owned()]);
        args
    }
}

/// Write Leviath's `rage` bundle to `out` with `lev` (or the one found the
/// way a window finds it) on `parts`, or say why it could not, in words
/// fit for a report's index.
pub async fn rage(
    lev: Option<&Path>,
    parts: &LeviathParts,
    which: &Rage,
    out: &Path,
) -> Result<(), String> {
    let host = parts.host.as_ref();
    let spawner = parts.spawner.as_ref();
    let lev = resolve::lev_path(lev, host, spawner, parts.timings.shell).await;
    let args = which.args(out);
    let words: Vec<&str> = args.iter().map(String::as_str).collect();
    let spec = lev_command(&lev, host, &words);
    // Packing a run's logs can take a while: as long as a sidecar's start.
    let output = spawner
        .output(&spec, parts.timings.ready)
        .await
        .map_err(|error| format!("the task runner could not be started: {error}"))?;
    match output.success {
        true => Ok(()),
        false => Err(format!(
            "the task runner could not pack its diagnostics: {}",
            tail(&format!("{}\n{}", output.stdout, output.stderr))
        )),
    }
}

/// [`rage`] on a runtime of its own, for a caller that is not async. It
/// waits for `lev`, so call it off the UI thread.
pub fn rage_now(parts: &LeviathParts, which: &Rage, out: &Path) -> Result<(), String> {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("the OS refused PolyWright a runtime to reach Leviath on")
        .block_on(rage(None, parts, which, out))
}

#[cfg(test)]
#[path = "rage_tests.rs"]
mod tests;
