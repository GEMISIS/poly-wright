//! The project window: Project start, the generated panels, Changes and
//! Decisions, with the drawer open and closed, and their empty states.

use polywright_core::{Event, TaskId, TaskStatus};

use super::common::{self, Startup};
use super::{Launch, Scene};
use crate::fixtures;
use crate::stage::Stage;

/// The project window's scenes.
pub fn scenes() -> Vec<Scene> {
    vec![
        Scene::app("project-start", Launch::Project, project_start),
        Scene::app(
            "project-start-closed",
            Launch::Project,
            project_start_closed,
        ),
        Scene::app("project-start-empty", Launch::Project, project_start_empty),
        Scene::app("project-loading", Launch::Project, project_loading),
        Scene::app("panel", Launch::Project, panel),
        Scene::app("panel-proposed", Launch::Project, panel_proposed),
        Scene::app("changes", Launch::Project, changes),
        Scene::app("changes-empty", Launch::Project, changes_empty),
        Scene::app("decisions", Launch::Project, decisions),
        Scene::app("decisions-empty", Launch::Project, decisions_empty),
    ]
}

/// A project with panels and decisions.
fn full() -> Startup {
    Startup {
        workspace: fixtures::workspace(),
        decisions: fixtures::decisions(),
        ..Startup::default()
    }
}

fn project_start(stage: &mut Stage) {
    common::answer(stage, full());
}

fn project_start_closed(stage: &mut Stage) {
    common::answer(stage, full());
    stage.click("Close the Project Agent");
}

fn project_start_empty(stage: &mut Stage) {
    common::answer(stage, Startup::default());
    stage.click("Close the Project Agent");
}

fn project_loading(stage: &mut Stage) {
    stage.settle();
}

fn panel(stage: &mut Stage) {
    common::answer(stage, full());
    stage.click("Close the Project Agent");
    stage.click("Roadmap");
}

fn panel_proposed(stage: &mut Stage) {
    common::answer(stage, full());
    stage.click("Release checklist");
}

fn changes(stage: &mut Stage) {
    common::answer(
        stage,
        Startup {
            tasks: vec![
                fixtures::finished_task("t1", "Add the quick-add bar", 30),
                fixtures::task(
                    "t2",
                    "Write sync conflict tests",
                    "tester",
                    TaskStatus::Running { stage: None },
                    5,
                ),
            ],
            ..full()
        },
    );
    stage.click("Close the Project Agent");
    stage.click("Changes");
    stage.click("Add the quick-add bar");
    stage.emit(Event::Diff {
        task: TaskId("t1".to_string()),
        diff: Ok(fixtures::DIFF.to_string()),
    });
    stage.settle();
}

fn changes_empty(stage: &mut Stage) {
    common::answer(stage, full());
    stage.click("Close the Project Agent");
    stage.click("Changes");
}

fn decisions(stage: &mut Stage) {
    common::answer(stage, full());
    stage.click("Close the Project Agent");
    stage.click("Decisions");
}

fn decisions_empty(stage: &mut Stage) {
    common::answer(
        stage,
        Startup {
            workspace: fixtures::workspace(),
            ..Startup::default()
        },
    );
    stage.click("Close the Project Agent");
    stage.click("Decisions");
}
