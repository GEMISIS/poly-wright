//! The project window's frame: the toolbar's agent pill and its popover,
//! the status bar's pace, the nav's states and its context menu, renaming,
//! reordering and removing panels, and the panel container's header, menu
//! and ask bar.

use eframe::egui::{self, Key, accesskit::Role};
use egui_kittest::kittest::{NodeT, Queryable};
use polywright_core::task::TaskRecord;
use polywright_core::workspace::{ViewSpec, WorkspaceManifest};
use polywright_core::{ActivityKind, ActivityOutcome, Command, Event, TaskId, TaskStatus};
use polywright_testkit::tracing_guard;

use super::{Rig, Setup};
use crate::screens::project::drawer::CLOSE;
use crate::screens::project::panel::UPDATED;
use crate::tests::fixtures::{TODO_VIEW, decision, finished_task, task, view};
use crate::views::Page;

/// Content other than [`TODO_VIEW`], as agent work changes a panel.
const OTHER: &str = r#"{"components": [{"id": "root", "component": "Text", "text": "Hi"}]}"#;

/// Panels A, B and C, all kept.
fn three() -> Vec<ViewSpec> {
    vec![
        view("a", "A", TODO_VIEW, true),
        view("b", "B", TODO_VIEW, true),
        view("c", "C", TODO_VIEW, true),
    ]
}

/// A loaded rig whose workspace holds `views`, the drawer closed.
fn with_views(views: Vec<ViewSpec>) -> Rig {
    let mut rig = Rig::new().loaded();
    rig.emit(Event::Workspace(WorkspaceManifest { views }));
    rig.harness.run();
    rig.click(CLOSE);
    rig.commands();
    rig
}

/// The nav row called `label`.
fn row<'a>(rig: &'a Rig, label: &'a str) -> egui_kittest::Node<'a> {
    rig.harness
        .query_all_by_label(label)
        .find(|node| node.accesskit_node().role() == Role::Tab)
        .unwrap_or_else(|| panic!("no nav row {label:?}"))
}

/// Open the context menu of the nav row `label` and choose `item`.
fn menu(rig: &mut Rig, label: &str, item: &str) {
    row(rig, label).click_secondary();
    rig.harness.step();
    rig.harness.step();
    rig.click(item);
}

/// A task by `specialist` that is still running, with `sub_agents`.
fn running(id: &str, specialist: &str, sub_agents: u32) -> TaskRecord {
    let mut record = task(id, id, TaskStatus::Running { stage: None });
    record.specialist = specialist.to_string();
    record.sub_agents = sub_agents;
    record
}

#[test]
fn the_pill_counts_running_agents_and_opens_the_activity_popover() {
    let _trace = tracing_guard();
    let mut rig = with_views(Vec::new());
    // Let the startup scan drop off the list.
    rig.harness.run_steps(24);
    assert!(rig.has_label("Ready"));
    rig.emit(Event::Tasks(vec![running("t1", "coder", 2)]));
    rig.emit(Event::Actions(42));
    rig.harness.step();
    rig.harness.step();
    assert!(rig.has_label("3 agents"));
    assert!(rig.has_label("42 actions/min"));
    assert!(rig.has_label("42 actions in the last minute"));
    rig.control("3 agents").hover();
    rig.harness.step();
    rig.click("3 agents");
    assert!(
        rig.has_label("coder (+2 sub-agents)"),
        "who, in the popover"
    );
    assert!(
        !rig.has_label("Nothing is running."),
        "agents are running, even without activities"
    );

    // The Project Agent's turn and a task's update count too.
    rig.emit(Event::TurnStarted {
        conversation: crate::tests::fixtures::conv(),
        turn: polywright_core::TurnId("turn".to_string()),
    });
    rig.emit(Event::TaskUpdated(Box::new(running("t2", "tester", 1))));
    rig.harness.step();
    rig.harness.step();
    assert!(rig.has_label("6 agents"));
}

#[test]
fn the_popover_marks_how_each_piece_of_work_ended() {
    let _trace = tracing_guard();
    let mut rig = with_views(Vec::new());
    rig.start(11, "Indexing", ActivityKind::Background, false);
    rig.start(12, "Coder", ActivityKind::Agent, true);
    rig.start(13, "Tester", ActivityKind::Agent, true);
    rig.start(14, "Reviewer", ActivityKind::Agent, true);
    rig.finish(12, ActivityOutcome::Succeeded);
    rig.finish(
        13,
        ActivityOutcome::Failed {
            message: "it broke".to_string(),
        },
    );
    rig.finish(14, ActivityOutcome::Cancelled);
    rig.harness.step();
    rig.click(crate::screens::project::status_bar::SUMMARY_NAME);
    for label in [
        "Indexing",
        "Coder",
        "Tester",
        "Reviewer",
        "Failed: it broke",
    ] {
        assert!(rig.has_label(label), "{label}");
    }
    assert!(rig.has_label("Cancelled"));
}

#[test]
fn a_panel_s_context_menu_moves_renames_and_removes_it() {
    let _trace = tracing_guard();
    let mut rig = with_views(three());
    menu(&mut rig, "B", "Move up");
    assert_eq!(
        rig.commands(),
        [Command::MoveView {
            view: "b".to_string(),
            index: 0,
        }]
    );
    rig.emit(Event::Workspace(WorkspaceManifest { views: three() }));
    rig.harness.run();
    menu(&mut rig, "B", "Move down");
    assert_eq!(
        rig.commands(),
        [Command::MoveView {
            view: "b".to_string(),
            index: 2,
        }]
    );
    rig.emit(Event::Workspace(WorkspaceManifest { views: three() }));
    rig.harness.run();
    // The first can't move up, nor the last down.
    menu(&mut rig, "A", "Move up");
    rig.harness.key_press(Key::Escape);
    menu(&mut rig, "C", "Move down");
    rig.harness.key_press(Key::Escape);
    rig.harness.run();
    assert!(rig.commands().is_empty());

    menu(&mut rig, "C", "Remove panel");
    assert!(rig.has_label("Remove “C”?"));
    rig.click("Cancel");
    assert!(rig.commands().is_empty());
    menu(&mut rig, "C", "Remove panel");
    rig.click("Remove panel");
    assert_eq!(rig.commands(), [Command::RemoveView("c".to_string())]);
}

#[test]
fn a_panel_is_renamed_in_place() {
    let _trace = tracing_guard();
    let mut rig = with_views(three());
    menu(&mut rig, "B", "Rename…");
    assert!(rig.harness.get_by_label("Rename B").is_focused());
    rig.type_into(Role::TextInput, "Rename B", " side");
    rig.harness.key_press(Key::Enter);
    rig.harness.run();
    assert_eq!(
        rig.commands(),
        [Command::RenameView {
            view: "b".to_string(),
            title: "B side".to_string(),
        }]
    );
    assert_eq!(rig.project_screen().ui_state.renaming, None);
    assert_eq!(rig.nav_value("B"), "generating", "saving shows at once");

    // Escape keeps the old name; so does an empty or unchanged one.
    rig.emit(Event::Workspace(WorkspaceManifest { views: three() }));
    rig.harness.run();
    menu(&mut rig, "C", "Rename…");
    rig.type_into(Role::TextInput, "Rename C", "D");
    rig.harness.key_press(Key::Escape);
    rig.harness.run();
    menu(&mut rig, "C", "Rename…");
    rig.harness.key_press(Key::Enter);
    rig.harness.run();
    menu(&mut rig, "C", "Rename…");
    rig.harness.get_by_label("Rename C").focus();
    rig.harness.step();
    rig.harness
        .key_press_modifiers(egui::Modifiers::COMMAND, Key::A);
    rig.harness.key_press(Key::Backspace);
    rig.harness.step();
    rig.harness.key_press(Key::Enter);
    rig.harness.run();
    assert!(rig.commands().is_empty());
    assert_eq!(rig.project_screen().ui_state.renaming, None);
}

#[test]
fn a_panel_row_can_be_dragged_to_a_new_place() {
    let _trace = tracing_guard();
    let mut rig = with_views(three());
    let from = row(&rig, "A").rect();
    let to = row(&rig, "C").rect();
    rig.harness.hover_at(from.center());
    rig.harness.step();
    rig.harness.drag_at(from.center());
    rig.harness.step();
    let steps = 6;
    for step in 1..=steps {
        let t = step as f32 / steps as f32;
        let target = to.center() + egui::vec2(0.0, to.height() / 4.0);
        rig.harness.hover_at(from.center().lerp(target, t));
        rig.harness.step();
    }
    // Back over the top half of C, then down again: either way it lands.
    rig.harness
        .hover_at(to.center() - egui::vec2(0.0, to.height() / 4.0));
    rig.harness.step();
    rig.harness
        .hover_at(to.center() + egui::vec2(0.0, to.height() / 4.0));
    rig.harness.step();
    rig.harness
        .drop_at(to.center() + egui::vec2(0.0, to.height() / 4.0));
    rig.harness.step();
    rig.harness.step();
    assert_eq!(
        rig.commands(),
        [Command::MoveView {
            view: "a".to_string(),
            index: 2,
        }]
    );

    // Dropped where it already is, it stays.
    rig.emit(Event::Workspace(WorkspaceManifest { views: three() }));
    rig.harness.run();
    let b = row(&rig, "B").rect();
    rig.harness.drag_at(b.center());
    rig.harness.step();
    for step in 1..=4 {
        rig.harness
            .hover_at(b.center() + egui::vec2(step as f32 * 4.0, 2.0));
        rig.harness.step();
    }
    rig.harness.drop_at(b.center() + egui::vec2(16.0, 2.0));
    rig.harness.step();
    rig.harness.step();
    assert!(rig.commands().is_empty());
}

#[test]
fn a_panel_s_header_menu_moves_and_renames_it() {
    let _trace = tracing_guard();
    let mut rig = with_views(three());
    rig.show("B");
    rig.click("B actions");
    rig.click("Move up");
    rig.click("B actions");
    rig.click("Move down");
    assert_eq!(
        rig.commands(),
        [
            Command::MoveView {
                view: "b".to_string(),
                index: 0,
            },
            Command::MoveView {
                view: "b".to_string(),
                index: 2,
            }
        ]
    );
    rig.emit(Event::Workspace(WorkspaceManifest { views: three() }));
    rig.harness.run();
    rig.click("B actions");
    rig.click("Rename…");
    rig.harness.run();
    assert!(rig.has_label("Rename B"), "the nav row becomes a field");
}

#[test]
fn new_content_is_marked_in_the_nav_and_said_in_the_header() {
    let _trace = tracing_guard();
    let mut rig = with_views(three());
    // Panels that arrived after the first workspace are new until seen.
    assert_eq!(rig.nav_value("B"), "new");
    rig.show("B");
    rig.show("A");
    assert_eq!(rig.nav_value("B"), "", "seen");
    let mut views = three();
    views[0].doc = OTHER.parse().expect("json");
    views[1].doc = OTHER.parse().expect("json");
    rig.emit(Event::Workspace(WorkspaceManifest { views }));
    rig.harness.step();
    rig.harness.step();
    assert!(rig.has_label(UPDATED), "the panel shown says so");
    assert_eq!(rig.nav_value("B"), "updated", "the others are marked");
    assert_eq!(rig.nav_value("A"), "");
    rig.show("B");
    assert_eq!(rig.nav_value("B"), "", "seen");
    assert!(rig.has_label(UPDATED));
    rig.harness.run_steps(40);
    assert!(!rig.has_label(UPDATED), "faded after a while");
}

#[test]
fn a_panel_still_on_its_way_shows_skeletons() {
    let _trace = tracing_guard();
    let mut rig = Setup {
        storage: Some(remembered_page("panel:roadmap")),
        ..Setup::default()
    }
    .build();
    rig.harness.step();
    rig.harness.step();
    assert_eq!(
        rig.project_screen().ui_state.page,
        Page::Panel("roadmap".to_string())
    );
    assert!(!rig.has_label(crate::screens::project::panel::PANEL_GONE));
    rig.startup();
    rig.harness.run();
    assert!(rig.has_label(crate::screens::project::panel::PANEL_GONE));
}

/// Saved preferences that open the project on `page`.
fn remembered_page(page: &str) -> polywright_testkit::FakeStorage {
    let mut storage = polywright_testkit::FakeStorage::default();
    let mut prefs = crate::prefs::Prefs::default();
    prefs.project(super::ROOT).last_page = Some(page.to_string());
    prefs.save(&mut storage);
    storage
}

#[test]
fn panels_there_from_the_start_are_not_news() {
    let _trace = tracing_guard();
    let mut rig = Rig::new();
    rig.commands();
    rig.emit(Event::Setup(crate::tests::fixtures::ready_report()));
    rig.emit(Event::Workspace(WorkspaceManifest { views: three() }));
    rig.harness.run();
    assert_eq!(rig.nav_value("A"), "");
    rig.show("A");
    assert!(rig.has_label("A actions"));
    assert!(!rig.has_label(UPDATED));
}

#[test]
fn the_ask_bar_marks_hover_and_focus() {
    let _trace = tracing_guard();
    let mut rig = with_views(three());
    rig.show("A");
    let field = rig.harness.get_by_label("Question about A").rect();
    rig.harness.hover_at(field.center());
    rig.harness.step();
    rig.harness.step();
    rig.harness.get_by_label("Question about A").focus();
    rig.harness.step();
    rig.type_into(Role::MultilineTextInput, "Question about A", "Why?");
    rig.harness.key_press(Key::Enter);
    rig.harness.run();
    assert_eq!(
        rig.commands(),
        [Command::SendMessage {
            conversation: crate::tests::fixtures::conv(),
            text: "Why?".to_string(),
            panel: Some("a".to_string()),
            attachments: Vec::new(),
        }]
    );
}

#[test]
fn project_start_lists_recent_work_and_links_to_it() {
    let _trace = tracing_guard();
    let mut rig = with_views(three());
    let mut applied = finished_task("t3", "Name quarters");
    applied.disposition = polywright_core::task::TaskDisposition::Applied;
    let needs = crate::tests::fixtures::conflicted_task(
        "t4",
        "Header",
        polywright_core::task::TaskDisposition::NeedsYou,
        vec![crate::tests::fixtures::open_conflict(
            "src/App.tsx",
            Some("why"),
        )],
    );
    rig.emit(Event::Tasks(vec![
        crate::tests::fixtures::landed_task("t1", "Add a footer", &["footer.html"]),
        running("t2", "tester", 0),
        applied,
        needs,
    ]));
    rig.emit(Event::Decisions(vec![decision("d1", "Accent color", 60)]));
    rig.harness.run();
    assert!(rig.has_label("Add a footer"));
    assert!(rig.has_label("Landed · 1 file"));
    assert!(rig.has_label("Changes applied"));
    assert!(rig.has_label("1 file needs you"));
    assert!(rig.has_label("Accent color"));
    rig.reveal_and_click("Decide →");
    assert!(rig.has_label("This task and your edits both changed App.tsx"));
    rig.click(crate::views::conflict::CLOSE);
    rig.commands();
    rig.reveal_and_click("See changes →");
    assert_eq!(rig.project_screen().ui_state.page, Page::History);
    assert_eq!(
        rig.commands(),
        [Command::LoadDiff(TaskId("t1".to_string()))]
    );

    rig.show("Project start");
    view_all(&mut rig, 0);
    assert_eq!(rig.project_screen().ui_state.page, Page::History);
    rig.show("Project start");
    view_all(&mut rig, 1);
    assert_eq!(rig.project_screen().ui_state.page, Page::Decisions);
    // A panel's open scrolls the page to one decision, once.
    let first = rig.project_screen().model.ledger.records[0].id.clone();
    match &mut rig.harness.state_mut().screen {
        crate::screens::Screen::Project(project) => project.ui_state.reveal_decision = Some(first),
        crate::screens::Screen::Start(_) => panic!("no project is open"),
    }
    rig.harness.run();
    assert_eq!(rig.project_screen().ui_state.reveal_decision, None);
}

/// Follow the `index`th "View all" on Project start.
fn view_all(rig: &mut Rig, index: usize) {
    rig.harness
        .query_all_by_label("View all")
        .nth(index)
        .expect("a View all link")
        .click_accesskit();
    rig.harness.step();
    rig.harness.step();
}

#[test]
fn project_start_stacks_recent_work_in_a_narrow_window() {
    let _trace = tracing_guard();
    let mut rig = Setup {
        size: egui::vec2(960.0, 700.0),
        ..Setup::default()
    }
    .build()
    .loaded();
    rig.click(CLOSE);
    rig.harness.run();
    assert!(rig.has_label(crate::views::project_start::NO_TASKS));
    assert!(rig.has_label(crate::views::project_start::NO_DECISIONS));
}

#[test]
fn project_start_shows_skeletons_while_it_loads() {
    let _trace = tracing_guard();
    let mut rig = Rig::new();
    rig.harness.step();
    rig.harness.step();
    assert!(rig.has_label("Project panels"));
    assert!(!rig.has_label(crate::views::project_start::NO_DESCRIPTION));
    assert!(!rig.has_label(crate::views::project_start::NO_PANELS));
    assert!(!rig.has_label(crate::views::project_start::NO_TASKS));
}

#[test]
fn project_start_offers_to_finish_setting_up() {
    let _trace = tracing_guard();
    let mut rig = Rig::new();
    rig.commands();
    let mut report = crate::tests::fixtures::ready_report();
    report.git_repo = false;
    rig.answer_startup(report, Vec::new());
    rig.harness.run();
    assert!(
        rig.has_label(crate::views::setup_checklist::ALL_SET),
        "version control is optional"
    );
    rig.reveal_and_click("Make it a repository");
    rig.harness.run();
    assert!(rig.has_label(crate::views::setup_checklist::GIT_CONFIRM));
}

#[test]
fn project_start_s_dashed_card_asks_for_a_new_panel_and_cards_say_what_changed() {
    let _trace = tracing_guard();
    let mut rig = with_views(three());
    let mut views = three();
    views[2].doc = OTHER.parse().expect("json");
    rig.emit(Event::Workspace(WorkspaceManifest { views }));
    rig.harness.run();
    assert!(rig.has_label("updated"));
    rig.harness
        .get_by_role_and_label(Role::Button, "New panel")
        .click_accesskit();
    rig.harness.step();
    assert_eq!(
        rig.project_screen().ui_state.composer,
        crate::screens::project::nav::NEW_PANEL_PROMPT
    );
}

#[test]
fn the_meta_line_says_the_tools_then_the_place() {
    use crate::views::project_start::meta_line;
    let project = super::project();
    assert_eq!(meta_line(&project, &[]).chars().count(), 48);
    let tools = ["Rust".to_string(), "egui".to_string()];
    assert!(meta_line(&project, &tools).starts_with("Rust, egui · /Users"));
}

#[test]
fn a_panel_s_header_menu_asks_the_agent_to_change_it() {
    let _trace = tracing_guard();
    let mut rig = with_views(three());
    rig.show("B");
    rig.click("B actions");
    rig.click("Ask the agent to change this panel");
    let ui_state = &rig.project_screen().ui_state;
    assert!(ui_state.drawer_open);
    assert_eq!(ui_state.composer, "Change the B panel: ");
    rig.click(CLOSE);
    rig.click("B actions");
    rig.click("Remove panel");
    rig.click("Remove panel");
    assert!(
        rig.commands()
            .contains(&Command::RemoveView("b".to_string()))
    );
}

#[test]
fn the_drawer_sends_from_the_panel_the_page_shows() {
    let _trace = tracing_guard();
    let mut rig = with_views(three());
    rig.show("B");
    rig.click("B actions");
    rig.click("Ask the agent to change this panel");
    rig.type_into(Role::MultilineTextInput, "Message", "make it blue");
    rig.click("Send");
    assert_eq!(
        rig.commands(),
        [Command::SendMessage {
            conversation: crate::tests::fixtures::conv(),
            text: "Change the B panel: make it blue".to_string(),
            panel: Some("b".to_string()),
            attachments: Vec::new(),
        }]
    );
    // Away from any panel, the drawer asks about the whole project.
    rig.show("Project start");
    rig.type_into(Role::MultilineTextInput, "Message", "And overall?");
    rig.click("Send");
    assert_eq!(
        rig.commands(),
        [Command::SendMessage {
            conversation: crate::tests::fixtures::conv(),
            text: "And overall?".to_string(),
            panel: None,
            attachments: Vec::new(),
        }]
    );
}

#[test]
fn a_proposed_panel_can_be_removed_from_its_banner() {
    let _trace = tracing_guard();
    let mut rig = with_views(vec![view("todos", "Todos", TODO_VIEW, false)]);
    rig.show("Todos");
    assert!(rig.has_label(crate::views::panel_frame::PROPOSED_NOTE));
    rig.click("Remove");
    assert_eq!(rig.commands(), [Command::RemoveView("todos".to_string())]);
}

#[test]
fn a_panel_whose_file_is_broken_offers_to_have_it_fixed() {
    let _trace = tracing_guard();
    let broken = ViewSpec {
        error: Some("not a panel file: EOF".to_string()),
        ..view("arch", "Arch", TODO_VIEW, true)
    };
    let mut rig = with_views(vec![broken]);
    rig.show("Arch");
    assert!(rig.has_label(crate::views::panel_frame::ERROR_TITLE));
    rig.click(crate::views::panel_frame::FIX);
    let ui_state = &rig.project_screen().ui_state;
    assert!(ui_state.drawer_open);
    assert!(
        ui_state
            .unsent
            .iter()
            .any(|unsent| unsent.text.contains("not a panel file: EOF"))
            || rig.commands().iter().any(|command| matches!(
                command,
                Command::SendMessage { text, .. } if text.contains("not a panel file: EOF")
            ))
    );
}

#[test]
fn a_panel_takes_the_icon_chosen_from_its_menu() {
    let _trace = tracing_guard();
    let mut rig = with_views(three());
    menu(&mut rig, "A", "Panel icon");
    rig.click("Gear");
    rig.harness.run();
    let chosen: Vec<Option<String>> = rig
        .app()
        .prefs
        .projects
        .values()
        .map(|project| project.panel_icons.get("a").cloned())
        .collect();
    assert_eq!(chosen, [Some("Gear".to_string())]);
    assert!(rig.has_label("A"), "the row stays under its new icon");
}
