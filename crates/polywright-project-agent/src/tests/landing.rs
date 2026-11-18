//! Landing (contract §17.1), called on the service directly: a finished
//! task lands, a stopped one is thrown away, a failed one waits; conflicts
//! go to the resolver and only what it cannot settle to the user; undo,
//! History, the diff, git commits on request, and round 4's tasks.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::atomic::Ordering;

use polywright_backend::tools::{ConflictsResolved, FileResolved, Resolution};
use polywright_core::clock::Timestamp;
use polywright_core::landing::{Conflict, FileChange as Landed, Lander, Landing};
use polywright_core::settings::UserSettings;
use polywright_core::setup::BackendStatus;
use polywright_core::store::StateStore;
use polywright_core::task::{
    ChangedFile, ConflictChoice, FileChange, TaskDisposition, TaskRecord, TaskResult, TaskStatus,
};
use polywright_core::worker::with_details;
use polywright_core::{ActivityId, Event, Subject, TaskId};
use polywright_landing::merge;

use super::support::*;
use crate::land::{
    COULD_NOT_COMMIT, COULD_NOT_LAND, COULD_NOT_SETTLE, COULD_NOT_UNDO, NO_HISTORY, NO_WORKSPACE,
    NOTHING_TO_LAND, NOTHING_TO_UNDO, SETTLED, landing_outcome,
};
use crate::migrate::{migrated_notice, not_migrated};
use crate::resolve::{
    CONFLICT_RESOLVER, KEPT_CHANGING, NOT_ANSWERED, NOT_FINISHED, NOT_FOR_FILES, NOT_LANDED,
    NOT_STARTED, NOT_WRITTEN, STILL_MARKED, UNFENCED, recommended,
};
use crate::restart::{INTERRUPTED, KEEP_FAILED_DAYS};
use crate::tasks::{LiveTask, NO_DIFF, NOT_RUNNING, STOP_FAILED};

fn id(name: &str) -> TaskId {
    TaskId(name.to_string())
}

fn record(name: &str, status: TaskStatus) -> TaskRecord {
    TaskRecord {
        id: id(name),
        conversation: None,
        specialist: "coder".to_string(),
        title: format!("Task {name}"),
        instructions: "Do it".to_string(),
        constraints: Vec::new(),
        workdir: PathBuf::from(format!("/w/{name}")),
        branch: None,
        base: None,
        created_at: Timestamp::now(),
        status,
        run_id: None,
        result: Some(TaskResult {
            summary: "It did it.".to_string(),
            ..TaskResult::default()
        }),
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
    }
}

/// A text conflict in `path` whose project version is `ours\n`.
fn conflict(path: &str) -> Conflict {
    Conflict {
        path: path.to_string(),
        base: Some("base\n".to_string()),
        ours: Some("ours\n".to_string()),
        theirs: Some("theirs\n".to_string()),
        marked: Some("<<<<<<< ours\nours\n=======\ntheirs\n>>>>>>> theirs\n".to_string()),
        binary: false,
    }
}

/// A binary conflict in `path`, both sides in base64.
fn binary(path: &str) -> Conflict {
    Conflict {
        path: path.to_string(),
        base: None,
        ours: Some(merge::encode(b"\0ours")),
        theirs: Some(merge::encode(b"\0theirs")),
        marked: None,
        binary: true,
    }
}

fn updates(events: &[Event]) -> Vec<TaskRecord> {
    events
        .iter()
        .filter_map(|event| match event {
            Event::TaskUpdated(record) => Some(*record.clone()),
            _ => None,
        })
        .collect()
}

fn notices(events: &[Event]) -> Vec<String> {
    events
        .iter()
        .filter_map(|event| match event {
            Event::Notice { text, .. } => Some(text.clone()),
            _ => None,
        })
        .collect()
}

fn refusals(events: &[Event]) -> Vec<(Subject, String)> {
    events
        .iter()
        .filter_map(|event| match event {
            Event::Refused { subject, message } => Some((subject.clone(), message.clone())),
            _ => None,
        })
        .collect()
}

fn saved(unit: &Unit, name: &str) -> TaskRecord {
    unit.rig
        .store
        .inner
        .load_tasks()
        .unwrap()
        .into_iter()
        .find(|record| record.id == id(name))
        .unwrap()
}

/// The resolver task saved for `name`.
fn resolver_of(unit: &Unit, name: &str) -> TaskRecord {
    unit.rig
        .store
        .inner
        .load_tasks()
        .unwrap()
        .into_iter()
        .rfind(|record| record.resolves == Some(id(name)))
        .expect("a resolver task")
}

/// Write `text` to `path` in the project.
fn project_file(unit: &Unit, path: &str, text: &str) {
    let file = unit.rig.project.root.join(path);
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(file, text).unwrap();
}

/// `name`, finished, landed with `conflicts`: its record now resolving, its
/// resolver started.
fn conflicted(unit: &Unit, name: &str, conflicts: Vec<Conflict>) -> TaskRecord {
    for conflict in &conflicts {
        let ours = merge::version_bytes(conflict.ours.as_deref(), conflict.binary).unwrap();
        let file = unit.rig.project.root.join(&conflict.path);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(file, ours).unwrap();
    }
    unit.rig.lander.open(&id(name)).unwrap();
    unit.rig.lander.script_land(Landing {
        landed: vec!["a.css".to_string()],
        conflicts,
        ..Landing::default()
    });
    let mut record = record(name, TaskStatus::Succeeded);
    unit.service.settle(&mut record);
    record
}

/// The resolver's answer: each file with how and why.
fn answer(files: &[(&str, Resolution, &str)]) -> TaskResult {
    let answer = ConflictsResolved {
        files: files
            .iter()
            .map(|(path, outcome, why)| FileResolved {
                path: path.to_string(),
                outcome: *outcome,
                why: why.to_string(),
                loses: String::new(),
                value: None,
            })
            .collect(),
    };
    TaskResult {
        summary: format!("```json\n{}\n```", serde_json::to_string(&answer).unwrap()),
        ..TaskResult::default()
    }
}

/// Finish `resolver` as `status` with `result`.
fn finish_resolver(unit: &Unit, mut resolver: TaskRecord, status: TaskStatus, result: &TaskResult) {
    resolver.status = status;
    unit.service.resolver_finished(resolver, result);
}

// ── Landing on finish ───────────────────────────────────────────────────

#[test]
fn what_stayed_behind_as_generated_in_the_task_s_copy_is_on_its_card() {
    let unit = Rig::new(Vec::new()).unit();
    unit.rig.vcs.repo.store(false, Ordering::SeqCst);
    unit.rig.lander.open(&id("t1")).unwrap();
    unit.rig.lander.script_land(Landing {
        landed: vec!["src/main.c".to_string()],
        left_out: vec![
            "build/CMakeCache.txt".to_string(),
            "build/Makefile".to_string(),
        ],
        ..Landing::default()
    });
    let mut task = record("t1", TaskStatus::Succeeded);
    let changed = |path: &str| ChangedFile {
        path: path.to_string(),
        change: FileChange::Added,
    };
    task.result.as_mut().unwrap().changed_files = vec![
        changed("src/main.c"),
        changed("build/CMakeCache.txt"),
        changed("build/Makefile"),
    ];
    unit.service.settle(&mut task);
    let note = "Left out 2 generated files tied to the task's copy (build/…).";
    assert_eq!(task.disposition, TaskDisposition::Landed);
    assert_eq!(
        task.result.as_ref().unwrap().changed_files,
        [changed("src/main.c")],
        "its changed files are what landed"
    );
    assert_eq!(
        task.landing.as_ref().unwrap().left_out.as_deref(),
        Some(note)
    );
    assert_eq!(
        updates(&unit.events()).last(),
        Some(&task),
        "saved and shown"
    );
    assert!(crate::task_report::landing_report(&task).ends_with(note));
}

#[test]
fn a_task_that_succeeds_lands_and_its_workspace_closes() {
    let unit = Rig::new(Vec::new()).unit();
    unit.rig.vcs.repo.store(false, Ordering::SeqCst);
    unit.rig.lander.open(&id("t1")).unwrap();
    let mut task = record("t1", TaskStatus::Succeeded);
    unit.service.settle(&mut task);
    assert_eq!(task.disposition, TaskDisposition::Landed);
    assert_eq!(
        task.landing.as_ref().unwrap().files,
        ["index.html", "dark.css"]
    );
    assert_eq!(unit.rig.lander.find(&id("t1")), None, "closed");
    let events = unit.events();
    assert_eq!(updates(&events).last(), Some(&task));
    assert!(
        events
            .iter()
            .any(|event| matches!(event, Event::History(history)
        if history[0].task == id("t1")))
    );
    assert_eq!(saved(&unit, "t1"), task);
    assert!(unit.rig.vcs.calls().is_empty(), "git is never touched");
    assert_eq!(landing_outcome(&task), Ok(()));
}

#[test]
fn landing_is_committed_only_when_the_user_asked_and_the_project_uses_git() {
    let unit = Rig::new(Vec::new())
        .settings(UserSettings {
            commit_landed: true,
            ..UserSettings::default()
        })
        .unit();
    let land = |name: &str| {
        unit.rig.lander.open(&id(name)).unwrap();
        let mut task = record(name, TaskStatus::Succeeded);
        unit.service.settle(&mut task);
    };
    land("t1");
    assert_eq!(
        unit.rig.vcs.calls(),
        ["commit PolyWright: Task t1: index.html dark.css"]
    );
    unit.rig.vcs.fail.set("commit");
    land("t2");
    let said = notices(&unit.events());
    assert_eq!(
        said,
        [with_details(
            COULD_NOT_COMMIT,
            "git commit failed: a test failure"
        )]
    );
    unit.rig.vcs.repo.store(false, Ordering::SeqCst);
    land("t3");
    assert_eq!(unit.rig.vcs.calls().len(), 2, "not a repository: no commit");
    // A task that changed nothing has nothing to commit.
    unit.rig.vcs.repo.store(true, Ordering::SeqCst);
    unit.rig.lander.open(&id("t4")).unwrap();
    unit.rig.lander.set_changes(&id("t4"), Vec::new());
    let mut empty = record("t4", TaskStatus::Succeeded);
    unit.service.settle(&mut empty);
    assert_eq!(empty.landed_files(), 0);
    assert_eq!(unit.rig.vcs.calls().len(), 2);
}

#[test]
fn a_task_whose_changes_cannot_land_waits_and_says_why_plainly() {
    let unit = Rig::new(Vec::new()).unit();
    let mut gone = record("t1", TaskStatus::Succeeded);
    unit.service.settle(&mut gone);
    assert_eq!(gone.disposition, TaskDisposition::Pending);
    let landing = gone.landing.clone().unwrap();
    assert_eq!(landing.problem.as_deref(), Some(NO_WORKSPACE));
    assert_eq!(landing.details, None);
    assert_eq!(landing_outcome(&gone), Err(NO_WORKSPACE.to_string()));

    unit.rig.lander.open(&id("t2")).unwrap();
    unit.rig.lander.fail("land");
    let mut failed = record("t2", TaskStatus::Succeeded);
    unit.service.settle(&mut failed);
    let landing = failed.landing.clone().unwrap();
    assert_eq!(landing.problem.as_deref(), Some(COULD_NOT_LAND));
    assert_eq!(
        landing.details.as_deref(),
        Some("couldn't land a test path: a test failure")
    );
    let said = notices(&unit.events());
    assert_eq!(said.len(), 2);
    assert_eq!(
        said[1],
        with_details(
            &format!("“Task t2” finished, but its changes didn't land. {COULD_NOT_LAND}"),
            "couldn't land a test path: a test failure"
        )
    );
    assert!(!said[0].contains("Details"), "{}", said[0]);
}

#[test]
fn a_stopped_task_is_thrown_away_and_a_failed_one_keeps_its_workspace() {
    let unit = Rig::new(Vec::new()).unit();
    unit.rig.lander.open(&id("stopped")).unwrap();
    let mut stopped = record("stopped", TaskStatus::Cancelled);
    unit.service.settle(&mut stopped);
    assert_eq!(stopped.disposition, TaskDisposition::Discarded);
    assert_eq!(unit.rig.lander.find(&id("stopped")), None);

    unit.rig.lander.open(&id("failed")).unwrap();
    let mut failed = record(
        "failed",
        TaskStatus::Failed {
            message: "tests failed".to_string(),
        },
    );
    unit.service.settle(&mut failed);
    assert_eq!(failed.disposition, TaskDisposition::Pending);
    assert!(unit.rig.lander.find(&id("failed")).is_some(), "kept");
    assert_eq!(landing_outcome(&failed), Err(COULD_NOT_LAND.to_string()));

    // A workspace that cannot be removed is only logged.
    unit.rig.lander.open(&id("stuck")).unwrap();
    unit.rig.lander.fail("close");
    let mut stuck = record("stuck", TaskStatus::Cancelled);
    unit.service.settle(&mut stuck);
    assert_eq!(stuck.disposition, TaskDisposition::Discarded);
    unit.rig.lander.open(&id("landed")).unwrap();
    let mut landed = record("landed", TaskStatus::Succeeded);
    unit.service.settle(&mut landed);
    assert_eq!(landed.disposition, TaskDisposition::Landed);
}

#[test]
fn a_landed_panel_shows_at_once() {
    for path in [
        ".polywright/panels/tests.yaml",
        ".polywright/local/panels/mine.yaml",
    ] {
        let unit = Rig::new(Vec::new()).unit();
        unit.rig.lander.open(&id("t1")).unwrap();
        unit.rig.lander.script_land(Landing {
            landed: vec![path.to_string()],
            ..Landing::default()
        });
        unit.service
            .settle(&mut record("t1", TaskStatus::Succeeded));
        let events = unit.events();
        assert!(
            events.iter().any(|e| matches!(e, Event::Workspace(_))),
            "{path}"
        );
    }
    let unit = Rig::new(Vec::new()).unit();
    unit.rig.lander.open(&id("t1")).unwrap();
    unit.service
        .settle(&mut record("t1", TaskStatus::Succeeded));
    assert!(
        !unit
            .events()
            .iter()
            .any(|e| matches!(e, Event::Workspace(_)))
    );
}

#[test]
fn history_that_cannot_be_read_says_so() {
    let unit = Rig::new(Vec::new()).unit();
    unit.rig.lander.fail("history");
    unit.service.emit_history();
    assert_eq!(
        notices(&unit.events()),
        [with_details(
            NO_HISTORY,
            "couldn't history a test path: a test failure"
        )]
    );
    unit.rig.lander.clear("history");
    unit.service.emit_history();
    assert_eq!(unit.events(), [Event::History(Vec::new())]);
}

// ── Conflicts and the resolver ──────────────────────────────────────────

#[test]
fn conflicts_go_to_the_resolver_and_the_rest_lands() {
    let unit = Rig::new(Vec::new()).unit();
    let task = conflicted(&unit, "t1", vec![conflict("b.js"), binary("logo.png")]);
    assert_eq!(task.disposition, TaskDisposition::Resolving);
    let landing = task.landing.clone().unwrap();
    assert_eq!(landing.files, ["a.css"]);
    assert_eq!(landing.conflicts.len(), 2);
    let text = &landing.conflicts[0];
    assert_eq!(text.ours, Some(merge::fingerprint(b"ours\n")));
    assert!(
        text.compare.contains("-ours\n+theirs\n"),
        "{}",
        text.compare
    );
    assert!(landing.conflicts[1].binary);
    assert!(landing.conflicts[1].compare.contains("Binary files"));
    assert!(
        landing_outcome(&task)
            .unwrap_err()
            .starts_with("2 of its files")
    );

    // The resolver works in its own workspace, the marked file in it.
    let request = unit.rig.backend.wait_started(1)[0].clone();
    assert_eq!(request.specialist, CONFLICT_RESOLVER);
    assert_eq!(request.title, "Resolve 2 conflicts in \"Task t1\"");
    assert!(
        request
            .instructions
            .starts_with("Landing the task \"Task t1\" ran into 2 files")
    );
    let input = |name: &str| {
        request
            .context
            .iter()
            .find(|(input, _)| input == name)
            .unwrap()
            .1
            .clone()
    };
    assert!(input("conflicts").contains("--- conflict: b.js ---"));
    assert_eq!(input("original"), "Title: Task t1\nSummary: It did it.");
    assert!(request.unattended, "it writes its files");
    let resolver = resolver_of(&unit, "t1");
    assert_eq!(resolver.workdir, request.workdir);
    assert_eq!(
        std::fs::read_to_string(request.workdir.join("b.js")).unwrap(),
        conflict("b.js").marked.unwrap()
    );
    assert!(!request.workdir.join("logo.png").exists());
    // It posts no card of its own.
    assert!(
        !unit
            .events()
            .iter()
            .any(|e| matches!(e, Event::MessageAdded { .. }))
    );
}

#[test]
fn a_resolver_that_cannot_start_leaves_the_files_to_the_user() {
    let unit = Rig::with(
        Vec::new(),
        Vec::new(),
        BackendStatus::NotInstalled {
            hint: "brew install leviath".to_string(),
        },
    )
    .unit();
    conflicted(&unit, "t1", vec![conflict("b.js")]);
    let task = saved(&unit, "t1");
    assert_eq!(task.disposition, TaskDisposition::NeedsYou);
    let why = task.open_conflicts()[0].unresolved.clone().unwrap();
    assert!(
        why.starts_with(&format!("{NOT_STARTED}\n\nDetails:\nLeviath")),
        "{why}"
    );

    // Or when its workspace cannot be made.
    let unit = Rig::new(Vec::new()).unit();
    unit.rig.lander.open(&id("t2")).unwrap();
    unit.rig.lander.script_land(Landing {
        conflicts: vec![conflict("b.js")],
        ..Landing::default()
    });
    unit.rig.lander.fail("open");
    unit.service
        .settle(&mut record("t2", TaskStatus::Succeeded));
    let task = saved(&unit, "t2");
    assert_eq!(task.disposition, TaskDisposition::NeedsYou);
    assert!(
        task.open_conflicts()[0]
            .unresolved
            .as_ref()
            .unwrap()
            .contains(crate::tasks::NO_COPY)
    );
}

#[test]
fn the_resolver_s_answer_settles_what_it_can_and_leaves_the_rest_to_the_user() {
    let unit = Rig::new(Vec::new()).unit();
    let paths = [
        "a.js", "b.js", "c.js", "e.md", "f.md", "g.md", "h.md", "i.md",
    ];
    let mut conflicts: Vec<Conflict> = paths.iter().map(|path| conflict(path)).collect();
    conflicts.push(binary("d.png"));
    conflicted(&unit, "t1", conflicts);
    let resolver = resolver_of(&unit, "t1");
    let work = resolver.workdir.clone();
    std::fs::write(work.join("a.js"), "merged\n").unwrap();
    std::fs::remove_file(work.join("c.js")).unwrap();
    // Anything else it wrote is put back.
    unit.rig.lander.set_changes(
        &resolver.id,
        vec![
            Landed::Modified("a.js".to_string()),
            Landed::Modified("src/other.js".to_string()),
        ],
    );
    let result = answer(&[
        ("a.js", Resolution::Merged, "kept both"),
        ("b.js", Resolution::Merged, "tried"),
        ("c.js", Resolution::Merged, "lost it"),
        ("d.png", Resolution::Theirs, "the task's logo is newer."),
        ("e.md", Resolution::Ours, "the user's edit wins"),
        ("f.md", Resolution::Unresolved, "both rewrote the intro"),
        ("g.md", Resolution::Unresolved, " "),
        ("i.md", Resolution::Rebase, "not a file's"),
    ]);
    finish_resolver(&unit, resolver.clone(), TaskStatus::Succeeded, &result);

    let resolved = unit.rig.lander.resolved();
    assert_eq!(
        resolved,
        [
            (id("t1"), "a.js".to_string(), Some(b"merged\n".to_vec())),
            (id("t1"), "e.md".to_string(), Some(b"ours\n".to_vec())),
        ]
    );
    let task = saved(&unit, "t1");
    assert_eq!(task.disposition, TaskDisposition::NeedsYou);
    let why: BTreeMap<String, String> = task
        .open_conflicts()
        .iter()
        .map(|c| (c.path.clone(), c.unresolved.clone().unwrap()))
        .collect();
    assert_eq!(
        why,
        BTreeMap::from([
            ("b.js".to_string(), STILL_MARKED.to_string()),
            ("c.js".to_string(), NOT_WRITTEN.to_string()),
            (
                "d.png".to_string(),
                "The conflict resolver suggests \"Use the task's\": the task's logo is newer. \
                 It replaces the project's version of this file."
                    .to_string()
            ),
            ("f.md".to_string(), "both rewrote the intro".to_string()),
            ("g.md".to_string(), NOT_ANSWERED.to_string()),
            ("h.md".to_string(), NOT_ANSWERED.to_string()),
            ("i.md".to_string(), NOT_FOR_FILES.to_string()),
        ])
    );
    assert_eq!(task.landing.unwrap().files, ["a.css", "a.js", "e.md"]);
    let resolver = saved(&unit, &resolver.id.0);
    assert_eq!(resolver.disposition, TaskDisposition::Landed);
    assert_eq!(resolver.landing.unwrap().files, ["a.js", "e.md"]);
    assert!(
        unit.rig
            .lander
            .calls()
            .contains(&format!("revert {} src/other.js", resolver.id.0))
    );
    assert_eq!(unit.rig.lander.find(&resolver.id), None, "closed");
}

#[test]
fn a_resolver_that_settles_everything_lands_the_task() {
    let unit = Rig::new(Vec::new())
        .settings(UserSettings {
            commit_landed: true,
            ..UserSettings::default()
        })
        .unit();
    conflicted(&unit, "t1", vec![conflict("b.js")]);
    let resolver = resolver_of(&unit, "t1");
    std::fs::write(resolver.workdir.join("b.js"), "both\n").unwrap();
    unit.rig
        .lander
        .set_changes(&resolver.id, vec![Landed::Modified("b.js".to_string())]);
    let result = answer(&[("b.js", Resolution::Merged, "kept both")]);
    finish_resolver(&unit, resolver, TaskStatus::Succeeded, &result);
    let task = saved(&unit, "t1");
    assert_eq!(task.disposition, TaskDisposition::Landed);
    assert!(task.open_conflicts().is_empty());
    assert_eq!(task.landing.unwrap().files, ["a.css", "b.js"]);
    assert_eq!(unit.rig.lander.find(&id("t1")), None);
    assert_eq!(
        unit.rig.vcs.calls(),
        ["commit PolyWright: Task t1: a.css b.js"]
    );
}

#[test]
fn a_resolver_whose_fence_fails_has_none_of_its_merges_used() {
    for (op, error) in [
        ("revert", "couldn't revert a test path: a test failure"),
        ("changes", "couldn't changes a test path: a test failure"),
    ] {
        let unit = Rig::new(Vec::new()).unit();
        conflicted(&unit, "t1", vec![conflict("b.js"), conflict("c.js")]);
        let resolver = resolver_of(&unit, "t1");
        std::fs::write(resolver.workdir.join("b.js"), "both\n").unwrap();
        // It wrote outside its fence, and that cannot be put back, or what
        // it wrote cannot be told.
        unit.rig
            .lander
            .set_changes(&resolver.id, vec![Landed::Added("x.js".to_string())]);
        unit.rig.lander.fail(op);
        let result = answer(&[
            ("b.js", Resolution::Merged, "kept both"),
            ("c.js", Resolution::Ours, "newer"),
        ]);
        finish_resolver(&unit, resolver, TaskStatus::Succeeded, &result);
        // Its merge waits for the user; a version that is not its own lands.
        assert_eq!(
            unit.rig.lander.resolved(),
            [(id("t1"), "c.js".to_string(), Some(b"ours\n".to_vec()))],
            "{op}"
        );
        let task = saved(&unit, "t1");
        assert_eq!(task.disposition, TaskDisposition::NeedsYou, "{op}");
        let open = task.open_conflicts();
        assert_eq!(open.len(), 1, "{op}");
        assert_eq!(open[0].path, "b.js");
        assert_eq!(open[0].unresolved, Some(with_details(UNFENCED, error)));
    }
}

#[cfg(unix)]
#[test]
fn a_resolver_s_merge_is_never_read_through_a_link() {
    let unit = Rig::new(Vec::new()).unit();
    conflicted(&unit, "t1", vec![conflict("b.js")]);
    let resolver = resolver_of(&unit, "t1");
    let outside = tempfile::tempdir().unwrap();
    std::fs::write(outside.path().join("key"), "secret\n").unwrap();
    let merged = resolver.workdir.join("b.js");
    let _ = std::fs::remove_file(&merged);
    std::os::unix::fs::symlink(outside.path().join("key"), &merged).unwrap();
    let result = answer(&[("b.js", Resolution::Merged, "kept both")]);
    finish_resolver(&unit, resolver, TaskStatus::Succeeded, &result);
    assert_eq!(unit.rig.lander.resolved(), []);
    let task = saved(&unit, "t1");
    assert_eq!(
        task.open_conflicts()[0].unresolved.as_deref(),
        Some(NOT_WRITTEN)
    );
}

#[test]
fn a_resolution_that_cannot_land_waits_for_the_user() {
    let unit = Rig::new(Vec::new()).unit();
    conflicted(&unit, "t1", vec![conflict("b.js")]);
    let resolver = resolver_of(&unit, "t1");
    unit.rig.lander.fail("resolve");
    unit.rig.lander.fail("close");
    let result = answer(&[("b.js", Resolution::Ours, "newer")]);
    finish_resolver(&unit, resolver, TaskStatus::Succeeded, &result);
    let why = saved(&unit, "t1").open_conflicts()[0]
        .unresolved
        .clone()
        .unwrap();
    assert_eq!(
        why,
        with_details(NOT_LANDED, "couldn't resolve a test path: a test failure")
    );
}

#[test]
fn a_resolver_that_fails_or_answers_nonsense_leaves_everything_to_the_user() {
    for (status, summary) in [
        (
            TaskStatus::Failed {
                message: "no model".to_string(),
            },
            "{}",
        ),
        (TaskStatus::Succeeded, "I merged it, I think."),
    ] {
        let unit = Rig::new(Vec::new()).unit();
        conflicted(&unit, "t1", vec![conflict("b.js")]);
        let resolver = resolver_of(&unit, "t1");
        let result = TaskResult {
            summary: summary.to_string(),
            ..TaskResult::default()
        };
        finish_resolver(&unit, resolver, status, &result);
        let task = saved(&unit, "t1");
        assert_eq!(task.disposition, TaskDisposition::NeedsYou);
        assert_eq!(
            task.open_conflicts()[0].unresolved.as_deref(),
            Some(NOT_FINISHED)
        );
    }
    // A resolver for a task that is gone just ends.
    let unit = Rig::new(Vec::new()).unit();
    let mut orphan = record("r", TaskStatus::Succeeded);
    orphan.resolves = Some(id("gone"));
    unit.service
        .resolver_finished(orphan, &TaskResult::default());
    assert_eq!(saved(&unit, "r").disposition, TaskDisposition::Landed);
}

#[test]
fn a_file_that_changed_again_while_it_was_resolved_lands_again() {
    // It merges now: settled without the resolver.
    let unit = Rig::new(Vec::new()).unit();
    conflicted(&unit, "t1", vec![conflict("b.js")]);
    let resolver = resolver_of(&unit, "t1");
    project_file(&unit, "b.js", "ours, again\n");
    let result = answer(&[("b.js", Resolution::Ours, "newer")]);
    finish_resolver(&unit, resolver, TaskStatus::Succeeded, &result);
    assert!(unit.rig.lander.resolved().is_empty());
    assert!(
        unit.rig
            .lander
            .calls()
            .contains(&"land t1 b.js".to_string())
    );
    assert_eq!(saved(&unit, "t1").disposition, TaskDisposition::Landed);

    // It conflicts again: a second round, then the user.
    let unit = Rig::new(Vec::new()).unit();
    conflicted(&unit, "t1", vec![conflict("b.js")]);
    for round in 1..=2 {
        let resolver = resolver_of(&unit, "t1");
        project_file(&unit, "b.js", &format!("ours, round {round}\n"));
        unit.rig.lander.script_land(Landing {
            conflicts: vec![Conflict {
                ours: Some(format!("ours, round {round}\n")),
                ..conflict("b.js")
            }],
            ..Landing::default()
        });
        let result = answer(&[("b.js", Resolution::Ours, "newer")]);
        finish_resolver(&unit, resolver, TaskStatus::Succeeded, &result);
    }
    assert_eq!(unit.rig.backend.wait_started(2).len(), 2, "two rounds");
    let task = saved(&unit, "t1");
    assert_eq!(task.disposition, TaskDisposition::NeedsYou);
    let open = &task.open_conflicts()[0];
    assert_eq!(open.unresolved.as_deref(), Some(KEPT_CHANGING));
    assert_eq!(open.ours, Some(merge::fingerprint(b"ours, round 2\n")));

    // Landing it again fails: the user decides.
    let unit = Rig::new(Vec::new()).unit();
    conflicted(&unit, "t1", vec![conflict("b.js")]);
    let resolver = resolver_of(&unit, "t1");
    project_file(&unit, "b.js", "changed\n");
    unit.rig.lander.fail("land");
    finish_resolver(
        &unit,
        resolver,
        TaskStatus::Succeeded,
        &answer(&[("b.js", Resolution::Ours, "newer")]),
    );
    assert_eq!(
        saved(&unit, "t1").open_conflicts()[0].unresolved.as_deref(),
        Some(KEPT_CHANGING)
    );
}

// ── The user's choices ──────────────────────────────────────────────────

#[test]
fn the_user_settles_what_the_resolver_could_not() {
    let unit = Rig::new(Vec::new()).unit();
    conflicted(&unit, "t1", vec![conflict("b.js"), binary("logo.png")]);
    let resolver = resolver_of(&unit, "t1");
    finish_resolver(
        &unit,
        resolver,
        TaskStatus::Succeeded,
        &answer(&[
            ("b.js", Resolution::Unresolved, "both rewrote it"),
            ("logo.png", Resolution::Unresolved, "two logos"),
        ]),
    );
    unit.events();
    let choose = |path: &str, choice: ConflictChoice| {
        unit.service
            .choose_command(id("t1"), path.to_string(), choice);
        unit.events()
    };
    let events = choose("nope.js", ConflictChoice::KeepMine);
    // The task as it stands comes first, then the refusal.
    let first = events
        .iter()
        .position(|e| matches!(e, Event::TaskUpdated(_)));
    let refusal = events
        .iter()
        .position(|e| matches!(e, Event::Refused { .. }));
    assert!(first.is_some() && first < refusal, "{events:?}");
    assert_eq!(
        refusals(&events),
        [(
            Subject::Conflict {
                task: id("t1"),
                path: "nope.js".to_string(),
            },
            SETTLED.to_string()
        )]
    );
    // Records that can't be read say so under the file's name, and send
    // nothing else: nothing is known of the task.
    unit.rig.store.fail.set("load_tasks");
    let events = choose("b.js", ConflictChoice::KeepMine);
    assert!(
        !events
            .iter()
            .any(|e| matches!(e, Event::Tasks(_) | Event::TaskUpdated(_))),
        "{events:?}"
    );
    let refused = refusals(&events);
    assert_eq!(
        refused[0].0,
        Subject::Conflict {
            task: id("t1"),
            path: "b.js".to_string(),
        }
    );
    assert!(
        refused[0]
            .1
            .starts_with("Could not read the task records: ")
    );
    unit.rig.store.fail.clear("load_tasks");
    unit.rig.lander.fail("resolve");
    let events = choose("b.js", ConflictChoice::KeepMine);
    assert_eq!(
        refusals(&events)[0].1,
        with_details(
            COULD_NOT_SETTLE,
            "couldn't resolve a test path: a test failure"
        )
    );
    unit.rig.lander.clear("resolve");
    choose("b.js", ConflictChoice::KeepMine);
    let task = saved(&unit, "t1");
    assert_eq!(task.disposition, TaskDisposition::NeedsYou, "one is left");
    choose("logo.png", ConflictChoice::UseTheirs);
    let task = saved(&unit, "t1");
    assert_eq!(task.disposition, TaskDisposition::Landed);
    assert_eq!(task.landing.unwrap().files, ["a.css", "b.js", "logo.png"]);
    let resolved = unit.rig.lander.resolved();
    assert_eq!(resolved[0].2.as_deref(), Some(&b"ours\n"[..]));
    assert_eq!(resolved[1].2.as_deref(), Some(&b"\0theirs"[..]));
}

// ── Undo, landing anyway, stopping ──────────────────────────────────────

#[test]
fn undo_puts_a_landed_task_back() {
    let unit = Rig::new(Vec::new())
        .settings(UserSettings {
            commit_landed: true,
            ..UserSettings::default()
        })
        .unit();
    let undo = |name: &str| {
        unit.service.undo_command(id(name));
        unit.events()
    };
    // Not landed: nothing to undo.
    unit.rig
        .store
        .inner
        .save_task(&record("t0", TaskStatus::Succeeded))
        .unwrap();
    assert_eq!(refusals(&undo("t0"))[0].1, NOTHING_TO_UNDO);

    unit.rig.lander.open(&id("t1")).unwrap();
    unit.service
        .settle(&mut record("t1", TaskStatus::Succeeded));
    unit.events();
    undo("t1");
    let task = saved(&unit, "t1");
    assert_eq!(task.disposition, TaskDisposition::Undone);
    assert!(
        unit.rig
            .vcs
            .calls()
            .contains(&"commit PolyWright: Undo Task t1: index.html dark.css".to_string())
    );

    // The lander has no landing for it, or cannot undo it.
    let mut landed = record("t2", TaskStatus::Succeeded);
    landed.disposition = TaskDisposition::Landed;
    unit.rig.store.inner.save_task(&landed).unwrap();
    assert_eq!(refusals(&undo("t2"))[0].1, NOTHING_TO_UNDO);
    unit.rig.lander.fail("undo");
    assert_eq!(
        refusals(&undo("t2"))[0].1,
        with_details(COULD_NOT_UNDO, "couldn't undo a test path: a test failure")
    );
}

#[test]
fn an_undo_that_conflicts_goes_to_the_resolver() {
    let unit = Rig::new(Vec::new()).unit();
    unit.rig.lander.open(&id("t1")).unwrap();
    unit.service
        .settle(&mut record("t1", TaskStatus::Succeeded));
    project_file(&unit, "index.html", "ours\n");
    unit.rig.lander.script_undo(Landing {
        landed: vec![".polywright/panels/x.yaml".to_string()],
        conflicts: vec![conflict("index.html")],
        ..Landing::default()
    });
    unit.events();
    unit.service.undo_command(id("t1"));
    let events = unit.events();
    assert!(events.iter().any(|e| matches!(e, Event::Workspace(_))));
    let task = saved(&unit, "t1");
    assert_eq!(task.disposition, TaskDisposition::Resolving);
    assert!(task.landing.as_ref().unwrap().undoing);
    let request = unit.rig.backend.wait_started(1)[0].clone();
    assert!(request.instructions.starts_with("Undoing the task"));
    // A file that changed again meanwhile cannot land again: the user
    // decides; the rest is undone.
    let resolver = resolver_of(&unit, "t1");
    project_file(&unit, "index.html", "changed again\n");
    finish_resolver(
        &unit,
        resolver,
        TaskStatus::Succeeded,
        &answer(&[("index.html", Resolution::Ours, "undo it")]),
    );
    let task = saved(&unit, "t1");
    assert_eq!(task.disposition, TaskDisposition::NeedsYou);
    assert_eq!(
        task.open_conflicts()[0].unresolved.as_deref(),
        Some(KEPT_CHANGING)
    );
    // The user settles it: the task is undone.
    unit.service.choose_command(
        id("t1"),
        "index.html".to_string(),
        ConflictChoice::UseTheirs,
    );
    unit.events();
    assert_eq!(saved(&unit, "t1").disposition, TaskDisposition::Undone);
}

#[test]
fn a_task_that_did_not_land_can_land_anyway() {
    let unit = Rig::new(Vec::new()).unit();
    unit.rig.lander.open(&id("t1")).unwrap();
    let failed = record(
        "t1",
        TaskStatus::Failed {
            message: "x".to_string(),
        },
    );
    unit.rig.store.inner.save_task(&failed).unwrap();
    unit.service.land_command(id("t1"));
    unit.events();
    let task = saved(&unit, "t1");
    assert_eq!(task.disposition, TaskDisposition::Landed);
    unit.service.land_command(id("t1"));
    assert_eq!(
        refusals(&unit.events()),
        [(Subject::Task(id("t1")), NOTHING_TO_LAND.to_string())]
    );
}

#[test]
fn stopping_a_task_that_ended_throws_its_workspace_away() {
    let unit = Rig::new(Vec::new()).unit();
    unit.rig.lander.open(&id("t1")).unwrap();
    let failed = record(
        "t1",
        TaskStatus::Failed {
            message: "x".to_string(),
        },
    );
    unit.rig.store.inner.save_task(&failed).unwrap();
    unit.service.stop_task(&id("t1"), Subject::Task(id("t1")));
    unit.events();
    assert_eq!(saved(&unit, "t1").disposition, TaskDisposition::Discarded);
    assert_eq!(unit.rig.lander.find(&id("t1")), None);
    // Nothing left to stop.
    unit.service.stop_task(&id("t1"), Subject::Task(id("t1")));
    assert_eq!(
        refusals(&unit.events()),
        [(Subject::Task(id("t1")), NOT_RUNNING.to_string())]
    );
}

#[test]
fn a_running_task_that_is_stopped_ends_stopped_whatever_it_says() {
    let unit = Rig::new(Vec::new()).unit();
    unit.rig.lander.open(&id("t1")).unwrap();
    let running = record("t1", TaskStatus::Running { stage: None });
    unit.rig.store.inner.save_task(&running).unwrap();
    unit.service.state().tasks.insert(
        id("t1"),
        LiveTask {
            record: running,
            activity: ActivityId(3),
            caller: None,
            scout: None,
            filing: false,
            interactions: BTreeMap::new(),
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
    // The backend cannot cancel it: the user hears why, and it runs on.
    unit.rig.backend.fail.set("cancel");
    unit.service.stop_task(&id("t1"), Subject::Task(id("t1")));
    let events = unit.events();
    assert_eq!(
        refusals(&events)[0].1,
        with_details(STOP_FAILED, "could not reach the backend: offline")
    );
    assert!(!unit.service.state().tasks[&id("t1")].stopping);
    unit.rig.backend.fail.clear("cancel");
    unit.service.stop_task(&id("t1"), Subject::Task(id("t1")));
    unit.events();
    assert!(unit.service.state().tasks[&id("t1")].stopping);
    // It finished just as it was stopped: nothing lands.
    unit.service
        .task_finished(&id("t1"), TaskStatus::Succeeded, None);
    unit.events();
    let task = saved(&unit, "t1");
    assert_eq!(task.status, TaskStatus::Cancelled);
    assert_eq!(task.disposition, TaskDisposition::Discarded);
    assert!(unit.rig.lander.resolved().is_empty());
}

#[test]
fn a_task_s_diff_comes_from_the_lander() {
    let unit = Rig::new(Vec::new()).unit();
    unit.rig.lander.open(&id("t1")).unwrap();
    unit.service.load_diff(id("t1"));
    unit.service.load_diff(id("gone"));
    let diffs: Vec<Event> = unit
        .events()
        .into_iter()
        .filter(|e| matches!(e, Event::Diff { .. }))
        .collect();
    assert!(diffs.contains(&Event::Diff {
        task: id("t1"),
        diff: Ok("diff --git a/t1 b/t1\n".to_string()),
    }));
    assert!(diffs.contains(&Event::Diff {
        task: id("gone"),
        diff: Err(with_details(NO_DIFF, "no landing for task gone")),
    }));
}

// ── After a restart ─────────────────────────────────────────────────────

#[test]
fn a_restart_leaves_stranded_conflicts_to_the_user_and_closes_old_workspaces() {
    let unit = Rig::new(Vec::new()).unit();
    let stranded = conflicted(&unit, "t1", vec![conflict("b.js")]);
    // Its resolver ended without settling it.
    let mut resolver = resolver_of(&unit, "t1");
    resolver.status = TaskStatus::Cancelled;
    unit.rig.store.inner.save_task(&resolver).unwrap();
    // Another is still being resolved by a running resolver.
    let mut busy = stranded.clone();
    busy.id = id("t2");
    unit.rig.store.inner.save_task(&busy).unwrap();
    let mut working = record("r2", TaskStatus::Running { stage: None });
    working.resolves = Some(id("t2"));
    unit.rig.store.inner.save_task(&working).unwrap();
    // An old failed task, and a recent one.
    let mut old = record(
        "old",
        TaskStatus::Failed {
            message: "x".to_string(),
        },
    );
    old.created_at =
        Timestamp::now() - polywright_core::clock::Duration::days(KEEP_FAILED_DAYS + 1);
    unit.rig.store.inner.save_task(&old).unwrap();
    unit.rig.lander.open(&id("old")).unwrap();
    let recent = record(
        "recent",
        TaskStatus::Failed {
            message: "x".to_string(),
        },
    );
    unit.rig.store.inner.save_task(&recent).unwrap();
    unit.rig.lander.open(&id("recent")).unwrap();
    // An old one whose workspace is gone already is left as it is.
    let mut bare = old.clone();
    bare.id = id("bare");
    unit.rig.store.inner.save_task(&bare).unwrap();

    unit.service.tidy();
    let task = saved(&unit, "t1");
    assert_eq!(task.disposition, TaskDisposition::NeedsYou);
    assert_eq!(
        task.open_conflicts()[0].unresolved.as_deref(),
        Some(INTERRUPTED)
    );
    assert_eq!(saved(&unit, "t2").disposition, TaskDisposition::Resolving);
    assert_eq!(saved(&unit, "old").disposition, TaskDisposition::Discarded);
    assert_eq!(unit.rig.lander.find(&id("old")), None);
    assert_eq!(saved(&unit, "recent").disposition, TaskDisposition::Pending);
    assert_eq!(saved(&unit, "bare").disposition, TaskDisposition::Pending);
}

// ── Round 4's tasks ─────────────────────────────────────────────────────

/// A round 4 task waiting on its branch.
fn round_four(name: &str) -> TaskRecord {
    TaskRecord {
        branch: Some(format!("polywright/{name}")),
        base: Some(BASE.to_string()),
        workdir: PathBuf::from(format!("/p/.polywright/worktrees/{name}")),
        result: Some(TaskResult {
            changed_files: vec![ChangedFile {
                path: "index.html".to_string(),
                change: FileChange::Modified,
            }],
            ..TaskResult::default()
        }),
        ..record(name, TaskStatus::Succeeded)
    }
}

#[test]
fn round_four_tasks_land_through_the_new_engine_once() {
    let unit = Rig::new(Vec::new()).unit();
    let vcs = &unit.rig.vcs;
    let branch = "polywright/old";
    *vcs.changed.lock().unwrap() = [
        "taken.txt",
        "merged.txt",
        "same.txt",
        "clash.txt",
        "gone.txt",
    ]
    .iter()
    .map(|path| ChangedFile {
        path: path.to_string(),
        change: FileChange::Modified,
    })
    .collect();
    // Only the task changed it.
    vcs.file_at(BASE, "taken.txt", "one\n");
    vcs.file_at(branch, "taken.txt", "two\n");
    project_file(&unit, "taken.txt", "one\n");
    // Both changed it, apart.
    vcs.file_at(BASE, "merged.txt", "a\nb\nc\n");
    vcs.file_at(branch, "merged.txt", "a\nb\nC\n");
    project_file(&unit, "merged.txt", "A\nb\nc\n");
    // Both made the same change.
    vcs.file_at(BASE, "same.txt", "x\n");
    vcs.file_at(branch, "same.txt", "y\n");
    project_file(&unit, "same.txt", "y\n");
    // Both changed the same line.
    vcs.file_at(BASE, "clash.txt", "x\n");
    vcs.file_at(branch, "clash.txt", "theirs\n");
    project_file(&unit, "clash.txt", "ours\n");
    // The task removed it.
    vcs.file_at(BASE, "gone.txt", "bye\n");
    project_file(&unit, "gone.txt", "bye\n");
    let waiting = round_four("old");
    unit.rig.store.inner.save_task(&waiting).unwrap();
    // Not round 4's waiting tasks: left alone.
    let mut applied = round_four("applied");
    applied.disposition = TaskDisposition::Applied;
    unit.rig.store.inner.save_task(&applied).unwrap();
    unit.rig
        .store
        .inner
        .save_task(&record("new", TaskStatus::Succeeded))
        .unwrap();

    unit.service.migrate();
    let events = unit.events();
    assert_eq!(notices(&events), [migrated_notice(1)]);
    let resolved: Vec<(String, Option<Vec<u8>>)> = unit
        .rig
        .lander
        .resolved()
        .into_iter()
        .map(|(_, path, contents)| (path, contents))
        .collect();
    assert_eq!(
        resolved,
        [
            ("taken.txt".to_string(), Some(b"two\n".to_vec())),
            ("merged.txt".to_string(), Some(b"A\nb\nC\n".to_vec())),
            ("gone.txt".to_string(), None),
        ]
    );
    let task = saved(&unit, "old");
    assert_eq!(task.disposition, TaskDisposition::Resolving);
    assert_eq!(
        task.branch.as_deref(),
        Some(branch),
        "the branch is the user's"
    );
    assert_eq!(task.open_conflicts()[0].path, "clash.txt");
    assert_eq!(
        std::fs::read_to_string(task.workdir.join("taken.txt")).unwrap(),
        "two\n",
        "the task's version is in its workspace"
    );
    assert!(
        vcs.calls()
            .contains(&"remove /p/.polywright/worktrees/old".to_string())
    );
    assert_eq!(
        saved(&unit, "applied").disposition,
        TaskDisposition::Applied
    );
    // Brought in once: nothing waits now.
    unit.service.migrate();
    assert_eq!(notices(&unit.events()), Vec::<String>::new());
    assert_eq!(migrated_notice(2).split("2 tasks").count(), 2);
}

#[test]
fn a_round_four_task_that_cannot_be_read_is_left_and_said() {
    let unit = Rig::new(Vec::new()).unit();
    // One whose base was never recorded starts from HEAD.
    let headless = TaskRecord {
        base: None,
        ..round_four("old")
    };
    unit.rig.store.inner.save_task(&headless).unwrap();
    unit.rig.vcs.fail.set("changed");
    unit.service.migrate();
    let said = notices(&unit.events());
    assert_eq!(
        said,
        [with_details(
            &not_migrated("Task old"),
            "git changed failed: a test failure"
        )]
    );
    unit.rig.vcs.fail.clear("changed");
    unit.rig.lander.fail("open");
    unit.service.migrate();
    assert!(notices(&unit.events())[0].starts_with(&not_migrated("Task old")));
    assert_eq!(saved(&unit, "old").disposition, TaskDisposition::Pending);

    // A file it cannot read, or settle, is skipped; the rest still lands.
    unit.rig.lander.clear("open");
    unit.rig.vcs.fail.set("show");
    unit.rig.vcs.fail.set("remove");
    unit.service.migrate();
    let said = notices(&unit.events());
    assert_eq!(said.len(), 3, "{said:?}");
    assert!(said[0].contains("git show failed"));
    assert_eq!(said[2], migrated_notice(1));
    let unit = Rig::new(Vec::new()).unit();
    unit.rig.store.inner.save_task(&round_four("old")).unwrap();
    // Only the task changed it, so it is written, and that fails.
    unit.rig.vcs.file_at(BASE, "index.html", "old\n");
    unit.rig
        .vcs
        .file_at("polywright/old", "index.html", "new\n");
    project_file(&unit, "index.html", "old\n");
    unit.rig.lander.fail("resolve");
    unit.service.migrate();
    let said = notices(&unit.events());
    assert!(said[0].contains("couldn't resolve a test path"), "{said:?}");
}

// ── The owner's live example ────────────────────────────────────────────

/// Two tasks both add the app preview page (once a panel asset, now a
/// project file: the floor puts back any agent write in `.polywright/`): the
/// earlier panel task, and "Fix app preview panel path", a follow-up. In
/// round 4 git refused the merge (add/add) and Changes showed git's raw
/// output in a red banner. Now the second landing is a conflict with no
/// base, the conflict resolver settles it, and it lands; no git and no
/// merge-tool output reaches the user.
#[test]
fn two_tasks_that_add_the_same_panel_page_resolve_and_land() {
    use polywright_backend::TaskEvent;
    use polywright_backend::tools::DISPATCH_SPECIALIST;
    use polywright_core::conversation::MessageContent;
    use serde_json::json;

    const PAGE: &str = "web/app-preview/preview.html";
    let dispatch = |id: &str, title: &str| {
        call(
            id,
            DISPATCH_SPECIALIST,
            json!({"specialist": "coder", "title": title, "task": "Make the app preview page."}),
        )
    };
    let mut rig = Rig::new(vec![
        calls(vec![
            dispatch("a", "App preview panel"),
            dispatch("b", "Fix app preview panel path"),
        ]),
        reply("Started both."),
    ]);
    let landing = rig._temp.path().parent().unwrap().join("real-landing");
    rig.real_lander = Some(std::sync::Arc::new(polywright_landing::FsLander::new(
        &rig.project.root,
        &landing,
    )));
    let root = rig.project.root.clone();
    let mut h = rig.start();
    let conversation = h.open();
    h.say(&conversation, "Make an app preview panel, and fix its path");
    let first = h.task_started();
    let second = h.task_started();
    let requests = h.rig.backend.wait_started(2);
    let workdir = |task: &TaskId| {
        requests
            .iter()
            .find(|request| request.task == *task)
            .unwrap()
            .workdir
            .clone()
    };
    let write = |dir: &std::path::Path, text: &str| {
        let page = dir.join(PAGE);
        std::fs::create_dir_all(page.parent().unwrap()).unwrap();
        std::fs::write(page, text).unwrap();
    };
    write(&workdir(&first), "<iframe src=\"/preview\"></iframe>\n");
    write(&workdir(&second), "<iframe src=\"./preview/\"></iframe>\n");
    let finish = |h: &Harness, task: &TaskId, summary: &str| {
        h.rig.backend.emit(
            task,
            TaskEvent::Finished {
                task: task.clone(),
                status: TaskStatus::Succeeded,
                result: Some(TaskResult {
                    summary: summary.to_string(),
                    ..TaskResult::default()
                }),
            },
        );
    };

    // The earlier task lands as it is.
    finish(&h, &first, "Added the app preview panel.");
    h.next("the first landing", &|e| {
        matches!(e, Event::TaskUpdated(r)
            if r.id == first && r.disposition == TaskDisposition::Landed)
    });
    assert_eq!(
        std::fs::read_to_string(root.join(PAGE)).unwrap(),
        "<iframe src=\"/preview\"></iframe>\n"
    );

    // The follow-up conflicts with it: a file both added, so no base.
    finish(&h, &second, "Fixed the preview page's path.");
    let resolving = h.next("the follow-up resolving", &|e| {
        matches!(e, Event::TaskUpdated(r)
            if r.id == second && r.disposition == TaskDisposition::Resolving)
    });
    let Event::TaskUpdated(resolving) = resolving else {
        unreachable!("{resolving:?}")
    };
    assert_eq!(resolving.open_conflicts().len(), 1, "Resolving 1 conflict…");
    assert_eq!(resolving.open_conflicts()[0].path, PAGE);
    let resolver = h.rig.backend.wait_started(3)[2].clone();
    assert_eq!(resolver.specialist, CONFLICT_RESOLVER);
    let conflicts = &resolver
        .context
        .iter()
        .find(|(name, _)| name == "conflicts")
        .unwrap()
        .1;
    assert!(
        conflicts.contains("(no such file: both sides added it)"),
        "{conflicts}"
    );
    let marked = std::fs::read_to_string(resolver.workdir.join(PAGE)).unwrap();
    assert!(merge::has_markers(&marked), "{marked}");

    // The resolver keeps the later task's version, adjusted.
    let settled = "<iframe src=\"./preview/\" title=\"App preview\"></iframe>\n";
    std::fs::write(resolver.workdir.join(PAGE), settled).unwrap();
    let answer = json!({"files": [{
        "path": PAGE,
        "outcome": "merged",
        "why": "Kept the follow-up's fixed path and the earlier page's frame."
    }]});
    finish(&h, &resolver.task, &answer.to_string());
    h.next("the follow-up landed", &|e| {
        matches!(e, Event::TaskUpdated(r)
            if r.id == second && r.disposition == TaskDisposition::Landed)
    });
    assert_eq!(std::fs::read_to_string(root.join(PAGE)).unwrap(), settled);

    // Nothing git or a merge tool says ever reaches the user, and nothing
    // was an error.
    let all = h.all();
    for event in &all {
        let text = format!("{event:?}");
        for raw in ["CONFLICT (add/add)", "Automatic merge failed", "git merge"] {
            assert!(!text.contains(raw), "{raw} in {text}");
        }
    }
    assert!(!all.iter().any(|e| matches!(e, Event::Notice { .. })));
    // Each task posted its card; the resolver posted none of its own.
    let cards = all
        .iter()
        .filter(|e| {
            matches!(e, Event::MessageAdded { message, .. }
                if matches!(message.content, MessageContent::TaskStarted { .. }))
        })
        .count();
    assert_eq!(cards, 2);
    // History holds both, newest first. It is sent after the landing, so
    // wait for it rather than read the events seen so far.
    h.until("history with both tasks", &|seen| {
        seen.iter()
            .any(|e| matches!(e, Event::History(history) if history.len() == 2))
    });
    let history = h
        .all()
        .iter()
        .rev()
        .find_map(|e| match e {
            Event::History(history) => Some(history.clone()),
            _ => None,
        })
        .unwrap();
    assert_eq!(history[0].task, second);
    h.stop();
}

// ── Through the worker's commands ───────────────────────────────────────

#[test]
fn the_landing_commands_reach_the_service() {
    use polywright_core::Command;

    let mut h = Rig::new(Vec::new()).start();
    let gone = id("gone");
    let subject = Subject::Task(gone.clone());
    h.send(Command::LoadHistory);
    h.next("the history", &|e| matches!(e, Event::History(_)));
    h.send(Command::LoadDiff(gone.clone()));
    h.next("the diff", &|e| matches!(e, Event::Diff { .. }));
    h.send(Command::LandTask(gone.clone()));
    assert_eq!(h.refused(&subject), NOTHING_TO_LAND);
    h.send(Command::UndoTask(gone.clone()));
    assert_eq!(h.refused(&subject), NOTHING_TO_UNDO);
    h.send(Command::ResolveConflict {
        task: gone.clone(),
        path: "a.js".to_string(),
        choice: ConflictChoice::KeepMine,
    });
    // The task is gone: the tasks as they stand come first.
    assert!(matches!(
        h.next("the tasks", &|e| matches!(e, Event::Tasks(_))),
        Event::Tasks(_)
    ));
    h.refused(&Subject::Conflict {
        task: gone,
        path: "a.js".to_string(),
    });
    h.rig.store.fail.set("load_tasks");
    h.send(Command::LoadTasks);
    assert!(h.notice().starts_with("Could not read the task records: "));
    h.rig.store.fail.clear("load_tasks");
    h.send(Command::SetCommitLanded(true));
    let settings = std::sync::Arc::clone(&h.rig.settings);
    polywright_testkit::wait_until("the setting to be saved", &mut || {
        polywright_core::settings::SettingsStore::load(&settings.inner)
            .is_ok_and(|saved| saved.commit_landed)
    });
    h.stop();
}

#[test]
fn a_resolver_whose_copy_is_gone_still_lands_the_choices_it_made() {
    let unit = Rig::new(Vec::new()).unit();
    // A file the task removed, which the project changed: nothing to seed.
    let removed = Conflict {
        theirs: None,
        marked: None,
        ..conflict("gone.js")
    };
    conflicted(&unit, "t1", vec![conflict("b.js"), removed]);
    let resolver = resolver_of(&unit, "t1");
    assert!(!resolver.workdir.join("gone.js").exists());
    let workspace = unit.rig.lander.find(&resolver.id).unwrap();
    unit.rig.lander.close(&workspace).unwrap();
    let result = answer(&[
        ("b.js", Resolution::Ours, "newer"),
        ("gone.js", Resolution::Ours, "still used"),
    ]);
    finish_resolver(&unit, resolver, TaskStatus::Succeeded, &result);
    let task = saved(&unit, "t1");
    assert_eq!(task.disposition, TaskDisposition::Landed);
    assert_eq!(task.landing.unwrap().files, ["a.css", "b.js", "gone.js"]);
}

#[test]
fn a_resolver_s_theirs_is_a_suggestion_on_the_card_until_the_user_presses_it() {
    let unit = Rig::new(Vec::new()).unit();
    conflicted(&unit, "t1", vec![conflict("b.js")]);
    let resolver = resolver_of(&unit, "t1");
    finish_resolver(
        &unit,
        resolver,
        TaskStatus::Succeeded,
        &answer(&[("b.js", Resolution::Theirs, "the task's is newer")]),
    );
    // Nothing was written: the project's file is the user's, untouched.
    assert!(unit.rig.lander.resolved().is_empty());
    assert_eq!(
        std::fs::read_to_string(unit.rig.project.root.join("b.js")).unwrap(),
        "ours\n"
    );
    let task = saved(&unit, "t1");
    assert_eq!(task.disposition, TaskDisposition::NeedsYou);
    assert_eq!(
        task.open_conflicts()[0].unresolved.as_deref(),
        Some(
            "The conflict resolver suggests \"Use the task's\": the task's is newer. \
             It replaces the project's version of this file."
        )
    );
    // Pressing the card's button lands it through the lander.
    unit.service
        .choose_command(id("t1"), "b.js".to_string(), ConflictChoice::UseTheirs);
    unit.events();
    assert_eq!(
        unit.rig.lander.resolved(),
        [(id("t1"), "b.js".to_string(), Some(b"theirs\n".to_vec()))]
    );
    assert_eq!(saved(&unit, "t1").disposition, TaskDisposition::Landed);
}

#[test]
fn a_suggestion_is_named_by_the_button_that_would_carry_it_out() {
    assert_eq!(
        recommended("", false),
        "The conflict resolver suggests \"Use the task's\". It replaces the project's \
         version of this file."
    );
    assert_eq!(
        recommended("it was wrong.", true),
        "The conflict resolver suggests \"Undo it anyway\": it was wrong. It replaces the \
         project's version of this file."
    );
}
