//! A check stage's request for a made file, answered by the service from
//! the run alone, or refused as nothing the run made.

use std::time::Duration;

use chrono::Utc;
use polywright_backend::BackendError;
use polywright_core::task::{TaskDisposition, TaskRecord, TaskStatus};

use super::*;
use crate::readers::Desk;
use crate::tests::support::*;
use crate::tests::wrong_files::wav;
use polywright_testkit::wait_until;

/// A run's part by its sha256, a file by its bare name, nothing else.
#[test]
fn a_made_entry_is_a_sha256_or_a_bare_name_never_a_path() {
    let sha = "AB".repeat(32);
    assert_eq!(
        run_file(&sha),
        Some(RunFile::Blob(sha.to_ascii_lowercase()))
    );
    assert_eq!(
        run_file("track-1.wav"),
        Some(RunFile::Artifact("track-1.wav".to_owned()))
    );
    for not_made in [
        "",
        ".",
        "..",
        "made/track.wav",
        "..\\track.wav",
        &"x".repeat(256),
    ] {
        assert_eq!(run_file(not_made), None, "{not_made:?}");
    }
}

#[test]
fn a_request_waits_for_its_answer_and_reads_the_file_or_the_refusal() {
    let staged = tempfile::tempdir().unwrap();
    let dir = staged.path();
    let short = Duration::from_millis(1);
    // A path is refused without asking.
    let refused = ask(dir, "made/x.wav", short, short).unwrap_err();
    assert!(refused.contains(NOT_MADE), "{refused}");
    assert!(requests(dir).is_empty());
    // One not answered in time is no answer: the request stays for the
    // service, and a retry reads the file once it comes.
    let late = ask(dir, "track.wav", Duration::ZERO, short).unwrap_err();
    assert_eq!(late, "\"track.wav\" wasn't fetched in time");
    assert_eq!(requests(dir).len(), 1, "the request stays");
    let answer = MadeAnswer {
        made: "track.wav".to_owned(),
        error: None,
    };
    write_answer(dir, &request_id("track.wav"), &answer, Some(&wav(0.5)));
    assert_eq!(ask(dir, "track.wav", short, short).unwrap(), wav(0.5));
    assert!(requests(dir).is_empty(), "the request is answered");
    // An answer with a file reads it; one with an error is the error; one
    // whose file is gone says so.
    let id = request_id("one.wav");
    let answer = MadeAnswer {
        made: "one.wav".to_owned(),
        error: None,
    };
    write_answer(dir, &id, &answer, Some(&wav(1.0)));
    assert_eq!(ask(dir, "one.wav", short, short).unwrap(), wav(1.0));
    std::fs::remove_file(desk_file(dir, &id, "blob")).unwrap();
    let gone = ask(dir, "one.wav", short, short).unwrap_err();
    assert!(gone.starts_with("the made file couldn't be read"), "{gone}");
    let refused = MadeAnswer {
        made: "two.wav".to_owned(),
        error: Some(format!("\"two.wav\" is {NOT_MADE}")),
    };
    write_answer(dir, &request_id("two.wav"), &refused, None);
    assert_eq!(
        ask(dir, "two.wav", short, short).unwrap_err(),
        refused.error.unwrap()
    );
    // Asked where nothing can be written, it says so.
    let file = tempfile::NamedTempFile::new().unwrap();
    let blocked = ask(file.path(), "three.wav", short, short).unwrap_err();
    assert!(
        blocked.starts_with("the made file couldn't be asked for"),
        "{blocked}"
    );
    write_answer(file.path(), "x", &answer, None);
}

#[test]
fn the_requests_are_those_not_answered_yet_in_order() {
    let staged = tempfile::tempdir().unwrap();
    let dir = staged.path();
    std::fs::create_dir_all(dir.join(MADE_DIR)).unwrap();
    for (id, made) in [("b", "two.wav"), ("a", "one.wav")] {
        let text = serde_json::to_string(&MadeRequest {
            made: made.to_owned(),
        })
        .unwrap();
        std::fs::write(desk_file(dir, id, "request.json"), text).unwrap();
    }
    std::fs::write(desk_file(dir, "c", "request.json"), "nope").unwrap();
    std::fs::create_dir(desk_file(dir, "d", "request.json")).unwrap();
    let asked: Vec<String> = requests(dir)
        .into_iter()
        .map(|(_, request)| request.made)
        .collect();
    assert_eq!(asked, ["one.wav", "two.wav"]);
    let answered = MadeAnswer {
        made: "one.wav".to_owned(),
        error: None,
    };
    write_answer(dir, "a", &answered, Some(b"x"));
    assert_eq!(requests(dir).len(), 1);
}

/// A live task `id` in `unit`'s state, its run accepted as `run`.
fn live(unit: &Unit, id: &str, run: Option<&str>) -> TaskId {
    let task = TaskId(id.to_owned());
    let record = TaskRecord {
        id: task.clone(),
        conversation: None,
        specialist: "composer".to_owned(),
        title: "Compose".to_owned(),
        instructions: String::new(),
        constraints: Vec::new(),
        workdir: std::path::PathBuf::new(),
        branch: None,
        base: None,
        created_at: Utc::now(),
        status: TaskStatus::Running { stage: None },
        run_id: run.map(str::to_owned),
        result: None,
        disposition: TaskDisposition::Pending,
        sub_agents: 0,
        auto_approved: Vec::new(),
        landing: None,
        resolves: None,
        ambiguous: false,
        runs_as: None,
        inputs: Default::default(),
        refused: Default::default(),
        never_launched: false,
    };
    unit.service.state().tasks.insert(
        task.clone(),
        crate::tasks::LiveTask {
            record,
            activity: polywright_core::ActivityId(1),
            caller: None,
            scout: None,
            filing: false,
            interactions: std::collections::BTreeMap::new(),
            doing: Default::default(),
            stopping: false,
            accepts: None,
            blueprint: None,
            waiting: None,
            resolving: false,
            confirmed: Vec::new(),
            retry: crate::retired::Retry::Never,
        },
    );
    task
}

/// Leave a request for `made` in `task`'s desk at `root`; the desk's folder.
fn asked(root: &Path, task: &TaskId, made: &str) -> PathBuf {
    let staged = StagedRun::new(root, &task.0);
    let dir = staged.dir().to_path_buf();
    std::fs::create_dir_all(dir.join(MADE_DIR)).unwrap();
    let text = serde_json::to_string(&MadeRequest {
        made: made.to_owned(),
    })
    .unwrap();
    std::fs::write(desk_file(&dir, &request_id(made), "request.json"), text).unwrap();
    dir
}

#[test]
fn the_service_fetches_a_made_file_from_the_run_alone() {
    let unit = Rig::new(Vec::new()).unit();
    let root = unit.service.project.root.clone();
    // A task whose run isn't accepted yet keeps its request.
    let waiting = live(&unit, "task_w", None);
    let dir = asked(&root, &waiting, "one.wav");
    unit.service.answer_made(&waiting);
    assert_eq!(requests(&dir).len(), 1);
    // A sha256 is fetched as a part, a name as a file, both from the run;
    // one the run doesn't have is nothing it made; a fetch that fails says
    // why. The backend's replies, in that order (its last one stays).
    let task = live(&unit, "task_1", Some("run_1"));
    unit.rig.backend.inner.on_run_file(Ok(wav(1.0)));
    unit.rig.backend.inner.on_run_file(Ok(wav(2.0)));
    unit.rig
        .backend
        .inner
        .on_run_file(Err(BackendError::NotFound("no such part".to_owned())));
    unit.rig
        .backend
        .inner
        .on_run_file(Err(BackendError::Unavailable("gone".to_owned())));
    let sha = "ab".repeat(32);
    let dir = asked(&root, &task, &sha);
    unit.service.answer_made(&task);
    assert_eq!(
        ask(&dir, &sha, Duration::ZERO, Duration::ZERO),
        Ok(wav(1.0))
    );
    asked(&root, &task, "one.wav");
    unit.service.answer_made(&task);
    assert_eq!(
        ask(&dir, "one.wav", Duration::ZERO, Duration::ZERO),
        Ok(wav(2.0))
    );
    asked(&root, &task, "ghost.wav");
    unit.service.answer_made(&task);
    let ghost = ask(&dir, "ghost.wav", Duration::ZERO, Duration::ZERO).unwrap_err();
    assert_eq!(ghost, format!("\"ghost.wav\" is {NOT_MADE}"));
    asked(&root, &task, "lost.wav");
    unit.service.answer_made(&task);
    let lost = ask(&dir, "lost.wav", Duration::ZERO, Duration::ZERO).unwrap_err();
    assert!(lost.starts_with("PolyWright couldn't fetch it"), "{lost}");
    // Every fetch went through the run's own id; a request naming a path
    // is left alone (the tool never writes one).
    let calls = unit.rig.backend.inner.calls();
    let runs: Vec<&str> = calls
        .iter()
        .filter_map(|call| match call {
            polywright_backend::fake::FakeBackendCall::RunFile { run_id, .. } => Some(run_id),
            _ => None,
        })
        .map(String::as_str)
        .collect();
    assert_eq!(runs, ["run_1"; 4]);
    asked(&root, &task, "made/x.wav");
    unit.service.answer_made(&task);
    assert_eq!(requests(&dir).len(), 1);
}

#[test]
fn the_desk_is_read_while_the_task_runs_and_let_go_after() {
    let unit = Rig::new(Vec::new()).unit();
    unit.service.made_poll_ms.store(5, Ordering::SeqCst);
    let root = unit.service.project.root.clone();
    let task = live(&unit, "task_p", Some("run_p"));
    let dir = asked(&root, &task, "one.wav");
    unit.rig.backend.inner.on_run_file(Ok(wav(1.0)));
    unit.service.poll_made(&task);
    // Asked twice, it still has the one reader; a task that is not live
    // gets none.
    let reader = |unit: &Unit| unit.service.state().readers[&task][&Desk::Made].id();
    let first = reader(&unit);
    unit.service.poll_made(&task);
    assert_eq!(reader(&unit), first);
    let gone = TaskId("gone".to_owned());
    unit.service.poll_made(&gone);
    assert!(!unit.service.state().readers.contains_key(&gone));
    wait_until("the made file's answer", &mut || {
        read_answer(&dir, &request_id("one.wav")).is_some()
    });
    // Taken out of the live tasks, as when it ends, its reader stops at
    // once; once the read under way, if any, is done, nothing reads the
    // desk.
    {
        let mut state = unit.service.state();
        state.tasks.remove(&task);
        crate::readers::stop_readers(&mut state, &task);
        assert!(!state.readers.contains_key(&task));
    }
    unit.events();
    asked(&root, &task, "two.wav");
    assert_eq!(requests(&dir).len(), 1, "a task that ended is read no more");
}
