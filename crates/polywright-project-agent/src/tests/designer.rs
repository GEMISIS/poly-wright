//! What following a task to its end takes in a test (its run, its end, its
//! saved record, a panel the project keeps), named for the retired panel
//! designer's tests it began with; and a scaffold that cannot land.

use polywright_backend::TaskEvent;
use polywright_backend::tools::PROPOSE_PROJECT;
use polywright_core::TaskId;
use polywright_core::conversation::{CreatorMode, MessageContent, NoticeTone};
use polywright_core::panel::{self, PanelStorage};
use polywright_core::store::StateStore;
use polywright_core::task::{TaskDisposition, TaskRecord, TaskResult, TaskStatus};
use polywright_core::worker::{CreationStep, StepState};

use super::creator::{
    accept_proposal, creator_rig, finished, progress, project_agent_opened, proposal,
    start_creator, step,
};
use super::support::*;
use crate::creator::SCAFFOLD_WAITING;

/// `rig`, its project keeping the panel `id`, titled `title`, already.
pub(crate) fn with_panel(rig: Rig, id: &str, title: &str) -> Rig {
    let kept = panel::from_text(&spec(id, title)).unwrap();
    panel::write_panel(&rig.project.root, PanelStorage::Committed, &kept).unwrap();
    rig
}

/// A spec of the panel `id`, titled `title`: every task, in a table.
pub(crate) fn spec(id: &str, title: &str) -> String {
    format!(
        "panel_id: {id}\ntitle: {title}\nlayout: main\ncomponents:\n  - slot: main\n    \
         component: view.table\n    bind: {{ items: [task] }}\n"
    )
}

/// Finish `task` with `status`, its summary `summary`.
pub(crate) fn finish(h: &Harness, task: &TaskId, status: TaskStatus, summary: &str) {
    h.rig.backend.emit(
        task,
        TaskEvent::Finished {
            task: task.clone(),
            status,
            result: Some(TaskResult {
                summary: summary.to_string(),
                ..TaskResult::default()
            }),
        },
    );
}

/// Tell `task` that its run is `run`, in `stage`.
pub(crate) fn running_in(h: &Harness, task: &TaskId, run: &str, stage: &str) {
    h.rig.backend.emit(
        task,
        TaskEvent::Accepted {
            task: task.clone(),
            run_id: run.to_string(),
        },
    );
    h.rig.backend.emit(
        task,
        TaskEvent::Status {
            task: task.clone(),
            status: TaskStatus::Running {
                stage: Some(stage.to_string()),
            },
        },
    );
}

/// The saved record of `task`.
pub(crate) fn record(h: &Harness, task: &TaskId) -> TaskRecord {
    let records = h.rig.store.inner.load_tasks().unwrap();
    records.into_iter().find(|r| r.id == *task).unwrap()
}

#[test]
fn a_scaffold_that_cannot_land_says_why_on_its_step() {
    let rig = creator_rig(vec![
        calls(vec![call("p", PROPOSE_PROJECT, proposal())]),
        reply("Hello."),
    ]);
    let mut h = rig.start();
    let creator = start_creator(&mut h, CreatorMode::NewProject);
    h.say(&creator, "A todo app");
    accept_proposal(&mut h, &creator);
    let scaffold = h.task_started();
    h.rig.lander.fail("land");
    finish(&h, &scaffold, TaskStatus::Succeeded, "Scaffolded.");
    let (_, messages) = project_agent_opened(&mut h);
    let reason = crate::land::COULD_NOT_LAND;
    assert_eq!(
        messages[0].content,
        MessageContent::Notice {
            text: format!(
                "Todo's starting setup hasn't fully landed yet: {}. Its card shows what is \
                 left. {}",
                reason.trim_end_matches('.'),
                crate::setup_agents::STILL_SETTING_UP
            ),
            tone: NoticeTone::Warning,
        }
    );
    finished(&mut h);
    assert!(progress(&h.all()).contains(&step(
        CreationStep::Scaffold,
        StepState::Done,
        Some(&format!("{SCAFFOLD_WAITING}{reason}"))
    )));
    assert_eq!(record(&h, &scaffold).disposition, TaskDisposition::Pending);
    h.stop();
}
