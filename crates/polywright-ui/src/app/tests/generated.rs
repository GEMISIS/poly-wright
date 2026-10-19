//! Generated panels in the shell: listed in the nav after Project start,
//! proposed ones marked, drawn from real A2UI documents in the panel
//! container.

use eframe::egui::accesskit::Role;
use polywright_core::workspace::{ViewSpec, WorkspaceManifest};
use polywright_core::{Command, Event};
use polywright_testkit::tracing_guard;

use super::Rig;
use crate::screens::project::panel::PANEL_GONE;
use crate::tests::fixtures::{TODO_VIEW, view};
use crate::views::Page;
use crate::views::generated::PROPOSED_NOTE;
use crate::views::panel_frame::{ERROR_TITLE, FIX};

/// A loaded rig whose workspace holds `views`, the drawer closed.
fn with_views(views: Vec<ViewSpec>) -> Rig {
    let mut rig = Rig::new().loaded();
    rig.emit(Event::Workspace(WorkspaceManifest { views }));
    rig.harness.run();
    rig.click(crate::screens::project::drawer::CLOSE);
    rig
}

#[test]
fn proposed_panels_are_marked_and_can_be_kept_or_removed() {
    let _trace = tracing_guard();
    let mut rig = with_views(vec![view("todos", "Todos", TODO_VIEW, false)]);
    assert_eq!(rig.nav_value("Todos"), "proposed");
    rig.show("Todos");
    assert_eq!(
        rig.project_screen().ui_state.page,
        Page::Panel("todos".to_string())
    );
    assert!(rig.has_label(PROPOSED_NOTE));
    assert!(rig.has_label("Made for tests"));

    rig.click("Keep it");
    assert_eq!(rig.commands(), [Command::AcceptView("todos".to_string())]);
    assert!(rig.has_label("Saving…"));
    rig.emit(Event::Workspace(WorkspaceManifest {
        views: vec![view("todos", "Todos", TODO_VIEW, false)],
    }));
    rig.harness.run();
    rig.click("Remove");
    assert_eq!(rig.commands(), [Command::RemoveView("todos".to_string())]);
}

#[test]
fn a_panel_s_menu_removes_it_or_asks_the_agent_to_change_it() {
    let _trace = tracing_guard();
    let mut rig = with_views(vec![view("todos", "Todos", TODO_VIEW, true)]);
    rig.show("Todos");
    assert!(!rig.has_label(PROPOSED_NOTE));
    rig.click("Todos actions");
    rig.click("Ask the agent to change this panel");
    let ui_state = &rig.project_screen().ui_state;
    assert!(ui_state.drawer_open);
    assert_eq!(ui_state.composer, "Change the Todos panel: ");
    rig.click("Todos actions");
    rig.click("Remove panel");
    assert!(rig.commands().is_empty(), "it asks first");
    assert!(rig.has_label("Remove “Todos”?"));
    rig.click("Remove panel");
    assert_eq!(rig.commands(), [Command::RemoveView("todos".to_string())]);
    rig.emit(Event::Workspace(WorkspaceManifest::default()));
    rig.harness.run();
    assert!(rig.has_label(PANEL_GONE));
}

#[test]
fn edits_redraw_the_panel_and_buttons_ask_the_project_agent() {
    let _trace = tracing_guard();
    let mut rig = with_views(vec![view("todos", "Todos", TODO_VIEW, true)]);
    rig.show("Todos");
    assert!(rig.has_label("Open todos"));

    rig.click("Write tests");
    rig.harness.run();
    let tree = rig.project_screen().model.workspace.get("todos").cloned();
    let tree = format!("{tree:?}");
    assert!(tree.contains("checked: true"), "{tree}");

    rig.type_into(Role::TextInput, "Owner", "!");
    rig.harness.run();
    rig.click("Plan it");
    let expected = Command::ViewAction {
        view: "todos".to_string(),
        action: "plan".to_string(),
        context: r#"{"owner": "sam!"}"#.parse().expect("json"),
    };
    assert_eq!(rig.commands(), [expected]);
    assert!(rig.has_label("Sent “plan” to the Project Agent."));
}

#[test]
fn an_invalid_panel_or_a_failed_edit_is_shown_honestly() {
    let _trace = tracing_guard();
    let bad_edit = r#"{"components": [
      {"id": "root", "component": "TextField", "label": "Deep", "value": {"path": "/owner/deeper"}}
     ], "data": {"owner": "sam"}}"#;
    let undescribed = ViewSpec {
        description: String::new(),
        ..view("broken", "Broken", r#"{"components": []}"#, true)
    };
    let mut rig = with_views(vec![undescribed, view("deep", "Deep", bad_edit, true)]);
    assert_eq!(rig.nav_value("Broken"), "failed", "the nav marks it");
    rig.show("Broken");
    assert!(rig.has_label(ERROR_TITLE));
    assert!(!rig.has_label("Made for tests"));
    assert!(rig.has_label_containing("root"), "the error says why");
    assert!(rig.has_label(".polywright/panels/broken.json"));
    rig.show("Deep");
    rig.type_into(Role::TextInput, "Deep", "x");
    rig.harness.run();
    assert!(rig.has_label_containing("That change couldn’t be saved: "));
}

#[test]
fn the_ask_bar_scopes_its_question_to_the_panel() {
    let _trace = tracing_guard();
    let mut rig = with_views(vec![view("todos", "Todos", TODO_VIEW, true)]);
    rig.show("Todos");
    rig.type_into(
        Role::MultilineTextInput,
        "Question about Todos",
        "What is left?",
    );
    rig.click("Ask about Todos");
    assert_eq!(
        rig.commands(),
        [Command::SendMessage {
            conversation: crate::tests::fixtures::conv(),
            text: "What is left?".to_string(),
            panel: Some("todos".to_string()),
        }]
    );
    assert!(
        rig.project_screen().ui_state.drawer_open,
        "the drawer opens on it"
    );
}

#[test]
fn an_empty_panel_invites_the_agent_to_fill_it() {
    let _trace = tracing_guard();
    let empty = r#"{"components": [
      {"id": "root", "component": "List", "children": {"path": "/items", "componentId": "item"}},
      {"id": "item", "component": "Text", "text": {"path": "title"}}
     ], "data": {"items": []}}"#;
    let mut rig = with_views(vec![view("feedback", "Feedback", empty, true)]);
    rig.show("Feedback");
    assert!(rig.has_label("Nothing here yet"));
    assert!(rig.has_label(crate::views::generated::EMPTY));
    rig.click("Ask the agent");
    let ui_state = &rig.project_screen().ui_state;
    assert!(ui_state.drawer_open);
    assert_eq!(ui_state.composer, "Fill in the Feedback panel: ");
}

#[test]
fn a_panel_that_cannot_be_shown_offers_to_have_it_fixed() {
    let _trace = tracing_guard();
    let mut rig = with_views(vec![view(
        "broken",
        "Broken",
        r#"{"components": []}"#,
        true,
    )]);
    rig.show("Broken");
    rig.click(FIX);
    let sent = rig.commands();
    let [
        Command::SendMessage {
            text,
            panel: Some(panel),
            ..
        },
    ] = &sent[..]
    else {
        panic!("{sent:?}");
    };
    assert_eq!(panel, "broken");
    assert!(
        text.starts_with(
            "The “Broken” panel has an error. Its file, .polywright/panels/broken.json, says: "
        ),
        "{text}"
    );
    assert!(
        rig.project_screen().ui_state.drawer_open,
        "it shows the reply"
    );
}

#[test]
fn project_start_cards_say_how_each_panel_stands() {
    use crate::theme::Tone;
    use crate::views::generated::state_tone;
    let mut workspace = crate::model::workspace::Workspace::default();
    workspace.loaded(WorkspaceManifest {
        views: vec![
            view("a", "A", TODO_VIEW, true),
            view("b", "B", TODO_VIEW, false),
            view("c", "C", r#"{"components": []}"#, true),
        ],
    });
    let states: Vec<(&str, Tone)> = workspace.views.iter().map(state_tone).collect();
    assert_eq!(
        states,
        [
            ("ready", Tone::Success),
            ("proposed", Tone::Warning),
            ("failed", Tone::Danger)
        ]
    );
}

/// A panel holding a diagram whose API node knows its file and panel.
const DIAGRAM_VIEW: &str = r#"{"components": [
  {"id": "root", "component": "Diagram",
   "source": "flowchart LR\n  api[API] --> db[(DB)]",
   "details": {"api": {"text": "Serves requests.", "file": "src/api.ts", "panel": "todos"}}}
 ], "data": {}}"#;

#[test]
fn a_diagram_s_details_open_its_file_and_its_panel_and_ask_the_agent() {
    let _trace = tracing_guard();
    let mut rig = with_views(vec![
        view("todos", "Todos", TODO_VIEW, true),
        view("map", "Map", DIAGRAM_VIEW, true),
    ]);
    rig.show("Map");
    rig.launched_all();
    rig.click("API");
    assert!(rig.has_label("Serves requests."));
    rig.click("Open file");
    assert_eq!(
        rig.launched_all(),
        [],
        "nothing is revealed in the file manager"
    );
    assert_eq!(
        rig.project_screen().ui_state.page,
        Page::File("src/api.ts".to_string()),
        "the file opens in the editor"
    );
    rig.show("Map");
    rig.commands();
    rig.click("API");
    rig.click("Ask the Project Agent about this");
    let commands = rig.commands();
    assert!(
        matches!(
            commands.as_slice(),
            [Command::SendMessage { text, panel: Some(panel), .. }]
                if text.contains("“API”") && panel == "map"
        ),
        "{commands:?}"
    );
    assert!(rig.project_screen().ui_state.drawer_open);
    rig.click(crate::screens::project::drawer::CLOSE);
    rig.click("API");
    rig.click("Open panel");
    assert_eq!(
        rig.project_screen().ui_state.page,
        Page::Panel("todos".to_string())
    );
}
