//! Letting agents run commands without asking: the user's setting reaches
//! every new specialist run, and changes nothing the Project Agent itself
//! guards. One-way doors still go to the user, and a task's changes still
//! wait in Changes for Apply.

use polywright_backend::TaskEvent;
use polywright_backend::fake::FakeTaskScript;
use polywright_backend::tools::{DISPATCH_SPECIALIST, RECORD_ASSUMPTION};
use polywright_core::decision::AutonomyLevel;
use polywright_core::settings::{SettingsStore, UserSettings};
use polywright_core::setup::BackendStatus;
use polywright_core::store::StateStore;
use polywright_core::task::{TaskDisposition, TaskResult, TaskStatus};
use polywright_core::{Command, Event, TaskId};
use serde_json::json;

use super::support::*;

fn accepted() -> FakeTaskScript {
    FakeTaskScript::Events(vec![TaskEvent::Accepted {
        task: TaskId("ignored".to_string()),
        run_id: "run-1".to_string(),
    }])
}

#[test]
fn the_setting_is_saved_reported_and_read_for_new_runs() {
    let mut h = Rig::new(Vec::new()).start();
    h.send(Command::SetRunWithoutAsking(true));
    let report = h.setup();
    assert!(report.run_without_asking);
    assert_eq!(report.default_autonomy, AutonomyLevel::Balanced);
    assert!(h.rig.settings.inner.load().unwrap().run_without_asking);
    h.send(Command::SetRunWithoutAsking(false));
    assert!(!h.setup().run_without_asking);
    assert!(!h.rig.settings.inner.load().unwrap().run_without_asking);
    h.stop();
}

#[test]
fn running_without_asking_still_leaves_one_way_doors_to_the_user() {
    let architecture = json!({
        "summary": "Split the app",
        "assumption": "Use two services",
        "rationale": "It scales",
        "category": "architecture",
        "impact": "low",
    });
    let rig = Rig::with(
        vec![
            calls(vec![
                call("oneway", RECORD_ASSUMPTION, architecture),
                call("work", DISPATCH_SPECIALIST, dispatch_args("coder")),
            ]),
            reply("Started. Review it in Changes once it is done."),
        ],
        vec![accepted()],
        BackendStatus::Ready {
            version: "lev 1.0".to_string(),
        },
    )
    .settings(UserSettings {
        autonomy: AutonomyLevel::Autonomous,
        run_without_asking: true,
        ..UserSettings::default()
    });
    let mut h = rig.start();
    let conversation = h.open();
    h.say(&conversation, "Make the accent nicer");

    // The specialist's run waives its prompts.
    let task = h.task_started();
    let request = &h.rig.backend.wait_started(1)[0];
    assert!(request.run_without_asking);

    // Its changes land like any task's, and git is not touched.
    h.rig.backend.emit(
        &task,
        TaskEvent::Finished {
            task: task.clone(),
            status: TaskStatus::Succeeded,
            result: Some(TaskResult {
                summary: "The accent is blue.".to_string(),
                ..TaskResult::default()
            }),
        },
    );
    h.message("the task's card", &|c| {
        matches!(
            c,
            polywright_core::conversation::MessageContent::TaskFinished { .. }
        )
    });
    let tasks = h.rig.store.inner.load_tasks().unwrap();
    let record = tasks.iter().find(|record| record.id == task).unwrap();
    assert_eq!(record.status, TaskStatus::Succeeded);
    assert_eq!(record.disposition, TaskDisposition::Landed);
    let vcs = h.rig.vcs.calls();
    assert!(
        !vcs.iter().any(|call| call.starts_with("commit")),
        "{vcs:?}"
    );

    // A one-way door is still the user's, even for an autonomous agent.
    let second = &h.requests(2)[1];
    let (refusal, is_error) = result_of(second, "oneway");
    assert!(is_error);
    assert!(refusal.contains("one-way doors"), "{refusal}");
    assert!(h.rig.store.inner.load_decisions().unwrap().is_empty());
    assert_eq!(h.count(&|e| matches!(e, Event::DecisionRecorded(_))), 0);
    h.stop();
}
