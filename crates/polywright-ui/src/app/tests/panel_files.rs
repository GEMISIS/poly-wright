//! Panels as files in the shell: a pending task's pill, its preview and
//! the way back, the files too large to show, moving a panel to this Mac
//! or back with its docs, and Settings > Workspace.

use std::collections::BTreeMap;

use eframe::egui::accesskit::Toggled;
use egui_kittest::kittest::NodeT;
use polywright_core::manifest::ProjectManifest;
use polywright_core::panel::PanelStorage;
use polywright_core::setup::SetupReport;
use polywright_core::workspace::{ViewSpec, WorkspaceManifest, panel_file};
use polywright_core::{Command, Event, TaskId};
use polywright_testkit::tracing_guard;

use super::Rig;
use super::settings::settings_with;
use crate::screens::settings::SettingsSection;
use crate::tests::fixtures::{TODO_VIEW, ready_report, view};
use crate::views::DrawerTab;
use crate::views::panel_frame::{
    BACK, CANCEL, CLOSE, COMMIT, DISMISS, KEEP_LOCAL, MOVE_FILES, OPEN_TASK, OPEN_TASKS,
    PANEL_ONLY, PREVIEW, changed_by, changed_by_tasks, previewing, too_large,
};
use crate::views::settings_view::workspace::{INTRO, project_note};

/// A loaded rig whose workspace holds `views`, the drawer closed, showing
/// the first.
fn showing(views: Vec<ViewSpec>) -> Rig {
    let title = views[0].title.clone();
    let mut rig = Rig::new().loaded();
    rig.emit(Event::Workspace(WorkspaceManifest { views }));
    rig.harness.run();
    rig.click(crate::screens::project::drawer::CLOSE);
    rig.show(&title);
    rig.commands();
    rig
}

fn task() -> TaskId {
    TaskId("task_1".to_string())
}

fn pending(view: &str, files: BTreeMap<String, String>) -> Event {
    Event::PanelPending {
        view: view.to_string(),
        task: task(),
        title: "Add auth".to_string(),
        files,
    }
}

#[test]
fn a_pending_tasks_version_can_be_previewed_and_reviewed() {
    let _trace = tracing_guard();
    let mut rig = showing(vec![view("todos", "Todos", TODO_VIEW, true)]);
    let theirs = view(
        "todos",
        "Todos",
        r#"{"components": [{"id": "root", "component": "Text", "text": "Signed in"}]}"#,
        true,
    );
    let text = polywright_core::panel::to_json(&theirs.panel_file());
    rig.emit(pending(
        "todos",
        BTreeMap::from([(panel_file("todos"), text)]),
    ));
    rig.harness.run();
    assert!(rig.has_label(&changed_by("Add auth")));
    assert!(
        rig.has_label("Open todos"),
        "the panel's own version, until asked"
    );
    rig.click(PREVIEW);
    rig.harness.run();
    assert!(rig.has_label(&previewing("Add auth")));
    assert!(rig.has_label("Signed in"));
    assert!(!rig.has_label("Open todos"));
    rig.click(BACK);
    rig.harness.run();
    assert!(rig.has_label("Open todos"));
    rig.emit(Event::Tasks(vec![crate::tests::fixtures::task(
        &task().0,
        "Add auth",
        polywright_core::TaskStatus::Running { stage: None },
    )]));
    rig.click(OPEN_TASK);
    let ui_state = &rig.project_screen().ui_state;
    assert!(ui_state.drawer_open);
    assert_eq!(ui_state.drawer_tab, DrawerTab::Tasks);
    assert_eq!(ui_state.chat.task, Some(task()));
    assert_eq!(changed_by("Add auth"), "Being changed by “Add auth”");
    rig.emit(pending("todos", BTreeMap::new()));
    rig.show("Todos");
    assert!(!rig.has_label(&changed_by("Add auth")), "landed or stopped");
}

/// Task `id`'s version of the view `view`, with `files`.
fn pending_of(view: &str, id: &str, title: &str, files: BTreeMap<String, String>) -> Event {
    Event::PanelPending {
        view: view.to_string(),
        task: TaskId(id.to_string()),
        title: title.to_string(),
        files,
    }
}

/// A version whose `docs/a.md` reads `text`.
fn doc(text: &str) -> BTreeMap<String, String> {
    BTreeMap::from([("docs/a.md".to_string(), text.to_string())])
}

#[test]
fn several_tasks_share_one_pill_and_any_of_them_can_be_previewed() {
    let _trace = tracing_guard();
    let mut rig = showing(vec![view("todos", "Todos", TODO_VIEW, true)]);
    let running = |id, title| {
        let status = polywright_core::TaskStatus::Running { stage: None };
        crate::tests::fixtures::task(id, title, status)
    };
    let tasks = vec![running("t1", "Add auth"), running("t2", "Fix login")];
    rig.emit(Event::Tasks(tasks));
    rig.emit(pending_of("todos", "t1", "Add auth", doc("A")));
    rig.emit(pending_of("todos", "t2", "Fix login", doc("B")));
    rig.harness.run();
    assert!(rig.has_label(&changed_by_tasks(2)));
    assert!(!rig.has_label(&changed_by("Add auth")), "one row");
    rig.click(PREVIEW);
    rig.harness.run();
    rig.click("Fix login");
    rig.harness.run();
    assert!(rig.has_label(&previewing("Fix login")));
    let previews = &rig.project_screen().model.workspace.previews;
    assert_eq!(previews["todos"].task, TaskId("t2".to_string()));
    rig.click(OPEN_TASK);
    let ui_state = &rig.project_screen().ui_state;
    assert_eq!(ui_state.chat.task, Some(TaskId("t2".to_string())));
    rig.click(crate::screens::project::drawer::CLOSE);
    rig.click(BACK);
    rig.harness.run();
    rig.click(OPEN_TASKS);
    let ui_state = &rig.project_screen().ui_state;
    assert!(ui_state.drawer_open);
    assert_eq!(ui_state.drawer_tab, DrawerTab::Tasks);
    assert_eq!(ui_state.chat.task, None, "the list of them");
}

#[test]
fn a_pill_can_be_dismissed_until_a_task_changes_the_panel_again() {
    let _trace = tracing_guard();
    let mut rig = showing(vec![view("todos", "Todos", TODO_VIEW, true)]);
    rig.emit(pending_of("todos", "t1", "Add auth", doc("A")));
    rig.harness.run();
    rig.click(PREVIEW);
    rig.harness.run();
    rig.click(DISMISS);
    rig.harness.run();
    assert!(!rig.has_label(&previewing("Add auth")));
    assert!(!rig.has_label(&changed_by("Add auth")));
    assert!(rig.has_label("Open todos"), "back to the panel's own");
    rig.emit(pending_of("todos", "t1", "Add auth", doc("A, again")));
    rig.harness.run();
    assert!(rig.has_label(&changed_by("Add auth")));
}

#[test]
fn a_finished_task_s_pill_never_shows_and_its_preview_comes_back() {
    let _trace = tracing_guard();
    let mut rig = showing(vec![view("todos", "Todos", TODO_VIEW, true)]);
    rig.emit(pending_of("todos", "t1", "Add auth", doc("A")));
    rig.harness.run();
    rig.click(PREVIEW);
    rig.harness.run();
    let task = |status| crate::tests::fixtures::task("t1", "Add auth", status);
    rig.emit(Event::TaskUpdated(Box::new(task(
        polywright_core::TaskStatus::Succeeded,
    ))));
    rig.harness.run();
    assert!(!rig.has_label(&previewing("Add auth")));
    assert!(rig.has_label("Open todos"), "back to the panel's own");
    assert!(rig.has_label(&crate::views::editor::updated_by("Add auth")));
    rig.emit(pending_of("todos", "t1", "Add auth", doc("late")));
    rig.harness.run();
    assert!(!rig.has_label(&changed_by("Add auth")), "a late version");
    // A task the loaded list says ended shows none either.
    let failed = crate::tests::fixtures::task(
        "t2",
        "Fix login",
        polywright_core::TaskStatus::Failed {
            message: "no".to_string(),
        },
    );
    rig.emit(Event::Tasks(vec![failed]));
    rig.emit(pending_of("todos", "t2", "Fix login", doc("B")));
    rig.harness.run();
    assert!(!rig.has_label(&changed_by("Fix login")));
}

#[test]
fn a_file_too_large_to_show_is_named() {
    let _trace = tracing_guard();
    let mut rig = showing(vec![view("todos", "Todos", TODO_VIEW, true)]);
    rig.emit(Event::PanelFiles {
        view: "todos".to_string(),
        files: BTreeMap::from([("docs/a.md".to_string(), "# A".to_string())]),
        too_large: BTreeMap::from([("docs/x.md".to_string(), 2_300_000)]),
    });
    rig.harness.run();
    assert!(rig.has_label("docs/x.md is too large to show (2.3 MB)"));
    assert_eq!(too_large("a", 1_048_577), "a is too large to show (1.0 MB)");
}

/// Open the panel's "…" menu and choose `item`.
fn menu(rig: &mut Rig, title: &str, item: &str) {
    rig.click(&format!("{title} actions"));
    rig.click(item);
}

#[test]
fn a_panel_without_files_to_move_moves_at_once() {
    let _trace = tracing_guard();
    let local = ViewSpec {
        storage: PanelStorage::Local,
        ..view("todos", "Todos", TODO_VIEW, true)
    };
    let mut rig = showing(vec![local]);
    menu(&mut rig, "Todos", COMMIT);
    assert_eq!(
        rig.commands(),
        [Command::MovePanel {
            view: "todos".to_string(),
            storage: PanelStorage::Committed,
            files: Vec::new(),
        }]
    );
}

fn with_docs(rig: &mut Rig) {
    rig.emit(Event::PanelFiles {
        view: "todos".to_string(),
        files: BTreeMap::from([
            ("docs/a.md".to_string(), "# A".to_string()),
            ("README.md".to_string(), "R".to_string()),
        ]),
        too_large: BTreeMap::from([(".polywright/data/big.json".to_string(), 2_000_000)]),
    });
    rig.harness.run();
}

#[test]
fn moving_a_panel_asks_whether_its_docs_go_with_it() {
    let _trace = tracing_guard();
    let mut rig = showing(vec![view("todos", "Todos", TODO_VIEW, true)]);
    with_docs(&mut rig);
    menu(&mut rig, "Todos", KEEP_LOCAL);
    assert!(rig.commands().is_empty(), "it asks first");
    assert!(rig.has_label("Keep “Todos” on this Mac only?"));
    assert!(rig.has_label("docs/a.md"));
    assert!(rig.has_label(".polywright/data/big.json"));
    rig.click(MOVE_FILES);
    let docs = vec![
        "docs/a.md".to_string(),
        ".polywright/data/big.json".to_string(),
    ];
    assert_eq!(
        rig.commands(),
        [Command::MovePanel {
            view: "todos".to_string(),
            storage: PanelStorage::Local,
            files: docs,
        }]
    );
    rig.emit(Event::Workspace(WorkspaceManifest {
        views: vec![view("todos", "Todos", TODO_VIEW, true)],
    }));
    rig.harness.run();
    menu(&mut rig, "Todos", KEEP_LOCAL);
    rig.click(PANEL_ONLY);
    assert_eq!(
        rig.commands(),
        [Command::MovePanel {
            view: "todos".to_string(),
            storage: PanelStorage::Local,
            files: Vec::new(),
        }]
    );
}

#[test]
fn a_move_can_be_called_off() {
    let _trace = tracing_guard();
    let mut rig = showing(vec![view("todos", "Todos", TODO_VIEW, true)]);
    with_docs(&mut rig);
    for way_out in [CANCEL, CLOSE] {
        menu(&mut rig, "Todos", KEEP_LOCAL);
        rig.click(way_out);
        rig.harness.run();
        assert!(
            rig.project_screen().ui_state.panel_move.is_none(),
            "{way_out}"
        );
    }
    menu(&mut rig, "Todos", KEEP_LOCAL);
    rig.harness.key_press(eframe::egui::Key::Escape);
    rig.harness.run();
    assert!(rig.project_screen().ui_state.panel_move.is_none());
    assert!(rig.commands().is_empty());
}

#[test]
fn a_local_panels_docs_can_come_back_to_the_project() {
    let _trace = tracing_guard();
    let local = ViewSpec {
        storage: PanelStorage::Local,
        ..view("todos", "Todos", TODO_VIEW, true)
    };
    let mut rig = showing(vec![local]);
    rig.emit(Event::PanelFiles {
        view: "todos".to_string(),
        files: BTreeMap::from([(".polywright/local/docs/a.md".to_string(), "# A".to_string())]),
        too_large: BTreeMap::new(),
    });
    rig.harness.run();
    menu(&mut rig, "Todos", COMMIT);
    assert!(rig.has_label("Commit “Todos” with the project?"));
    rig.click(MOVE_FILES);
    assert_eq!(
        rig.commands(),
        [Command::MovePanel {
            view: "todos".to_string(),
            storage: PanelStorage::Committed,
            files: vec![".polywright/local/docs/a.md".to_string()],
        }]
    );
}

#[test]
fn a_broken_panel_does_not_offer_to_move() {
    let _trace = tracing_guard();
    let broken = ViewSpec {
        error: Some("not a panel file: EOF".to_string()),
        storage: PanelStorage::Local,
        ..view("todos", "Todos", TODO_VIEW, true)
    };
    let mut rig = showing(vec![broken]);
    menu(&mut rig, "Todos", COMMIT);
    assert!(rig.commands().is_empty());
    assert!(rig.has_label("not a panel file: EOF"));
    assert!(rig.has_label(".polywright/local/panels/todos.json"));
}

fn chosen(rig: &Rig, name: &str) -> bool {
    rig.control(name).accesskit_node().toggled() == Some(Toggled::True)
}

#[test]
fn settings_choose_where_new_panels_go() {
    let _trace = tracing_guard();
    let mut rig = settings_with(ready_report(), SettingsSection::Workspace);
    assert!(rig.has_label(INTRO));
    assert!(chosen(&rig, "Panel files: In the project"));
    rig.click("Panel files: In the project");
    assert!(rig.commands().is_empty(), "already chosen");
    rig.click("Panel files: On this Mac only");
    assert_eq!(
        rig.commands(),
        [Command::SetPanelStorage(PanelStorage::Local)]
    );
    rig.harness.run();
    assert!(rig.has_label("Saving…"));
    rig.emit(Event::Setup(SetupReport {
        panel_storage: PanelStorage::Local,
        ..ready_report()
    }));
    rig.harness.run();
    assert!(chosen(&rig, "Panel files: On this Mac only"));
    assert!(!rig.has_label_containing("chooses for itself"));
    let mut own = ProjectManifest::named("todo-web");
    own.panel_storage = Some(PanelStorage::Committed);
    rig.emit(Event::ProjectConfig(Some(own)));
    rig.harness.run();
    assert!(rig.has_label(&project_note(PanelStorage::Committed)));
    assert!(project_note(PanelStorage::Local).contains("On this Mac only"));
}

#[test]
fn the_workspace_section_waits_for_the_report_and_shows_refusals() {
    let _trace = tracing_guard();
    let mut rig = Rig::new();
    rig.commands();
    rig.harness
        .state_mut()
        .open_settings(Some(SettingsSection::Workspace));
    rig.harness.run();
    assert!(rig.has_label(crate::views::settings_view::WAITING));
    let mut rig = settings_with(ready_report(), SettingsSection::Workspace);
    rig.click("Panel files: On this Mac only");
    rig.emit(Event::Refused {
        subject: polywright_core::Subject::Settings,
        message: "Could not save your settings: disk full.".to_string(),
    });
    rig.harness.run();
    assert!(rig.has_label("Could not save your settings: disk full."));
}
