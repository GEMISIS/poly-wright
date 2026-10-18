//! Tests for the backend: probe, start, reconciliation, cancel, answer and
//! shutdown, against the mock sidecar.

use std::collections::BTreeMap;

use polywright_core::task::TaskStatus;
use serde_json::{Value, json};

use super::*;
use crate::mock_tests::{
    Reply, Rig, data, eventually, fast, gql_error, recorded, result_reply, run, run_reply,
    sink as recorder, spawned, wait_finished,
};

fn config() -> LeviathConfig {
    LeviathConfig {
        project_root: PathBuf::from("/p"),
        lev: Some(PathBuf::from("/opt/lev")),
        window: "w1".into(),
    }
}

fn request(task: &str) -> TaskRequest {
    TaskRequest {
        task: TaskId(task.into()),
        specialist: "coder".into(),
        title: "Add a button".into(),
        instructions: "Add it.".into(),
        constraints: Vec::new(),
        acceptance: Vec::new(),
        workdir: PathBuf::from("/p/.polywright/worktrees/t"),
        graph: json!({ "entry": "a", "inputs": [{ "name": "task" }] }),
        context: Vec::new(),
        metadata: BTreeMap::new(),
        unattended: false,
    }
}

fn backend(rig: &Rig) -> LeviathBackend {
    LeviathBackend::with_parts(config(), rig.parts(fast()))
}

fn accepted(task: &str, run_id: &str) -> TaskEvent {
    TaskEvent::Accepted {
        task: TaskId(task.into()),
        run_id: run_id.into(),
    }
}

/// A RUN answer whose open question is `id` with `options`.
fn asking(id: &str, options: &[&str]) -> Reply {
    let mut record = run("r1", "WAITING_INPUT");
    record["openInteraction"] = json!({
        "id": id, "kind": "MULTIPLE_CHOICE", "prompt": "Which?", "options": options,
        "toolName": null, "toolCall": null,
    });
    run_reply(record)
}

fn answered(outcome: &str) -> Reply {
    data(json!({ "answerInteraction": { "interactionId": "i1", "outcome": outcome } }))
}

#[test]
fn the_real_backend_starts_nothing_until_asked() {
    let backend = LeviathBackend::new(config());
    assert!(matches!(backend.sidecar.phase(), Phase::Idle));
    assert_eq!(Timings::default().spawn, Duration::from_secs(340));
    drop(backend);
}

#[tokio::test]
async fn probe_starts_the_sidecar_and_then_rechecks_it() {
    let rig = Rig::new(true).await;
    let serve = rig.serve();
    // The failed recheck below restarts the sidecar.
    let _restarted = rig.serve();
    let backend = backend(&rig);
    let ready = BackendStatus::Ready {
        version: "lev 0.6.4".into(),
    };
    assert_eq!(backend.probe().await, ready);
    assert_eq!(backend.probe().await, ready);
    assert_eq!(rig.mock.requests("PolywrightProbe").len(), 2);
    rig.mock
        .on("PolywrightProbe", gql_error("INTERNAL", "x"))
        .on("PolywrightProbe", gql_error("INTERNAL", "x"));
    // The queued healthy answer is used once more, then the failures.
    assert_eq!(backend.probe().await, ready);
    let status = backend.probe().await;
    assert!(
        format!("{status:?}").contains("did not answer"),
        "{status:?}"
    );
    assert!(serve.child.killed());
    backend.shutdown().await;
    assert!(serve.child.killed());
}

#[tokio::test]
async fn probe_reports_what_preflight_found() {
    let rig = Rig::new(true).await;
    let spawner = Arc::new(crate::mock_tests::FakeSpawner::default());
    spawner.on(
        "--version",
        crate::mock_tests::error(std::io::ErrorKind::NotFound),
    );
    let rig = Rig {
        mock: rig.mock,
        spawner,
    };
    let backend = backend(&rig);
    assert_eq!(
        backend.probe().await,
        BackendStatus::NotInstalled {
            hint: preflight::INSTALL_HINT.into()
        }
    );
    let error = backend.start(request("t1"), recorder().0).await;
    assert_eq!(
        error,
        Err(BackendError::Unavailable(format!(
            "Leviath is not installed. {}",
            preflight::INSTALL_HINT
        )))
    );
}

#[tokio::test]
async fn a_task_is_subscribed_before_it_is_spawned_and_followed_to_the_end() {
    let rig = Rig::new(true).await;
    let _serve = rig.serve();
    let backend = backend(&rig);
    rig.mock
        .on(
            "PolywrightSpawn",
            data(json!({ "spawnRun": {
                "__typename": "SpawnedOutput", "runId": "r1",
                "warnings": [{ "path": "stages.review", "code": "MAY_NEVER_FINISH", "message": "may never finish", "hint": null }],
                "run": null,
            } })),
        )
        .on("PolywrightRun", run_reply(run("r1", "RUNNING")))
        .on("PolywrightResult", result_reply("r1", "COMPLETE", "Did it"));
    let (spawned_before_tx, spawned_before_rx) = tokio::sync::oneshot::channel();
    let mock = rig.mock.clone();
    rig.mock.ws_script(move |mut conn| async move {
        conn.ack().await;
        let subscribe = conn.expect("subscribe").await;
        let _ = spawned_before_tx.send((mock.requests("PolywrightSpawn").len(), subscribe));
        conn.frame(json!({ "__typename": "SubscriptionOpenedEvent", "seq": 1, "serverInstance": "s" }))
            .await;
        mock.wait_for("PolywrightRun", 1).await;
        conn.frame(json!({ "__typename": "RunCompletedEvent", "runId": "r1", "status": "COMPLETE", "error": null }))
            .await;
        conn.hold().await;
    });
    let (sink, events) = recorder();
    backend.start(request("t1"), sink).await.expect("started");
    let (spawns, subscribe) = spawned_before_rx.await.expect("seen");
    assert_eq!(spawns, 0, "the spawn came before the subscription");
    assert_eq!(
        subscribe["payload"]["variables"]["filter"]["metadata"]["some"]["value"],
        json!({ "eq": "t1" })
    );
    let all = wait_finished(&events).await;
    assert_eq!(all[0], accepted("t1", "r1"));
    assert_eq!(
        all[1],
        TaskEvent::Activity {
            task: TaskId("t1".into()),
            detail: "Leviath warns: stages.review: may never finish".into()
        }
    );
    assert_eq!(
        all[2],
        TaskEvent::Status {
            task: TaskId("t1".into()),
            status: TaskStatus::Running {
                stage: Some("implement".into())
            }
        }
    );
    let spawn = rig.mock.requests("PolywrightSpawn");
    let sent: &Value = &spawn[0].variables["request"];
    assert_eq!(sent["workdir"], "/p/.polywright/worktrees/t");
    assert_eq!(
        sent["delivery"]["metadata"][1],
        json!({ "key": "polywright.window", "value": "w1" })
    );
    assert_eq!(sent.get("launch"), None);
    backend.shutdown().await;
}

#[tokio::test]
async fn a_task_whose_subscription_will_not_open_is_followed_anyway() {
    let _t = polywright_testkit::tracing_guard();
    let rig = Rig::new(true).await;
    let _serve = rig.serve();
    let backend = backend(&rig);
    rig.mock
        .on("PolywrightSpawn", spawned("r1"))
        .on("PolywrightRun", run_reply(run("r1", "COMPLETE")))
        .on("PolywrightResult", result_reply("r1", "COMPLETE", "Did it"));
    rig.mock.ws(crate::mock_tests::WsPlan::Refuse(500));
    rig.mock.ws_script(|mut conn| async move {
        conn.open().await;
        conn.hold().await;
    });
    let (sink, events) = recorder();
    backend.start(request("t1"), sink).await.expect("started");
    let all = wait_finished(&events).await;
    assert_eq!(all.len(), 2);
}

#[tokio::test]
async fn a_task_is_polled_when_the_sidecar_has_no_subscriptions() {
    let rig = Rig::new(false).await;
    let _serve = rig.serve();
    let backend = backend(&rig);
    rig.mock
        .on("PolywrightSpawn", spawned("r1"))
        .on("PolywrightRun", run_reply(run("r1", "COMPLETE")))
        .on("PolywrightResult", result_reply("r1", "COMPLETE", "Did it"));
    let (sink, events) = recorder();
    let mut req = request("t1");
    req.unattended = true;
    backend.start(req, sink).await.expect("started");
    wait_finished(&events).await;
    let spawn = rig.mock.requests("PolywrightSpawn");
    assert_eq!(
        spawn[0].variables["request"]["launch"],
        json!({ "unattended": { "all": true } })
    );
    assert!(rig.mock.ws_headers().is_empty());
}

#[tokio::test]
async fn a_refused_spawn_says_why() {
    let rig = Rig::new(false).await;
    let _serve = rig.serve();
    let backend = backend(&rig);
    rig.mock
        .on(
            "PolywrightSpawn",
            data(json!({ "spawnRun": {
                "__typename": "SpawnRejectedOutput",
                "issues": [
                    { "path": "inputs.extra", "code": "UNKNOWN", "message": "no such input", "hint": "known: task" },
                    { "path": "workdir", "code": "NOT_ALLOWED", "message": "outside the root", "hint": null },
                ],
            } })),
        )
        .on("PolywrightSpawn", data(json!({ "spawnRun": 7 })))
        .on("PolywrightSpawn", gql_error("BAD_USER_INPUT", "bad"));
    let (sink, events) = recorder();
    assert_eq!(
        backend.start(request("t1"), sink.clone()).await,
        Err(BackendError::Rejected(
            "inputs.extra: no such input (known: task); workdir: outside the root".into()
        ))
    );
    let error = backend.start(request("t1"), sink.clone()).await;
    assert!(
        format!("{error:?}").starts_with("Err(Unavailable(\"unexpected answer"),
        "{error:?}"
    );
    assert_eq!(
        backend.start(request("t1"), sink).await,
        Err(BackendError::Rejected("bad (BAD_USER_INPUT)".into()))
    );
    assert!(recorded(&events).is_empty());
    // No reconciliation for a definite refusal.
    assert!(rig.mock.requests("PolywrightFind").is_empty());
}

#[tokio::test]
async fn a_spawn_whose_answer_was_lost_is_reconciled_by_its_metadata() {
    let rig = Rig::new(false).await;
    let _serve = rig.serve();
    let backend = backend(&rig);
    rig.mock
        .on(
            "PolywrightSpawn",
            Reply::Status(408, "request took longer than 330 s".into()),
        )
        .on(
            "PolywrightFind",
            data(json!({ "runs": { "results": [{ "id": "r9", "status": "RUNNING" }] } })),
        )
        .on("PolywrightRun", run_reply(run("r9", "COMPLETE")))
        .on("PolywrightResult", result_reply("r9", "COMPLETE", "Did it"));
    let (sink, events) = recorder();
    backend
        .start(request("t1"), sink)
        .await
        .expect("reconciled");
    let all = wait_finished(&events).await;
    assert_eq!(all[0], accepted("t1", "r9"));
    let find = rig.mock.requests("PolywrightFind");
    assert_eq!(
        find[0].variables,
        json!({ "filter": inputs::task_filter(&TaskId("t1".into())) })
    );
}

#[tokio::test]
async fn a_lost_spawn_with_no_run_to_find_fails_as_transport() {
    let rig = Rig::new(false).await;
    let _serve = rig.serve();
    let backend = backend(&rig);
    rig.mock
        .on("PolywrightSpawn", Reply::Drop)
        .on("PolywrightFind", data(json!({ "runs": { "results": [] } })))
        .on("PolywrightFind", data(json!({ "runs": 1 })))
        .on("PolywrightFind", gql_error("INTERNAL", "x"));
    for _ in 0..3 {
        let error = backend.start(request("t1"), recorder().0).await;
        assert!(
            format!("{error:?}").starts_with("Err(Transport(\"Leviath did not confirm the run"),
            "{error:?}"
        );
    }
}

#[tokio::test]
async fn starting_a_task_again_replaces_its_watcher() {
    let rig = Rig::new(false).await;
    let _serve = rig.serve();
    let backend = backend(&rig);
    rig.mock
        .on("PolywrightSpawn", spawned("r1"))
        .on("PolywrightSpawn", spawned("r2"))
        .on("PolywrightRun", run_reply(run("r1", "RUNNING")));
    backend
        .start(request("t1"), recorder().0)
        .await
        .expect("first");
    backend
        .start(request("t1"), recorder().0)
        .await
        .expect("second");
    assert_eq!(backend.run_id(&TaskId("t1".into())), Ok("r2".into()));
    backend.shutdown().await;
}

#[tokio::test]
async fn cancel_cancels_the_task_s_run() {
    let rig = Rig::new(false).await;
    let _serve = rig.serve();
    let backend = backend(&rig);
    let unknown = backend.cancel(TaskId("nope".into())).await;
    assert_eq!(
        unknown,
        Err(BackendError::NotFound(
            "no Leviath run for task nope".into()
        ))
    );
    rig.mock
        .on("PolywrightSpawn", spawned("r1"))
        .on("PolywrightRun", run_reply(run("r1", "RUNNING")))
        .on(
            "PolywrightCancel",
            data(json!({ "cancelRun": { "run": { "id": "r1", "status": "CANCELLED" }, "warnings": [] } })),
        )
        .on("PolywrightCancel", gql_error("CONFLICT", "it already finished"));
    backend
        .start(request("t1"), recorder().0)
        .await
        .expect("started");
    assert_eq!(backend.cancel(TaskId("t1".into())).await, Ok(()));
    assert_eq!(
        rig.mock.requests("PolywrightCancel")[0].variables,
        json!({ "id": "r1" })
    );
    assert_eq!(
        backend.cancel(TaskId("t1".into())).await,
        Err(BackendError::Rejected(
            "it already finished (CONFLICT)".into()
        ))
    );
    // With the sidecar gone, nothing can be cancelled.
    backend.sidecar.stop();
    let gone = backend.cancel(TaskId("t1".into())).await;
    assert!(
        format!("{gone:?}").starts_with("Err(Unavailable("),
        "{gone:?}"
    );
}

#[tokio::test]
async fn answers_reach_the_run_s_question() {
    let rig = Rig::new(false).await;
    let _serve = rig.serve();
    let backend = backend(&rig);
    let t1 = || TaskId("t1".into());
    assert_eq!(
        backend
            .answer(
                TaskId("nope".into()),
                "i1".into(),
                InteractionAnswer::Approve
            )
            .await,
        Err(BackendError::NotFound(
            "no Leviath run for task nope".into()
        ))
    );
    rig.mock
        .on("PolywrightSpawn", spawned("r1"))
        .on("PolywrightRun", asking("i1", &["Red", "Blue"]))
        .on("PolywrightAnswer", answered("ACCEPTED"));
    backend
        .start(request("t1"), recorder().0)
        .await
        .expect("started");
    assert_eq!(
        backend
            .answer(t1(), "i1".into(), InteractionAnswer::Approve)
            .await,
        Ok(())
    );
    assert_eq!(
        backend
            .answer(t1(), "i1".into(), InteractionAnswer::Choice("Blue".into()))
            .await,
        Ok(())
    );
    let sent = rig.mock.requests("PolywrightAnswer");
    assert_eq!(
        sent[0].variables,
        json!({ "request": { "interactionId": "i1", "answer": { "approve": { "scope": "ONCE" } } } })
    );
    assert_eq!(
        sent[1].variables["request"]["answer"],
        json!({ "choice": 1 })
    );
    // A choice that is not offered, and a question no longer open.
    assert_eq!(
        backend
            .answer(t1(), "i1".into(), InteractionAnswer::Choice("Green".into()))
            .await,
        Err(BackendError::Rejected(
            "\"Green\" is not one of the options (Red, Blue)".into()
        ))
    );
    assert_eq!(
        backend
            .answer(t1(), "i2".into(), InteractionAnswer::Choice("Red".into()))
            .await,
        Err(BackendError::NotFound(
            "that question is no longer open".into()
        ))
    );
    backend.shutdown().await;
}

#[tokio::test]
async fn answers_that_cannot_land_say_so() {
    let rig = Rig::new(false).await;
    let _serve = rig.serve();
    let backend = backend(&rig);
    let t1 = || TaskId("t1".into());
    rig.mock
        .on("PolywrightSpawn", spawned("r1"))
        .on("PolywrightRun", run_reply(run("r1", "RUNNING")))
        .on("PolywrightAnswer", answered("ALREADY_SETTLED"))
        .on("PolywrightAnswer", data(json!({ "answerInteraction": 3 })))
        .on(
            "PolywrightAnswer",
            gql_error("NOT_FOUND", "no such question"),
        );
    backend
        .start(request("t1"), recorder().0)
        .await
        .expect("started");
    assert_eq!(
        backend
            .answer(t1(), "i1".into(), InteractionAnswer::Text("blue".into()))
            .await,
        Err(BackendError::NotFound(
            "that question was already answered, or it expired".into()
        ))
    );
    let bad = backend
        .answer(t1(), "i1".into(), InteractionAnswer::Text("blue".into()))
        .await;
    assert!(
        format!("{bad:?}").starts_with("Err(Unavailable(\"unexpected"),
        "{bad:?}"
    );
    assert_eq!(
        backend
            .answer(t1(), "i1".into(), InteractionAnswer::Text("blue".into()))
            .await,
        Err(BackendError::NotFound(
            "no such question (NOT_FOUND)".into()
        ))
    );
    rig.mock.on("PolywrightRun", gql_error("INTERNAL", "x"));
    // The run read for a choice's options fails (after the queued answer).
    let _ = backend
        .answer(t1(), "i1".into(), InteractionAnswer::Choice("Red".into()))
        .await;
    let failed = backend
        .answer(t1(), "i1".into(), InteractionAnswer::Choice("Red".into()))
        .await;
    assert_eq!(
        failed,
        Err(BackendError::Unavailable("x (INTERNAL)".into()))
    );
    backend.sidecar.stop();
    let gone = backend
        .answer(t1(), "i1".into(), InteractionAnswer::Approve)
        .await;
    assert!(
        format!("{gone:?}").starts_with("Err(Unavailable("),
        "{gone:?}"
    );
}

#[tokio::test]
async fn shutdown_kills_the_sidecar_and_stops_following() {
    let rig = Rig::new(true).await;
    let serve = rig.serve();
    let backend = backend(&rig);
    rig.mock
        .on("PolywrightSpawn", spawned("r1"))
        .on("PolywrightRun", run_reply(run("r1", "RUNNING")));
    rig.mock.ws_script(|mut conn| async move {
        conn.open().await;
        conn.hold().await;
    });
    let (sink, events) = recorder();
    backend.start(request("t1"), sink).await.expect("started");
    eventually("the first status", &mut || recorded(&events).len() >= 2).await;
    backend.shutdown().await;
    assert!(serve.child.killed());
    assert!(backend.tasks.lock().expect("lock").is_empty());
    let status = backend.probe().await;
    assert!(format!("{status:?}").contains("closing"), "{status:?}");
    // Nothing more arrives; the run itself keeps going in Leviath.
    let before = recorded(&events).len();
    tokio::time::sleep(Duration::from_millis(20)).await;
    assert_eq!(recorded(&events).len(), before);
    assert!(rig.mock.requests("PolywrightCancel").is_empty());
}

#[tokio::test]
async fn dropping_the_backend_kills_the_sidecar() {
    let rig = Rig::new(false).await;
    let serve = rig.serve();
    let backend = backend(&rig);
    assert!(matches!(backend.probe().await, BackendStatus::Ready { .. }));
    drop(backend);
    assert!(serve.child.killed());
}
