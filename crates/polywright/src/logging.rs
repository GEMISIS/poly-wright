//! Which log lines PolyWright prints, and where.
//!
//! The filter comes from the first of these that is set and not blank:
//!
//! 1. the `--log <FILTER>` flag;
//! 2. the `POLYWRIGHT_LOG` environment variable;
//! 3. [`DEFAULT_FILTER`]: warnings from everything, and PolyWright's own
//!    `info` lines.
//!
//! Filters use `tracing`'s env-filter syntax (`debug`, `polywright_ui=trace`,
//! `warn,wgpu=error`). `RUST_LOG` is deliberately not read: a value exported
//! for some other Rust program should not flood PolyWright's output.
//!
//! Lines go to stderr, never stdout, so `polywright info --json` stays
//! parseable. They are written by a background thread, never by the thread
//! that logs (see [`LogQueue`]), so a stalled stderr cannot freeze the
//! window; [`flush`] waits for that thread at exit. Nothing here logs
//! environment values wholesale: the only value ever echoed is the filter
//! itself, in the error for an invalid one.

use std::fmt;
use std::io::{self, IsTerminal, Write};
use std::sync::OnceLock;
use std::time::Duration;

use anyhow::Context;
use tracing_subscriber::EnvFilter;

mod queue;

pub use queue::{LOG_THREAD, LogQueue, QUEUE_LINES, Spawn, spawn_log_thread};

/// The environment variable consulted when `--log` is not given.
pub const ENV_VAR: &str = "POLYWRIGHT_LOG";

/// The filter used when neither `--log` nor [`ENV_VAR`] is set.
pub const DEFAULT_FILTER: &str =
    "warn,polywright=info,polywright_ui=info,polywright_core=info,polywright_audio=info";

/// Where a log filter came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LogSource {
    /// The `--log` flag.
    Flag,
    /// The [`ENV_VAR`] environment variable.
    Env,
    /// [`DEFAULT_FILTER`].
    Default,
}

impl LogSource {
    /// How the source is named in messages, such as `--log`.
    pub fn label(self) -> &'static str {
        match self {
            Self::Flag => "--log",
            Self::Env => ENV_VAR,
            Self::Default => "the default filter",
        }
    }
}

/// A validated log filter and where it came from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LogSpec {
    /// The filter, in env-filter syntax.
    pub filter: String,
    /// Where it came from.
    pub source: LogSource,
}

/// A log filter that does not parse.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LogError {
    /// Where the filter came from.
    pub source: LogSource,
    /// The filter as given.
    pub filter: String,
    /// Why it was rejected.
    pub reason: String,
}

impl fmt::Display for LogError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "invalid log filter {:?} from {}: {}",
            self.filter,
            self.source.label(),
            self.reason
        )
    }
}

impl std::error::Error for LogError {}

/// Choose and validate the log filter: `flag` (from `--log`) over `env` (the
/// value of [`ENV_VAR`]) over [`DEFAULT_FILTER`]. A blank value counts as
/// unset.
pub fn resolve(flag: Option<&str>, env: Option<String>) -> Result<LogSpec, LogError> {
    let (filter, source) = if let Some(flag) = non_blank(flag) {
        (flag, LogSource::Flag)
    } else if let Some(env) = non_blank(env.as_deref()) {
        (env, LogSource::Env)
    } else {
        (DEFAULT_FILTER, LogSource::Default)
    };
    EnvFilter::try_new(filter).map_err(|e| LogError {
        source,
        filter: filter.to_string(),
        reason: e.to_string(),
    })?;
    Ok(LogSpec {
        filter: filter.to_string(),
        source,
    })
}

fn non_blank(value: Option<&str>) -> Option<&str> {
    value.filter(|v| !v.trim().is_empty())
}

/// How long [`flush`] waits for queued lines to reach stderr. At a normal
/// exit that takes microseconds; the limit matters only when stderr is
/// stuck, so that a paused terminal cannot hold the process open.
pub const FLUSH_TIMEOUT: Duration = Duration::from_secs(1);

/// The queue behind the installed subscriber, kept for [`flush`].
static INSTALLED: OnceLock<LogQueue> = OnceLock::new();

/// Install the process-wide subscriber: formatted lines on stderr, filtered
/// by `spec`, with colour only when stderr is a terminal.
///
/// Lines are queued for the [`LOG_THREAD`], which writes them; logging never
/// waits for stderr (see [`LogQueue`]). Records from the `log` crate (winit,
/// wgpu and eframe use it) are bridged into the same subscriber. Fails if the
/// filter does not parse, the thread cannot start, or a global subscriber or
/// logger is already installed, so it can succeed only once per process.
pub fn install(spec: &LogSpec) -> anyhow::Result<()> {
    let ansi = io::stderr().is_terminal();
    install_to(spec, Box::new(io::stderr()), ansi, &spawn_log_thread)
}

/// [`install`], writing to `sink` (with colour if `ansi`) from a thread that
/// `spawn` starts: [`spawn_log_thread`] for the real one. Fails, installing
/// nothing, if the filter does not parse or `spawn` fails, and fails if a
/// global subscriber or logger is already installed.
pub fn install_to(
    spec: &LogSpec,
    sink: Box<dyn Write + Send>,
    ansi: bool,
    spawn: &Spawn,
) -> anyhow::Result<()> {
    let filter = EnvFilter::try_new(&spec.filter)?;
    let queue =
        LogQueue::start(sink, QUEUE_LINES, spawn).context("could not start the log thread")?;
    tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_writer(queue.clone())
        .with_ansi(ansi)
        .try_init()
        .map_err(anyhow::Error::from_boxed)?;
    let _ = INSTALLED.set(queue);
    Ok(())
}

/// Wait, up to [`FLUSH_TIMEOUT`], until every line this thread has logged
/// is written. Does nothing if [`install`] never succeeded.
///
/// Best effort for other threads: a line another thread logs while this
/// waits, or after it returns, may be lost when the process exits.
pub fn flush() {
    if let Some(queue) = INSTALLED.get() {
        queue.wait_until_written(FLUSH_TIMEOUT);
    }
}

/// Calls [`flush`] when dropped. `main` holds one for its whole run, so the
/// lines logged just before the process exits, or unwinds from a panic, still
/// reach stderr.
#[derive(Debug)]
pub struct FlushOnDrop;

impl Drop for FlushOnDrop {
    fn drop(&mut self) {
        flush();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spec(filter: &str, source: LogSource) -> LogSpec {
        LogSpec {
            filter: filter.to_string(),
            source,
        }
    }

    #[test]
    fn the_flag_wins_over_the_environment() {
        assert_eq!(
            resolve(Some("debug"), Some("trace".to_string())),
            Ok(spec("debug", LogSource::Flag))
        );
    }

    #[test]
    fn the_environment_wins_over_the_default() {
        assert_eq!(
            resolve(None, Some("polywright=trace".to_string())),
            Ok(spec("polywright=trace", LogSource::Env))
        );
    }

    #[test]
    fn the_default_applies_when_nothing_is_set() {
        assert_eq!(
            resolve(None, None),
            Ok(spec(DEFAULT_FILTER, LogSource::Default))
        );
    }

    #[test]
    fn blank_values_count_as_unset() {
        assert_eq!(
            resolve(Some(" "), Some("info".to_string())),
            Ok(spec("info", LogSource::Env))
        );
        assert_eq!(
            resolve(Some(""), Some("\t".to_string())),
            Ok(spec(DEFAULT_FILTER, LogSource::Default))
        );
    }

    #[test]
    fn an_invalid_flag_is_rejected_and_named() {
        let err = resolve(Some("polywright=loud"), None).unwrap_err();
        assert_eq!(err.source, LogSource::Flag);
        assert_eq!(err.filter, "polywright=loud");
        let message = err.to_string();
        assert!(
            message.starts_with("invalid log filter \"polywright=loud\" from --log: "),
            "{message}"
        );
        assert!(!err.reason.is_empty());
    }

    #[test]
    fn an_invalid_environment_value_is_rejected_and_named() {
        let err = resolve(None, Some("polywright=loud".to_string())).unwrap_err();
        assert_eq!(err.source, LogSource::Env);
        assert!(err.to_string().contains("from POLYWRIGHT_LOG: "), "{err}");
    }

    #[test]
    fn every_source_has_a_label() {
        assert_eq!(LogSource::Flag.label(), "--log");
        assert_eq!(LogSource::Env.label(), "POLYWRIGHT_LOG");
        assert_eq!(LogSource::Default.label(), "the default filter");
    }

    #[test]
    fn the_default_filter_parses() {
        assert!(EnvFilter::try_new(DEFAULT_FILTER).is_ok());
    }
}
