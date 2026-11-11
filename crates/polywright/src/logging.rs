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
//! parseable. Two kinds of command append them to a file in the profile's
//! log folder instead ([`LogTarget::File`], chosen by [`target`]):
//!
//! - a window running on its own, with no terminal to write to, logs to
//!   [`LOG_FILE_NAME`] (`polywright.log`);
//! - a conversation in the terminal (`chat` and `new --cli`), whose output
//!   is the conversation itself, logs to [`CHAT_LOG_FILE_NAME`]
//!   (`polywright-chat.log`) beside it, so it never rotates the file a
//!   running window holds.
//!
//! Each file is kept to [`MAX_LOG_BYTES`] the same way ([`open_log_file`]).
//! When `--log` or [`ENV_VAR`] asked for lines, a conversation says once on
//! stderr which file they go to. What a terminal user is meant to read,
//! such as the error that ends a command, is written to stderr directly,
//! never as a log line. They
//! are written by a background thread, never by the thread
//! that logs (see [`LogQueue`]), so a stalled stderr cannot freeze the
//! window; [`flush`] waits for that thread at exit. Nothing here logs
//! environment values wholesale: the only value ever echoed is the filter
//! itself, in the error for an invalid one.

use std::fmt;
use std::fs::{self, File, OpenOptions};
use std::io::{self, IsTerminal, Write};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::Duration;

use anyhow::Context;
use polywright_core::profile::Profile;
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

/// Where log lines go.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LogTarget {
    /// The process's stderr: a terminal command, or a window that holds the
    /// terminal.
    Stderr,
    /// The end of this file: a window running on its own, or a
    /// conversation in the terminal.
    File(PathBuf),
}

/// Where a command logs, given `file`, the window's log file in the
/// profile: there for a window running on its own (`alone`); to
/// [`CHAT_LOG_FILE_NAME`] beside it for a conversation in the terminal
/// (`talks`: `chat` and `new --cli`); to stderr for anything else, and when
/// the system has no log folder.
///
/// A conversation logs to its file whether or not it has a terminal. In
/// run 8, `new --cli` with its streams piped logged to the file, only
/// because the command can open a window, while `chat` on the same project
/// wrote the same lines to stderr, in among what the user reads. It keeps
/// out of the window's own file, which opening rotates by renaming: the
/// window's lines would go to the renamed file, and on Windows the rename
/// fails while the window holds it.
pub fn target(alone: bool, talks: bool, file: Option<PathBuf>) -> LogTarget {
    match (alone, talks, file) {
        (true, _, Some(path)) => LogTarget::File(path),
        (false, true, Some(path)) => LogTarget::File(path.with_file_name(CHAT_LOG_FILE_NAME)),
        _ => LogTarget::Stderr,
    }
}

/// The window's log file's name.
pub const LOG_FILE_NAME: &str = "polywright.log";

/// The name of the log file a conversation in the terminal writes, beside
/// the window's.
pub const CHAT_LOG_FILE_NAME: &str = "polywright-chat.log";

/// How big the log file may grow before the next window that opens it
/// starts a new one, keeping the old one as [`previous_log`].
pub const MAX_LOG_BYTES: u64 = 5 * 1024 * 1024;

/// Where a window running on its own writes its log, on the operating system
/// named `os` (a value of [`std::env::consts::OS`]):
/// `~/Library/Logs/PolyWright/polywright.log` on macOS, where Console finds
/// it, and `logs/polywright.log` in PolyWright's folder of the user's local
/// data elsewhere (`data_dir`, such as `~/.local/share` or
/// `%LOCALAPPDATA%`). `None` when the system has no such folder.
pub fn log_file(os: &str, home: Option<&Path>, data_dir: Option<&Path>) -> Option<PathBuf> {
    if os == "macos" {
        home.map(|home| home.join("Library/Logs/PolyWright").join(LOG_FILE_NAME))
    } else {
        data_dir.map(|data| {
            data.join(polywright_ui::APP_ID)
                .join("logs")
                .join(LOG_FILE_NAME)
        })
    }
}

/// [`log_file`] for this system and this user.
pub fn default_log_file() -> Option<PathBuf> {
    log_file(
        std::env::consts::OS,
        dirs::home_dir().as_deref(),
        dirs::data_local_dir().as_deref(),
    )
}

/// Where a window running on its own, or a conversation in the terminal,
/// logs in `profile`: the sandbox's
/// own `logs/polywright.log`, or [`log_file`] in `profile`'s folders for the
/// real installation.
pub fn profile_log_file(profile: &Profile, os: &str) -> Option<PathBuf> {
    match profile.log_dir() {
        Some(dir) => Some(dir.join(LOG_FILE_NAME)),
        None => {
            let dirs = profile.dirs();
            log_file(os, dirs.home.as_deref(), dirs.data_local.as_deref())
        }
    }
}

/// Where the log file before `path` is kept: `polywright.1.log` beside it.
pub fn previous_log(path: &Path) -> PathBuf {
    path.with_extension("1.log")
}

/// Open the log file at `path` to append to it, creating it and its folder
/// if they are missing. A file already `max_bytes` or bigger is first moved
/// to [`previous_log`], replacing the one there, so the log never grows past
/// about twice that. One that cannot be moved (another process holds it, on
/// Windows) is appended to as it is: logging goes on, a while past the cap.
pub fn open_log_file(path: &Path, max_bytes: u64) -> io::Result<File> {
    if let Some(folder) = path.parent() {
        fs::create_dir_all(folder)?;
    }
    if fs::metadata(path).is_ok_and(|meta| meta.len() >= max_bytes) {
        let _kept = fs::rename(path, previous_log(path));
    }
    OpenOptions::new().create(true).append(true).open(path)
}

/// Install the process-wide subscriber for `target`: [`install`] for
/// stderr, [`install_file`] for a file.
pub fn install_for(spec: &LogSpec, target: &LogTarget) -> anyhow::Result<()> {
    match target {
        LogTarget::Stderr => install(spec),
        LogTarget::File(path) => install_file(spec, path),
    }
}

/// [`install`], appending to the log file at `path` (opened with
/// [`open_log_file`], capped at [`MAX_LOG_BYTES`]) instead of stderr, with
/// no colour. Fails, installing nothing, if the file cannot be opened.
pub fn install_file(spec: &LogSpec, path: &Path) -> anyhow::Result<()> {
    let file = open_log_file(path, MAX_LOG_BYTES)
        .with_context(|| format!("could not open the log file {}", path.display()))?;
    install_to(spec, Box::new(file), false, &spawn_log_thread)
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

    #[test]
    fn a_mac_logs_where_console_finds_it() {
        assert_eq!(
            log_file("macos", Some(Path::new("/Users/me")), None),
            Some(PathBuf::from(
                "/Users/me/Library/Logs/PolyWright/polywright.log"
            ))
        );
        assert_eq!(log_file("macos", None, Some(Path::new("/data"))), None);
    }

    #[test]
    fn elsewhere_the_log_is_in_the_data_folder() {
        let data = Path::new("/home/me/.local/share");
        let expected = data.join("dev.polywright.app/logs/polywright.log");
        for os in ["linux", "windows", "freebsd"] {
            assert_eq!(
                log_file(os, Some(Path::new("/home/me")), Some(data)),
                Some(expected.clone()),
                "{os}"
            );
            assert_eq!(log_file(os, Some(Path::new("/home/me")), None), None);
        }
    }

    #[test]
    fn this_system_has_a_log_file() {
        let path = default_log_file().expect("a home or data folder");
        assert_eq!(path.file_name(), Some(std::ffi::OsStr::new(LOG_FILE_NAME)));
    }

    #[test]
    fn a_profile_logs_in_its_own_folder_and_the_real_install_where_it_always_has() {
        use polywright_core::profile::BaseDirs;
        let real = Profile::real(BaseDirs::system());
        assert_eq!(
            profile_log_file(&real, std::env::consts::OS),
            default_log_file()
        );
        let dirs = BaseDirs {
            data: Some(PathBuf::from("/data")),
            ..BaseDirs::default()
        };
        let sandbox = Profile::sandbox(dirs).unwrap();
        assert_eq!(
            profile_log_file(&sandbox, "macos"),
            Some(PathBuf::from(
                "/data/dev.polywright.app/profiles/sandbox/logs/polywright.log"
            ))
        );
    }

    #[test]
    fn the_previous_log_sits_beside_it() {
        assert_eq!(
            previous_log(Path::new("/logs/polywright.log")),
            PathBuf::from("/logs/polywright.1.log")
        );
    }

    #[test]
    fn the_log_file_and_its_folder_are_created_and_appended_to() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("deep/logs/polywright.log");
        open_log_file(&path, 1024)
            .unwrap()
            .write_all(b"one\n")
            .unwrap();
        open_log_file(&path, 1024)
            .unwrap()
            .write_all(b"two\n")
            .unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), "one\ntwo\n");
        assert!(!previous_log(&path).exists());
    }

    #[test]
    fn a_full_log_starts_over_and_keeps_the_last_one() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("polywright.log");
        fs::write(&path, "old enough\n").unwrap();
        fs::write(previous_log(&path), "older\n").unwrap();
        open_log_file(&path, 4)
            .unwrap()
            .write_all(b"new\n")
            .unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), "new\n");
        assert_eq!(
            fs::read_to_string(previous_log(&path)).unwrap(),
            "old enough\n"
        );
    }

    #[test]
    fn a_log_file_that_cannot_be_made_is_an_error() {
        let temp = tempfile::tempdir().unwrap();
        let file = temp.path().join("file");
        fs::write(&file, "").unwrap();
        assert!(open_log_file(&file.join("polywright.log"), 1024).is_err());
    }

    #[test]
    fn a_full_log_that_cannot_be_moved_is_appended_to() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("polywright.log");
        fs::write(&path, "full\n").unwrap();
        // A folder where the previous log goes cannot be replaced by a file.
        fs::create_dir(previous_log(&path)).unwrap();
        fs::write(previous_log(&path).join("keep"), "").unwrap();
        open_log_file(&path, 1)
            .unwrap()
            .write_all(b"more\n")
            .unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), "full\nmore\n");
    }

    #[test]
    fn a_conversation_logs_beside_the_window_never_in_its_file() {
        let window = PathBuf::from("/logs/polywright.log");
        let chat = PathBuf::from("/logs/polywright-chat.log");
        let file = || Some(window.clone());
        assert_eq!(target(true, false, file()), LogTarget::File(window.clone()));
        assert_eq!(target(false, true, file()), LogTarget::File(chat));
        assert_eq!(target(false, false, file()), LogTarget::Stderr);
        assert_eq!(target(false, true, None), LogTarget::Stderr);
    }

    #[test]
    fn a_log_file_with_no_folder_is_opened_where_it_is() {
        // A bare file name has an empty parent: the working directory.
        let temp = tempfile::tempdir().unwrap();
        let name = temp.path().join("polywright.log");
        assert!(open_log_file(&name, 1024).is_ok());
        assert!(open_log_file(Path::new(""), 1024).is_err());
    }
}
