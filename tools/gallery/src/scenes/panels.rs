//! Panels as files: a panel a finished task would change, with its pill and
//! in preview, a panel whose file has an error, moving a panel to this Mac
//! with its files, and Settings > Workspace.

use std::collections::BTreeMap;

use polywright_core::panel::{PanelError, PanelStorage, to_json};
use polywright_core::workspace::{ViewSpec, panel_file};
use polywright_core::{Event, TaskId};

use polywright_ui::SettingsSection;

use super::common::{self, Startup};
use super::{Launch, Scene};
use crate::fixtures;
use crate::stage::Stage;

/// The panels' scenes.
pub fn scenes() -> Vec<Scene> {
    vec![
        Scene::app("panel-pending", Launch::Project, panel_pending),
        Scene::app("panel-pending-preview", Launch::Project, panel_previewing),
        Scene::app("panel-error", Launch::Project, panel_error),
        Scene::app("panel-move", Launch::Project, panel_move),
        Scene::app("settings-workspace", Launch::Project, settings_workspace),
    ]
}

/// The roadmap as the "Add auth" task leaves it: one goal more.
const ROADMAP_WITH_AUTH: &str = r#"{"components": [
  {"id": "root", "component": "Column", "children": ["title", "intro", "goals", "owner", "go"]},
  {"id": "title", "component": "Text", "text": "Q4 goals", "variant": "h2"},
  {"id": "intro", "component": "Text", "text": "What Northstar ships this quarter, in priority order.", "variant": "caption"},
  {"id": "goals", "component": "List", "children": {"path": "/goals", "componentId": "goal"}},
  {"id": "goal", "component": "CheckBox", "label": {"path": "title"}, "value": {"path": "done"}},
  {"id": "owner", "component": "TextField", "label": "Owner", "value": {"path": "/owner"}},
  {"id": "go", "component": "Button", "label": "Plan the next goal", "primary": true,
   "action": {"event": {"name": "plan", "context": {"owner": {"path": "/owner"}}}}}
 ],
 "data": {"goals": [
   {"title": "Offline editing for every plan", "done": true},
   {"title": "Sign in with a passkey", "done": true},
   {"title": "Share a plan with a link", "done": false},
   {"title": "Keyboard-first quick add", "done": false}
 ], "owner": "Sam"}}"#;

/// Northstar with the "Add auth" task changing the roadmap in its
/// workspace, the roadmap open and the drawer closed.
fn waiting(stage: &mut Stage) {
    let task = fixtures::task(
        "t1",
        "Add auth",
        "coder",
        polywright_core::TaskStatus::Running {
            stage: Some("Writing the sign-in flow".to_string()),
        },
        12,
    );
    common::answer(
        stage,
        Startup {
            workspace: fixtures::workspace(),
            tasks: vec![task],
            ..Startup::default()
        },
    );
    stage.click("Close the Project Agent");
    stage.click("Roadmap");
    let theirs = fixtures::view(
        "roadmap",
        "Roadmap",
        "Quarterly goals and what ships next.",
        ROADMAP_WITH_AUTH,
        true,
    );
    stage.emit(Event::PanelPending {
        view: "roadmap".to_string(),
        task: TaskId("t1".to_string()),
        title: "Add auth".to_string(),
        files: BTreeMap::from([(panel_file("roadmap"), to_json(&theirs.panel_file()))]),
    });
    stage.settle();
}

fn panel_pending(stage: &mut Stage) {
    waiting(stage);
}

fn panel_previewing(stage: &mut Stage) {
    waiting(stage);
    stage.click("Preview");
    stage.settle();
}

/// The roadmap, showing its doc and data files, asking whether they move
/// with it to this Mac.
fn panel_move(stage: &mut Stage) {
    common::answer(
        stage,
        Startup {
            workspace: fixtures::workspace(),
            ..Startup::default()
        },
    );
    stage.click("Close the Project Agent");
    stage.click("Roadmap");
    stage.emit(Event::PanelFiles {
        view: "roadmap".to_string(),
        files: BTreeMap::from([
            ("docs/roadmap.md".to_string(), "# Roadmap".to_string()),
            (".polywright/data/goals.json".to_string(), "[]".to_string()),
            ("README.md".to_string(), "# Northstar".to_string()),
        ]),
        too_large: BTreeMap::new(),
    });
    stage.settle();
    stage.click("Roadmap actions");
    stage.settle();
    stage.click("Keep on this Mac only");
    stage.settle();
}

/// Settings > Workspace, where new panels' files go.
fn settings_workspace(stage: &mut Stage) {
    common::answer(
        stage,
        Startup {
            workspace: fixtures::workspace(),
            ..Startup::default()
        },
    );
    stage.click("Close the Project Agent");
    stage
        .harness
        .state_mut()
        .open_settings(Some(SettingsSection::Workspace));
    stage.settle();
}

fn panel_error(stage: &mut Stage) {
    let mut workspace = fixtures::workspace();
    let error = PanelError::Format("expected `,` or `}` at line 14 column 5".to_string());
    workspace.views[1] = ViewSpec::broken("architecture", PanelStorage::Committed, &error, true);
    common::answer(
        stage,
        Startup {
            workspace,
            ..Startup::default()
        },
    );
    stage.click("Close the Project Agent");
    stage.click("architecture");
}
