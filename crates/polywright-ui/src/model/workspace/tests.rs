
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
