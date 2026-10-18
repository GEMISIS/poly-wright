//! Generated views in the shell: listed after the built-in views, proposed
//! ones marked, drawn from real A2UI documents.

use eframe::egui::accesskit::Role;
use polywright_audio::Cue;
use polywright_core::workspace::{ViewSpec, WorkspaceManifest};
use polywright_core::{Command, Event};
use polywright_testkit::tracing_guard;

use super::Rig;
use crate::tests::fixtures::{TODO_VIEW, view};
use crate::views::ViewId;
use crate::views::generated::PROPOSED_NOTE;

/// A loaded rig whose workspace holds `views`.
fn with_views(views: Vec<ViewSpec>) -> Rig {
    let mut rig = Rig::new().loaded();
    rig.emit(Event::Workspace(WorkspaceManifest { views }));
    rig.harness.run();
    rig
}

#[test]
fn proposed_views_are_marked_and_can_be_accepted_or_removed() {
    let _trace = tracing_guard();
    let mut rig = with_views(vec![view("todos", "Todos", TODO_VIEW, false)]);
    assert!(rig.has_label("Generated"));
    rig.show("Todos (Proposed)");
    assert_eq!(
        rig.app().ui_state.view,
        ViewId::Generated("todos".to_string())
    );
    assert!(rig.has_label("Proposed"));
    assert!(rig.has_label(PROPOSED_NOTE));
    assert!(rig.has_label("Made for tests"));
    rig.cues.take();

    rig.click("Accept");
    assert_eq!(rig.commands(), [Command::AcceptView("todos".to_string())]);
    assert_eq!(rig.played(), [Cue::Confirm]);
    assert!(rig.has_label("Saving..."));
    rig.emit(Event::Workspace(WorkspaceManifest {
        views: vec![view("todos", "Todos", TODO_VIEW, false)],
    }));
    rig.harness.run();
    rig.click("Remove");
    assert_eq!(rig.commands(), [Command::RemoveView("todos".to_string())]);
}

#[test]
fn an_accepted_view_can_still_be_removed_and_then_says_it_is_gone() {
    let _trace = tracing_guard();
    let mut rig = with_views(vec![view("todos", "Todos", TODO_VIEW, true)]);
    rig.show("Todos");
    assert!(!rig.has_label("Proposed"));
    rig.click("Remove view");
    assert_eq!(rig.commands(), [Command::RemoveView("todos".to_string())]);
    rig.emit(Event::Workspace(WorkspaceManifest::default()));
    rig.harness.run();
    assert!(rig.has_label("This view is no longer in the workspace."));
    assert!(!rig.has_label("Generated"));
}

#[test]
fn edits_redraw_the_view_and_buttons_ask_the_project_agent() {
    let _trace = tracing_guard();
    let mut rig = with_views(vec![view("todos", "Todos", TODO_VIEW, true)]);
    rig.show("Todos");
    assert!(rig.has_label("Open todos"));
    rig.cues.take();

    rig.click("Write tests");
    rig.harness.run();
    let tree = rig.app().model.workspace.get("todos").cloned();
    let tree = format!("{tree:?}");
    assert!(tree.contains("checked: true"), "{tree}");
    assert_eq!(rig.played(), [Cue::ToggleOn]);

    rig.type_into(Role::TextInput, "Owner", "!");
    rig.harness.run();
    rig.click("Plan it");
    let commands = rig.commands();
    let expected = Command::ViewAction {
        view: "todos".to_string(),
        action: "plan".to_string(),
        context: r#"{"owner": "sam!"}"#.parse().expect("json"),
    };
    assert_eq!(commands, [expected]);
    assert!(rig.has_label("Sent \"plan\" to the Project Agent."));
}

#[test]
fn an_invalid_view_or_a_failed_edit_is_shown_honestly() {
    let _trace = tracing_guard();
    let bad_edit = r#"{"components": [
      {"id": "root", "component": "TextField", "label": "Deep", "value": {"path": "/owner/deeper"}}
     ], "data": {"owner": "sam"}}"#;
    let undescribed = ViewSpec {
        description: String::new(),
        ..view("broken", "Broken", r#"{"components": []}"#, true)
    };
    let mut rig = with_views(vec![undescribed, view("deep", "Deep", bad_edit, true)]);
    rig.show("Broken");
    assert!(rig.has_label_containing("This view could not be drawn: "));
    assert!(!rig.has_label("Made for tests"));
    rig.show("Deep");
    rig.type_into(Role::TextInput, "Deep", "x");
    rig.harness.run();
    assert!(rig.has_label_containing("That change could not be saved: "));
}
