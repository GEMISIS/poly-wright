use polywright_core::task::{TaskDisposition, TaskRecord, TaskStatus};

use super::*;
use crate::tests::fixtures::{TODO_VIEW, view};

fn manifest(views: Vec<ViewSpec>) -> WorkspaceManifest {
    WorkspaceManifest { views }
}

#[test]
fn panels_arrive_with_the_workspace() {
    let mut workspace = Workspace {
        loading: true,
        ..Workspace::default()
    };
    workspace.pending.insert("todos".to_string());
    let broken = ViewSpec {
        error: Some("not a panel file: EOF".to_string()),
        ..view("broken", "Broken", TODO_VIEW, true)
    };
    workspace.loaded(manifest(vec![
        view("todos", "Todos", TODO_VIEW, false),
        broken,
    ]));
    assert!(!workspace.loading && workspace.pending.is_empty());
    assert!(!workspace.get("todos").expect("todos").broken());
    assert!(workspace.get("broken").expect("broken").broken());
    assert_eq!(workspace.get("missing"), None);
}

#[test]
fn a_stopped_worker_clears_what_was_waiting() {
    let mut workspace = Workspace {
        loading: true,
        ..Workspace::default()
    };
    workspace.pending.insert("x".to_string());
    workspace.worker_stopped();
    assert!(!workspace.loading && workspace.pending.is_empty());
}

#[test]
fn a_refusal_ends_the_wait_and_says_why() {
    let mut workspace = Workspace::default();
    workspace.pending.insert("x".to_string());
    workspace.refused("x".to_string(), "No.".to_string());
    assert!(workspace.pending.is_empty());
    assert_eq!(workspace.refusals["x"], "No.");
}

#[test]
fn new_content_from_a_later_workspace_is_marked_changed_until_seen() {
    let mut workspace = Workspace::default();
    workspace.loaded(manifest(vec![view("todos", "Todos", TODO_VIEW, true)]));
    assert!(
        workspace.changed.is_empty(),
        "the first workspace is not news"
    );

    // Renamed, kept or moved: the same content, not a change.
    workspace.loaded(manifest(vec![view("todos", "Renamed", TODO_VIEW, false)]));
    assert!(workspace.changed.is_empty());

    // New content is a change; a new panel is new.
    let other = r#"{"pipeui": 1, "ui": {"kind": "text", "text": "Hi"}}"#;
    workspace.loaded(manifest(vec![
        view("todos", "Renamed", other, true),
        view("ideas", "Ideas", TODO_VIEW, true),
    ]));
    let ids =
        |set: &std::collections::BTreeSet<String>| -> Vec<String> { set.iter().cloned().collect() };
    assert_eq!(ids(&workspace.changed), ["todos"]);
    assert_eq!(ids(&workspace.fresh), ["ideas"]);

    // A panel that leaves takes its mark with it.
    workspace.loaded(manifest(vec![view("ideas", "Ideas", TODO_VIEW, true)]));
    assert!(workspace.changed.is_empty());
    assert_eq!(ids(&workspace.fresh), ["ideas"]);
    workspace.loaded(manifest(Vec::new()));
    assert!(workspace.fresh.is_empty());

    // A panel a task landed is new, even before the workspace shows it.
    workspace.arrived(&["roadmap".to_string()]);
    assert_eq!(ids(&workspace.fresh), ["roadmap"]);
}

// ── Bound files and the versions tasks would leave ──────────────────────

fn files(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
    pairs
        .iter()
        .map(|(path, text)| (path.to_string(), text.to_string()))
        .collect()
}

fn task(id: &str) -> TaskId {
    TaskId(id.to_string())
}

/// Keep `version` as task `id`'s version of the panel `view`.
fn keep(workspace: &mut Workspace, view: &str, id: &str, version: BTreeMap<String, String>) {
    let title = format!("Task {id}");
    workspace.task_version(view.to_string(), task(id), title, version);
}

#[test]
fn a_panels_files_are_kept_and_leave_with_it() {
    let mut workspace = Workspace::default();
    let read = files(&[("docs/a.md", "# A")]);
    let large = BTreeMap::from([("docs/big.md".to_string(), 2_000_000)]);
    workspace.files_read("todos".to_string(), read.clone(), large.clone());
    assert_eq!(
        workspace.files["todos"],
        ViewFiles {
            text: read,
            too_large: large
        }
    );
    workspace.files_read("later".to_string(), BTreeMap::new(), BTreeMap::new());
    workspace.loaded(manifest(vec![view("later", "Later", TODO_VIEW, true)]));
    assert_eq!(workspace.files.keys().collect::<Vec<_>>(), ["later"]);
}

#[test]
fn task_versions_come_and_go() {
    let mut workspace = Workspace::default();
    let version = files(&[("docs/a.md", "by the task")]);
    keep(&mut workspace, "arch", "t1", version.clone());
    keep(&mut workspace, "arch", "t2", version.clone());
    keep(&mut workspace, "arch", "t1", version);
    let tasks: Vec<&str> = workspace.versions["arch"]
        .iter()
        .map(|version| version.task.0.as_str())
        .collect();
    assert_eq!(tasks, ["t2", "t1"], "a new version replaces the old one");
    keep(&mut workspace, "arch", "t1", BTreeMap::new());
    keep(&mut workspace, "arch", "t2", BTreeMap::new());
    assert!(
        workspace.versions.is_empty(),
        "applied or discarded, they go"
    );
}

/// Task `id`'s record, at `status` and `disposition`.
fn record(id: &str, status: TaskStatus, disposition: TaskDisposition) -> TaskRecord {
    TaskRecord {
        disposition,
        ..crate::tests::fixtures::task(id, &format!("Task {id}"), status)
    }
}

/// The tasks whose pills the panel `id` shows.
fn pilled(workspace: &Workspace, id: &str) -> Vec<String> {
    let pills = workspace.pills(id).into_iter();
    pills.map(|version| version.task.0.clone()).collect()
}

#[test]
fn a_task_heard_to_end_loses_its_versions_and_keeps_none() {
    let running = TaskStatus::Running { stage: None };
    let ends = [
        (TaskStatus::Succeeded, TaskDisposition::Pending),
        (
            TaskStatus::Failed {
                message: "no".into(),
            },
            TaskDisposition::Pending,
        ),
        (TaskStatus::Cancelled, TaskDisposition::Discarded),
        (running.clone(), TaskDisposition::Landed),
        (running.clone(), TaskDisposition::Resolving),
    ];
    for (status, disposition) in ends {
        let mut workspace = Workspace::default();
        keep(&mut workspace, "arch", "t1", files(&[("docs/a.md", "A")]));
        keep(&mut workspace, "notes", "t1", files(&[("docs/n.md", "N")]));
        keep(&mut workspace, "arch", "t2", files(&[("docs/a.md", "B")]));
        workspace.task_changed(&record("t2", running.clone(), TaskDisposition::Pending));
        let ended = record("t1", status, disposition);
        workspace.task_changed(&ended);
        workspace.task_changed(&ended);
        assert_eq!(pilled(&workspace, "arch"), ["t2"]);
        assert!(!workspace.versions.contains_key("notes"));
        keep(
            &mut workspace,
            "arch",
            "t1",
            files(&[("docs/a.md", "late")]),
        );
        assert_eq!(
            pilled(&workspace, "arch"),
            ["t2"],
            "a late version never shows"
        );
    }
}

#[test]
fn a_dismissed_pill_stays_hidden_until_a_task_changes_the_panel_again() {
    let mut workspace = Workspace::default();
    workspace.loaded(manifest(vec![view("todos", "Todos", TODO_VIEW, true)]));
    keep(&mut workspace, "todos", "t1", files(&[("docs/a.md", "A")]));
    keep(&mut workspace, "todos", "t2", files(&[("docs/a.md", "B")]));
    workspace.dismiss("todos");
    assert!(pilled(&workspace, "todos").is_empty());
    keep(&mut workspace, "todos", "t1", files(&[("docs/a.md", "A")]));
    assert!(pilled(&workspace, "todos").is_empty(), "the same version");
    keep(
        &mut workspace,
        "todos",
        "t1",
        files(&[("docs/a.md", "A, again")]),
    );
    assert_eq!(pilled(&workspace, "todos"), ["t1"], "a new one shows");
    keep(&mut workspace, "todos", "t2", BTreeMap::new());
    let key = ("todos".to_string(), task("t2"));
    assert!(!workspace.dismissed.contains_key(&key));
    workspace.dismiss("todos");
    let succeeded = record("t1", TaskStatus::Succeeded, TaskDisposition::Pending);
    workspace.task_changed(&succeeded);
    assert!(workspace.dismissed.is_empty(), "an ended task's go");
    let queued = record("t3", TaskStatus::Queued, TaskDisposition::Pending);
    workspace.task_changed(&queued);
    assert_eq!(workspace.ended.len(), 1, "a running task has not ended");
}
