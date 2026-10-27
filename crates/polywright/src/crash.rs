//! Crash capture: what a crash leaves behind for the next launch to offer
//! reporting.
//!
//! A window's process [`start`]s two things, from the composition root:
//!
//! - **A panic hook** ([`install`]) that writes a [`CrashReport`] to
//!   `<logs>/crashes/<id>.json`: the version, the OS, the thread, the
//!   panic's message and place, a backtrace, and the log's last
//!   [`TAIL_LINES`] lines, all redacted. Then it hands the panic to the hook
//!   that was there before, so the usual message still prints. A panic in
//!   background work that PolyWright catches, failing just that work, is
//!   reported too, marked as contained ([`contained`]).
//! - **A session marker** ([`Session`]): a file in `crashes/sessions/` that
//!   the process holds an exclusive lock on while it runs and removes when
//!   it exits cleanly. A marker nobody holds belongs to a process that ended
//!   without cleaning up (an abort, a kill, a power cut); the next
//!   [`Session::begin`] records it as "PolyWright closed unexpectedly", with
//!   the log's tail, unless the hook already reported that session's panic.
//!
//! The launcher lists the reports the user has not dismissed ([`undismissed`])
//! and records a dismissal ([`dismiss`]) in `crashes/dismissed.txt`; the
//! reports themselves stay, so a later bug report can still include them.
//!
//! Nothing here uploads anything.

use std::ffi::OsStr;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::panic::PanicHookInfo;
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};

use chrono::{DateTime, Utc};
use polywright_core::Secret;
use polywright_core::diagnostics::{CrashReport, Redactor, UNCLEAN_EXIT};
use polywright_project_agent::IO_THREAD;

/// The folder beside the log file that holds crash reports.
pub const CRASHES_DIR: &str = "crashes";

/// The folder in [`CRASHES_DIR`] that holds the session markers.
pub const SESSIONS_DIR: &str = "sessions";

/// The file in [`CRASHES_DIR`] that lists the dismissed reports' ids.
pub const DISMISSED_FILE: &str = "dismissed.txt";

/// How many of the log's last lines a crash report keeps.
pub const TAIL_LINES: usize = 200;

/// A session marker's extension.
pub const MARKER_EXTENSION: &str = "session";

/// The extension of the file that says a session's panic was reported.
pub const CRASHED_EXTENSION: &str = "crashed";

/// The variable that makes a development build panic on purpose as its
/// window opens, to try crash capture.
pub const TEST_CRASH_ENV: &str = "POLYWRIGHT_TEST_CRASH";

/// What that purposeful panic says.
pub const TEST_CRASH_MESSAGE: &str = "a test crash, asked for with POLYWRIGHT_TEST_CRASH";

/// Where crash reports go for a process logging to `log_file`: `crashes`
/// beside it.
pub fn crashes_dir(log_file: &Path) -> PathBuf {
    log_file
        .parent()
        .unwrap_or_else(|| Path::new(""))
        .join(CRASHES_DIR)
}

/// Whether a purposeful test crash was asked for: only in a development
/// build, with [`TEST_CRASH_ENV`] set to something other than empty or `0`.
pub fn test_crash_requested(dev_build: bool, value: Option<&OsStr>) -> bool {
    dev_build && value.is_some_and(|value| !value.is_empty() && value != "0")
}

/// What every crash report says about this build and machine.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CrashFacts {
    /// The version and build, such as `0.1.0 (development build)`.
    pub version: String,
    /// The operating system and architecture, such as `macos aarch64`.
    pub os: String,
    /// The home folder, written as `~` in every report.
    pub home: Option<PathBuf>,
}

/// Writes crash reports. The panic hook holds one.
#[derive(Debug, Clone)]
pub struct Recorder {
    /// Where reports go ([`crashes_dir`]).
    pub dir: PathBuf,
    /// The log whose tail each report keeps.
    pub log_file: Option<PathBuf>,
    /// The build and machine.
    pub facts: CrashFacts,
    /// This process's session marker's name, so a panic marks it reported.
    pub session: Option<String>,
    /// The time.
    pub now: fn() -> DateTime<Utc>,
    /// Writes out the log lines still queued, before the tail is read.
    pub flush: fn(),
    /// The keys every report replaces wherever they appear, once they have
    /// been read ([`read_keys`]).
    pub keys: Keys,
}

/// Reads the keys a report must never carry: the Meta key PolyWright
/// stores, and Leviath's it shares. A seam: the binary reads the OS
/// credential store ([`crate::report::stored_keys`]); tests pass made-up
/// keys.
pub type KeyReader = dyn Fn() -> Vec<Secret> + Send + Sync;

/// The keys a report replaces exactly, once they have been read. The panic
/// hook only ever looks, so it never waits for the credential store.
pub type Keys = Arc<OnceLock<Vec<Secret>>>;

/// Read the keys into `keys` with `read`, on a thread of its own: the
/// credential store can be slow, or ask the user, and this runs as the
/// window opens. Until they are in, a report is redacted by the keys'
/// shapes alone.
pub fn read_keys(keys: &Keys, read: Arc<KeyReader>) {
    let keys = Arc::clone(keys);
    let thread = std::thread::Builder::new().name("polywright-crash-keys".to_string());
    let _ = thread.spawn(move || keys.set(read()));
}

impl Recorder {
    fn redactor(&self) -> Redactor {
        let redactor = match &self.facts.home {
            Some(home) => Redactor::with_home(home),
            None => Redactor::default(),
        };
        self.keys
            .get()
            .into_iter()
            .flatten()
            .fold(redactor, |redactor, key| redactor.with_secret(key.expose()))
    }

    /// The log's last [`TAIL_LINES`] lines, redacted.
    fn tail(&self, redactor: &Redactor) -> Vec<String> {
        let tail = self
            .log_file
            .as_deref()
            .map(|path| log_tail(path, TAIL_LINES))
            .unwrap_or_default();
        tail.iter().map(|line| redactor.redact(line)).collect()
    }

    /// The report of a panic: its `message`, the `thread` it happened on,
    /// its `location`, and the `backtrace`, redacted, with the log's tail.
    pub fn panic_report(
        &self,
        message: &str,
        thread: Option<String>,
        location: Option<String>,
        backtrace: &str,
    ) -> CrashReport {
        let redactor = self.redactor();
        let at = (self.now)();
        CrashReport {
            id: report_id(at),
            at,
            version: self.facts.version.clone(),
            os: self.facts.os.clone(),
            message: redactor.redact(message),
            backtrace: redactor.redact(backtrace),
            unclean_exit: false,
            contained: false,
            thread,
            location: location.map(|location| redactor.redact(&location)),
            log_tail: self.tail(&redactor),
        }
    }

    /// The report of a session that ended without a clean exit and without
    /// a panic, found now.
    pub fn unclean_report(&self) -> CrashReport {
        let redactor = self.redactor();
        let at = (self.now)();
        CrashReport {
            id: report_id(at),
            at,
            version: self.facts.version.clone(),
            os: self.facts.os.clone(),
            message: UNCLEAN_EXIT.to_string(),
            backtrace: String::new(),
            unclean_exit: true,
            contained: false,
            thread: None,
            location: None,
            log_tail: self.tail(&redactor),
        }
    }

    /// Write `report` as `<dir>/<id>.json`, with a suffix on its id if one
    /// with that id is there already. Returns where it went.
    pub fn write(&self, report: &CrashReport) -> io::Result<PathBuf> {
        fs::create_dir_all(&self.dir)?;
        let mut report = report.clone();
        let base = report.id.clone();
        let mut serial = 1;
        while self.dir.join(format!("{}.json", report.id)).exists() {
            serial += 1;
            report.id = format!("{base}-{serial}");
        }
        let path = self.dir.join(format!("{}.json", report.id));
        let text = serde_json::to_string_pretty(&report).expect("a crash report always serializes");
        fs::write(&path, text).map(|()| path)
    }

    /// Record the panic `info` describes: write its report, and mark this
    /// session's panic as reported so the next launch does not report the
    /// same end again as an unclean exit. A panic PolyWright catches and
    /// goes on from ([`contained`]) is marked so in its report, and leaves
    /// the session as it was: the window is still open.
    pub fn record_panic(&self, info: &PanicHookInfo<'_>) -> io::Result<PathBuf> {
        (self.flush)();
        let message = polywright_core::contain::message(info.payload());
        let location = info.location().map(ToString::to_string);
        let thread = std::thread::current().name().map(str::to_string);
        let backtrace = std::backtrace::Backtrace::force_capture().to_string();
        let mut report = self.panic_report(&message, thread, location, &backtrace);
        report.contained = contained(report.thread.as_deref());
        if let Some(session) = self.session.as_ref().filter(|_| !report.contained) {
            let crashed = sessions_dir(&self.dir).join(format!("{session}.{CRASHED_EXTENSION}"));
            if let Err(error) = fs::write(&crashed, "") {
                tracing::warn!(%error, "the session could not be marked as crashed");
            }
        }
        self.write(&report)
    }
}

/// Whether a panic starting now on `thread` is one PolyWright goes on
/// from: inside a [`polywright_core::contain::catch`], or on the Project
/// Agent's async runtime ([`IO_THREAD`]), whose tasks and blocking jobs
/// tokio runs each behind a catch of its own, failing just that one.
pub fn contained(thread: Option<&str>) -> bool {
    polywright_core::contain::containing() || thread == Some(IO_THREAD)
}

/// A report's id for a crash at `at`, such as `20261019T143012.123Z`.
fn report_id(at: DateTime<Utc>) -> String {
    at.format("%Y%m%dT%H%M%S%.3fZ").to_string()
}

/// The last `count` lines of the log at `path`; none when it cannot be read.
pub fn log_tail(path: &Path, count: usize) -> Vec<String> {
    let text = fs::read(path).unwrap_or_default();
    let text = String::from_utf8_lossy(&text);
    let lines: Vec<&str> = text.lines().collect();
    let start = lines.len().saturating_sub(count);
    lines
        .get(start..)
        .unwrap_or_default()
        .iter()
        .map(|line| (*line).to_string())
        .collect()
}

/// Install `recorder`'s panic hook in front of the one there now, which
/// still runs after it. A report that cannot be written is logged.
pub fn install(recorder: Recorder) {
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        if let Err(error) = recorder.record_panic(info) {
            tracing::error!(%error, "the crash report could not be written");
        }
        previous(info);
    }));
}

/// Where the session markers go in `dir`, a crashes folder.
fn sessions_dir(dir: &Path) -> PathBuf {
    dir.join(SESSIONS_DIR)
}

/// A session marker's name for a process `pid` started at `at`.
pub fn session_name(at: DateTime<Utc>, pid: u32) -> String {
    format!("{}-{pid}", at.format("%Y%m%dT%H%M%S%.3fZ"))
}

/// This process's session: its marker, locked until it is dropped, which
/// removes it.
#[derive(Debug)]
pub struct Session {
    marker: PathBuf,
    /// Holds the marker's lock; closed before the marker is removed.
    file: Option<File>,
}

impl Session {
    /// Record every earlier session that ended uncleanly (see
    /// [`sweep`]), then mark this one, named `name`, as running. Returns the
    /// session and how many unclean exits were recorded.
    pub fn begin(recorder: &Recorder, name: &str) -> io::Result<(Self, usize)> {
        let found = sweep(recorder)?;
        let marker = sessions_dir(&recorder.dir).join(format!("{name}.{MARKER_EXTENSION}"));
        let file = OpenOptions::new()
            .create(true)
            .truncate(true)
            .write(true)
            .open(&marker)
            .and_then(|mut file| {
                file.lock()
                    .and_then(|()| writeln!(file, "{}", std::process::id()))
                    .map(|()| file)
            });
        file.map(|file| {
            let session = Self {
                marker,
                file: Some(file),
            };
            (session, found)
        })
    }

    /// The marker this session holds.
    pub fn marker(&self) -> &Path {
        &self.marker
    }
}

impl Drop for Session {
    /// A clean exit: the marker, and any mark of a reported panic, go.
    fn drop(&mut self) {
        drop(self.file.take());
        let _ = fs::remove_file(&self.marker);
        let _ = fs::remove_file(self.marker.with_extension(CRASHED_EXTENSION));
    }
}

/// Record a report for every session marker in `recorder`'s folder that no
/// running process holds and whose panic was not already reported, and
/// remove those markers. A marker another process holds is a window still
/// open. Returns how many unclean exits were recorded.
pub fn sweep(recorder: &Recorder) -> io::Result<usize> {
    let dir = sessions_dir(&recorder.dir);
    fs::create_dir_all(&dir)?;
    let mut found = 0;
    for marker in files_with(&dir, MARKER_EXTENSION) {
        // A marker that cannot be opened or locked is in use, or not one.
        let Ok(file) = OpenOptions::new().read(true).write(true).open(&marker) else {
            continue;
        };
        if file.try_lock().is_err() {
            continue;
        }
        drop(file);
        let crashed = marker.with_extension(CRASHED_EXTENSION);
        if !crashed.exists() {
            let written = recorder.write(&recorder.unclean_report()).is_ok();
            found += usize::from(written);
        }
        let _ = fs::remove_file(&crashed);
        let _ = fs::remove_file(&marker);
    }
    Ok(found)
}

/// The files in `dir` with `extension`, sorted; none when it cannot be read.
fn files_with(dir: &Path, extension: &str) -> Vec<PathBuf> {
    let mut paths: Vec<PathBuf> = fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.extension() == Some(OsStr::new(extension)))
        .collect();
    paths.sort();
    paths
}

/// Whether `id` can name a crash report's file: letters, digits, `-`, `_`
/// and `.`, and not starting with a dot, so it never leaves the folder.
pub fn is_report_id(id: &str) -> bool {
    !id.is_empty()
        && !id.starts_with('.')
        && id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.'))
}

/// Every crash report in `dir` that parses, newest first.
pub fn list(dir: &Path) -> Vec<CrashReport> {
    let mut reports: Vec<CrashReport> = files_with(dir, "json")
        .iter()
        .filter_map(|path| {
            let text = fs::read_to_string(path).ok()?;
            serde_json::from_str(&text).ok()
        })
        .collect();
    reports.sort_by(|a, b| (b.at, &b.id).cmp(&(a.at, &a.id)));
    reports
}

/// The ids of the reports the user dismissed.
pub fn dismissed(dir: &Path) -> Vec<String> {
    fs::read_to_string(dir.join(DISMISSED_FILE))
        .unwrap_or_default()
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(str::to_string)
        .collect()
}

/// The crash reports in `dir` the user has not dismissed, newest first.
pub fn undismissed(dir: &Path) -> Vec<CrashReport> {
    let dismissed = dismissed(dir);
    list(dir)
        .into_iter()
        .filter(|report| !dismissed.contains(&report.id))
        .collect()
}

/// Stop offering to report the crash `id` from `dir`.
pub fn dismiss(dir: &Path, id: &str) -> io::Result<()> {
    if dismissed(dir).iter().any(|done| done == id) {
        return Ok(());
    }
    fs::create_dir_all(dir)
        .and_then(|()| {
            OpenOptions::new()
                .create(true)
                .append(true)
                .open(dir.join(DISMISSED_FILE))
        })
        .and_then(|mut file| writeln!(file, "{id}"))
}

/// Start crash capture for a window logging to `log_file`: record earlier
/// unclean exits, mark this session, and install the panic hook. Hold the
/// returned session until the window closes; dropping it is the clean exit.
/// With no log file there is nowhere to keep reports, and nothing starts.
/// Every report replaces `keys` exactly, once they are read.
pub fn start(
    log_file: Option<PathBuf>,
    facts: CrashFacts,
    flush: fn(),
    keys: Keys,
) -> Option<Session> {
    let log_file = log_file?;
    let name = session_name(Utc::now(), std::process::id());
    let mut recorder = Recorder {
        dir: crashes_dir(&log_file),
        log_file: Some(log_file),
        facts,
        session: None,
        now: Utc::now,
        flush,
        keys,
    };
    let session = match Session::begin(&recorder, &name) {
        Ok((session, found)) => {
            // Fields are plain identifiers: see `polywright_core::store`.
            let unclean = found;
            tracing::info!(unclean, "crash capture is on");
            recorder.session = Some(name);
            Some(session)
        }
        Err(error) => {
            tracing::warn!(%error, "crash capture could not mark this session");
            None
        }
    };
    install(recorder);
    session
}

#[cfg(test)]
#[path = "crash_tests.rs"]
mod tests;
