//! Tests for crash capture's files: reports, session markers and
//! dismissals. The panic hook itself is process-wide, so its tests live in
//! `tests/crash_hook.rs`, a test binary of their own.

use std::ffi::OsString;

use super::*;

fn stamp() -> DateTime<Utc> {
    DateTime::from_timestamp(1_800_000_000, 123_000_000).unwrap()
}

fn later() -> DateTime<Utc> {
    DateTime::from_timestamp(1_800_000_100, 0).unwrap()
}

fn no_flush() {}

/// A recorder writing to `<base>/logs/crashes`, reading `<base>/logs/polywright.log`.
fn recorder(base: &Path) -> Recorder {
    let log = base.join("logs/polywright.log");
    Recorder {
        dir: crashes_dir(&log),
        log_file: Some(log),
        facts: CrashFacts {
            version: "0.1.0 (development build)".to_string(),
            os: "macos aarch64".to_string(),
            home: Some(PathBuf::from("/Users/ann")),
        },
        session: None,
        now: stamp,
        flush: no_flush,
        keys: Keys::default(),
    }
}

fn write_log(base: &Path, lines: &[&str]) {
    fs::create_dir_all(base.join("logs")).unwrap();
    fs::write(base.join("logs/polywright.log"), lines.join("\n")).unwrap();
}

#[test]
fn crash_reports_sit_beside_the_log() {
    assert_eq!(
        crashes_dir(Path::new("/logs/polywright.log")),
        PathBuf::from("/logs/crashes")
    );
    assert_eq!(crashes_dir(Path::new("")), PathBuf::from("crashes"));
}

#[test]
fn a_test_crash_needs_a_development_build_and_a_value() {
    let on = OsString::from("1");
    assert!(test_crash_requested(true, Some(&on)));
    assert!(!test_crash_requested(false, Some(&on)));
    assert!(!test_crash_requested(true, None));
    assert!(!test_crash_requested(true, Some(OsStr::new(""))));
    assert!(!test_crash_requested(true, Some(OsStr::new("0"))));
}

#[test]
fn a_panic_report_is_redacted_and_keeps_the_logs_tail() {
    let temp = tempfile::tempdir().unwrap();
    let mut lines: Vec<String> = (0..250).map(|n| format!("line {n}")).collect();
    lines.push("OPENAI_API_KEY=abc123 in /Users/ann/x".to_string());
    let refs: Vec<&str> = lines.iter().map(String::as_str).collect();
    write_log(temp.path(), &refs);
    let report = recorder(temp.path()).panic_report(
        "failed at /Users/ann/p with token: abcdefg",
        Some("main".to_string()),
        Some("/Users/ann/src/main.rs:1:2".to_string()),
        "0: frame at /Users/ann/src/lib.rs",
    );
    assert_eq!(report.id, "20270115T080000.123Z");
    assert_eq!(report.at, stamp());
    assert_eq!(report.message, "failed at ~/p with token: [redacted]");
    assert_eq!(report.location.as_deref(), Some("~/src/main.rs:1:2"));
    assert_eq!(report.backtrace, "0: frame at ~/src/lib.rs");
    assert_eq!(report.thread.as_deref(), Some("main"));
    assert!(!report.unclean_exit);
    assert_eq!(report.log_tail.len(), TAIL_LINES);
    assert_eq!(report.log_tail[0], "line 51");
    assert_eq!(
        report.log_tail.last().map(String::as_str),
        Some("OPENAI_API_KEY=[redacted] in ~/x")
    );
}

/// A made-up Meta key, of no shape the redactor knows on its own.
const FAKE_KEY: &str = "MUSE-fake-7f3a9c2e1b";

#[test]
fn the_stored_key_is_read_off_the_ui_thread_and_never_reported() {
    let temp = tempfile::tempdir().unwrap();
    write_log(temp.path(), &[&format!("pasted {FAKE_KEY} here")]);
    let recorder = recorder(temp.path());
    // Before the key is read, only its shape could give it away.
    let early = recorder.unclean_report();
    assert_eq!(early.log_tail, [format!("pasted {FAKE_KEY} here")]);

    read_keys(
        &recorder.keys,
        Arc::new(|| vec![Secret::new(FAKE_KEY.to_string())]),
    );
    polywright_testkit::wait_until("the keys to be read", &mut || recorder.keys.get().is_some());
    let report = recorder.panic_report(&format!("Meta refused {FAKE_KEY}"), None, None, FAKE_KEY);
    assert_eq!(report.message, "Meta refused [redacted]");
    assert_eq!(report.backtrace, "[redacted]");
    assert_eq!(report.log_tail, ["pasted [redacted] here"]);
    assert_eq!(
        recorder.unclean_report().log_tail,
        ["pasted [redacted] here"]
    );
}

#[test]
fn an_unclean_exit_says_so_without_a_home_or_a_log() {
    let temp = tempfile::tempdir().unwrap();
    let mut recorder = recorder(temp.path());
    recorder.facts.home = None;
    recorder.log_file = None;
    let report = recorder.unclean_report();
    assert!(report.unclean_exit);
    assert_eq!(report.message, UNCLEAN_EXIT);
    assert!(report.backtrace.is_empty() && report.log_tail.is_empty());
    assert_eq!(report.thread, None);
}

#[test]
fn reports_with_the_same_id_are_both_kept() {
    let temp = tempfile::tempdir().unwrap();
    let recorder = recorder(temp.path());
    let report = recorder.unclean_report();
    let first = recorder.write(&report).unwrap();
    let second = recorder.write(&report).unwrap();
    let third = recorder.write(&report).unwrap();
    assert_eq!(first.file_name().unwrap(), "20270115T080000.123Z.json");
    assert_eq!(second.file_name().unwrap(), "20270115T080000.123Z-2.json");
    assert_eq!(third.file_name().unwrap(), "20270115T080000.123Z-3.json");
    let ids: Vec<String> = list(&recorder.dir).into_iter().map(|r| r.id).collect();
    assert_eq!(ids.len(), 3);
    assert!(ids.contains(&"20270115T080000.123Z-2".to_string()));
}

#[test]
fn a_report_that_cannot_be_written_is_an_error() {
    let temp = tempfile::tempdir().unwrap();
    let mut recorder = recorder(temp.path());
    fs::write(temp.path().join("file"), "").unwrap();
    recorder.dir = temp.path().join("file/crashes");
    assert!(recorder.write(&recorder.unclean_report()).is_err());
}

#[test]
fn the_tail_of_a_missing_log_is_empty() {
    assert!(log_tail(Path::new("/no/such/polywright.log"), 5).is_empty());
    let temp = tempfile::tempdir().unwrap();
    let log = temp.path().join("log");
    fs::write(&log, "a\nb\nc\n").unwrap();
    assert_eq!(log_tail(&log, 2), ["b", "c"]);
    assert_eq!(log_tail(&log, 9), ["a", "b", "c"]);
}

#[test]
fn a_session_name_is_its_start_and_process() {
    assert_eq!(session_name(stamp(), 42), "20270115T080000.123Z-42");
}

#[test]
fn a_clean_exit_removes_the_marker_and_the_next_launch_finds_nothing() {
    let temp = tempfile::tempdir().unwrap();
    let recorder = recorder(temp.path());
    let (session, found) = Session::begin(&recorder, "one").unwrap();
    assert_eq!(found, 0);
    assert!(session.marker().exists());
    let crashed = session.marker().with_extension(CRASHED_EXTENSION);
    fs::write(&crashed, "").unwrap();
    let marker = session.marker().to_path_buf();
    drop(session);
    assert!(!marker.exists() && !crashed.exists());
    let (_next, found) = Session::begin(&recorder, "two").unwrap();
    assert_eq!(found, 0);
    assert!(list(&recorder.dir).is_empty());
}

#[test]
fn a_marker_nobody_holds_is_an_unclean_exit_unless_its_panic_was_reported() {
    let temp = tempfile::tempdir().unwrap();
    write_log(temp.path(), &["before the end"]);
    let recorder = recorder(temp.path());
    let sessions = recorder.dir.join(SESSIONS_DIR);
    fs::create_dir_all(&sessions).unwrap();
    // Killed: its marker stayed behind.
    fs::write(sessions.join("killed.session"), "1").unwrap();
    // Panicked: the hook reported it, and marked it.
    fs::write(sessions.join("panicked.session"), "2").unwrap();
    fs::write(sessions.join("panicked.crashed"), "").unwrap();
    // Not a marker at all.
    fs::create_dir(sessions.join("odd.session")).unwrap();
    // Still running: another window holds its lock.
    let running = sessions.join("running.session");
    let holder = File::create(&running).unwrap();
    holder.lock().unwrap();

    let found = sweep(&recorder).unwrap();
    assert_eq!(found, 1);
    let reports = list(&recorder.dir);
    assert_eq!(reports.len(), 1);
    assert!(reports[0].unclean_exit);
    assert_eq!(reports[0].log_tail, ["before the end"]);
    assert!(!sessions.join("killed.session").exists());
    assert!(!sessions.join("panicked.session").exists());
    assert!(!sessions.join("panicked.crashed").exists());
    assert!(running.exists(), "a running window's marker is left alone");
    drop(holder);
}

#[test]
fn a_session_cannot_begin_where_nothing_can_be_written() {
    let temp = tempfile::tempdir().unwrap();
    let mut recorder = recorder(temp.path());
    fs::write(temp.path().join("file"), "").unwrap();
    recorder.dir = temp.path().join("file/crashes");
    assert!(Session::begin(&recorder, "x").is_err());

    // A folder where this session's marker goes is not a marker to take.
    let recorder = self::recorder(temp.path());
    fs::create_dir_all(recorder.dir.join(SESSIONS_DIR).join("y.session")).unwrap();
    assert!(Session::begin(&recorder, "y").is_err());
}

#[test]
fn reports_are_listed_newest_first_and_bad_files_are_skipped() {
    let temp = tempfile::tempdir().unwrap();
    let mut recorder = recorder(temp.path());
    let old = recorder.write(&recorder.unclean_report()).unwrap();
    recorder.now = later;
    recorder.write(&recorder.unclean_report()).unwrap();
    fs::write(recorder.dir.join("broken.json"), "{").unwrap();
    fs::create_dir(recorder.dir.join("folder.json")).unwrap();
    fs::write(recorder.dir.join("notes.txt"), "").unwrap();
    let ids: Vec<String> = list(&recorder.dir).into_iter().map(|r| r.id).collect();
    assert_eq!(ids, ["20270115T080140.000Z", "20270115T080000.123Z"]);
    assert!(old.exists());
    assert!(list(&temp.path().join("nowhere")).is_empty());
}

#[test]
fn dismissed_reports_are_no_longer_offered_but_are_kept() {
    let temp = tempfile::tempdir().unwrap();
    let mut recorder = recorder(temp.path());
    recorder.write(&recorder.unclean_report()).unwrap();
    recorder.now = later;
    recorder.write(&recorder.unclean_report()).unwrap();
    assert_eq!(undismissed(&recorder.dir).len(), 2);
    dismiss(&recorder.dir, "20270115T080140.000Z").unwrap();
    dismiss(&recorder.dir, "20270115T080140.000Z").unwrap();
    assert_eq!(dismissed(&recorder.dir), ["20270115T080140.000Z"]);
    let left: Vec<String> = undismissed(&recorder.dir)
        .into_iter()
        .map(|r| r.id)
        .collect();
    assert_eq!(left, ["20270115T080000.123Z"]);
    assert_eq!(list(&recorder.dir).len(), 2);
}

#[test]
fn a_dismissal_that_cannot_be_saved_is_an_error() {
    let temp = tempfile::tempdir().unwrap();
    fs::write(temp.path().join("file"), "").unwrap();
    assert!(dismiss(&temp.path().join("file/crashes"), "x").is_err());
}

#[test]
fn a_report_id_never_leaves_the_folder() {
    assert!(is_report_id("20270115T080000.123Z-2"));
    for bad in ["", ".hidden", "../x", "a/b", "a\\b", "a b"] {
        assert!(!is_report_id(bad), "{bad:?}");
    }
}
