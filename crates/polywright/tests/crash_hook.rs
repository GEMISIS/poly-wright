//! The panic hook, with real panics. A panic hook is process-wide, so this
//! is a test binary of its own, and one test, so nothing else panics while
//! the hook is in place. Every panic happens on a thread of its own, which
//! the test joins: the runner never sees it, let alone aborts.

use polywright_core::clock::Timestamp;
use std::fs;
use std::path::{Path, PathBuf};

use polywright::crash::{
    self, CRASHED_EXTENSION, CrashFacts, Keys, Recorder, SESSIONS_DIR, TEST_CRASH_MESSAGE,
};

fn facts() -> CrashFacts {
    CrashFacts {
        version: "0.1.0 (development build)".to_string(),
        os: "test os".to_string(),
        home: None,
    }
}

fn no_flush() {}

/// A made-up Meta key, of no shape the redactor knows on its own.
const FAKE_KEY: &str = "MUSE-fake-7f3a9c2e1b";

/// The keys a window read before it crashed: [`FAKE_KEY`].
fn keys() -> Keys {
    let keys = Keys::default();
    keys.set(vec![polywright_core::Secret::new(FAKE_KEY.to_string())])
        .unwrap();
    keys
}

/// Panic on a thread named `name` with what `panic` does, and wait for it.
fn panic_on(name: &str, panic: fn()) {
    let thread = std::thread::Builder::new()
        .name(name.to_string())
        .spawn(panic)
        .unwrap();
    assert!(thread.join().is_err(), "the thread panicked");
}

/// The panics reported in `dir`, newest first.
fn reports(dir: &Path) -> Vec<polywright_core::diagnostics::CrashReport> {
    crash::list(dir)
        .into_iter()
        .filter(|report| !report.unclean_exit)
        .collect()
}

#[test]
fn panics_are_recorded_without_stopping_the_process() {
    let temp = tempfile::tempdir().unwrap();
    let log = temp.path().join("logs/polywright.log");
    fs::create_dir_all(log.parent().unwrap()).unwrap();
    fs::write(
        &log,
        format!("started\nOPENAI_API_KEY=abc123\npasted {FAKE_KEY} in a note\n"),
    )
    .unwrap();
    let dir = crash::crashes_dir(&log);

    // With nowhere to keep reports, nothing starts.
    assert!(crash::start(None, facts(), no_flush, Keys::default()).is_none());

    // An earlier window that was killed left its marker behind.
    fs::create_dir_all(dir.join(SESSIONS_DIR)).unwrap();
    fs::write(dir.join(SESSIONS_DIR).join("killed.session"), "1").unwrap();

    // A window's start: the killed one is recorded, then a session marker,
    // and the hook.
    let session = crash::start(Some(log.clone()), facts(), no_flush, keys()).expect("a session");
    let unclean = crash::list(&dir);
    assert_eq!(unclean.len(), 1);
    assert!(unclean[0].unclean_exit);
    let marker = session.marker().to_path_buf();
    assert!(marker.exists());

    panic_on("worker", || panic!("{}", TEST_CRASH_MESSAGE));
    let found = reports(&dir);
    assert_eq!(found.len(), 1);
    let report = &found[0];
    assert_eq!(report.message, TEST_CRASH_MESSAGE);
    assert_eq!(report.thread.as_deref(), Some("worker"));
    assert!(
        report
            .location
            .as_deref()
            .unwrap()
            .contains("crash_hook.rs")
    );
    assert!(!report.backtrace.is_empty());
    assert_eq!(
        report.log_tail,
        [
            "started",
            "OPENAI_API_KEY=[redacted]",
            "pasted [redacted] in a note"
        ]
    );
    assert!(
        marker.with_extension(CRASHED_EXTENSION).exists(),
        "the session's panic is marked as reported"
    );

    // A literal message, and a payload that is not text.
    panic_on("literal", || panic!("plain words"));
    panic_on("number", || std::panic::panic_any(42_u8));
    let messages: Vec<String> = reports(&dir).into_iter().map(|r| r.message).collect();
    assert!(messages.contains(&"plain words".to_string()));
    assert!(messages.contains(&"a panic with no message".to_string()));

    // The stored key never reaches a report.
    panic_on("keyed", || panic!("Meta refused {FAKE_KEY}"));
    let messages: Vec<String> = reports(&dir).into_iter().map(|r| r.message).collect();
    assert!(messages.contains(&"Meta refused [redacted]".to_string()));

    // A bug PolyWright contains, failing just the work it was in, is
    // reported as contained, and leaves the session as it was: the window
    // is still open. A panic on the Project Agent's async runtime is one:
    // tokio fails just that task.
    fs::remove_file(marker.with_extension(CRASHED_EXTENSION)).unwrap();
    let caught = std::thread::spawn(|| {
        polywright_core::contain::catch(|| -> u8 { panic!("a contained bug") })
    });
    assert_eq!(caught.join().unwrap(), Err("a contained bug".to_string()));
    panic_on(polywright_project_agent::IO_THREAD, || {
        panic!("a task's bug")
    });
    assert!(!marker.with_extension(CRASHED_EXTENSION).exists());
    let contained: Vec<(String, bool)> = reports(&dir)
        .into_iter()
        .map(|report| (report.message, report.contained))
        .collect();
    assert!(contained.contains(&("a contained bug".to_string(), true)));
    assert!(contained.contains(&("a task's bug".to_string(), true)));
    assert!(contained.contains(&("plain words".to_string(), false)));

    // A clean exit takes the marker, and the mark, away.
    drop(session);
    assert!(!marker.exists());
    assert!(!marker.with_extension(CRASHED_EXTENSION).exists());

    // A hook whose reports cannot be written, with a session it cannot
    // mark, still lets the panic through to the hook before it.
    fs::write(temp.path().join("file"), "").unwrap();
    crash::install(Recorder {
        dir: temp.path().join("file/crashes"),
        log_file: None,
        facts: facts(),
        session: Some("gone".to_string()),
        now: Timestamp::now,
        flush: no_flush,
        keys: Keys::default(),
    });
    let before = reports(&dir).len();
    panic_on("unwritable", || panic!("not written here"));
    let after = reports(&dir);
    assert_eq!(after.len(), before + 1, "the earlier hook still records it");
    assert!(!dir.join(SESSIONS_DIR).join("gone.crashed").exists());

    // A window whose log folder cannot hold reports still starts, with no
    // session.
    let blocked: PathBuf = temp.path().join("file/logs/polywright.log");
    assert!(crash::start(Some(blocked), facts(), no_flush, Keys::default()).is_none());
    // Its hook has no session to mark, and nowhere to write, but the
    // first hook still records the panic.
    let before = reports(&dir).len();
    panic_on("sessionless", || panic!("no session"));
    assert_eq!(reports(&dir).len(), before + 1);
}
