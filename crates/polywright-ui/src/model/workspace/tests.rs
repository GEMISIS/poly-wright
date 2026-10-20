use polywright_core::task::{TaskDisposition, TaskRecord, TaskStatus};
use polywright_core::workspace::panel_file;

use super::*;
use crate::tests::fixtures::{TODO_VIEW, view};

fn manifest(views: Vec<ViewSpec>) -> WorkspaceManifest {
    WorkspaceManifest { views }
}

/// The checkbox's state in the view `id`'s tree, found by drawing it.
fn tree_of(workspace: &Workspace, id: &str) -> Node {
    let drawn = workspace.get(id).expect("the view").drawn.clone();
    drawn.expect("it drew").tree
}

#[test]
fn views_are_drawn_when_they_arrive_or_say_why_not() {
    let mut workspace = Workspace {
        loading: true,
        ..Workspace::default()
    };
    workspace.pending.insert("todos".to_string());
    workspace.loaded(manifest(vec![
        view("todos", "Todos", TODO_VIEW, false),
        view("broken", "Broken", r#"{"components": []}"#, true),
    ]));
    assert!(!workspace.loading && workspace.pending.is_empty());
    assert!(workspace.get("todos").expect("todos").drawn.is_ok());
    let broken = workspace.get("broken").expect("broken").drawn.clone();
    assert!(broken.expect_err("invalid").contains("root"));
    assert_eq!(workspace.get("missing"), None);
}

#[test]
fn edits_write_the_local_data_and_draw_again() {
    let mut workspace = Workspace::default();
    workspace.loaded(manifest(vec![view("todos", "Todos", TODO_VIEW, true)]));
    let before = tree_of(&workspace, "todos");
    workspace.apply_edit("todos", None, "/todos/0/done", EditValue::Bool(true));
    let after = tree_of(&workspace, "todos");
    assert_ne!(before, after);
    assert!(format!("{after:?}").contains("checked: true"));

    // An unchanged spec keeps the edited data across a reload; a changed one
    // starts again.
    workspace.loaded(manifest(vec![view("todos", "Todos", TODO_VIEW, true)]));
    assert_eq!(tree_of(&workspace, "todos"), after);
    workspace.loaded(manifest(vec![view("todos", "Renamed", TODO_VIEW, true)]));
    assert_eq!(tree_of(&workspace, "todos"), before);
}

#[test]
fn a_bad_edit_is_reported_and_leaves_the_tree() {
    let mut workspace = Workspace::default();
    workspace.loaded(manifest(vec![
        view("todos", "Todos", TODO_VIEW, true),
        view("broken", "Broken", "{}", true),
    ]));
    let before = tree_of(&workspace, "todos");
    workspace.apply_edit(
        "todos",
        None,
        "/owner/deeper",
        EditValue::Text("x".to_string()),
    );
    let drawn = workspace
        .get("todos")
        .expect("todos")
        .drawn
        .clone()
        .expect("drew");
    assert!(drawn.edit_error.is_some());
    assert_eq!(drawn.tree, before);

    // A good edit clears the error.
    workspace.apply_edit("todos", None, "/owner", EditValue::Text("kim".to_string()));
    let drawn = workspace
        .get("todos")
        .expect("todos")
        .drawn
        .clone()
        .expect("drew");
    assert_eq!(drawn.edit_error, None);

    // Edits to views that are not there, or did not draw, go nowhere.
    workspace.apply_edit("broken", None, "/x", EditValue::Bool(true));
    workspace.apply_edit("missing", None, "/x", EditValue::Bool(true));
    assert!(workspace.get("broken").expect("broken").drawn.is_err());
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
    let other = r#"{"components": [{"id": "root", "component": "Text", "text": "Hi"}]}"#;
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

/// The text of a panel file holding `spec`.
fn panel_text(spec: &ViewSpec) -> String {
    polywright_core::panel::to_json(&spec.panel_file())
}

/// Keep `version` as task `id`'s version of the view `view`.
fn keep(workspace: &mut Workspace, view: &str, id: &str, version: BTreeMap<String, String>) {
    let title = format!("Task {id}");
    workspace.task_version(view.to_string(), task(id), title, version);
}

#[test]
fn a_views_files_redraw_it_and_leave_with_it() {
    let mut workspace = Workspace::default();
    workspace.loaded(manifest(vec![view("todos", "Todos", TODO_VIEW, true)]));
    workspace.apply_edit("todos", None, "/todos/0/done", EditValue::Bool(true));
    let edited = tree_of(&workspace, "todos");
    let read = files(&[("docs/a.md", "# A")]);
    let large = BTreeMap::from([("docs/big.md".to_string(), 2_000_000)]);
    workspace.files_read("todos".to_string(), read.clone(), large.clone());
    assert_ne!(
        tree_of(&workspace, "todos"),
        edited,
        "drawn again from its document"
    );
    assert_eq!(
        workspace.files["todos"],
        ViewFiles {
            text: read,
            too_large: large
        }
    );
    // Files for a view not drawn yet are kept for when it is.
    let later = files(&[("x.md", "X")]);
    workspace.files_read("later".to_string(), later, BTreeMap::new());
    workspace.loaded(manifest(vec![
        view("todos", "Todos", TODO_VIEW, true),
        view("later", "Later", TODO_VIEW, true),
    ]));
    assert!(workspace.get("later").expect("later").drawn.is_ok());
    workspace.loaded(manifest(vec![view("later", "Later", TODO_VIEW, true)]));
    assert_eq!(workspace.files.keys().collect::<Vec<_>>(), ["later"]);
}

#[test]
fn a_panel_whose_file_is_broken_draws_its_error() {
    let mut workspace = Workspace::default();
    let broken = ViewSpec {
        error: Some("not a panel file: EOF".to_string()),
        ..view("arch", "Arch", TODO_VIEW, true)
    };
    workspace.loaded(manifest(vec![broken]));
    let drawn = workspace.get("arch").expect("arch").drawn.clone();
    assert_eq!(drawn, Err("not a panel file: EOF".to_string()));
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

#[test]
fn a_preview_shows_the_tasks_version_until_the_user_goes_back() {
    let mut workspace = Workspace::default();
    workspace.loaded(manifest(vec![view("todos", "Todos", TODO_VIEW, false)]));
    let theirs = view("todos", "Todos, by the task", TODO_VIEW, true);
    let mut version = files(&[("docs/a.md", "A")]);
    version.insert(panel_file("todos"), panel_text(&theirs));
    keep(&mut workspace, "todos", "t1", version);
    workspace.preview("todos", &task("t1"));
    let shown = workspace.shown("todos").expect("shown");
    assert_eq!(shown.spec.title, "Todos, by the task");
    assert!(!shown.spec.accepted, "as accepted as the panel is");
    assert_eq!(workspace.get("todos").expect("todos").spec.title, "Todos");
    // Edits go to what is shown.
    workspace.apply_edit("todos", None, "/todos/0/done", EditValue::Bool(true));
    let previewed = workspace.previews["todos"]
        .view
        .drawn
        .clone()
        .expect("drew");
    assert!(format!("{:?}", previewed.tree).contains("checked: true"));
    assert!(!format!("{:?}", tree_of(&workspace, "todos")).contains("checked: true"));
    // A reload keeps the preview; a new version of it shows at once.
    workspace.loaded(manifest(vec![view("todos", "Todos", TODO_VIEW, true)]));
    assert_eq!(workspace.previews["todos"].task, task("t1"));
    let newer = BTreeMap::from([(panel_file("todos"), "{".to_string())]);
    keep(&mut workspace, "todos", "t1", newer);
    let broken = workspace.shown("todos").expect("shown").drawn.clone();
    assert!(broken.expect_err("broken").starts_with("not a panel file"));
    workspace.back_to_current("todos");
    assert_eq!(workspace.shown("todos").expect("shown").spec.title, "Todos");
}

#[test]
fn a_preview_ends_with_its_version() {
    let mut workspace = Workspace::default();
    workspace.loaded(manifest(vec![view("todos", "Todos", TODO_VIEW, true)]));
    keep(&mut workspace, "todos", "t1", files(&[("docs/a.md", "A")]));
    keep(&mut workspace, "todos", "t2", files(&[("docs/a.md", "B")]));
    workspace.preview("todos", &task("t1"));
    assert_eq!(
        workspace.shown("todos").expect("shown").spec,
        workspace.get("todos").expect("todos").spec,
        "without its own panel file, the task's version is the panel's"
    );
    keep(&mut workspace, "todos", "t2", files(&[("docs/a.md", "C")]));
    assert_eq!(
        workspace.previews["todos"].task,
        task("t1"),
        "another task's news"
    );
    keep(&mut workspace, "todos", "t1", BTreeMap::new());
    assert!(workspace.previews.is_empty(), "applied or discarded");
    workspace.preview("todos", &task("t9"));
    assert!(workspace.previews.is_empty(), "no such version");
}

/// Task `id`'s record, at `status` and `disposition`.
fn record(id: &str, status: TaskStatus, disposition: TaskDisposition) -> TaskRecord {
    TaskRecord {
        disposition,
        ..crate::tests::fixtures::task(id, &format!("Task {id}"), status)
    }
}

/// The tasks whose pills the view `id` shows.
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
        workspace.task_changed(
            &record("t2", running.clone(), TaskDisposition::Pending),
            0.0,
        );
        workspace.task_changed(&record("t1", status, disposition), 0.0);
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
fn a_preview_returns_to_the_panel_when_its_task_ends() {
    let mut workspace = Workspace::default();
    workspace.loaded(manifest(vec![view("todos", "Todos", TODO_VIEW, true)]));
    keep(&mut workspace, "todos", "t1", files(&[("docs/a.md", "A")]));
    workspace.preview("todos", &task("t1"));
    let succeeded = record("t1", TaskStatus::Succeeded, TaskDisposition::Pending);
    workspace.task_changed(&succeeded, 3.0);
    assert!(workspace.previews.is_empty());
    assert_eq!(workspace.updated_by["todos"], ("Task t1".to_string(), 3.0));
    let landed = record("t1", TaskStatus::Succeeded, TaskDisposition::Landed);
    workspace.task_changed(&landed, 9.0);
    assert_eq!(workspace.updated_by["todos"].1, 3.0, "heard once");
    // Stopped: back, with nothing to say.
    keep(&mut workspace, "todos", "t2", files(&[("docs/a.md", "B")]));
    workspace.preview("todos", &task("t2"));
    workspace.task_changed(
        &record("t2", TaskStatus::Cancelled, TaskDisposition::Pending),
        4.0,
    );
    assert!(workspace.previews.is_empty());
    assert_eq!(workspace.updated_by["todos"].0, "Task t1");
}

#[test]
fn a_preview_whose_version_went_first_notes_its_task_when_it_ends() {
    let mut workspace = Workspace::default();
    workspace.loaded(manifest(vec![
        view("todos", "Todos", TODO_VIEW, true),
        view("more", "More", TODO_VIEW, true),
    ]));
    for id in ["todos", "more"] {
        keep(&mut workspace, id, "t1", files(&[("docs/a.md", "A")]));
        workspace.preview(id, &task("t1"));
        keep(&mut workspace, id, "t1", BTreeMap::new());
    }
    assert!(workspace.previews.is_empty());
    workspace.back_to_current("more");
    workspace.task_changed(
        &record("t1", TaskStatus::Succeeded, TaskDisposition::Pending),
        2.0,
    );
    let noted: Vec<&String> = workspace.updated_by.keys().collect();
    assert_eq!(noted, ["todos"], "a preview the user left says nothing");
}

#[test]
fn a_dismissed_pill_stays_hidden_until_a_task_changes_the_panel_again() {
    let mut workspace = Workspace::default();
    workspace.loaded(manifest(vec![view("todos", "Todos", TODO_VIEW, true)]));
    keep(&mut workspace, "todos", "t1", files(&[("docs/a.md", "A")]));
    keep(&mut workspace, "todos", "t2", files(&[("docs/a.md", "B")]));
    workspace.preview("todos", &task("t2"));
    workspace.dismiss("todos");
    assert!(pilled(&workspace, "todos").is_empty());
    assert!(workspace.previews.is_empty(), "its preview ends");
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
    workspace.task_changed(&succeeded, 0.0);
    assert!(workspace.dismissed.is_empty(), "an ended task's go");
    let queued = record("t3", TaskStatus::Queued, TaskDisposition::Pending);
    workspace.task_changed(&queued, 0.0);
    assert_eq!(workspace.ended.len(), 1, "a running task has not ended");
}

#[test]
fn a_panel_a_task_adds_previews_from_its_file_alone() {
    let mut workspace = Workspace::default();
    let added = view("new", "New", TODO_VIEW, false);
    let version = BTreeMap::from([(panel_file("new"), panel_text(&added))]);
    keep(&mut workspace, "new", "t1", version);
    workspace.preview("new", &task("t1"));
    let shown = workspace.shown("new").expect("shown");
    assert_eq!(shown.spec.title, "New");
    assert!(shown.spec.accepted);
    keep(&mut workspace, "ghost", "t1", files(&[("docs/a.md", "A")]));
    workspace.preview("ghost", &task("t1"));
    assert_eq!(workspace.shown("ghost"), None, "nothing to draw it from");
}

#[test]
fn an_edit_of_a_view_s_own_state_file_writes_it_and_returns_its_text() {
    const STATE: &str = ".polywright/panels/todos/state.json";
    let mut workspace = Workspace::default();
    workspace.loaded(manifest(vec![
        view("todos", "Todos", TODO_VIEW, true),
        view("broken", "Broken", "{}", true),
    ]));
    let text = workspace
        .apply_edit("todos", Some(STATE), "/in", EditValue::Json(2.5.into()))
        .expect("written");
    assert!(text.contains("\"in\": 2.5"), "{text}");
    assert_eq!(workspace.files["todos"].text[STATE], text);
    // A pointer that can't be written is reported in place.
    let none = workspace.apply_edit("todos", Some(STATE), "/in/deeper", EditValue::Bool(true));
    assert_eq!(none, None);
    let drawn = workspace
        .get("todos")
        .expect("todos")
        .drawn
        .clone()
        .expect("drew");
    assert!(drawn.edit_error.is_some());
    // Views that are not there, or did not draw, write nothing.
    assert_eq!(
        workspace.apply_edit("broken", Some(STATE), "/x", EditValue::Bool(true)),
        None
    );
    assert_eq!(
        workspace.apply_edit("missing", Some(STATE), "/x", EditValue::Bool(true)),
        None
    );
}
