//! The project window's layout: the drawer docked and floating, the nav,
//! and Project start.

use eframe::egui;
use egui_kittest::kittest::Queryable;
use polywright_core::workspace::WorkspaceManifest;
use polywright_core::{Command, EntryKind, Event};
use polywright_testkit::tracing_guard;

use super::{Rig, Setup, entry, summary};
use crate::screens::project::drawer::CLOSE;
use crate::screens::project::nav::NEW_PANEL_PROMPT;
use crate::screens::project::toolbar::AGENT_BUTTON;
use crate::tests::fixtures::{TODO_VIEW, view};
use crate::views::Page;
use crate::views::project_start::{NO_DESCRIPTION, NO_PANELS, SUGGEST_PANELS};

/// A loaded rig in a `width`-wide window.
fn rig_at(width: f32) -> Rig {
    Setup {
        size: egui::vec2(width, 700.0),
        ..Setup::default()
    }
    .build()
    .loaded()
}

#[test]
fn the_drawer_opens_by_default_and_the_toolbar_toggles_it() {
    let _trace = tracing_guard();
    let mut rig = rig_at(1280.0);
    assert!(rig.has_label(CLOSE), "open on first open");
    rig.click(CLOSE);
    rig.harness.run();
    assert!(!rig.has_label(CLOSE));
    assert!(!rig.project_screen().ui_state.drawer_open);
    rig.click(AGENT_BUTTON);
    rig.harness.run();
    assert!(rig.has_label(CLOSE));
}

#[test]
fn the_drawer_says_what_the_open_conversation_s_turns_cost() {
    let _trace = tracing_guard();
    let mut rig = rig_at(1280.0);
    assert!(rig.has_label("todo-web"), "nothing spent yet");
    let mut calls = polywright_core::spend::CallLedger::default();
    calls.add(
        &crate::tests::fixtures::in_conv(),
        crate::tests::fixtures::call(Some(420_000)),
    );
    calls.add(
        &polywright_core::spend::CallFor::Task(polywright_core::TaskId("t1".to_string())),
        crate::tests::fixtures::call(Some(9)),
    );
    rig.emit(Event::CallsSpent(calls.clone()));
    rig.harness.run();
    assert!(rig.has_label("todo-web · $0.42"));
    // Calls nothing priced say so, never "$0.00".
    calls.set(
        &crate::tests::fixtures::in_conv(),
        crate::tests::fixtures::call(None),
    );
    rig.emit(Event::CallsSpent(calls));
    rig.harness.run();
    assert!(rig.has_label("todo-web · cost unknown"));
}

#[test]
fn the_drawer_slides_closed_and_open() {
    let _trace = tracing_guard();
    let mut rig = Setup {
        step_dt: 1.0 / 60.0,
        max_steps: 64,
        ..Setup::default()
    }
    .build()
    .loaded();
    rig.control(CLOSE).click();
    rig.harness.step();
    rig.harness.step();
    assert!(rig.has_label(CLOSE), "still sliding");
    rig.harness.run();
    assert!(!rig.has_label(CLOSE), "closed");
    rig.control(AGENT_BUTTON).click();
    rig.harness.step();
    rig.harness.step();
    assert!(rig.has_label(CLOSE), "sliding open");
    rig.harness.run();
}

#[test]
fn a_narrow_window_floats_the_drawer_and_escape_closes_it() {
    let _trace = tracing_guard();
    let mut rig = rig_at(960.0);
    assert!(rig.has_label(CLOSE));
    let drawer = rig.control(CLOSE).rect();
    assert!(drawer.right() <= 960.0);
    rig.harness.key_press(egui::Key::Escape);
    rig.harness.run();
    assert!(!rig.project_screen().ui_state.drawer_open);
    assert!(!rig.has_label(CLOSE));
    rig.click(AGENT_BUTTON);
    rig.harness.run();
    assert!(rig.has_label(CLOSE));
}

#[test]
fn new_panel_opens_the_drawer_with_the_composer_prefilled() {
    let _trace = tracing_guard();
    let mut rig = rig_at(1280.0);
    rig.click(CLOSE);
    rig.click("New panel");
    rig.harness.run();
    let ui_state = &rig.project_screen().ui_state;
    assert!(ui_state.drawer_open);
    assert_eq!(ui_state.composer, NEW_PANEL_PROMPT);
    assert!(rig.harness.get_by_label("Message").is_focused());
}

#[test]
fn project_start_invites_a_first_panel_and_a_description() {
    let _trace = tracing_guard();
    let mut rig = rig_at(1280.0);
    rig.click(CLOSE);
    assert!(rig.has_label(NO_DESCRIPTION));
    assert!(rig.has_label(NO_PANELS));
    assert!(rig.has_label("Model connection: OpenRouter"));
    rig.reveal_and_click("Suggest panels");
    assert_eq!(rig.project_screen().ui_state.composer, SUGGEST_PANELS);
    rig.click(CLOSE);
    rig.click("Ask Project Agent");
    assert!(rig.project_screen().ui_state.drawer_open);
}

#[test]
fn project_start_lists_the_panels_and_opens_them() {
    let _trace = tracing_guard();
    let mut rig = rig_at(1280.0);
    rig.emit(Event::Workspace(WorkspaceManifest {
        views: vec![
            view("todos", "Todos", TODO_VIEW, true),
            view("ideas", "Ideas", TODO_VIEW, false),
        ],
    }));
    rig.harness.run();
    rig.click(CLOSE);
    rig.click("Open Todos");
    assert_eq!(
        rig.project_screen().ui_state.page,
        Page::Panel("todos".to_string())
    );
    rig.show("Project start");
    rig.reveal_and_click("Open Ideas");
    assert_eq!(
        rig.project_screen().ui_state.page,
        Page::Panel("ideas".to_string())
    );
    assert_eq!(rig.nav_value("Ideas"), "proposed");
}

#[test]
fn project_start_stacks_its_status_card_in_a_narrow_window() {
    let _trace = tracing_guard();
    let rig = rig_at(960.0);
    assert!(rig.has_label("Model connection: OpenRouter"));
}

#[test]
fn the_files_list_reads_the_folder() {
    let _trace = tracing_guard();
    let mut rig = rig_at(1280.0);
    rig.click(CLOSE);
    rig.reveal_and_click("Files");
    assert!(rig.has_label("assets/"));
    assert!(rig.has_label("index.html"));
    assert!(rig.has_label("latest (other)"));
    assert!(rig.has_label("3 entries"));
}

#[test]
fn a_failed_read_explains_itself_and_can_be_retried() {
    let _trace = tracing_guard();
    let mut rig = Rig::new();
    rig.startup();
    rig.load(Err("permission denied".to_string()));
    rig.click(CLOSE);
    rig.reveal_and_click("Files");
    assert!(rig.has_label("Could not read the project: permission denied"));
    rig.reveal_and_click("Try again");
    assert_eq!(rig.commands(), [Command::LoadSummary]);
    assert!(rig.has_label("Reading the project folder…"));
}

#[test]
fn a_big_or_empty_folder_says_so() {
    let _trace = tracing_guard();
    let mut rig = Rig::new();
    rig.startup();
    let many = (0..1000)
        .map(|i| entry(&format!("file-{i:04}.txt"), EntryKind::File))
        .collect();
    rig.load(Ok(summary(many, true)));
    rig.click(CLOSE);
    rig.reveal_and_click("Files");
    assert!(rig.has_label("Showing the first 1000 entries. The folder has more."));
    assert!(rig.has_label("file-0000.txt"));
    assert!(
        !rig.has_label("file-0999.txt"),
        "only visible rows are laid out"
    );

    let mut empty = Rig::new();
    empty.startup();
    empty.load(Ok(summary(Vec::new(), false)));
    empty.click(CLOSE);
    empty.reveal_and_click("Files");
    assert!(empty.has_label("This folder is empty."));
}

#[test]
fn the_ask_bar_on_project_start_asks_about_the_whole_project() {
    let _trace = tracing_guard();
    let mut rig = rig_at(1280.0);
    rig.click(CLOSE);
    rig.click("Ask about todo-web");
    assert!(rig.commands().is_empty(), "nothing typed");
    rig.type_into(
        egui::accesskit::Role::MultilineTextInput,
        "Question about todo-web",
        "What is this?",
    );
    rig.harness.key_press(egui::Key::Enter);
    rig.harness.run();
    assert_eq!(
        rig.commands(),
        [Command::SendMessage {
            conversation: crate::tests::fixtures::conv(),
            text: "What is this?".to_string(),
            panel: None,
            attachments: Vec::new(),
        }]
    );
}

#[test]
fn a_question_asked_before_the_conversation_opens_waits_for_it() {
    let _trace = tracing_guard();
    let mut rig = Rig::new();
    rig.commands();
    rig.click(CLOSE);
    rig.type_into(
        egui::accesskit::Role::MultilineTextInput,
        "Question about todo-web",
        "Hi",
    );
    rig.click("Ask about todo-web");
    assert!(rig.has_label("Waiting for the conversation to open"));
}

#[test]
fn a_filed_bug_report_shows_a_card_that_opens_the_issue() {
    use crate::screens::project::drawer::{DISMISS_FILED, FILED, FILED_DETAIL, OPEN_ISSUE};
    let _trace = tracing_guard();
    let mut rig = rig_at(1280.0);
    assert!(!rig.has_label(FILED));
    let url = "https://github.com/GEMISIS/poly-wright/issues/12";
    rig.emit(Event::BugReportFiled {
        url: url.to_string(),
    });
    rig.harness.run();
    assert!(rig.has_label(FILED));
    assert!(rig.has_label(FILED_DETAIL));
    rig.control(OPEN_ISSUE).click();
    rig.harness.step();
    let opened: Vec<String> = rig
        .harness
        .output()
        .platform_output
        .commands
        .iter()
        .filter_map(|command| match command {
            egui::OutputCommand::OpenUrl(open) => Some(open.url.clone()),
            _ => None,
        })
        .collect();
    assert_eq!(opened, [url]);
    rig.harness.run();
    assert!(rig.has_label(FILED), "it stays until dismissed");
    rig.click(DISMISS_FILED);
    rig.harness.run();
    assert!(!rig.has_label(FILED));
    assert_eq!(rig.project_screen().model.bug_report.filed, None);
}

#[test]
fn the_floating_drawer_leaves_the_toolbar_in_reach_under_a_menu_strip() {
    let _trace = tracing_guard();
    // Menus live in this window, in a strip above the toolbar: the sheet
    // starts under both, not a toolbar's height from the window's top.
    let mut rig = rig_at(960.0);
    let close = rig.control(CLOSE).rect();
    let button = rig.control(AGENT_BUTTON).rect();
    assert!(button.top() > 0.0 && button.right() > close.left());
    assert!(
        rig.harness.ctx.layer_id_at(button.center()) != rig.harness.ctx.layer_id_at(close.center()),
        "the sheet is over the toolbar's button"
    );
    rig.click(AGENT_BUTTON);
    rig.harness.run();
    assert!(!rig.project_screen().ui_state.drawer_open);
    assert!(!rig.has_label(CLOSE));
}

#[test]
fn the_floating_drawer_draws_in_a_window_too_small_for_it() {
    let _trace = tracing_guard();
    // Far under the minimum window (reachable by zooming): neither side of
    // the sheet may go below nothing, which egui refuses.
    for size in [egui::vec2(960.0, 120.0), egui::vec2(60.0, 700.0)] {
        let mut rig = Setup {
            size,
            ..Setup::default()
        }
        .build()
        .loaded();
        rig.harness.run();
        rig.harness.run();
    }
}
