//! Panels as files in the shell: moving a panel to this Mac or back, and
//! Settings > Workspace.

use eframe::egui::accesskit::Toggled;
use egui_kittest::kittest::NodeT;
use polywright_core::manifest::ProjectManifest;
use polywright_core::panel::PanelStorage;
use polywright_core::setup::SetupReport;
use polywright_core::workspace::{ViewSpec, WorkspaceManifest};
use polywright_core::{Command, Event};
use polywright_testkit::tracing_guard;

use super::Rig;
use super::settings::settings_with;
use crate::screens::settings::SettingsSection;
use crate::tests::fixtures::{TODO_VIEW, ready_report, view};
use crate::views::panel_frame::{COMMIT, KEEP_LOCAL};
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
        }]
    );
}

#[test]
fn a_committed_panel_moves_to_this_mac_at_once() {
    let _trace = tracing_guard();
    let mut rig = showing(vec![view("todos", "Todos", TODO_VIEW, true)]);
    menu(&mut rig, "Todos", KEEP_LOCAL);
    assert_eq!(
        rig.commands(),
        [Command::MovePanel {
            view: "todos".to_string(),
            storage: PanelStorage::Local,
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
    assert!(rig.has_label(".polywright/local/panels/todos.yaml"));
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
