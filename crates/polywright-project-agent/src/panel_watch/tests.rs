//! The panels' watcher, pending versions, moving a panel and the files
//! specialists keep current, called on the service directly.

use std::sync::atomic::Ordering;
use std::time::Duration;

use chrono::Utc;
use polywright_core::manifest::ProjectManifest;
use polywright_core::settings::UserSettings;
use polywright_core::store::StateStore;
use polywright_core::task::{TaskDisposition, TaskStatus};
use polywright_core::workspace::ViewSpec;
use polywright_core::{Subject, TaskId};
use polywright_testkit::{TempProject, wait_until};
use serde_json::json;

use super::*;
use crate::tests::support::{Rig, Unit};

fn doc(files: &[&str]) -> Value {
    let sources: serde_json::Map<String, Value> = files
        .iter()
        .enumerate()
        .map(|(n, file)| (format!("f{n}"), json!({"kind": "file", "path": file})))
        .collect();
    json!({"pipeui": 1, "sources": sources})
}

fn view(id: &str, files: &[&str]) -> ViewSpec {
    ViewSpec {
        id: id.to_string(),
        title: format!("{id} title"),
        description: String::new(),
        doc: doc(files),
        accepted: true,
        storage: PanelStorage::Committed,
        error: None,
    }
}

fn unit() -> Unit {
    Rig::new(Vec::new()).unit()
}

fn save(unit: &Unit, views: Vec<ViewSpec>) -> WorkspaceManifest {
    let workspace = WorkspaceManifest { views };
    unit.rig.store.inner.save_workspace(&workspace).unwrap();
    workspace
}

fn write(root: &Path, path: &str, text: &str) {
    let file = root.join(path);
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(file, text).unwrap();
}

fn files(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
    pairs
        .iter()
        .map(|(path, text)| (path.to_string(), text.to_string()))
        .collect()
}

fn panel_files(view: &str, pairs: &[(&str, &str)], too_large: &[(&str, u64)]) -> Event {
    Event::PanelFiles {
        view: view.to_string(),
        files: files(pairs),
        too_large: too_large
            .iter()
            .map(|(path, size)| (path.to_string(), *size))
            .collect(),
    }
}

/// A look's events.
fn look(unit: &Unit) -> Vec<Event> {
    unit.service.look_at_panels();
    unit.events()
}

#[test]
fn a_look_sends_a_panels_files_once_and_again_when_they_change() {
    let unit = unit();
    let root = unit.rig.project.root.clone();
    write(&root, "docs/a.md", "# A");
    let workspace = save(&unit, vec![view("arch", &["docs/a.md", "docs/gone.md"])]);
    assert_eq!(
        look(&unit),
        [
            Event::Workspace(workspace.clone()),
            panel_files("arch", &[("docs/a.md", "# A")], &[]),
        ]
    );
    assert_eq!(look(&unit), [], "nothing changed");
    write(&root, "docs/a.md", "# A, again");
    assert_eq!(
        look(&unit),
        [panel_files("arch", &[("docs/a.md", "# A, again")], &[])]
    );
    let big = "x".repeat(usize::try_from(MAX_FILE_BYTES).unwrap() + 1);
    write(&root, "docs/gone.md", &big);
    assert_eq!(
        look(&unit),
        [panel_files(
            "arch",
            &[("docs/a.md", "# A, again")],
            &[("docs/gone.md", MAX_FILE_BYTES + 1)]
        )]
    );
    // Touched but the same: read again, and nothing to send.
    std::fs::write(root.join("docs/a.md"), "# A, again").unwrap();
    std::fs::File::options()
        .write(true)
        .open(root.join("docs/a.md"))
        .unwrap()
        .set_modified(SystemTime::UNIX_EPOCH + Duration::from_secs(1_000))
        .unwrap();
    assert_eq!(look(&unit), []);
}

#[test]
fn a_panel_that_binds_other_files_is_read_again() {
    let unit = unit();
    let root = unit.rig.project.root.clone();
    write(&root, "docs/a.md", "A");
    write(&root, "docs/b.md", "B");
    save(&unit, vec![view("arch", &["docs/a.md"])]);
    look(&unit);
    let workspace = save(&unit, vec![view("arch", &["docs/b.md"])]);
    assert_eq!(
        look(&unit),
        [
            Event::Workspace(workspace),
            panel_files("arch", &[("docs/b.md", "B")], &[]),
        ]
    );
}

#[test]
fn the_workspace_is_sent_only_when_the_ui_has_not_seen_it() {
    let unit = unit();
    let workspace = save(&unit, vec![view("arch", &[])]);
    unit.service.emit(Event::Workspace(workspace.clone()));
    assert_eq!(unit.events(), [Event::Workspace(workspace)]);
    assert_eq!(look(&unit), [], "the UI has it");
    let changed = save(&unit, vec![view("arch", &[]), view("plan", &[])]);
    assert_eq!(look(&unit), [Event::Workspace(changed)]);
}

#[test]
fn broken_panels_and_unreadable_workspaces_send_nothing() {
    let unit = unit();
    let root = unit.rig.project.root.clone();
    write(&root, "docs/a.md", "A");
    let broken = ViewSpec {
        error: Some("not a panel file".to_string()),
        ..view("arch", &["docs/a.md"])
    };
    let workspace = save(&unit, vec![broken]);
    assert_eq!(look(&unit), [Event::Workspace(workspace)]);
    unit.rig.store.fail.set("load_workspace");
    write(&root, "docs/a.md", "changed");
    assert_eq!(look(&unit), []);
}

#[test]
fn files_outside_the_project_are_never_read() {
    let temp = TempProject::new().with_file("a.md", "A");
    let root = temp.path();
    assert_eq!(resolve(root, "../a.md"), None);
    assert_eq!(resolve(root, "/etc/hosts"), None);
    assert_eq!(resolve(root, "a.md"), Some(root.join("a.md")));
    assert_eq!(stamp(root, "../a.md"), None);
    assert_eq!(stamp(root, "missing.md"), None);
    assert!(stamp(root, "a.md").is_some());
    assert_eq!(read_text(root, "."), None, "a folder is not a file");
    assert_eq!(read_text(root, "../a.md"), None);
    std::fs::write(root.join("bytes.bin"), [0xff, b'a']).unwrap();
    assert_eq!(read_text(root, "bytes.bin").as_deref(), Some("\u{fffd}a"));
}

// ── Running tasks' versions ─────────────────────────────────────────────

/// A running task whose workspace is `workdir`.
fn task(id: &str, workdir: &Path) -> TaskRecord {
    TaskRecord {
        id: TaskId(id.to_string()),
        conversation: None,
        specialist: "coder".to_string(),
        title: format!("Task {id}"),
        instructions: "Do it".to_string(),
        constraints: Vec::new(),
        workdir: workdir.to_path_buf(),
        branch: None,
        base: None,
        created_at: Utc::now(),
        status: TaskStatus::Running { stage: None },
        run_id: None,
        result: None,
        disposition: TaskDisposition::Pending,
        sub_agents: 0,
        auto_approved: Vec::new(),
        landing: None,
        resolves: None,
        ambiguous: false,
    }
}

fn pending(view: &str, task: &str, pairs: &[(&str, &str)]) -> Event {
    Event::PanelPending {
        view: view.to_string(),
        task: TaskId(task.to_string()),
        title: format!("Task {task}"),
        files: files(pairs),
    }
}

/// Only the pending versions among `events`.
fn pendings(events: Vec<Event>) -> Vec<Event> {
    events
        .into_iter()
        .filter(|event| matches!(event, Event::PanelPending { .. }))
        .collect()
}

#[test]
fn a_running_task_that_changes_a_bound_file_offers_its_version_until_it_ends() {
    let unit = unit();
    let root = unit.rig.project.root.clone();
    let workspace = TempProject::new();
    write(&root, "docs/a.md", "A now");
    write(&root, "docs/b.md", "B now");
    write(workspace.path(), "docs/a.md", "A by the task");
    write(workspace.path(), "docs/b.md", "B now");
    let big = "x".repeat(usize::try_from(MAX_FILE_BYTES).unwrap() + 1);
    write(workspace.path(), "docs/big.md", &big);
    let bound = ["docs/a.md", "docs/b.md", "docs/big.md", "docs/none.md"];
    save(&unit, vec![view("arch", &bound), view("other", &[])]);
    let mut record = task("t1", workspace.path());
    unit.rig.store.inner.save_task(&record).unwrap();
    assert_eq!(
        pendings(look(&unit)),
        [pending(
            "arch",
            "t1",
            &[("docs/a.md", "A by the task"), ("docs/b.md", "B now")]
        )],
        "the task's own files, and the project's for the rest; one too large \
         to show or not there is left out"
    );
    unit.service
        .panels
        .observe(&Event::TaskUpdated(Box::new(record.clone())));
    assert_eq!(look(&unit), [], "the same version is not sent again");
    record.status = TaskStatus::Succeeded;
    unit.rig.store.inner.save_task(&record).unwrap();
    unit.service.emit(Event::TaskUpdated(Box::new(record)));
    unit.events();
    assert_eq!(look(&unit), [pending("arch", "t1", &[])], "the pill goes");
    assert_eq!(look(&unit), []);
}

#[test]
fn a_pill_goes_when_the_task_s_last_update_came_before_its_record_ended() {
    let unit = unit();
    let workspace = TempProject::new();
    write(workspace.path(), "docs/a.md", "A by the task");
    save(&unit, vec![view("arch", &["docs/a.md"])]);
    let mut record = task("t1", workspace.path());
    unit.rig.store.inner.save_task(&record).unwrap();
    let version = pending("arch", "t1", &[("docs/a.md", "A by the task")]);
    assert_eq!(pendings(look(&unit)), [version]);
    // The task's last update is heard while its record still says it runs.
    unit.service
        .panels
        .observe(&Event::TaskUpdated(Box::new(record.clone())));
    assert_eq!(look(&unit), []);
    // Then its record ends, with no update to say so.
    record.status = TaskStatus::Failed {
        message: "It stopped".to_string(),
    };
    unit.rig.store.inner.save_task(&record).unwrap();
    assert_eq!(
        look(&unit),
        [pending("arch", "t1", &[])],
        "a version shown is checked every look"
    );
    assert_eq!(look(&unit), []);
}

#[test]
fn a_pill_goes_when_its_task_is_heard_to_end_whatever_its_record_says() {
    let ends: [fn(&mut TaskRecord); 6] = [
        |record| record.status = TaskStatus::Succeeded,
        |record| record.status = TaskStatus::Cancelled,
        |record| record.disposition = TaskDisposition::Landed,
        |record| record.disposition = TaskDisposition::Discarded,
        |record| record.disposition = TaskDisposition::Resolving,
        |record| record.disposition = TaskDisposition::Undone,
    ];
    for end in ends {
        let unit = unit();
        let workspace = TempProject::new();
        write(workspace.path(), "docs/a.md", "A by the task");
        save(&unit, vec![view("arch", &["docs/a.md"])]);
        let record = task("t1", workspace.path());
        unit.rig.store.inner.save_task(&record).unwrap();
        assert_eq!(pendings(look(&unit)).len(), 1);
        let mut ended = record.clone();
        end(&mut ended);
        unit.service.emit(Event::TaskUpdated(Box::new(ended)));
        // A late update, saved after the end, says it runs.
        unit.service
            .panels
            .observe(&Event::TaskUpdated(Box::new(record)));
        unit.events();
        assert_eq!(look(&unit), [pending("arch", "t1", &[])], "the pill goes");
        assert_eq!(look(&unit), [], "and stays gone");
    }
}

#[test]
fn the_look_after_the_last_task_ends_checks_the_versions_once_more() {
    let unit = unit();
    let root = unit.rig.project.root.clone();
    let workspace = TempProject::new();
    write(&root, "docs/a.md", "A");
    write(workspace.path(), "docs/a.md", "A");
    save(&unit, vec![view("arch", &["docs/a.md"])]);
    let record = task("t1", workspace.path());
    unit.rig.store.inner.save_task(&record).unwrap();
    unit.service
        .state()
        .tasks
        .insert(record.id.clone(), live(&record));
    assert_eq!(pendings(look(&unit)), [], "nothing changed yet");
    // Its last change, and it is followed no more, with no update.
    write(workspace.path(), "docs/a.md", "A by the task");
    unit.service.state().tasks.clear();
    assert_eq!(
        pendings(look(&unit)),
        [pending("arch", "t1", &[("docs/a.md", "A by the task")])]
    );
}

/// `record` as a live task.
fn live(record: &TaskRecord) -> crate::tasks::LiveTask {
    crate::tasks::LiveTask {
        record: record.clone(),
        activity: polywright_core::ActivityId(1),
        caller: None,
        scout: None,
        filing: false,
        interactions: BTreeMap::new(),
        doing: Default::default(),
        stopping: false,
        accepts: None,
        retry: crate::retired::Retry::Never,
    }
}

#[test]
fn a_running_task_s_workspace_is_looked_at_every_time() {
    let unit = unit();
    let root = unit.rig.project.root.clone();
    let workspace = TempProject::new();
    write(&root, "docs/a.md", "A");
    write(workspace.path(), "docs/a.md", "A");
    save(&unit, vec![view("arch", &["docs/a.md"])]);
    let record = task("t1", workspace.path());
    unit.rig.store.inner.save_task(&record).unwrap();
    assert_eq!(pendings(look(&unit)), [], "nothing changed yet");
    // The task is live: its workspace changes without an event.
    unit.service
        .state()
        .tasks
        .insert(record.id.clone(), live(&record));
    write(workspace.path(), "docs/a.md", "A, being changed");
    assert_eq!(
        pendings(look(&unit)),
        [pending("arch", "t1", &[("docs/a.md", "A, being changed")])]
    );
}

#[test]
fn a_task_that_changes_the_panel_itself_offers_the_panel_and_what_it_binds() {
    let unit = unit();
    let root = unit.rig.project.root.clone();
    let workspace = TempProject::new();
    write(&root, "docs/a.md", "A");
    write(&root, "docs/c.md", "C");
    write(workspace.path(), "docs/a.md", "A");
    write(workspace.path(), "docs/c.md", "C");
    save(&unit, vec![view("arch", &["docs/a.md"])]);
    let theirs = panel::to_json(&view("arch", &["docs/c.md"]).panel_file());
    write(workspace.path(), ".polywright/panels/arch.json", &theirs);
    let record = task("t1", workspace.path());
    unit.rig.store.inner.save_task(&record).unwrap();
    assert_eq!(
        pendings(look(&unit)),
        [pending(
            "arch",
            "t1",
            &[
                ("docs/c.md", "C"),
                (".polywright/panels/arch.json", &theirs)
            ]
        )]
    );
}

#[test]
fn a_task_that_adds_a_panel_offers_it_too() {
    let unit = unit();
    let workspace = TempProject::new();
    save(&unit, vec![view("arch", &[])]);
    let added = panel::to_json(&view("new", &["docs/n.md"]).panel_file());
    write(workspace.path(), ".polywright/panels/new.json", &added);
    write(workspace.path(), "docs/n.md", "N");
    write(workspace.path(), ".polywright/panels/broken.json", "{");
    write(workspace.path(), ".polywright/panels/Bad Name.json", "{}");
    write(workspace.path(), ".polywright/panels/notes.md", "notes");
    let record = task("t1", workspace.path());
    unit.rig.store.inner.save_task(&record).unwrap();
    assert_eq!(
        pendings(look(&unit)),
        [pending(
            "new",
            "t1",
            &[("docs/n.md", "N"), (".polywright/panels/new.json", &added)]
        )],
        "a broken new panel and a name that is not an id offer nothing"
    );
}

#[test]
fn a_task_that_removes_a_bound_file_offers_the_panel_without_it() {
    let unit = unit();
    let root = unit.rig.project.root.clone();
    let workspace = TempProject::new();
    write(&root, "docs/a.md", "A");
    save(&unit, vec![view("arch", &["docs/a.md"])]);
    let record = task("t1", workspace.path());
    unit.rig.store.inner.save_task(&record).unwrap();
    assert_eq!(pendings(look(&unit)), [pending("arch", "t1", &[])]);
}

#[test]
fn only_running_tasks_offer_versions() {
    let unit = unit();
    let workspace = TempProject::new();
    write(workspace.path(), "docs/a.md", "A by the task");
    save(&unit, vec![view("arch", &["docs/a.md"])]);
    let finished = TaskRecord {
        status: TaskStatus::Succeeded,
        ..task("t1", workspace.path())
    };
    let resolver = TaskRecord {
        resolves: Some(TaskId("t1".to_string())),
        ..task("t2", workspace.path())
    };
    for record in [finished, resolver] {
        unit.rig.store.inner.save_task(&record).unwrap();
    }
    assert_eq!(pendings(look(&unit)), []);
}

#[test]
fn tasks_that_cannot_be_read_offer_nothing() {
    let unit = unit();
    let workspace = TempProject::new();
    write(workspace.path(), "docs/a.md", "A by the task");
    save(&unit, vec![view("arch", &["docs/a.md"])]);
    let record = task("t1", workspace.path());
    unit.rig.store.inner.save_task(&record).unwrap();
    unit.rig.store.fail.set("load_tasks");
    assert_eq!(pendings(look(&unit)), []);
    unit.rig.store.fail.clear("load_tasks");
    unit.service
        .panels
        .observe(&Event::TaskUpdated(Box::new(record)));
    assert_eq!(
        pendings(look(&unit)),
        [pending("arch", "t1", &[("docs/a.md", "A by the task")])]
    );
}

// ── Panels a task keeps on this machine ─────────────────────────────────

/// Write `view` as a local panel file under `root`.
fn local(root: &Path, view: &ViewSpec) -> String {
    let text = panel::to_json(&view.panel_file());
    write(root, &local_panel_file(&view.id), &text);
    text
}

#[test]
fn a_task_that_keeps_panels_on_this_machine_offers_them_too() {
    let unit = unit();
    let root = unit.rig.project.root.clone();
    let workspace = TempProject::new();
    let mine = ViewSpec {
        storage: PanelStorage::Local,
        ..view("mine", &[])
    };
    save(&unit, vec![mine.clone(), view("same", &[])]);
    local(&root, &view("same", &[]));
    local(workspace.path(), &view("same", &[]));
    let theirs = local(workspace.path(), &view("mine", &["docs/m.md"]));
    let added = local(workspace.path(), &view("notes", &[]));
    write(
        workspace.path(),
        ".polywright/local/panels/Bad Name.json",
        "{}",
    );
    let folder = workspace
        .path()
        .join(".polywright/local/panels/folder.json");
    std::fs::create_dir_all(folder).unwrap();
    write(&root, "docs/m.md", "M");
    write(workspace.path(), "docs/m.md", "M");
    let record = task("t1", workspace.path());
    unit.rig.store.inner.save_task(&record).unwrap();
    assert_eq!(
        pendings(look(&unit)),
        [
            pending(
                "mine",
                "t1",
                &[
                    ("docs/m.md", "M"),
                    (".polywright/panels/mine.json", &theirs)
                ]
            ),
            pending("notes", "t1", &[(".polywright/panels/notes.json", &added)]),
        ],
        "a panel the project has as it is, a name that is not an id, or a folder, offers nothing"
    );
}

// ── The watcher ─────────────────────────────────────────────────────────

#[test]
fn the_watcher_looks_until_polywright_closes() {
    let unit = unit();
    let root = unit.rig.project.root.clone();
    write(&root, "docs/a.md", "A");
    save(&unit, vec![view("arch", &["docs/a.md"])]);
    unit.service.panel_poll_ms.store(5, Ordering::SeqCst);
    unit.service.watch_panels();
    unit.service.watch_panels();
    let mut seen = Vec::new();
    wait_until("the watcher to read the panel's file", &mut || {
        seen.extend(unit.link.drain());
        seen.contains(&panel_files("arch", &[("docs/a.md", "A")], &[]))
    });
    write(&root, "docs/a.md", "A, changed");
    wait_until("the watcher to see the change", &mut || {
        seen.extend(unit.link.drain());
        seen.contains(&panel_files("arch", &[("docs/a.md", "A, changed")], &[]))
    });
    unit.service.closing.store(true, Ordering::SeqCst);
    // Wait for the watcher itself to end, not for a while.
    wait_until("the watcher to stop", &mut || {
        lock(&unit.service.panels.watcher)
            .as_ref()
            .is_some_and(tokio::task::JoinHandle::is_finished)
    });
    unit.link.drain();
    write(&root, "docs/a.md", "A, after closing");
    assert_eq!(unit.link.drain(), [], "the watcher stopped");
}

// ── Moving a panel ──────────────────────────────────────────────────────

fn moved(unit: &Unit) -> ViewSpec {
    unit.rig.store.inner.load_workspace().unwrap().views[0].clone()
}

fn refusal(unit: &Unit) -> String {
    unit.events()
        .into_iter()
        .find_map(|event| match event {
            Event::Refused {
                subject: Subject::View(_),
                message,
            } => Some(message),
            _ => None,
        })
        .expect("a refusal")
}

#[test]
fn a_panel_moves_to_this_machine_with_its_docs_and_back() {
    let unit = unit();
    let root = unit.rig.project.root.clone();
    write(&root, "docs/a.md", "A");
    write(&root, "README.md", "R");
    save(&unit, vec![view("arch", &["docs/a.md", "README.md"])]);
    unit.service
        .move_panel("arch", PanelStorage::Local, &["docs/a.md".to_string()]);
    let local = moved(&unit);
    assert_eq!(local.storage, PanelStorage::Local);
    assert_eq!(
        local.doc,
        doc(&[".polywright/local/docs/a.md", "README.md"])
    );
    assert!(!root.join("docs/a.md").exists());
    assert!(root.join(".polywright/local/docs/a.md").is_file());
    assert!(matches!(&unit.events()[..], [Event::Workspace(w)] if w.views[0] == local));
    let back = [".polywright/local/docs/a.md".to_string()];
    unit.service
        .move_panel("arch", PanelStorage::Committed, &back);
    assert_eq!(moved(&unit), view("arch", &["docs/a.md", "README.md"]));
    assert_eq!(
        std::fs::read_to_string(root.join("docs/a.md")).unwrap(),
        "A"
    );
}

#[test]
fn a_panel_moves_alone_when_its_files_stay() {
    let unit = unit();
    save(&unit, vec![view("arch", &["docs/a.md"])]);
    unit.service.move_panel("arch", PanelStorage::Local, &[]);
    assert_eq!(moved(&unit).storage, PanelStorage::Local);
    assert_eq!(moved(&unit).doc, doc(&["docs/a.md"]));
}

#[test]
fn a_move_that_cannot_happen_says_why_and_changes_nothing() {
    let unit = unit();
    let root = unit.rig.project.root.clone();
    write(&root, "docs/a.md", "A");
    write(&root, "docs/b.md", "B");
    write(&root, ".polywright/local/docs/b.md", "already");
    write(&root, "src/c.md", "C");
    let workspace = save(
        &unit,
        vec![view(
            "arch",
            &["docs/a.md", "docs/b.md", "src/c.md", "docs/none.md"],
        )],
    );
    let refused = |files: &[&str]| {
        let files: Vec<String> = files.iter().map(|file| file.to_string()).collect();
        unit.service.move_panel("arch", PanelStorage::Local, &files);
        refusal(&unit)
    };
    assert_eq!(
        refused(&["index.html"]),
        "index.html isn't one of this panel's files."
    );
    assert!(refused(&["src/c.md"]).starts_with("src/c.md stays where it is"));
    assert_eq!(
        refused(&["docs/none.md"]),
        "docs/none.md isn't there to move."
    );
    assert_eq!(
        refused(&["docs/b.md"]),
        ".polywright/local/docs/b.md is there already. Move or remove it first."
    );
    unit.service.move_panel("gone", PanelStorage::Local, &[]);
    assert_eq!(refusal(&unit), "There is no view called \"gone\".");
    assert_eq!(unit.rig.store.inner.load_workspace().unwrap(), workspace);
    assert!(root.join("docs/a.md").is_file());
}

#[test]
fn a_broken_panel_does_not_move() {
    let unit = unit();
    let broken = ViewSpec {
        error: Some("not a panel file".to_string()),
        ..view("arch", &[])
    };
    save(&unit, vec![broken]);
    unit.service.move_panel("arch", PanelStorage::Local, &[]);
    assert_eq!(refusal(&unit), BROKEN_PANEL);
}

#[test]
fn files_go_back_when_one_cannot_move_or_the_panel_cannot_be_saved() {
    let unit = unit();
    let root = unit.rig.project.root.clone();
    write(&root, "docs/a.md", "A");
    write(&root, ".polywright/data/r.json", "[]");
    // `local/data` is a file, so nothing can go inside it.
    write(&root, ".polywright/local/data", "");
    save(
        &unit,
        vec![view("arch", &["docs/a.md", ".polywright/data/r.json"])],
    );
    let both = [
        "docs/a.md".to_string(),
        ".polywright/data/r.json".to_string(),
    ];
    unit.service.move_panel("arch", PanelStorage::Local, &both);
    assert!(refusal(&unit).starts_with("Couldn't move .polywright/data/r.json: "));
    assert!(root.join("docs/a.md").is_file(), "the first one is back");
    assert!(!root.join(".polywright/local/docs/a.md").exists());
    unit.rig.store.fail.set("save_workspace");
    unit.service
        .move_panel("arch", PanelStorage::Local, &both[..1]);
    assert!(refusal(&unit).starts_with("Could not save the workspace"));
    assert!(root.join("docs/a.md").is_file(), "moved back");
    assert_eq!(moved(&unit).storage, PanelStorage::Committed);
}

#[test]
fn rebinding_reaches_every_file_node_of_the_file() {
    let mut value = json!({
        "pipeui": 1,
        "sources": {
            "a": {"kind": "file", "path": "docs/a.md"},
            "b": {"kind": "file", "path": "docs/b.md"},
            "c": {"kind": "files", "path": "docs/a.md"},
        },
        "sinks": {"save": {"kind": "file", "path": "docs/a.md"}},
        "transforms": {"t": {"kind": "file", "path": "docs/a.md"}},
    });
    rebind(&mut value, "docs/a.md", "x.md");
    assert_eq!(
        value,
        json!({
            "pipeui": 1,
            "sources": {
                "a": {"kind": "file", "path": "x.md"},
                "b": {"kind": "file", "path": "docs/b.md"},
                "c": {"kind": "files", "path": "docs/a.md"},
            },
            "sinks": {"save": {"kind": "file", "path": "x.md"}},
            "transforms": {"t": {"kind": "file", "path": "docs/a.md"}},
        })
    );
    let mut bare = json!({"pipeui": 1});
    rebind(&mut bare, "docs/a.md", "x.md");
    assert_eq!(bare, json!({"pipeui": 1}));
}

// ── Where panels go, and the files specialists keep current ─────────────

#[test]
fn new_panels_go_where_the_project_says_else_where_the_user_does() {
    let rig = Rig::new(Vec::new()).settings(UserSettings {
        panel_storage: PanelStorage::Local,
        ..UserSettings::default()
    });
    let unit = rig.unit();
    assert_eq!(unit.service.panel_storage(), PanelStorage::Local);
    let mut manifest = ProjectManifest::named("demo");
    manifest.panel_storage = Some(PanelStorage::Committed);
    unit.rig.store.inner.save_manifest(&manifest).unwrap();
    assert_eq!(unit.service.panel_storage(), PanelStorage::Committed);
}

fn takes_maintained() -> SpecialistDefinition {
    SpecialistDefinition {
        id: "coder".to_string(),
        name: "Coder".to_string(),
        description: "Changes code".to_string(),
        read_only: false,
        graph: json!({"inputs": [{"name": "task"}, {"name": MAINTAINED}]}),
    }
}

#[test]
fn specialists_that_take_it_learn_which_files_panels_show() {
    let unit = unit();
    assert_eq!(
        unit.service.maintained(&takes_maintained()),
        None,
        "no panels"
    );
    let described = ViewSpec {
        description: "How the parts fit".to_string(),
        ..view("arch", &["docs/architecture.md", "docs/a.md"])
    };
    let broken = ViewSpec {
        error: Some("broken".to_string()),
        ..view("broken", &["docs/hidden.md"])
    };
    save(&unit, vec![described, view("plan", &["docs/a.md"]), broken]);
    assert_eq!(
        unit.service.maintained(&takes_maintained()).as_deref(),
        Some(
            "docs/a.md — the arch title panel: How the parts fit; the plan title panel\n\
             docs/architecture.md — the arch title panel: How the parts fit"
        )
    );
    let other = SpecialistDefinition {
        graph: json!({"inputs": [{"name": "task"}]}),
        ..takes_maintained()
    };
    assert_eq!(unit.service.maintained(&other), None);
    let no_inputs = SpecialistDefinition {
        graph: json!({}),
        ..takes_maintained()
    };
    assert_eq!(unit.service.maintained(&no_inputs), None);
}

#[test]
fn only_a_new_panel_file_adds_a_panel() {
    let workspace = WorkspaceManifest::default();
    assert_eq!(
        added_panel(".polywright/panels/roadmap.json", &workspace),
        Some("roadmap".to_string())
    );
    for path in [
        "src/panels/roadmap.json",
        ".polywright/workspace.toml",
        ".polywright/panels/roadmap/data.md",
    ] {
        assert_eq!(added_panel(path, &workspace), None, "{path}");
    }
}
