//! A check stage's request for a made file, answered by the service from
//! the run alone, or refused as nothing the run made.

use std::time::Duration;

use polywright_backend::BackendError;
use polywright_core::clock::Timestamp;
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

/// What the service answered for `made` in the desk at `dir`: the file,
/// or the words that say why not.
fn served(dir: &Path, made: &str) -> Result<Vec<u8>, String> {
    let id = request_id(made);
    let answer = read_answer(dir, &id).expect("the service answered");
    match answer.error {
        Some(error) => Err(error),
        None => Ok(std::fs::read(desk_file(dir, &id, "blob")).unwrap()),
    }
}

/// Answer the request for `made` in `dir` as the service would: the file
/// when there is one, else `error`.
fn answer(dir: &Path, made: &str, bytes: Option<&[u8]>, error: Option<&str>) {
    let answer = MadeAnswer {
        made: made.to_owned(),
        error: error.map(str::to_owned),
    };
    write_answer(dir, &request_id(made), &answer, bytes);
}

#[test]
fn a_request_waits_for_its_answer_and_reads_the_file_or_the_refusal() {
    let staged = tempfile::tempdir().unwrap();
    let dir = staged.path();
    let short = Duration::from_millis(1);
    let sha = "ab".repeat(32);
    // A path is refused without asking.
    let refused = ask(dir, "made/x.wav", short, short).unwrap_err();
    assert!(refused.contains(NOT_MADE), "{refused}");
    assert!(requests(dir).is_empty());
    // One not answered in time is no answer: the request stays for the
    // service, and a retry reads the file once it comes.
    let late = ask(dir, &sha, Duration::ZERO, short).unwrap_err();
    assert_eq!(late, format!("{sha:?} wasn't fetched in time"));
    assert_eq!(requests(dir).len(), 1, "the request stays");
    answer(dir, &sha, Some(&wav(0.5)), None);
    assert_eq!(ask(dir, &sha, short, short).unwrap(), wav(0.5));
    assert!(requests(dir).is_empty(), "the request is answered");
    // A file asked for by its sha256 can't change: it is kept, and asked
    // again reads it without another request.
    assert_eq!(ask(dir, &sha, short, short).unwrap(), wav(0.5));
    assert!(requests(dir).is_empty(), "nothing is asked again");
    // A refusal of a sha256 is not kept: asked again, it is asked anew.
    let gone = "cd".repeat(32);
    answer(dir, &gone, None, Some("not made yet"));
    assert!(ask(dir, &gone, Duration::ZERO, short).is_err());
    assert_eq!(requests(dir).len(), 1, "a refusal is asked anew");
    assert!(read_answer(dir, &request_id(&gone)).is_none());
    // A name's answer is not kept either, a file or a refusal: a name can
    // come to mean a newer part.
    for (name, kept) in [("one.wav", Some(wav(1.0))), ("two.wav", None)] {
        answer(
            dir,
            name,
            kept.as_deref(),
            kept.is_none().then_some("not made yet"),
        );
        let again = ask(dir, name, Duration::ZERO, short).unwrap_err();
        assert!(again.ends_with("wasn't fetched in time"), "{again}");
        let id = request_id(name);
        assert!(read_answer(dir, &id).is_none(), "{name} was cleared");
        assert!(!desk_file(dir, &id, "blob").exists(), "{name}'s file");
    }
    // The answer the service then gives is the one read.
    crate::tests::support::serve_when_asked(dir.to_path_buf(), "one.wav", Some(wav(2.0)), None);
    let wait = Duration::from_secs(10);
    assert_eq!(ask(dir, "one.wav", wait, short).unwrap(), wav(2.0));
    // An answer whose file is gone says so; a refusal is the refusal.
    let id = request_id(&sha);
    std::fs::remove_file(desk_file(dir, &id, "blob")).unwrap();
    let missing = ask(dir, &sha, short, short).unwrap_err();
    assert!(
        missing.starts_with("the made file couldn't be read"),
        "{missing}"
    );
    // Asked where nothing can be written, it says so.
    let file = tempfile::NamedTempFile::new().unwrap();
    let blocked = ask(file.path(), "three.wav", short, short).unwrap_err();
    assert!(
        blocked.starts_with("the made file couldn't be asked for"),
        "{blocked}"
    );
    write_answer(
        file.path(),
        "x",
        &MadeAnswer {
            made: String::new(),
            error: None,
        },
        None,
    );
}

#[test]
fn a_request_already_left_is_waited_for_not_asked_again() {
    let staged = tempfile::tempdir().unwrap();
    let dir = staged.path();
    let short = Duration::from_millis(1);
    let name = "one.wav";
    // Asking after a refusal came in clears it and asks anew.
    post(dir, name).unwrap();
    answer(dir, name, None, Some("not made yet"));
    assert!(ask(dir, name, Duration::ZERO, short).is_err());
    assert!(read_answer(dir, &request_id(name)).is_none());
    assert_eq!(requests(dir).len(), 1, "asked anew");
    // Waiting reads the refusal and leaves no request.
    answer(dir, name, None, Some("not made yet"));
    let said = wait_answer(dir, name, Duration::ZERO, short).unwrap_err();
    assert_eq!(said, "not made yet");
    assert!(requests(dir).is_empty());
    // Or the file, and nothing is cleared.
    answer(dir, name, Some(&wav(0.5)), None);
    assert_eq!(wait_answer(dir, name, short, short).unwrap(), wav(0.5));
    assert!(read_answer(dir, &request_id(name)).is_some());
    // No answer in time is said so; a path is refused.
    let late = wait_answer(dir, "two.wav", Duration::ZERO, short).unwrap_err();
    assert_eq!(late, "\"two.wav\" wasn't fetched in time");
    let path = wait_answer(dir, "made/x.wav", short, short).unwrap_err();
    assert!(path.contains(NOT_MADE), "{path}");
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
        created_at: Timestamp::now(),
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
            asked: false,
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
    assert_eq!(served(&dir, &sha), Ok(wav(1.0)));
    asked(&root, &task, "one.wav");
    unit.service.answer_made(&task);
    assert_eq!(served(&dir, "one.wav"), Ok(wav(2.0)));
    asked(&root, &task, "ghost.wav");
    unit.service.answer_made(&task);
    let ghost = served(&dir, "ghost.wav").unwrap_err();
    assert_eq!(ghost, format!("\"ghost.wav\" is {NOT_MADE}"));
    asked(&root, &task, "lost.wav");
    unit.service.answer_made(&task);
    let lost = served(&dir, "lost.wav").unwrap_err();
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

/// A stored part named `name` under `sha`.
fn part(sha: &str, name: Option<&str>) -> polywright_backend::RunPart {
    polywright_backend::RunPart {
        sha256: sha.to_owned(),
        name: name.map(str::to_owned),
        mime_type: "audio/mpeg".to_owned(),
    }
}

/// The calls of `unit`'s backend to `run_parts`, and its files fetched.
fn calls_of(unit: &Unit) -> (usize, Vec<RunFile>) {
    let mut listings = 0;
    let mut files = Vec::new();
    for call in unit.rig.backend.inner.calls() {
        match call {
            polywright_backend::fake::FakeBackendCall::RunParts(_) => listings += 1,
            polywright_backend::fake::FakeBackendCall::RunFile { file, .. } => files.push(file),
            _ => {}
        }
    }
    (listings, files)
}

#[test]
fn a_name_is_resolved_by_its_listing_or_by_its_stand_in() {
    let sha = format!("fb14b1a713c8{}", "0".repeat(52));
    let other = "ab".repeat(32);
    let parts = [part(&other, Some("hero.png")), part(&sha, None)];
    assert_eq!(resolve(&parts, "hero.png"), Some(other.clone()));
    assert_eq!(resolve(&parts, "audio-fb14b1a713c8.mp3"), Some(sha.clone()));
    assert_eq!(resolve(&parts, "AUDIO-FB14B1A713C8"), Some(sha.clone()));
    // Leviath's own name for a part with none is its short hash alone.
    assert_eq!(resolve(&parts, "fb14b1a713c8.mp3"), Some(sha.clone()));
    for none in [
        "ghost.wav",
        "audio-fb14b1a713c9.mp3",
        "audio-fb14b1.mp3",
        "audio-zzzzzzzzzzzz.mp3",
        "audiofb14b1a713c8.mp3",
        "audio_fb14b1a713c8.mp3",
    ] {
        assert_eq!(resolve(&parts, none), None, "{none}");
    }
    // A file made again under a name is the newer take, the last listed.
    let newer = "cd".repeat(32);
    let again = [
        part(&other, Some("take.mp3")),
        part(&sha, Some("other.mp3")),
        part(&newer, Some("take.mp3")),
    ];
    assert_eq!(resolve(&again, "take.mp3"), Some(newer));
}

#[test]
fn a_refusal_names_what_the_run_holds_up_to_a_cap() {
    assert_eq!(not_made("x.wav", &[]), format!("\"x.wav\" is {NOT_MADE}"));
    // A part with no name is listed by its short form and type, so the
    // hint can be used; a name made twice is listed once.
    let sha = format!("FB14B1A713C8{}", "0".repeat(52));
    let nameless = [
        part(&sha, None),
        part("a", Some("one.wav")),
        part("b", Some("one.wav")),
    ];
    assert_eq!(
        not_made("x.wav", &nameless),
        format!("\"x.wav\" is {NOT_MADE}; it holds fb14b1a713c8 (audio/mpeg), \"one.wav\"")
    );
    let many: Vec<_> = (0..14)
        .map(|n| part("c", Some(&format!("n{n}.wav"))))
        .collect();
    let refusal = not_made("x.wav", &many);
    assert!(refusal.contains("\"n11.wav\""), "{refusal}");
    assert!(!refusal.contains("\"n12.wav\""), "{refusal}");
    assert!(refusal.ends_with(" and 2 more"), "{refusal}");
}

#[test]
fn a_made_name_is_fetched_mid_run_through_the_runs_listing_read_once() {
    let unit = Rig::new(Vec::new()).unit();
    let root = unit.service.project.root.clone();
    let task = live(&unit, "task_m", Some("run_m"));
    let sha = format!("fb14b1a713c8{}", "0".repeat(52));
    let backend = &unit.rig.backend.inner;
    // The listing knows the part, by name or only by its stand-in; the
    // artifact route is never needed, and the listing is read once for
    // the pass's three requests, the sha256 asked among them.
    backend.on_run_parts(Ok(vec![part(&sha, Some("take.mp3"))]));
    for _ in 0..3 {
        backend.on_run_file(Ok(wav(1.0)));
    }
    backend.on_run_file(Err(BackendError::NotFound("none".to_owned())));
    let dir = asked(&root, &task, "take.mp3");
    asked(&root, &task, "audio-fb14b1a713c8.mp3");
    asked(&root, &task, &sha);
    unit.service.answer_made(&task);
    assert_eq!(served(&dir, "take.mp3"), Ok(wav(1.0)));
    assert_eq!(served(&dir, "audio-fb14b1a713c8.mp3"), Ok(wav(1.0)));
    assert_eq!(served(&dir, &sha), Ok(wav(1.0)));
    let (listings, files) = calls_of(&unit);
    assert_eq!(listings, 1, "the listing is read once per pass");
    assert_eq!(files, vec![RunFile::Blob(sha); 3]);
    // The next pass reads it afresh; a name it doesn't know falls back to
    // the file route, and when that refuses too the answer says what the
    // run holds.
    asked(&root, &task, "ghost.mp3");
    unit.service.answer_made(&task);
    assert_eq!(calls_of(&unit).0, 2);
    assert_eq!(
        served(&dir, "ghost.mp3"),
        Err(format!(
            "\"ghost.mp3\" is {NOT_MADE}; it holds \"take.mp3\""
        ))
    );
}

#[test]
fn a_listing_that_cannot_be_read_is_never_answered_as_not_made() {
    let unit = Rig::new(Vec::new()).unit();
    let root = unit.service.project.root.clone();
    let task = live(&unit, "task_l", Some("run_l"));
    let backend = &unit.rig.backend.inner;
    backend.on_run_parts(Err(BackendError::Unavailable("down".to_owned())));
    // A finished run's file is still fetched by its name; one the file
    // route doesn't have says the listing couldn't be read.
    backend.on_run_file(Ok(wav(2.0)));
    backend.on_run_file(Err(BackendError::NotFound("none".to_owned())));
    let dir = asked(&root, &task, "done.mp3");
    asked(&root, &task, "later.mp3");
    unit.service.answer_made(&task);
    let mut answers = [served(&dir, "done.mp3"), served(&dir, "later.mp3")];
    answers.sort_by_key(Result::is_ok);
    let [Err(words), Ok(bytes)] = answers else {
        panic!("{answers:?}");
    };
    assert_eq!(bytes, wav(2.0));
    assert!(
        words.contains("couldn't read what the run holds"),
        "{words}"
    );
    assert!(words.contains("down"), "{words}");
    assert!(!words.contains(NOT_MADE), "{words}");
    assert_eq!(calls_of(&unit).0, 1, "a failed listing is read once too");
}

#[test]
fn the_backends_own_words_for_a_missing_file_never_reach_the_agent() {
    let unit = Rig::new(Vec::new()).unit();
    let root = unit.service.project.root.clone();
    let task = live(&unit, "task_r", Some("run_r"));
    let backend = &unit.rig.backend.inner;
    let sha = "ab".repeat(32);
    backend.on_run_parts(Ok(vec![part(&sha, Some("take.mp3"))]));
    backend.on_run_file(Err(BackendError::NotFound("RAW 404 body".to_owned())));
    // The sha256 asked for, and the name that resolves to one: both gone.
    let dir = asked(&root, &task, &"cd".repeat(32));
    asked(&root, &task, "take.mp3");
    unit.service.answer_made(&task);
    let cd = "cd".repeat(32);
    assert_eq!(served(&dir, &cd), Err(format!("{cd:?} is {NOT_MADE}")));
    let name = served(&dir, "take.mp3").unwrap_err();
    assert_eq!(
        name,
        format!("\"take.mp3\" is {NOT_MADE}; it holds \"take.mp3\"")
    );
}
