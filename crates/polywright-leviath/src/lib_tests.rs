//! Tests for the backend: probe, start, reconciliation, cancel, answer and
//! shutdown, against the mock sidecar.

use std::collections::BTreeMap;

use polywright_core::task::TaskStatus;
use serde_json::{Value, json};

use super::*;
use crate::mock_tests::{
    Reply, Rig, data, eventually, fast, gql_error, held, recorded, result_reply, run, run_reply,
    sink as recorder, spawned, wait_finished,
};

fn config() -> LeviathConfig {
    LeviathConfig {
        workdir_root: PathBuf::from("/p"),
        lev: Some(PathBuf::from("/opt/lev")),
        window: "w1".into(),
    }
}

fn request(task: &str) -> TaskRequest {
    TaskRequest {
        inputs: Vec::new(),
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
        run_without_asking: false,
        allow: Vec::new(),
        attachments: Vec::new(),
        blueprint: None,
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
        json!({ "allow": ["write_file", "edit_file"] })
    );
    assert!(rig.mock.ws_headers().is_empty());
}

#[tokio::test]
async fn a_user_who_lets_agents_run_without_asking_spawns_unattended() {
    let rig = Rig::new(false).await;
    let _serve = rig.serve();
    let backend = backend(&rig);
    rig.mock
        .on("PolywrightSpawn", spawned("r1"))
        .on("PolywrightRun", run_reply(run("r1", "COMPLETE")))
        .on("PolywrightResult", result_reply("r1", "COMPLETE", "Did it"));
    let (sink, events) = recorder();
    let mut req = request("t1");
    req.run_without_asking = true;
    backend.start(req, sink).await.expect("started");
    wait_finished(&events).await;
    let spawn = rig.mock.requests("PolywrightSpawn");
    assert_eq!(
        spawn[0].variables["request"]["launch"],
        json!({ "unattended": { "all": true } })
    );
    // PolyWright's own `lev serve` never refuses it: it is not started
    // with `--no-remote-yolo`.
    let calls = rig.spawner.args();
    assert!(
        calls.iter().any(|args| args.starts_with("serve ")),
        "{calls:?}"
    );
    assert!(!calls.iter().any(|args| args.contains("yolo")), "{calls:?}");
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
    // A definite refusal is not sent again.
    assert_eq!(rig.mock.requests("PolywrightSpawn").len(), 3);
}

#[tokio::test]
async fn an_installed_agent_leviath_cannot_use_is_told_apart() {
    let rig = Rig::new(false).await;
    let _serve = rig.serve();
    let backend = backend(&rig);
    rig.mock.on(
        "PolywrightSpawn",
        data(json!({ "spawnRun": {
            "__typename": "SpawnRejectedOutput",
            "issues": [{
                "path": "source.blueprint.digest", "code": "UNRESOLVABLE",
                "message": "the installed revision is another", "hint": null,
            }],
        } })),
    );
    let (sink, _events) = recorder();
    assert_eq!(
        backend.start(request("t1"), sink).await,
        Err(BackendError::Blueprint(
            "source.blueprint.digest: the installed revision is another".into()
        ))
    );
}

#[tokio::test]
async fn a_spawn_whose_answer_was_lost_is_sent_again_under_its_key() {
    let rig = Rig::new(false).await;
    let _serve = rig.serve();
    let backend = backend(&rig);
    rig.mock
        .on(
            "PolywrightSpawn",
            Reply::Status(408, "request took longer than 330 s".into()),
        )
        .on("PolywrightSpawn", spawned("r9"))
        .on("PolywrightRun", run_reply(run("r9", "COMPLETE")))
        .on("PolywrightResult", result_reply("r9", "COMPLETE", "Did it"));
    let (sink, events) = recorder();
    backend
        .start(request("t1"), sink)
        .await
        .expect("sent again");
    let all = wait_finished(&events).await;
    assert_eq!(all[0], accepted("t1", "r9"));
    let sent = rig.mock.requests("PolywrightSpawn");
    assert_eq!(sent.len(), 2);
    assert_eq!(sent[0].variables, sent[1].variables);
    let key = sent[0].variables["request"]["delivery"]["idempotencyKey"]
        .as_str()
        .expect("a key");
    assert!(key.starts_with("t1_"), "{key}");
}

#[tokio::test]
async fn each_run_a_task_starts_is_spawned_under_its_own_key() {
    let rig = Rig::new(false).await;
    let _serve = rig.serve();
    let backend = backend(&rig);
    // One task starts a planner, then a builder: two spawns, two runs.
    rig.mock
        .on("PolywrightSpawn", spawned("r1"))
        .on("PolywrightRun", run_reply(run("r1", "COMPLETE")))
        .on(
            "PolywrightResult",
            result_reply("r1", "COMPLETE", "Planned"),
        );
    let (sink, events) = recorder();
    backend.start(request("t1"), sink).await.expect("first");
    wait_finished(&events).await;
    rig.mock
        .on("PolywrightSpawn", spawned("r2"))
        .on("PolywrightRun", run_reply(run("r2", "COMPLETE")))
        .on("PolywrightResult", result_reply("r2", "COMPLETE", "Built"));
    let (sink, events) = recorder();
    backend.start(request("t1"), sink).await.expect("second");
    wait_finished(&events).await;
    let sent = rig.mock.requests("PolywrightSpawn");
    let keys: Vec<&str> = sent
        .iter()
        .map(|sent| {
            sent.variables["request"]["delivery"]["idempotencyKey"]
                .as_str()
                .expect("a key")
        })
        .collect();
    assert_eq!(keys.len(), 2);
    assert_ne!(keys[0], keys[1]);
}

/// Leviath answers a spawn past its own deadline with
/// `SPAWN_OUTCOME_UNKNOWN`: its run may have started, so the spawn is sent
/// again under its key, and one never confirmed fails as a lost answer.
#[tokio::test]
async fn a_spawn_whose_outcome_leviath_does_not_know_is_sent_again_under_its_key() {
    let rig = Rig::new(false).await;
    let _serve = rig.serve();
    let first = backend(&rig);
    let unknown = || {
        gql_error(
            gql::SPAWN_OUTCOME_UNKNOWN,
            "spawnRun took longer than 330 s",
        )
    };
    rig.mock
        .on("PolywrightSpawn", unknown())
        .on("PolywrightSpawn", spawned("r9"))
        .on("PolywrightRun", run_reply(run("r9", "COMPLETE")))
        .on("PolywrightResult", result_reply("r9", "COMPLETE", "Did it"));
    let (sink, events) = recorder();
    first.start(request("t1"), sink).await.expect("sent again");
    assert_eq!(wait_finished(&events).await[0], accepted("t1", "r9"));
    let sent = rig.mock.requests("PolywrightSpawn");
    assert_eq!(sent.len(), 2);
    assert_eq!(sent[0].variables, sent[1].variables, "the same key");

    let rig = Rig::new(false).await;
    let _serve = rig.serve();
    let again = backend(&rig);
    rig.mock.on("PolywrightSpawn", unknown());
    let error = again
        .start(request("t1"), recorder().0)
        .await
        .expect_err("never confirmed");
    assert!(matches!(error, BackendError::Transport(_)), "{error:?}");
    assert!(!error.refused_start());
    assert_eq!(
        rig.mock.requests("PolywrightSpawn").len(),
        SPAWN_TRIES as usize
    );
}

/// Only a refusal that proves nothing started is one: a code PolyWright
/// does not know, and a refusal of the spawn's key, which a run may hold,
/// keep their words but not that claim.
#[tokio::test]
async fn a_spawn_refused_in_a_way_that_proves_nothing_is_not_known_to_have_started_nothing() {
    let rig = Rig::new(false).await;
    let _serve = rig.serve();
    let backend = backend(&rig);
    rig.mock
        .on("PolywrightSpawn", gql_error("SOMETHING_NEW", "maybe"))
        .on(
            "PolywrightSpawn",
            data(json!({ "spawnRun": {
                "__typename": "SpawnRejectedOutput",
                "issues": [{
                    "path": "delivery.idempotency_key", "code": "CONFLICT",
                    "message": "held by run 'r1'", "hint": null,
                }],
            } })),
        );
    let unknown = backend.start(request("t1"), recorder().0).await;
    assert_eq!(
        unknown,
        Err(BackendError::Unclear("maybe (SOMETHING_NEW)".into()))
    );
    let held = backend.start(request("t1"), recorder().0).await;
    assert_eq!(
        held,
        Err(BackendError::Unclear(
            "delivery.idempotency_key: held by run 'r1'".into()
        ))
    );
    for error in [unknown, held] {
        assert!(!error.unwrap_err().refused_start());
    }
    // Neither is sent again: neither is a lost answer.
    assert_eq!(rig.mock.requests("PolywrightSpawn").len(), 2);
}

#[tokio::test]
async fn a_spawn_lost_every_time_fails_as_transport() {
    let rig = Rig::new(false).await;
    let _serve = rig.serve();
    let backend = backend(&rig);
    rig.mock.on("PolywrightSpawn", Reply::Drop);
    let error = backend.start(request("t1"), recorder().0).await;
    assert!(
        format!("{error:?}").starts_with("Err(Transport("),
        "{error:?}"
    );
    assert_eq!(
        rig.mock.requests("PolywrightSpawn").len(),
        SPAWN_TRIES as usize
    );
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
async fn approvals_are_answered_by_the_word_of_the_option_chosen() {
    let rig = Rig::new(false).await;
    let _serve = rig.serve();
    let backend = backend(&rig);
    rig.mock
        .on("PolywrightSpawn", spawned("r1"))
        .on("PolywrightAnswer", answered("ACCEPTED"));
    backend
        .start(request("t1"), recorder().0)
        .await
        .expect("started");
    let answers = [
        (None, "allow-stage"),
        (None, "allow-run"),
        (Some("run the unit tests only"), "deny-feedback"),
    ];
    for (feedback, id) in answers {
        let answer = InteractionAnswer::Option {
            id: id.to_string(),
            feedback: feedback.map(str::to_string),
        };
        assert_eq!(
            backend
                .answer(TaskId("t1".into()), "i1".into(), answer)
                .await,
            Ok(())
        );
    }
    let sent: Vec<Value> = rig
        .mock
        .requests("PolywrightAnswer")
        .into_iter()
        .map(|request| request.variables["request"]["answer"].clone())
        .collect();
    assert_eq!(
        sent,
        [
            json!({ "option": { "id": "allow-stage" } }),
            json!({ "option": { "id": "allow-run" } }),
            json!({ "option": { "id": "deny-feedback", "feedback": "run the unit tests only" } }),
        ]
    );
    backend.shutdown().await;
}

#[tokio::test]
async fn messages_and_progress_reach_the_task_s_run() {
    let rig = Rig::new(false).await;
    let _serve = rig.serve();
    let backend = backend(&rig);
    let t1 = || TaskId("t1".into());
    let unknown = BackendError::NotFound("no Leviath run for task nope".into());
    let nope = || TaskId("nope".into());
    assert_eq!(
        backend.send_message(nope(), "hi".into(), Vec::new()).await,
        Err(unknown.clone())
    );
    assert_eq!(backend.progress(nope()).await, Err(unknown));
    rig.mock
        .on("PolywrightSpawn", spawned("r1"))
        .on("PolywrightRun", run_reply(run("r1", "RUNNING")))
        .on(
            "PolywrightMessage",
            data(json!({ "sendMessage": { "run": { "id": "r1", "status": "RUNNING" } } })),
        )
        .on(
            "PolywrightProgress",
            data(json!({ "run": { "logs": "Writing preview.html\n" } })),
        );
    backend
        .start(request("t1"), recorder().0)
        .await
        .expect("started");
    assert_eq!(
        backend
            .send_message(t1(), "use port 3000".into(), Vec::new())
            .await,
        Ok(polywright_core::MessageDelivery::Delivered)
    );
    assert_eq!(
        rig.mock.requests("PolywrightMessage")[0].variables,
        json!({ "request": { "runId": "r1", "text": "use port 3000" } })
    );
    assert_eq!(
        backend.progress(t1()).await,
        Ok("Writing preview.html".into())
    );
    // With the sidecar gone, neither reaches it.
    backend.sidecar.stop();
    for gone in [
        format!(
            "{:?}",
            backend.send_message(t1(), "hi".into(), Vec::new()).await
        ),
        format!("{:?}", backend.progress(t1()).await),
    ] {
        assert!(gone.starts_with("Err(Unavailable("), "{gone}");
    }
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

fn t1() -> TaskId {
    TaskId("t1".into())
}

fn cancelled_run() -> Reply {
    data(json!({ "run": {
        "id": "r1", "status": "CANCELLED", "error": null, "finalOutput": null,
        "artifacts": { "results": [] }, "cost": { "costUsd": "0.01" },
    } }))
}

fn finished_cancelled(result: Option<polywright_core::task::TaskResult>) -> TaskEvent {
    TaskEvent::Finished {
        task: t1(),
        status: TaskStatus::Cancelled,
        result,
    }
}

#[tokio::test]
async fn follow_subscribes_to_a_run_and_follows_it_to_the_end() {
    let rig = Rig::new(true).await;
    let _serve = rig.serve();
    let backend = backend(&rig);
    rig.mock
        .on("PolywrightRun", run_reply(run("r1", "RUNNING")))
        .on("PolywrightResult", result_reply("r1", "COMPLETE", "Did it"));
    let mock = rig.mock.clone();
    let (subscribed_tx, subscribed_rx) = tokio::sync::oneshot::channel();
    rig.mock.ws_script(move |mut conn| async move {
        let subscribe = conn.open().await;
        let _ = subscribed_tx.send(subscribe);
        mock.wait_for("PolywrightRun", 1).await;
        conn.frame(json!({ "__typename": "RunCompletedEvent", "runId": "r1", "status": "COMPLETE", "error": null }))
            .await;
        conn.hold().await;
    });
    let (sink, events) = recorder();
    backend
        .follow(t1(), "r1".into(), sink)
        .await
        .expect("following");
    // Answers and cancels reach the run straight away.
    assert_eq!(backend.run_id(&t1()), Ok("r1".into()));
    let subscribe = subscribed_rx.await.expect("subscribed");
    // The task's runs, and the runs already below the one it follows.
    let filter = &subscribe["variables"]["filter"]["or"];
    assert_eq!(
        filter[0]["metadata"]["some"]["value"],
        json!({ "eq": "t1" })
    );
    assert_eq!(filter[1], json!({ "ancestorIds": { "has": "r1" } }));
    let all = wait_finished(&events).await;
    // No `Accepted`: the run was accepted before.
    assert_eq!(
        all,
        vec![
            TaskEvent::Status {
                task: t1(),
                status: TaskStatus::Running {
                    stage: Some("implement".into())
                }
            },
            TaskEvent::Finished {
                task: t1(),
                status: TaskStatus::Succeeded,
                result: Some(polywright_core::task::TaskResult {
                    summary: "Did it".into(),
                    artifacts: vec!["notes.md".into()],
                    outputs: vec![polywright_core::task::RunOutput {
                        name: "notes".into(),
                        path: "notes.md".into(),
                        mime: "text/markdown".into(),
                        sha256: None,
                        size: None,
                        part: false,
                    }],
                    cost_micros: Some(250_000),
                    ..Default::default()
                }),
            },
        ]
    );
    assert!(rig.mock.requests("PolywrightSpawn").is_empty());
    backend.shutdown().await;
}

#[tokio::test]
async fn following_a_run_that_already_ended_finishes_at_once() {
    let rig = Rig::new(false).await;
    let _serve = rig.serve();
    let backend = backend(&rig);
    rig.mock
        .on("PolywrightRun", run_reply(run("r1", "CANCELLED")))
        .on("PolywrightResult", cancelled_run());
    let (sink, events) = recorder();
    backend
        .follow(t1(), "r1".into(), sink)
        .await
        .expect("following");
    let all = wait_finished(&events).await;
    assert_eq!(
        all,
        vec![finished_cancelled(Some(
            polywright_core::task::TaskResult {
                cost_micros: Some(10_000),
                ..Default::default()
            }
        ))]
    );
    backend.shutdown().await;
}

#[tokio::test]
async fn a_finished_run_is_continued_with_what_was_found_and_followed_again() {
    let rig = Rig::new(false).await;
    let _serve = rig.serve();
    let backend = backend(&rig);
    let continued =
        json!({ "continueRun": { "segment": 2, "run": { "id": "r1", "status": "RUNNING" } } });
    rig.mock
        .on("PolywrightContinue", crate::mock_tests::data(continued))
        .on("PolywrightRun", run_reply(run("r1", "CANCELLED")))
        .on("PolywrightResult", cancelled_run());
    let (sink, events) = recorder();
    let told = (
        "the picture is 32 wide".to_string(),
        Some("note".to_string()),
    );
    backend
        .continue_run(t1(), "r1".into(), told, sink)
        .await
        .expect("continuing");
    assert_eq!(
        rig.mock.requests("PolywrightContinue")[0].variables,
        json!({ "request": {
            "runId": "r1", "text": "the picture is 32 wide", "region": { "name": "note" },
        } })
    );
    // It is followed like any run picked up again: this one ends at once.
    assert_eq!(backend.run_id(&t1()), Ok("r1".into()));
    let all = wait_finished(&events).await;
    assert_eq!(all.len(), 1, "{all:?}");
    backend.shutdown().await;
}

#[tokio::test]
async fn a_run_leviath_wont_continue_is_refused_and_not_followed() {
    let rig = Rig::new(false).await;
    let _serve = rig.serve();
    let backend = backend(&rig);
    rig.mock.on(
        "PolywrightContinue",
        crate::mock_tests::gql_error("CONFLICT", "the run has not finished"),
    );
    let told = ("again".to_string(), None);
    let continued = backend
        .continue_run(t1(), "r1".into(), told, recorder().0)
        .await;
    assert!(
        format!("{continued:?}").starts_with("Err(Rejected("),
        "{continued:?}"
    );
    // As a message, with no region named.
    assert_eq!(
        rig.mock.requests("PolywrightContinue")[0].variables,
        json!({ "request": { "runId": "r1", "text": "again" } })
    );
    assert!(rig.mock.requests("PolywrightRun").is_empty());
    assert!(backend.tasks.lock().expect("lock").is_empty());
    backend.shutdown().await;
}

#[tokio::test]
async fn continuing_needs_leviath() {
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
    let told = ("again".to_string(), None);
    let continued = backend
        .continue_run(t1(), "r1".into(), told, recorder().0)
        .await;
    assert!(
        format!("{continued:?}").starts_with("Err(Unavailable(\"Leviath is not installed"),
        "{continued:?}"
    );
}

#[tokio::test]
async fn following_a_run_leviath_no_longer_has_ends_the_task() {
    let rig = Rig::new(false).await;
    let _serve = rig.serve();
    let backend = backend(&rig);
    rig.mock.on("PolywrightRun", run_reply(json!(null)));
    let (sink, events) = recorder();
    backend
        .follow(TaskId("t2".into()), "r9".into(), sink)
        .await
        .expect("following");
    let all = wait_finished(&events).await;
    assert!(
        format!("{all:?}").contains("Leviath no longer has run r9"),
        "{all:?}"
    );
    backend.shutdown().await;
}

#[tokio::test]
async fn following_needs_leviath() {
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
    let followed = backend.follow(t1(), "r1".into(), recorder().0).await;
    assert!(
        format!("{followed:?}").starts_with("Err(Unavailable(\"Leviath is not installed"),
        "{followed:?}"
    );
    // Nothing is kept for it.
    assert!(backend.tasks.lock().expect("lock").is_empty());
}

#[tokio::test]
async fn a_cancel_during_the_spawn_cancels_the_run_once_it_is_named() {
    let rig = Rig::new(false).await;
    let _serve = rig.serve();
    let backend = Arc::new(backend(&rig));
    let (gate, reply) = held(spawned("r1"));
    rig.mock
        .on("PolywrightSpawn", reply)
        .on(
            "PolywrightCancel",
            data(json!({ "cancelRun": { "run": { "id": "r1", "status": "CANCELLED" }, "warnings": [] } })),
        )
        .on("PolywrightRun", run_reply(run("r1", "CANCELLED")))
        .on("PolywrightResult", cancelled_run());
    let (sink, events) = recorder();
    let starting = tokio::spawn({
        let backend = Arc::clone(&backend);
        async move { backend.start(request("t1"), sink).await }
    });
    rig.mock.wait_for("PolywrightSpawn", 1).await;
    // Kept for when the run has an id.
    assert_eq!(backend.cancel(t1()).await, Ok(()));
    assert!(rig.mock.requests("PolywrightCancel").is_empty());
    assert_eq!(
        backend
            .answer(t1(), "i1".into(), InteractionAnswer::Approve)
            .await,
        Err(BackendError::NotFound("no Leviath run for task t1".into()))
    );
    gate.send_replace(true);
    assert_eq!(starting.await.expect("joined"), Ok(()));
    assert_eq!(
        rig.mock.requests("PolywrightCancel")[0].variables,
        json!({ "id": "r1" })
    );
    let all = wait_finished(&events).await;
    assert_eq!(all[0], accepted("t1", "r1"));
    assert_eq!(
        all.last(),
        Some(&finished_cancelled(Some(
            polywright_core::task::TaskResult {
                cost_micros: Some(10_000),
                ..Default::default()
            }
        )))
    );
    backend.shutdown().await;
}

#[tokio::test]
async fn a_cancel_that_cannot_land_after_the_spawn_says_so() {
    let rig = Rig::new(false).await;
    let _serve = rig.serve();
    let backend = Arc::new(backend(&rig));
    let (gate, reply) = held(spawned("r1"));
    rig.mock
        .on("PolywrightSpawn", reply)
        .on(
            "PolywrightCancel",
            gql_error("CONFLICT", "it already finished"),
        )
        .on("PolywrightRun", run_reply(run("r1", "COMPLETE")))
        .on("PolywrightResult", result_reply("r1", "COMPLETE", "Did it"));
    let (sink, events) = recorder();
    let starting = tokio::spawn({
        let backend = Arc::clone(&backend);
        async move { backend.start(request("t1"), sink).await }
    });
    rig.mock.wait_for("PolywrightSpawn", 1).await;
    assert_eq!(backend.cancel(t1()).await, Ok(()));
    gate.send_replace(true);
    assert_eq!(starting.await.expect("joined"), Ok(()));
    let all = wait_finished(&events).await;
    assert_eq!(
        all[1],
        TaskEvent::Activity {
            task: t1(),
            detail: "Leviath could not cancel the run: it already finished (CONFLICT)".into()
        }
    );
    backend.shutdown().await;
}

#[tokio::test]
async fn a_cancel_before_the_spawn_means_nothing_runs() {
    let rig = Rig::new(false).await;
    // The sidecar is slow to start: its probe answers when the test says.
    let mock = crate::mock_tests::Mock::start().await;
    let (gate, reply) = held(crate::mock_tests::probe_reply(false));
    mock.on("PolywrightProbe", reply);
    let rig = Rig {
        mock,
        spawner: rig.spawner,
    };
    let _serve = rig.serve();
    let backend = Arc::new(backend(&rig));
    let (sink, events) = recorder();
    let starting = tokio::spawn({
        let backend = Arc::clone(&backend);
        async move { backend.start(request("t1"), sink).await }
    });
    rig.mock.wait_for("PolywrightProbe", 1).await;
    assert_eq!(backend.cancel(t1()).await, Ok(()));
    gate.send_replace(true);
    assert_eq!(starting.await.expect("joined"), Ok(()));
    assert_eq!(recorded(&events), vec![finished_cancelled(None)]);
    assert!(rig.mock.requests("PolywrightSpawn").is_empty());
    assert!(backend.tasks.lock().expect("lock").is_empty());
    backend.shutdown().await;
}

#[tokio::test]
async fn a_shutdown_during_spawns_leaves_nothing_following() {
    let rig = Rig::new(false).await;
    let _serve = rig.serve();
    let backend = Arc::new(backend(&rig));
    let (gate, first) = held(spawned("r1"));
    let (gate2, second) = held(gql_error("BAD_USER_INPUT", "bad"));
    rig.mock
        .on("PolywrightSpawn", first)
        .on("PolywrightSpawn", second);
    let start = |task: &str| {
        let backend = Arc::clone(&backend);
        let task = task.to_string();
        tokio::spawn(async move { backend.start(request(&task), recorder().0).await })
    };
    let (one, two) = (start("t1"), start("t2"));
    rig.mock.wait_for("PolywrightSpawn", 2).await;
    backend.shutdown().await;
    gate.send_replace(true);
    gate2.send_replace(true);
    let mut results = vec![
        format!("{:?}", one.await.expect("joined")),
        format!("{:?}", two.await.expect("joined")),
    ];
    results.sort();
    assert_eq!(
        results,
        ["Err(Rejected(\"bad (BAD_USER_INPUT)\"))", "Ok(())"]
    );
    assert!(backend.tasks.lock().expect("lock").is_empty());
    tokio::time::sleep(Duration::from_millis(20)).await;
    assert!(rig.mock.requests("PolywrightRun").is_empty());
}

#[tokio::test]
async fn context_the_graph_does_not_declare_is_refused_before_anything_is_sent() {
    let rig = Rig::new(false).await;
    let _serve = rig.serve();
    let backend = backend(&rig);
    let mut undeclared = request("t1");
    undeclared.context = vec![("items".into(), "character/mira".into())];
    let (sink, events) = recorder();
    let error = backend.start(undeclared, sink).await;
    let Err(BackendError::Rejected(message)) = error else {
        panic!("{error:?}");
    };
    assert!(
        message.contains("declares no input named \"items\""),
        "{message}"
    );
    assert!(recorded(&events).is_empty());
    assert!(rig.mock.requests("PolywrightSpawn").is_empty());
}

#[tokio::test]
async fn a_sub_agent_s_question_is_answered_on_the_sub_agent_s_run() {
    let rig = Rig::new(false).await;
    let _serve = rig.serve();
    let backend = backend(&rig);
    let mut worker = run("r2", "WAITING_INPUT");
    worker["openInteraction"] = json!({
        "id": "r2-ask-1", "kind": "MULTIPLE_CHOICE", "prompt": "Which?",
        "options": ["Red", "Blue"], "toolName": null, "toolCall": null,
    });
    rig.mock
        .on("PolywrightSpawn", spawned("r1"))
        .on("PolywrightRun", run_reply(worker))
        .on("PolywrightAnswer", answered("ACCEPTED"));
    backend
        .start(request("t1"), recorder().0)
        .await
        .expect("started");
    // As the task's watcher notes it when the worker asks.
    let askers = backend.tasks()[&TaskId("t1".into())].askers.clone();
    askers.insert("r2-ask-1", "r2");
    let chose = InteractionAnswer::Choice("Blue".into());
    let answer = backend.answer(TaskId("t1".into()), "r2-ask-1".into(), chose);
    assert_eq!(answer.await, Ok(()));
    let read = rig.mock.requests("PolywrightRun");
    assert!(read.iter().any(|sent| sent.variables["id"] == json!("r2")));

    let sent = rig.mock.requests("PolywrightAnswer");
    assert_eq!(
        sent[0].variables["request"],
        json!({ "interactionId": "r2-ask-1", "answer": { "choice": 1 } })
    );
    backend.shutdown().await;
}

/// An installed blueprint started with typed inputs sends each as its type
/// is written, by the blueprint's name, with the files its values name.
#[tokio::test]
async fn an_installed_blueprint_starts_with_typed_inputs_and_its_files() {
    let rig = Rig::new(false).await;
    let _serve = rig.serve();
    let backend = backend(&rig);
    rig.mock
        .on("PolywrightSpawn", spawned("r1"))
        .on("PolywrightRun", run_reply(run("r1", "COMPLETE")))
        .on("PolywrightResult", result_reply("r1", "COMPLETE", "Drawn"));
    let (sink, events) = recorder();
    let mut req = crate::inputs::tests::typed_request();
    req.task = TaskId("t1".into());
    backend.start(req, sink).await.expect("started");
    wait_finished(&events).await;
    let sent = &rig.mock.requests("PolywrightSpawn")[0].variables["request"];
    assert_eq!(
        sent["source"],
        json!({ "blueprint": { "name": "frame-artist", "digest": "d1" } })
    );
    let value = |name: &str| {
        let inputs = sent["inputs"].as_array().expect("inputs");
        let entry = inputs.iter().find(|input| input["name"] == name);
        entry.expect("sent")["value"].clone()
    };
    assert_eq!(value("style"), json!({ "text": "ink" }));
    assert_eq!(
        value("spec"),
        json!({ "record": [
            { "name": "scale", "value": { "float": 0.5 } },
            { "name": "tile", "value": { "bool": false } },
            { "name": "width", "value": { "int": 1920 } },
        ] })
    );
    assert_eq!(
        value("tags"),
        json!({ "list": [{ "text": "night" }, { "text": "rain" }] })
    );
    assert_eq!(value("key_pose"), json!({ "text": "key.png" }));
    assert_eq!(
        value("references"),
        json!({ "list": [{ "text": "mira.png" }, { "text": "tor.png" }] })
    );
    assert_eq!(value("sheet"), json!({ "text": "art/sheet.png" }));
    let attached: Vec<&str> = sent["attachments"]
        .as_array()
        .expect("attachments")
        .iter()
        .filter_map(|file| file["name"].as_str())
        .collect();
    assert_eq!(attached, ["key.png", "mira.png", "tor.png"]);
    backend.shutdown().await;
}

/// A typed input the request cannot carry refuses the start before
/// anything is sent, as a refusal that proves no run started.
#[tokio::test]
async fn a_typed_input_naming_a_file_that_is_not_attached_starts_nothing() {
    let rig = Rig::new(false).await;
    let _serve = rig.serve();
    let backend = backend(&rig);
    let (sink, _events) = recorder();
    let mut req = crate::inputs::tests::typed_request();
    req.attachments.clear();
    let refused = backend.start(req, sink).await.expect_err("refused");
    assert!(refused.refused_start(), "{refused:?}");
    assert!(rig.mock.requests("PolywrightSpawn").is_empty());
    backend.shutdown().await;
}
