//! A panel the designer can't plan, end to end with the fake backend and
//! the scripted reasoner: its task fails saying what is missing, the
//! Project Agent is told, and nothing is started to build it another way.

use polywright_backend::tools::DISPATCH_SPECIALIST;
use polywright_context::stage::StagedRun;
use polywright_core::conversation::MessageContent;
use polywright_core::store::ItemStore;
use polywright_core::task::TaskStatus;
use serde_json::json;

use super::designer::{finish, with_designer, with_panel};
use super::support::*;
use crate::panels::{NEEDS_KINDS, PANEL_DESIGNER, PROPOSE_KINDS};

#[test]
fn a_panel_that_needs_a_kind_the_project_lacks_fails_saying_so_and_starts_nothing() {
    let dispatch = calls(vec![call(
        "d",
        DISPATCH_SPECIALIST,
        json!({"specialist": PANEL_DESIGNER, "title": "Add levels to the overview panel",
               "task": "List the game's levels on the overview panel."}),
    )]);
    let steps = vec![
        dispatch,
        reply("I started the panel."),
        reply("It couldn't be built: the project keeps no level kind."),
    ];
    let rig = with_designer(Rig::new(steps)).with_lander();
    let mut rig = with_panel(rig, "overview", "Overview");
    // The model designer could run: it is never asked to.
    rig.catalog.model_designer.graph = json!({"stages": ["design"]});
    let mut h = rig.start();
    let conversation = h.open();
    h.say(&conversation, "Add levels to the overview panel");
    let task = h.task_started();
    // Its plan stage says the level kind is missing, and plans nothing.
    let staged = StagedRun::new(&h.rig.project.root, &task.0);
    std::fs::create_dir_all(staged.dir()).unwrap();
    let said = json!({"missing_kinds": ["level"], "why": "Levels need a level kind."});
    std::fs::write(staged.dir().join("no_plan.json"), said.to_string()).unwrap();
    finish(&h, &task, TaskStatus::Succeeded, "No plan.");
    // The task failed, in words that say what is missing, that nothing
    // took the panel's place, and how the panel is had.
    let ended = task.clone();
    let shown = h.message("the task's card", &move |content| {
        matches!(content, MessageContent::TaskFinished { task, .. } if *task == ended)
    });
    let MessageContent::TaskFinished {
        status, summary, ..
    } = shown.content
    else {
        unreachable!()
    };
    assert!(matches!(status, TaskStatus::Failed { .. }), "{status:?}");
    let expected =
        format!("{NEEDS_KINDS} the level kind. Levels need a level kind. {PROPOSE_KINDS}");
    assert!(summary.contains(&expected), "{summary}");
    // The Project Agent is told of the failure, in the task's own words.
    let requests = h.requests(3);
    let told = format!("{:?}", requests[2].history);
    assert!(told.contains(NEEDS_KINDS), "{told}");
    h.sync();
    // And nothing was started to get the panel built another way: no
    // model designer, no second run of the panel designer.
    assert_eq!(h.rig.backend.started().len(), 1);
    assert!(h.rig.store.inner.load_kinds().unwrap().is_empty());
    h.stop();
}
