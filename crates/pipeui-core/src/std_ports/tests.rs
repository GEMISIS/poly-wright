//! std-ports tests, on real temporary folders and real child processes
//! (this test binary, re-run as [`child`]).

use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use serde_json::json;

use super::*;
use crate::engine::RunId;
use crate::host::{
    Approval, ApprovalRequest, CommandCategory, CommandRunner, OutStream, ResolvedCommand,
    StateKey, StateStore, Storage, StreamEvent,
};

/// A new empty folder, removed when dropped.
struct Temp(PathBuf);

impl Temp {
    /// A fresh folder.
    fn new() -> Self {
        static COUNT: AtomicUsize = AtomicUsize::new(0);
        let n = COUNT.fetch_add(1, Ordering::SeqCst);
        let dir = std::env::temp_dir().join(format!("pipeui-std-{}-{n}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }

    /// A path inside it.
    fn at(&self, path: &str) -> PathBuf {
        self.0.join(path)
    }

    /// Put `text` at `path`, creating folders.
    fn put(&self, path: &str, text: &str) {
        let at = self.at(path);
        fs::create_dir_all(at.parent().unwrap()).unwrap();
        fs::write(at, text).unwrap();
    }
}

impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// A project path.
fn path(text: &str) -> ProjectPath {
    ProjectPath::new(text).unwrap()
}

#[test]
fn io_errors_map_to_port_errors() {
    let cases = [
        (io::ErrorKind::NotFound, PortErrorKind::NotFound),
        (io::ErrorKind::PermissionDenied, PortErrorKind::Denied),
        (io::ErrorKind::Other, PortErrorKind::Io),
    ];
    for (kind, want) in cases {
        assert_eq!(port_error(&io::Error::new(kind, "x")).kind, want);
    }
}

#[test]
fn files_are_read_written_atomically_against_a_base_and_listed() {
    let temp = Temp::new();
    let files = StdFs::new(&temp.0);
    assert_eq!(files.read(&path("a.json")), Ok(None));
    let hash = files
        .write(&path("dir/a.json"), b"{}", Base::Absent)
        .unwrap();
    assert_eq!(hash, ContentHash::of(b"{}"));
    assert_eq!(
        files.read(&path("dir/a.json")).unwrap().as_deref(),
        Some(&b"{}"[..])
    );
    // A stale base is a conflict, and nothing is written.
    let stale = files.write(&path("dir/a.json"), b"[]", Base::Hash(ContentHash(1)));
    assert_eq!(
        stale,
        Err(WriteError::Conflict {
            current: Some(hash)
        })
    );
    assert_eq!(
        files.write(&path("dir/a.json"), b"x", Base::Absent),
        Err(WriteError::Conflict {
            current: Some(hash)
        })
    );
    files
        .write(&path("dir/a.json"), b"[1]", Base::Hash(hash))
        .unwrap();
    files.write(&path("dir/a.json"), b"[2]", Base::Any).unwrap();
    // No temporary files are left behind.
    let names: Vec<_> = fs::read_dir(temp.at("dir"))
        .unwrap()
        .flatten()
        .map(|e| e.file_name())
        .collect();
    assert_eq!(names, vec![OsStr::new("a.json").to_owned()]);
    temp.put("dir/b.md", "# b");
    temp.put(".git/config", "x");
    temp.put("node_modules/m/index.js", "x");
    let listed = files.list(&["**".to_owned()]).unwrap();
    let paths: Vec<_> = listed.iter().map(|f| f.path.as_str()).collect();
    assert_eq!(paths, vec!["dir/a.json", "dir/b.md"]);
    assert_eq!(listed[1].mime.as_deref(), Some("text/markdown"));
    assert_eq!(listed[1].size, Some(3));
    assert!(listed[1].modified_ms.is_some());
    assert_eq!(files.list(&["*.md".to_owned()]).unwrap(), vec![]);
}

#[test]
fn file_failures_are_port_errors() {
    let temp = Temp::new();
    temp.put("file", "x");
    let files = StdFs::new(&temp.0);
    // A folder can't be read as a file.
    fs::create_dir_all(temp.at("folder")).unwrap();
    assert_ne!(
        files.read(&path("folder")).unwrap_err().kind,
        PortErrorKind::NotFound
    );
    assert!(matches!(
        files.write(&path("folder"), b"x", Base::Any),
        Err(WriteError::Port(_))
    ));
    // A file where a folder should be.
    assert!(matches!(
        files.write(&path("file/a.txt"), b"x", Base::Any),
        Err(WriteError::Port(_))
    ));
    let missing = StdFs::new(temp.at("missing"));
    assert_eq!(
        missing.list(&["**".to_owned()]).unwrap_err().kind,
        PortErrorKind::NotFound
    );
}

#[test]
fn the_polling_watcher_reports_creations_changes_and_removals() {
    let temp = Temp::new();
    temp.put("src/a.js", "1");
    temp.put("src/gone.js", "1");
    let watcher = PollingWatcher::new(&temp.0, Duration::from_millis(5));
    let (tx, rx) = crossbeam_channel::unbounded();
    let sink: ChangeSink = Arc::new(move |changes| {
        let _ = tx.send(changes);
    });
    let watch = watcher.watch(&["src/**".to_owned()], sink).unwrap();
    temp.put("src/a.js", "2");
    temp.put("src/b.js", "1");
    temp.put("src/bad\\name.js", "1");
    fs::remove_file(temp.at("src/gone.js")).unwrap();
    temp.put("other/c.js", "1");
    let mut seen = Vec::new();
    while seen.len() < 3 {
        seen.extend(rx.recv_timeout(Duration::from_secs(5)).unwrap());
    }
    seen.sort_by(|a, b| a.path.cmp(&b.path));
    assert_eq!(
        seen,
        vec![
            FileChange {
                path: path("src/a.js"),
                kind: ChangeKind::Modified
            },
            FileChange {
                path: path("src/b.js"),
                kind: ChangeKind::Created
            },
            FileChange {
                path: path("src/gone.js"),
                kind: ChangeKind::Removed
            },
        ]
    );
    watch.cancel();
    std::thread::sleep(Duration::from_millis(50));
    temp.put("src/d.js", "1");
    std::thread::sleep(Duration::from_millis(50));
    assert!(rx.try_recv().is_err());
}

#[test]
fn clocks_and_spawners_work() {
    let clock = SystemClock::default();
    assert!(clock.now_ms() < 1000);
    assert!(clock.wall_ms() > 1_600_000_000_000);
    let _ = SystemClock::new();
    let (tx, rx) = crossbeam_channel::bounded(1);
    ThreadSpawner.spawn("job", Box::new(move || tx.send(7).unwrap()));
    assert_eq!(rx.recv_timeout(Duration::from_secs(5)), Ok(7));
}

/// A state key.
fn key(key: &str, storage: Storage, attach: Option<&str>) -> StateKey {
    StateKey {
        panel: "deploy".to_owned(),
        key: key.to_owned(),
        attach: attach.map(path),
        storage,
    }
}

#[test]
fn state_is_kept_in_json_files() {
    let temp = Temp::new();
    let store = JsonStateStore::new(temp.at("state"), temp.at("project"));
    let local = key("history", Storage::Local, None);
    let shared = key("history", Storage::Shared, None);
    assert_eq!(store.load(&local), Ok(None));
    store.save(&local, &json!([1])).unwrap();
    store.save(&shared, &json!([2])).unwrap();
    assert_eq!(store.load(&local), Ok(Some(json!([1]))));
    assert_eq!(store.load(&shared), Ok(Some(json!([2]))));
    assert!(temp.at("state/local/state/deploy/history.json").exists());
    assert!(temp.at("state/shared/state/deploy/history.json").exists());
    store.remove(&local).unwrap();
    store.remove(&local).unwrap();
    assert_eq!(store.load(&local), Ok(None));
    // A value that isn't JSON.
    temp.put("state/local/state/deploy/bad.json", "{");
    let error = store.load(&key("bad", Storage::Local, None)).unwrap_err();
    assert_eq!(error.kind, PortErrorKind::Invalid);
    // Failures: a file where a folder should be, a folder where a file is.
    temp.put("blocked", "x");
    let blocked = JsonStateStore::new(temp.at("blocked"), temp.at("project"));
    assert!(blocked.save(&local, &json!(1)).is_err());
    fs::create_dir_all(temp.at("state/local/state/deploy/dir.json")).unwrap();
    assert!(store.remove(&key("dir", Storage::Local, None)).is_err());
    assert!(store.load(&key("dir", Storage::Local, None)).is_err());
}

#[test]
fn attached_state_follows_renames_and_orphans_are_listed() {
    let temp = Temp::new();
    temp.put("project/deploy.config.json", "{}");
    let store = JsonStateStore::new(temp.at("state"), temp.at("project"));
    let last = key("last", Storage::Local, Some("deploy.config.json"));
    let shared = key("notes", Storage::Shared, Some("deploy.config.json"));
    let nested = key("deep", Storage::Local, Some("infra/app.json"));
    store.save(&last, &json!({"stack": "Site"})).unwrap();
    store.save(&shared, &json!("n")).unwrap();
    store.save(&nested, &json!(1)).unwrap();
    store
        .save(
            &StateKey {
                panel: "other".to_owned(),
                ..nested.clone()
            },
            &json!(2),
        )
        .unwrap();
    temp.put("state/local/attached/infra/app.json.d/readme.txt", "x");
    assert!(
        temp.at("state/local/attached/deploy.config.json.d/deploy--last.json")
            .exists()
    );
    // The file exists, so only the nested one (whose file doesn't) is an orphan.
    assert_eq!(store.orphans("deploy"), Ok(vec![nested.clone()]));
    store
        .rename(&path("deploy.config.json"), &path("prod/deploy.json"))
        .unwrap();
    let moved = key("last", Storage::Local, Some("prod/deploy.json"));
    assert_eq!(store.load(&moved), Ok(Some(json!({"stack": "Site"}))));
    assert_eq!(store.load(&last), Ok(None));
    let moved_shared = key("notes", Storage::Shared, Some("prod/deploy.json"));
    assert_eq!(store.load(&moved_shared), Ok(Some(json!("n"))));
    // Renaming a file nothing is attached to moves nothing.
    store
        .rename(&path("none.json"), &path("other.json"))
        .unwrap();
    // The renamed file isn't in the project, so its values are orphans now.
    assert_eq!(
        store.orphans("deploy"),
        Ok(vec![nested, moved, moved_shared])
    );
    // A rename onto a path whose folder can't be made fails.
    temp.put("state/local/attached/blocked", "x");
    let error = store.rename(&path("prod/deploy.json"), &path("blocked/x.json"));
    assert!(error.is_err());
}

// ── Commands ─────────────────────────────────────────────────────────────────

/// Not a real test: the child process the runner tests start, by running
/// this test binary filtered to it. It does what `PIPEUI_CHILD` says.
#[test]
#[ignore = "a child process for the runner tests"]
fn child() {
    use std::io::Write;
    match std::env::var("PIPEUI_CHILD").as_deref() {
        Ok("echo") => {
            print!("hello");
            eprint!("oops");
            let _ = std::io::stdout().flush();
            std::process::exit(0);
        }
        Ok("env") => {
            print!("[{}]", std::env::var("GREETING").unwrap_or_default());
            let _ = std::io::stdout().flush();
            std::process::exit(0);
        }
        Ok("cwd") => {
            print!("[{}]", std::env::current_dir().unwrap().display());
            let _ = std::io::stdout().flush();
            std::process::exit(0);
        }
        Ok("fail") => std::process::exit(3),
        Ok("sleep") => loop {
            std::thread::sleep(Duration::from_millis(50));
        },
        _ => {}
    }
}

/// Starts this test binary as [`child`], with the program name in
/// `PIPEUI_CHILD`.
fn factory() -> CommandFactory {
    Arc::new(|program: &OsStr| {
        let mut command = Command::new(std::env::current_exe().unwrap());
        command.args([
            "std_ports::tests::child",
            "--exact",
            "--ignored",
            "--nocapture",
        ]);
        command.env("PIPEUI_CHILD", program);
        command
    })
}

/// A command running `argv`.
fn command(argv: &[&str], category: CommandCategory) -> ResolvedCommand {
    ResolvedCommand {
        panel: "p".to_owned(),
        node: "n".to_owned(),
        title: "t".to_owned(),
        argv: argv.iter().map(|a| (*a).to_owned()).collect(),
        cwd: None,
        env: Default::default(),
        category,
        timeout_ms: None,
        template: ContentHash(1),
    }
}

/// Run `command` on `runner`; its output and exit.
fn run(
    runner: &StdRunner,
    command: &ResolvedCommand,
    cancel: bool,
) -> (String, String, crate::wellknown::Exit) {
    let (tx, rx) = crossbeam_channel::unbounded();
    let sink: crate::host::StreamSink = Arc::new(move |event| {
        let _ = tx.send(event);
    });
    let handle = runner.spawn(RunId(1), command, sink).unwrap();
    if cancel {
        std::thread::sleep(Duration::from_millis(100));
        handle.cancel();
    }
    let (mut out, mut err) = (String::new(), String::new());
    loop {
        match rx.recv_timeout(Duration::from_secs(20)).unwrap() {
            StreamEvent::Output {
                stream: OutStream::Stdout,
                data,
            } => out += &String::from_utf8_lossy(&data),
            StreamEvent::Output {
                stream: OutStream::Stderr,
                data,
            } => err += &String::from_utf8_lossy(&data),
            StreamEvent::Exit(exit) => return (out, err, exit),
        }
    }
}

#[test]
fn commands_run_with_args_env_and_folder() {
    let temp = Temp::new();
    fs::create_dir_all(temp.at("sub")).unwrap();
    let runner = StdRunner::new(&temp.0, factory());
    let (out, err, exit) = run(
        &runner,
        &command(&["echo", "extra"], CommandCategory::Testing),
        false,
    );
    assert!(out.contains("hello"), "{out}");
    assert!(err.contains("oops"), "{err}");
    assert!(exit.success);
    assert_eq!(exit.code, Some(0));
    let mut env = command(&["env"], CommandCategory::Testing);
    env.env.insert("GREETING".to_owned(), "hi".to_owned());
    assert!(run(&runner, &env, false).0.contains("[hi]"));
    let mut cwd = command(&["cwd"], CommandCategory::Testing);
    cwd.cwd = Some(path("sub"));
    let (out, _, _) = run(&runner, &cwd, false);
    assert!(out.contains("sub]"), "{out}");
    let (_, _, exit) = run(
        &runner,
        &command(&["fail"], CommandCategory::Testing),
        false,
    );
    assert_eq!((exit.success, exit.code), (false, Some(3)));
}

#[test]
fn commands_are_cancelled_and_timed_out() {
    let temp = Temp::new();
    let runner = StdRunner::new(&temp.0, factory());
    let (_, _, exit) = run(&runner, &command(&["sleep"], CommandCategory::Build), true);
    assert!(
        exit.cancelled && !exit.success && !exit.timed_out,
        "{exit:?}"
    );
    let mut slow = command(&["sleep"], CommandCategory::Build);
    slow.timeout_ms = Some(200);
    let (_, _, exit) = run(&runner, &slow, false);
    assert!(
        exit.timed_out && !exit.success && !exit.cancelled,
        "{exit:?}"
    );
}

#[test]
fn spawn_failures_are_port_errors() {
    let temp = Temp::new();
    let missing: CommandFactory = Arc::new(|_: &OsStr| Command::new(Path::new("/no/such/program")));
    let runner = StdRunner::new(&temp.0, missing);
    let sink: crate::host::StreamSink = Arc::new(|_| {});
    let error = runner.spawn(
        RunId(1),
        &command(&["x"], CommandCategory::Build),
        sink.clone(),
    );
    assert_eq!(error.err().unwrap().kind, PortErrorKind::NotFound);
    let empty = runner.spawn(RunId(1), &command(&[], CommandCategory::Build), sink);
    assert_eq!(empty.err().unwrap().kind, PortErrorKind::Invalid);
}

#[test]
fn approvals_follow_the_policy() {
    let temp = Temp::new();
    let ask = StdRunner::new(&temp.0, factory());
    let request = |category| ApprovalRequest {
        run: RunId(1),
        command: command(&["x"], category),
    };
    assert_eq!(
        ask.approve(&request(CommandCategory::Testing)),
        Approval::Ask
    );
    assert_eq!(
        ask.approve(&request(CommandCategory::External)),
        Approval::Ask
    );
    ask.remember(&request(CommandCategory::Testing)).unwrap();
    assert_eq!(
        ask.approve(&request(CommandCategory::Testing)),
        Approval::Allow
    );
    let error = ask
        .remember(&request(CommandCategory::External))
        .unwrap_err();
    assert_eq!(error.kind, PortErrorKind::Denied);
    let allow = StdRunner::new(&temp.0, factory()).with_two_way(Approval::Allow);
    assert_eq!(
        allow.approve(&request(CommandCategory::Lint)),
        Approval::Allow
    );
    assert_eq!(
        allow.approve(&request(CommandCategory::Spending)),
        Approval::Ask
    );
}
