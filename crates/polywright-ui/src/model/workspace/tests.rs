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
    workspace.apply_edit("todos", "/todos/0/done", EditValue::Bool(true));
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
    workspace.apply_edit("todos", "/owner/deeper", EditValue::Text("x".to_string()));
    let drawn = workspace
        .get("todos")
        .expect("todos")
        .drawn
        .clone()
        .expect("drew");
    assert!(drawn.edit_error.is_some());
    assert_eq!(drawn.tree, before);

    // A good edit clears the error.
    workspace.apply_edit("todos", "/owner", EditValue::Text("kim".to_string()));
    let drawn = workspace
        .get("todos")
        .expect("todos")
        .drawn
        .clone()
        .expect("drew");
    assert_eq!(drawn.edit_error, None);

    // Edits to views that are not there, or did not draw, go nowhere.
    workspace.apply_edit("broken", "/x", EditValue::Bool(true));
    workspace.apply_edit("missing", "/x", EditValue::Bool(true));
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

    // New content, and a new panel, are.
    let other = r#"{"components": [{"id": "root", "component": "Text", "text": "Hi"}]}"#;
    workspace.loaded(manifest(vec![
        view("todos", "Renamed", other, true),
        view("ideas", "Ideas", TODO_VIEW, true),
    ]));
    let changed: Vec<&str> = workspace.changed.iter().map(String::as_str).collect();
    assert_eq!(changed, ["ideas", "todos"]);

    // A panel that leaves takes its mark with it.
    workspace.loaded(manifest(vec![view("ideas", "Ideas", TODO_VIEW, true)]));
    let changed: Vec<&str> = workspace.changed.iter().map(String::as_str).collect();
    assert_eq!(changed, ["ideas"]);
}
