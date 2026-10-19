//! Panels arriving as they're built: the creation progress counting them
//! down with the way into the project, a panel new in the nav, and the chat
//! card of a panel the user asked for.

use std::collections::BTreeMap;

use polywright_core::conversation::{Message, MessageContent, Role};
use polywright_core::worker::{CreationStep, StepState};
use polywright_core::workspace::WorkspaceManifest;
use polywright_core::{Event, TaskId, TaskStatus};

use super::common::{self, Startup};
use super::{Launch, Scene, creator, viz};
use crate::fixtures::{self, text};
use crate::stage::Stage;

/// The panels pipeline's scenes.
pub fn scenes() -> Vec<Scene> {
    vec![
        Scene::app(
            "creation-panels-countdown",
            Launch::Creator,
            creation_countdown,
        ),
        Scene::app("panel-new-dot", Launch::Project, new_dot),
        Scene::app("chat-open-panel", Launch::Project, open_panel),
    ]
}

/// What the test-health panel's data file holds in the scenes.
const TEST_HEALTH_JSON: &str = r#"{"summary": "212 of 220 passing",
 "runs": ["Oct 6", "Oct 9", "Oct 12", "Oct 15", "Oct 18"],
 "pass_rate": [91, 93, 92, 95, 96],
 "failing": [
  {"test": "sync relays a renamed goal", "since": "Oct 15", "why": "Timeout after 5 s"},
  {"test": "quick add keeps focus", "since": "Oct 18", "why": "Focus moves to the list"}
 ]}"#;

/// The panel `id`, from its recipe's example filled from `files`.
fn from_recipe(id: &str, description: &str, files: &[(&str, &str)]) -> polywright_core::workspace::ViewSpec {
    let recipe = polywright_a2ui::recipes()
        .iter()
        .find(|recipe| recipe.id == id)
        .expect("a recipe");
    let files: BTreeMap<&str, &str> = files.iter().copied().collect();
    let document = viz::inline(serde_json::from_str(recipe.example).expect("JSON"), &files);
    fixtures::view(id, recipe.title, description, &document.to_string(), true)
}

/// The test-health panel, filled in.
fn test_health() -> polywright_core::workspace::ViewSpec {
    from_recipe(
        "test-health",
        "How the test suite stands, run by run.",
        &[(".polywright/panels/test-health/data.json", TEST_HEALTH_JSON)],
    )
}

/// `task`'s panels, `planned` of them: `landed` in the project so far.
fn building(task: &str, planned: usize, landed: &[(&str, &str)], asked: bool) -> Event {
    Event::PanelsBuilding {
        task: TaskId(task.to_string()),
        planned,
        built: landed.len(),
        landed: landed
            .iter()
            .map(|(id, title)| (id.to_string(), title.to_string()))
            .collect(),
        failed: 0,
        asked,
    }
}

/// A new project whose scaffold has landed, two of its four panels in:
/// the Panels step counts down, and the project can be opened already.
fn creation_countdown(stage: &mut Stage) {
    creator::proposal(stage);
    let mut designer = fixtures::task(
        "t_panels",
        "Design the starting panels",
        "panel_designer",
        TaskStatus::Running {
            stage: Some("build".to_string()),
        },
        2,
    );
    designer.sub_agents = 2;
    stage.emit(Event::TaskUpdated(Box::new(designer)));
    stage.emit(building(
        "t_panels",
        4,
        &[("architecture", "Architecture"), ("roadmap", "Roadmap")],
        false,
    ));
    creator::progress(
        stage,
        vec![
            (CreationStep::SaveConfig, StepState::Done, None),
            (CreationStep::VersionControl, StepState::Done, None),
            (CreationStep::Scaffold, StepState::Done, None),
            (
                CreationStep::Panels,
                StepState::Running,
                Some("Building panels · 2 of 4 left"),
            ),
        ],
    );

}

/// Northstar on its start page, two panels the panel designer just landed
/// marked new in the nav, while it builds the last one.
fn new_dot(stage: &mut Stage) {
    let mut designer = fixtures::task(
        "t_panels",
        "Make a test panel",
        "panel_designer",
        TaskStatus::Running {
            stage: Some("build".to_string()),
        },
        1,
    );
    designer.sub_agents = 1;
    common::answer(
        stage,
        Startup {
            workspace: fixtures::workspace(),
            tasks: vec![designer],
            ..Startup::default()
        },
    );
    stage.click("Close the Project Agent");
    let mut workspace = fixtures::workspace();
    workspace.views.push(test_health());
    workspace.views.push(fixtures::view(
        "next-steps",
        "Next steps",
        "What to pick up next, in order.",
        fixtures::ROADMAP,
        true,
    ));
    stage.emit(Event::Workspace(workspace));
    stage.emit(building(
        "t_panels",
        3,
        &[("test-health", "Test health"), ("next-steps", "Next steps")],
        false,
    ));
    stage.settle();
}

/// The conversation where the user asked for a test panel: its card offers
/// "Open panel", and the panel opened as it landed.
fn open_panel(stage: &mut Stage) {
    let messages: Vec<Message> = vec![
        text(Role::User, "Make a panel that shows how the tests stand.", 3),
        text(
            Role::Agent,
            "I've asked the panel designer for a Test health panel: a pass-rate chart and the \
             failing tests. It opens as soon as it's built.",
            3,
        ),
        fixtures::message(
            Role::System,
            MessageContent::TaskStarted {
                task: TaskId("t_tests".to_string()),
                specialist: "panel_designer".to_string(),
                title: "Test health panel".to_string(),
            },
            3,
        ),
    ];
    let designer = fixtures::task(
        "t_tests",
        "Test health panel",
        "panel_designer",
        TaskStatus::Running {
            stage: Some("check".to_string()),
        },
        3,
    );
    common::answer(
        stage,
        Startup {
            messages,
            tasks: vec![designer],
            workspace: fixtures::workspace(),
            ..Startup::default()
        },
    );
    let mut workspace: WorkspaceManifest = fixtures::workspace();
    workspace.views.push(test_health());
    stage.emit(Event::Workspace(workspace));
    stage.emit(building(
        "t_tests",
        1,
        &[("test-health", "Test health")],
        true,
    ));
    stage.settle();
}
