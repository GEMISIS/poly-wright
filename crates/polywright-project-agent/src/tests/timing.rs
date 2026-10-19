//! Scratch: the creation pipeline's timeline, before round 5.

use std::time::{Duration, Instant};

use polywright_backend::tools::{PANEL_BUILDER_STAGE, PROPOSE_PROJECT};
use polywright_backend::{TaskEvent, WorkerOutput};
use polywright_core::conversation::CreatorMode;
use polywright_core::task::{TaskResult, TaskStatus};
use polywright_core::{Event, TaskId};
use serde_json::json;

use super::creator::{accept_proposal, creator_rig, proposal, start_creator};
use super::support::*;
use crate::land::STARTING_PANELS;

/// One live second, scaled.
const SEC: u64 = 4;

fn wait(secs: u64) {
    std::thread::sleep(Duration::from_millis(secs * SEC));
}

fn running(h: &Harness, task: &TaskId, stage: &str) {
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

fn built(id: &str) -> WorkerOutput {
    WorkerOutput {
        run_id: format!("run_{id}"),
        stage: PANEL_BUILDER_STAGE.to_string(),
        content: json!({"id": id, "title": id, "description": "", "a2ui": {"components": [{"id": "root", "component": "Text", "text": id}]}}).to_string(),
    }
}

#[test]
fn timeline_before() {
    let mut rig = creator_rig(vec![
        calls(vec![call("p", PROPOSE_PROJECT, proposal())]),
        reply("Added them."),
    ]);
    rig.catalog.specialists.push(polywright_backend::SpecialistDefinition {
        id: "panel_designer".to_string(),
        name: "Panel designer".to_string(),
        description: "designs panels".to_string(),
        read_only: false,
        graph: json!({"stages": ["survey"]}),
    });
    let mut h = rig.start();
    let creator = start_creator(&mut h, CreatorMode::NewProject);
    h.say(&creator, "A todo app");
    accept_proposal(&mut h, &creator);
    let t0 = Instant::now();
    let scaffold = h.task_started();
    for (stage, secs) in [("plan", 39), ("build", 87), ("verify", 56), ("summary", 13)] {
        running(&h, &scaffold, stage);
        wait(secs);
    }
    h.rig.backend.emit(
        &scaffold,
        TaskEvent::Finished {
            task: scaffold.clone(),
            status: TaskStatus::Succeeded,
            result: None,
        },
    );
    let designer = h.task_started();
    h.rig.backend.emit(
        &designer,
        TaskEvent::Accepted {
            task: designer.clone(),
            run_id: "run_design".to_string(),
        },
    );
    for (stage, secs) in [("survey", 26), ("plan", 35), ("build", 10)] {
        running(&h, &designer, stage);
        wait(secs);
    }
    // Three builders take 40 s; one loops for 6:47, and the fan-out waits.
    let looping = std::env::var("LOOPER").is_ok();
    wait(if looping { 407 } else { 40 });
    h.rig.backend.inner.on_worker_outputs(Ok(vec![
        built("architecture"),
        built("roadmap"),
        built("tests"),
        built("next-steps"),
    ]));
    for (stage, secs) in [("check", 43), ("summary", 104)] {
        running(&h, &designer, stage);
        wait(secs);
    }
    h.rig.backend.emit(
        &designer,
        TaskEvent::Finished {
            task: designer.clone(),
            status: TaskStatus::Succeeded,
            result: Some(TaskResult::default()),
        },
    );
    h.next("the panels", &|e| {
        matches!(e, Event::DecisionRecorded(r) if r.summary == STARTING_PANELS)
    });
    let shown = t0.elapsed();
    h.next("finished", &|e| matches!(e, Event::CreationFinished { .. }));
    let done = t0.elapsed();
    let live = |d: Duration| d.as_millis() as u64 / SEC;
    eprintln!(
        "BEFORE (looper={looping}): first panel shown at {} s, all panels {} s, setup finished {} s (live seconds)",
        live(shown),
        live(shown),
        live(done)
    );
    h.stop();
}
