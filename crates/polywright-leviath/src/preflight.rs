//! Checking Leviath before PolyWright starts anything of its own.
//!
//! In order: `lev --version` (is it installed?), `lev serve --help` (is this
//! `lev` new enough: does its server take the flags PolyWright starts it
//! with?), `lev daemon status --json` (is the running daemon this `lev`'s
//! build? PolyWright never replaces one that is not, so it stops there), and
//! `lev doctor --offline --json` (is a provider configured?). When no daemon
//! runs, `lev daemon start` starts one; Leviath runs it in its own data
//! directory and keeps the starter's serve token and `.env` from it.
//!
//! The rest of the minimum is checked once a server is up, against the
//! schema it serves (`sidecar::verdict`).

use std::io;
use std::path::Path;
use std::time::Duration;

use polywright_core::setup::BackendStatus;
use serde::Deserialize;

use crate::host::Host;
use crate::spawn::{ProcessOutput, ProcessSpec, Spawner};

/// Where to get Leviath.
pub const INSTALL_HINT: &str = "Install Leviath with its installer from https://leviath.dev \
    (`curl -fsSL https://leviath.dev/install.sh | sh` on macOS and Linux), then check again.";

/// What to do about a daemon of another build.
pub const BUILD_REMEDY: &str = "Your Leviath daemon is a different build from `lev`. Run `lev \
     daemon restart` (this restarts running Leviath agents) or use the matching lev. PolyWright \
     will not replace it for you.";

/// What a `lev` older than PolyWright needs is, as the start of a problem.
pub const OUTDATED: &str = "Your lev is older than PolyWright needs";

/// What to do about a `lev` that is too old.
pub const UPDATE_REMEDY: &str = polywright_core::setup::LEVIATH_UPDATE_REMEDY;

/// The `lev serve` flags PolyWright starts every server with.
pub const SERVE_FLAGS: [&str; 3] = ["--exit-on-stdin-eof", "--json", "--daemon"];

/// What preflight found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Preflight {
    /// `lev X.Y.Z`.
    pub version: String,
    /// Whether a daemon was already running.
    pub daemon_running: bool,
}

/// Every check, in order. `Err` is the status to show instead of starting
/// anything.
pub async fn run(
    lev: &Path,
    host: &dyn Host,
    spawner: &dyn Spawner,
    timeout: Duration,
) -> Result<Preflight, BackendStatus> {
    let found = serve_checks(lev, host, spawner, timeout).await?;
    doctor(lev, host, spawner, timeout).await?;
    Ok(found)
}

/// The checks a settings server needs: `lev --version`, `lev serve --help`
/// and `lev daemon status`, without the doctor. A settings server is how a
/// provider gets set up in the first place, so a Leviath with none must
/// still be able to start one.
pub async fn serve_checks(
    lev: &Path,
    host: &dyn Host,
    spawner: &dyn Spawner,
    timeout: Duration,
) -> Result<Preflight, BackendStatus> {
    let version = version(lev, host, spawner, timeout).await?;
    serve_flags(lev, host, spawner, timeout).await?;
    let daemon_running = daemon_status(lev, host, spawner, timeout).await?;
    Ok(Preflight {
        version,
        daemon_running,
    })
}

/// A `lev` command run from the home directory, with Leviath's `.env`
/// loading and colour off.
pub fn lev_command(lev: &Path, host: &dyn Host, args: &[&str]) -> ProcessSpec {
    let mut spec = ProcessSpec::new(lev.as_os_str(), args);
    spec.env = vec![
        ("LEVIATH_SKIP_DOTENV".into(), "1".into()),
        ("NO_COLOR".into(), "1".into()),
    ];
    spec.cwd = host.home_dir();
    spec
}

/// `lev --version`, as `lev X.Y.Z`.
async fn version(
    lev: &Path,
    host: &dyn Host,
    spawner: &dyn Spawner,
    timeout: Duration,
) -> Result<String, BackendStatus> {
    let spec = lev_command(lev, host, &["--version"]);
    let output = spawner
        .output(&spec, timeout)
        .await
        .map_err(could_not_run)?;
    match parse_version(&output.stdout) {
        Some(version) if output.success => Ok(version),
        _ => Err(attention(
            format!(
                "`lev --version` answered something PolyWright does not recognise: {}",
                tail(&format!("{}\n{}", output.stdout, output.stderr))
            ),
            "Check that `lev --version` works in a terminal, or reinstall Leviath with `cargo \
             install leviath-cli`.",
        )),
    }
}

/// Why `lev` could not run at all: not installed, or broken.
fn could_not_run(error: io::Error) -> BackendStatus {
    match error.kind() {
        io::ErrorKind::NotFound => BackendStatus::NotInstalled {
            hint: INSTALL_HINT.to_string(),
        },
        _ => attention(
            format!("PolyWright could not run `lev`: {error}"),
            "Check that `lev --version` works in a terminal.",
        ),
    }
}

/// `lev X.Y.Z` from the first line of `lev --version`.
pub fn parse_version(stdout: &str) -> Option<String> {
    let rest = stdout.lines().next()?.trim().strip_prefix("lev ")?;
    let version = rest.split_whitespace().next().unwrap_or_default();
    let numbers = version.split(['-', '+']).next().unwrap_or_default();
    let parts: Vec<&str> = numbers.split('.').collect();
    let valid = parts.len() == 3
        && parts
            .iter()
            .all(|part| !part.is_empty() && part.chars().all(|c| c.is_ascii_digit()));
    valid.then(|| format!("lev {version}"))
}

/// `lev serve --help`: refused, as too old, when it lacks any of
/// [`SERVE_FLAGS`].
async fn serve_flags(
    lev: &Path,
    host: &dyn Host,
    spawner: &dyn Spawner,
    timeout: Duration,
) -> Result<(), BackendStatus> {
    let spec = lev_command(lev, host, &["serve", "--help"]);
    let output = spawner
        .output(&spec, timeout)
        .await
        .map_err(could_not_run)?;
    let missing: Vec<&str> = SERVE_FLAGS
        .into_iter()
        .filter(|flag| !output.success || !output.stdout.contains(flag))
        .collect();
    match missing.is_empty() {
        true => Ok(()),
        false => Err(outdated(&format!(
            "its `lev serve` takes no {}",
            missing.join(", ")
        ))),
    }
}

/// The status for a `lev` too old for PolyWright, saying what it `lacks`.
pub fn outdated(lacks: &str) -> BackendStatus {
    attention(format!("{OUTDATED} ({lacks})"), UPDATE_REMEDY)
}

/// `lev daemon status --json`: whether a daemon runs, refusing one of
/// another build.
async fn daemon_status(
    lev: &Path,
    host: &dyn Host,
    spawner: &dyn Spawner,
    timeout: Duration,
) -> Result<bool, BackendStatus> {
    let spec = lev_command(lev, host, &["daemon", "status", "--json"]);
    let output = spawner
        .output(&spec, timeout)
        .await
        .map_err(could_not_run)?;
    let status = match output.success {
        true => serde_json::from_str::<DaemonStatus>(&output.stdout).ok(),
        false => None,
    };
    let Some(status) = status else {
        return Err(attention(
            format!(
                "`lev daemon status --json` failed: {}",
                tail(&format!("{}\n{}", output.stdout, output.stderr))
            ),
            "Run `lev daemon status` in a terminal to see what is wrong.",
        ));
    };
    match status.standing.as_deref() {
        Some(standing @ ("older" | "newer")) => Err(attention(
            format!(
                "The Leviath daemon is another build: {} ({}), {standing} than this lev ({})",
                status.version.as_deref().unwrap_or("unknown version"),
                status.build.as_deref().unwrap_or("unknown build"),
                status.cli.build
            ),
            BUILD_REMEDY,
        )),
        _ => Ok(status.running),
    }
}

/// The part of `lev daemon status --json` PolyWright reads.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct DaemonStatus {
    /// Whether a daemon answers.
    pub running: bool,
    /// The daemon's version.
    #[serde(default)]
    pub version: Option<String>,
    /// The daemon's build id.
    #[serde(default)]
    pub build: Option<String>,
    /// How the daemon's build stands to this `lev`'s: `same`, `older`,
    /// `newer` or `unordered` (another build of the same version, which a
    /// default spawn would not replace either). Null when none runs.
    #[serde(default)]
    pub standing: Option<String>,
    /// The `lev` asking.
    pub cli: CliBuild,
}

/// The `lev` that answered `lev daemon status --json`.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct CliBuild {
    /// Its build id.
    pub build: String,
}

/// One check in `lev doctor --json`.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
struct Check {
    name: String,
    status: String,
    #[serde(default)]
    detail: String,
}

/// `lev doctor --json`.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
struct Report {
    checks: Vec<Check>,
    passed: bool,
}

/// `lev doctor --offline --json`: the configuration parses and names a model
/// a configured provider serves. Bills nothing and never contacts the daemon.
async fn doctor(
    lev: &Path,
    host: &dyn Host,
    spawner: &dyn Spawner,
    timeout: Duration,
) -> Result<(), BackendStatus> {
    let spec = lev_command(lev, host, &["doctor", "--offline", "--json"]);
    let output = spawner
        .output(&spec, timeout)
        .await
        .map_err(could_not_run)?;
    doctor_verdict(&output)
}

/// What the doctor's answer means for PolyWright.
fn doctor_verdict(output: &ProcessOutput) -> Result<(), BackendStatus> {
    let Ok(report) = serde_json::from_str::<Report>(&output.stdout) else {
        // An answer that is not the report says nothing about the setup; only
        // a failing exit counts against it.
        return match output.success {
            true => Ok(()),
            false => Err(attention(
                format!(
                    "`lev doctor --offline` failed: {}",
                    tail(&format!("{}\n{}", output.stdout, output.stderr))
                ),
                "Run `lev doctor --offline` in a terminal to see what is wrong.",
            )),
        };
    };
    let failed: Vec<&Check> = report
        .checks
        .iter()
        .filter(|check| check.status == "fail")
        .collect();
    match failed.first() {
        None if report.passed => Ok(()),
        None => Err(attention(
            "`lev doctor --offline` did not pass".to_string(),
            "Run `lev doctor --offline` in a terminal to see what is wrong.",
        )),
        Some(first) => {
            let problem = format!(
                "Leviath is not ready: {}",
                failed
                    .iter()
                    .map(|check| format!("{}: {}", check.name, check.detail))
                    .collect::<Vec<_>>()
                    .join("; ")
            );
            let remedy = doctor_remedy(&first.name);
            match failed.iter().all(|check| check.name == NO_PROVIDER_CHECK) {
                // Only a provider is missing: settings servers still start,
                // so PolyWright can give Leviath its first one.
                true => Err(BackendStatus::NeedsProvider {
                    problem,
                    remedy: remedy.to_string(),
                }),
                false => Err(attention(problem, remedy)),
            }
        }
    }
}

/// The doctor check that fails when no configured provider serves the
/// default model: the one failure a settings server does not mind.
pub const NO_PROVIDER_CHECK: &str = "resolve";

/// What to do about a failing doctor check.
fn doctor_remedy(check: &str) -> &'static str {
    match check {
        NO_PROVIDER_CHECK => "Run `lev setup` to configure a model provider, then check again.",
        "config" => {
            "Fix Leviath's config file (`lev doctor --offline` says what is wrong), then check \
             again."
        }
        _ => "Run `lev doctor --offline` in a terminal to see what is wrong, then check again.",
    }
}

/// Start the daemon. Every server PolyWright starts attaches to a running
/// one and starts none, so this is the one place a daemon is started.
pub async fn start_daemon(
    lev: &Path,
    host: &dyn Host,
    spawner: &dyn Spawner,
    timeout: Duration,
) -> Result<(), BackendStatus> {
    let spec = lev_command(lev, host, &["daemon", "start"]);
    let output = spawner
        .output(&spec, timeout)
        .await
        .map_err(could_not_run)?;
    match output.success {
        true => Ok(()),
        false => Err(attention(
            format!(
                "The Leviath daemon would not start: {}",
                tail(&format!("{}\n{}", output.stdout, output.stderr))
            ),
            "Run `lev daemon start` in a terminal to see why.",
        )),
    }
}

/// A status that is not ready, in one sentence for an error.
pub fn describe(status: &BackendStatus) -> String {
    match status {
        BackendStatus::NeedsAttention { problem, remedy } => format!("{problem}. {remedy}"),
        BackendStatus::NotInstalled { hint } => format!("Leviath is not installed. {hint}"),
        _ => "Leviath is not ready".to_string(),
    }
}

/// [`BackendStatus::NeedsAttention`] with `problem` and `remedy`.
pub fn attention(problem: String, remedy: &str) -> BackendStatus {
    BackendStatus::NeedsAttention {
        problem,
        remedy: remedy.to_string(),
    }
}

/// The last few non-empty lines of `text`, joined, for a message.
pub fn tail(text: &str) -> String {
    let lines: Vec<&str> = text
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect();
    let start = lines.len().saturating_sub(5);
    match lines.get(start..) {
        Some(last) if !last.is_empty() => last.join(" / "),
        _ => "(it printed nothing)".to_string(),
    }
}

#[cfg(test)]
#[path = "preflight_tests.rs"]
mod tests;
