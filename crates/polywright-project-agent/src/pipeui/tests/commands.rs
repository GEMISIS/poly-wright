//! Panels' commands: approval under the autonomy level, runs as
//! activities, cancelling, and the test-runner recipe end to end.

use std::sync::Arc;

use pipeui_core::engine::{NodeState, RunId};
use pipeui_core::host::Named;
use pipeui_core::recipes;
use pipeui_core::test_support::FakeTransforms;
use pipeui_core::wellknown::STATUS;
use polywright_core::worker::PipeVerdict;
use polywright_core::{ActivityId, ActivityOutcome};

use super::*;

fn started(harness: &mut Harness, label: &str) -> ActivityId {
    let label = label.to_owned();
    let event = harness.next("the run's activity", &move |event| {
        matches!(event, Event::ActivityStarted { label: l, cancellable: true, .. } if *l == label)
    });
    let Event::ActivityStarted { id, .. } = event else {
        unreachable!("waited for it")
    };
    id
}

fn finished(harness: &mut Harness, id: ActivityId) -> ActivityOutcome {
    let event = harness.next(
        "the run's end",
        &move |event| matches!(event, Event::ActivityFinished { id: done, .. } if *done == id),
    );
    let Event::ActivityFinished { outcome, .. } = event else {
        unreachable!("waited for it")
    };
    outcome
}

/// Whether `seen` holds the engine's word that `node` of `panel` ran to
/// success.
fn ended(seen: &[Event], panel: &str, node: &str) -> bool {
    seen.iter().any(|event| {
        match event {
        Event::Pipe(DriverEvent::Updates { panel: at, updates }) => {
            at == panel
                && updates.iter().any(|update| {
                    matches!(update, Update::State { node: n, state: NodeState::Ok } if n == node)
                })
        }
        _ => false,
    }
    })
}

fn approve(harness: &Harness, run: RunId, verdict: PipeVerdict) {
    harness.send(Command::Pipe(PipeCommand::Approve {
        panel: "runner".to_owned(),
        run,
        verdict,
    }));
}

#[cfg(unix)]
#[test]
fn the_test_runner_recipe_runs_from_a_click_to_its_status() {
    let recipe = recipes::get("test-runner").unwrap();
    let mut doc = recipe.document();
    // Braces in an argument are params, so the report comes from a file.
    let script = "echo running >&2; cat report.json";
    doc["commands"]["jest"]["argv"] = json!(["sh", "-c", script]);
    let id = doc["id"].as_str().unwrap().to_owned();
    let mut rig = rig(Vec::new(), AutonomyLevel::Balanced, vec![view(doc, true)]);
    let report = r#"{"numFailedTests":0,"numPassedTests":2,"startTime":0,"testResults":[]}"#;
    std::fs::write(rig.project.root.join("report.json"), report).unwrap();
    for (path, text) in recipe.assets {
        let file = rig
            .project
            .root
            .join(".polywright/panels")
            .join(&id)
            .join(path);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(file, text).unwrap();
    }
    let status = Mime::parse(STATUS).unwrap();
    let summary = json!({"level": "ok", "text": "0 failing"});
    rig.transforms = Arc::new(
        FakeTransforms::new()
            .with(
                "summarize",
                Arc::new(move |_| {
                    let payload = Payload::json_as(status.clone(), &summary);
                    Ok(vec![Named {
                        port: "status".to_owned(),
                        payload,
                    }])
                }),
            )
            .with("when-watching", Arc::new(|_| Ok(Vec::new()))),
    );
    let mut harness = rig.start();
    let listed = panels(&mut harness);
    assert_eq!(listed[0].id, id);
    element(&harness, &id, click("run"));
    let request = approval(&mut harness);
    assert!(request.can_remember(), "tests are a two-way door");
    harness.send(Command::Pipe(PipeCommand::Approve {
        panel: id.clone(),
        run: request.run,
        verdict: PipeVerdict::Once,
    }));
    let activity = started(&mut harness, "Run Jest");
    assert_eq!(finished(&mut harness, activity), ActivityOutcome::Succeeded);
    harness.until("the log and the status badge update", &|seen| {
        updated(seen, &id, "log", "append") && updated(seen, &id, "status", "value")
    });
    harness.stop();
}

#[cfg(unix)]
#[test]
fn always_allow_runs_without_asking_and_deny_runs_nothing() {
    let doc = runner_doc(&["sh", "-c", "echo hi"], "testing");
    let mut harness = rig(Vec::new(), AutonomyLevel::GuideMe, vec![view(doc, true)]).start();
    panels(&mut harness);
    element(&harness, "runner", click("go"));
    let denied = approval(&mut harness);
    approve(&harness, denied.run, PipeVerdict::Deny);
    harness.next("the strip closes", &|event| {
        matches!(event, Event::Pipe(DriverEvent::ApprovalClosed { .. }))
    });
    element(&harness, "runner", click("go"));
    let always = approval(&mut harness);
    approve(&harness, always.run, PipeVerdict::Always);
    let first = started(&mut harness, "Work");
    assert_eq!(finished(&mut harness, first), ActivityOutcome::Succeeded);
    // The activity ends as the exit is sent to the driver, which handles
    // its control messages (the next click) before its data (the exit).
    // Until the engine has the exit the run is busy and a click is
    // dropped, so wait for the engine to say the run is over.
    harness.until("the engine to end the first run", &|seen| {
        ended(seen, "runner", "work")
    });
    element(&harness, "runner", click("go"));
    let second = started(&mut harness, "Work");
    assert_eq!(finished(&mut harness, second), ActivityOutcome::Succeeded);
    harness.until("the log shows both runs", &|seen| {
        updated(seen, "runner", "log", "append")
    });
    let asked = harness.count(&|event| matches!(event, Event::Pipe(DriverEvent::Approval { .. })));
    assert_eq!(asked, 2, "the remembered command didn't ask");
    harness.stop();
}

#[cfg(unix)]
#[test]
fn autonomous_runs_two_way_commands_and_asks_for_one_way_ones() {
    let doc = runner_doc(&["sleep", "30"], "testing");
    let mut deploy = runner_doc(&["true"], "external");
    deploy["id"] = json!("deploy");
    let views = vec![view(doc, true), view(deploy, true)];
    let mut harness = rig(Vec::new(), AutonomyLevel::Autonomous, views).start();
    panels(&mut harness);
    element(&harness, "deploy", click("go"));
    let request = approval(&mut harness);
    assert!(
        !request.can_remember(),
        "a one-way door is never remembered"
    );
    element(&harness, "runner", click("go"));
    let activity = started(&mut harness, "Work");
    harness.send(Command::Cancel(activity));
    assert_eq!(finished(&mut harness, activity), ActivityOutcome::Cancelled);
    harness.stop();
}

#[cfg(unix)]
#[test]
fn a_run_is_cancelled_by_its_id() {
    let doc = runner_doc(&["sleep", "30"], "build");
    let mut harness = rig(Vec::new(), AutonomyLevel::Balanced, vec![view(doc, true)]).start();
    panels(&mut harness);
    element(&harness, "runner", click("go"));
    let request = approval(&mut harness);
    approve(&harness, request.run, PipeVerdict::Once);
    let activity = started(&mut harness, "Work");
    let cancel = |panel: &str, run| {
        Command::Pipe(PipeCommand::Cancel {
            panel: panel.to_owned(),
            run,
        })
    };
    harness.send(cancel("other", request.run));
    harness.send(cancel("runner", RunId(9_999)));
    harness.send(cancel("runner", request.run));
    assert_eq!(finished(&mut harness, activity), ActivityOutcome::Cancelled);
    harness.stop();
}
