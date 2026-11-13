//! Tests for following a run, against the mock sidecar.

use polywright_backend::{Interaction, InteractionKind};
use polywright_core::AnswerChoice;
use polywright_core::task::{RunOutput, TaskResult};

use super::*;
use crate::mock_tests::{
    Mock, Reply, Rig, WsPlan, data, eventually, fast, gql_error, recorded, result_reply, run,
    run_reply, sink as recorder, wait_finished,
};

fn task() -> TaskId {
    TaskId("task_1".into())
}

fn finished_ok() -> TaskEvent {
    TaskEvent::Finished {
        task: task(),
        status: TaskStatus::Succeeded,
        result: Some(TaskResult {
            summary: "Did it".into(),
            changed_files: Vec::new(),
            notes: Vec::new(),
            artifacts: vec!["notes.md".into()],
            cost_micros: Some(250_000),
            priced_micros: 0,
            outputs: vec![RunOutput {
                name: "notes".into(),
                path: "notes.md".into(),
                mime: "text/markdown".into(),
                sha256: None,
                size: None,
                part: false,
            }],
            areas: Vec::new(),
            report: None,
        }),
    }
}

fn running(stage: &str) -> TaskEvent {
    TaskEvent::Status {
        task: task(),
        status: TaskStatus::Running {
            stage: Some(stage.into()),
        },
    }
}

fn endpoint_of(sidecar: &Sidecar) -> Endpoint {
    match sidecar.phase() {
        Phase::Up(live) => live.client.endpoint().clone(),
        _ => unreachable!("up"),
    }
}

#[tokio::test]
async fn open_waits_for_the_opening_frame() {
    let rig = Rig::new(true).await;
    let (sidecar, _serve) = rig.up(fast()).await;
    let endpoint = endpoint_of(&sidecar);
    rig.mock.ws_script(|mut conn| async move {
        conn.ack().await;
        let subscribe = conn.expect("subscribe").await;
        assert!(
            subscribe["payload"]["query"]
                .as_str()
                .expect("q")
                .contains("runEvents")
        );
        conn.send(json!({ "type": "ping" })).await;
        conn.expect("pong").await;
        // Not the opening frame: skipped.
        conn.frame(json!({ "__typename": "LogLineWrittenEvent" }))
            .await;
        conn.send(
            json!({ "type": "next", "id": "1", "payload": { "errors": [{ "message": "m" }] } }),
        )
        .await;
        conn.frame(
            json!({ "__typename": "SubscriptionOpenedEvent", "seq": 1, "serverInstance": "s" }),
        )
        .await;
        conn.hold().await;
    });
    assert!(
        open(&endpoint, &task(), None, None, Duration::from_secs(5))
            .await
            .is_ok()
    );
}

#[tokio::test]
async fn open_fails_when_the_subscription_does_not_open() {
    let rig = Rig::new(true).await;
    let (sidecar, _serve) = rig.up(fast()).await;
    let endpoint = endpoint_of(&sidecar);
    let t = Duration::from_secs(5);
    rig.mock.ws_script(|mut conn| async move {
        conn.ack().await;
        conn.expect("subscribe").await;
        conn.send(json!({ "type": "error", "id": "1", "payload": [{ "message": "bad filter" }] }))
            .await;
        conn.hold().await;
    });
    let error = open(&endpoint, &task(), None, None, t)
        .await
        .err()
        .expect("refused");
    assert!(error.contains("bad filter"), "{error}");
    rig.mock.ws_script(|mut conn| async move {
        conn.ack().await;
        conn.expect("subscribe").await;
        conn.send(json!({ "type": "complete", "id": "1" })).await;
        conn.hold().await;
    });
    let error = open(&endpoint, &task(), None, None, t)
        .await
        .err()
        .expect("closed");
    assert_eq!(error, "the subscription closed before it opened");
    rig.mock.ws_script(|mut conn| async move {
        conn.ack().await;
        conn.hold().await;
    });
    let error = open(&endpoint, &task(), None, None, Duration::from_millis(200))
        .await
        .err()
        .expect("timed out");
    assert_eq!(error, "the subscription did not open in time");
    rig.mock.ws(WsPlan::Refuse(401));
    assert!(open(&endpoint, &task(), None, None, t).await.is_err());
}

#[test]
fn frames_are_read_from_next_payloads() {
    assert_eq!(
        frame(
            &json!({ "data": { "runEvents": { "__typename": "EventsDroppedEvent", "count": 2 } } })
        ),
        Ok(Frame::EventsDroppedEvent { count: 2 })
    );
    // An event Leviath answered with an error is told apart from a payload
    // that is not a frame, so the watcher's warning can say which.
    assert_eq!(
        frame(&json!({ "errors": [{
            "message": "request took longer than 30 s",
            "extensions": { "code": "REQUEST_TIMEOUT" }
        }] })),
        Err(GqlError::Graphql {
            code: "REQUEST_TIMEOUT".into(),
            message: "request took longer than 30 s".into()
        })
    );
    assert!(matches!(
        frame(&json!({ "data": { "runEvents": 5 } })),
        Err(GqlError::Decode(_))
    ));
    assert!(matches!(frame(&json!({})), Err(GqlError::Decode(_))));
}

#[tokio::test]
async fn a_run_is_followed_over_its_subscription_to_the_end() {
    let _t = polywright_testkit::tracing_guard();
    let rig = Rig::new(true).await;
    let (sidecar, _serve) = rig.up(fast()).await;
    rig.mock
        .on("PolywrightRun", run_reply(run("r1", "STARTING")))
        .on("PolywrightResult", result_reply("r1", "COMPLETE", "Did it"));
    rig.mock.ws_script(|mut conn| async move {
        conn.open().await;
        for frame in [
            json!({ "__typename": "RunStatusChangedEvent", "runId": "r2", "status": "RUNNING", "stage": "x", "waitReason": null }),
            json!({ "__typename": "RunStatusChangedEvent", "runId": "r1", "status": "RUNNING", "stage": "plan", "waitReason": null }),
            json!({ "__typename": "ToolCallStartedEvent", "runId": "r1", "tool": "read_file", "arguments": {} }),
            json!({ "__typename": "InteractionOpenedEvent", "runId": "r1", "interaction": {
                "id": "i1", "kind": "CONFIRM", "prompt": "Go on?", "options": [], "toolName": null, "toolCall": null,
                "answerOptions": [{ "id": "yes", "label": "Yes" }, { "id": "no", "label": "No" }],
            } }),
            json!({ "__typename": "RunCompletedEvent", "runId": "r1", "status": "COMPLETE", "error": null }),
        ] {
            conn.frame(frame).await;
        }
        conn.hold().await;
    });
    let socket = open(
        &endpoint_of(&sidecar),
        &task(),
        None,
        None,
        Duration::from_secs(5),
    )
    .await
    .expect("open");
    let (sink, events) = recorder();
    Watcher::new(sidecar.clone(), sink, task(), "r1".into())
        .run(Some(socket))
        .await;
    assert_eq!(
        recorded(&events),
        vec![
            TaskEvent::Status {
                task: task(),
                status: TaskStatus::Starting
            },
            running("plan"),
            TaskEvent::Tool {
                task: task(),
                tool: "read_file".into()
            },
            TaskEvent::Actions {
                task: task(),
                count: 1
            },
            TaskEvent::NeedsInput {
                task: task(),
                interaction: Interaction {
                    id: "i1".into(),
                    kind: InteractionKind::Confirm,
                    prompt: "Go on?".into(),
                    options: Vec::new(),
                    tool: None,
                    answer_options: vec![
                        AnswerChoice::new("yes", "Yes"),
                        AnswerChoice::new("no", "No"),
                    ],
                    call: None,
                }
            },
            finished_ok(),
        ]
    );
    let read = rig.mock.requests("PolywrightRun");
    assert_eq!(
        read[0].variables,
        json!({ "id": "r1", "below": crate::inputs::running_below("r1") })
    );
    sidecar.stop();
}

#[tokio::test]
async fn pings_keep_the_subscription_alive_and_server_pings_are_answered() {
    let rig = Rig::new(true).await;
    let mut timings = fast();
    timings.ping = Duration::from_millis(30);
    let (sidecar, _serve) = rig.up(timings).await;
    rig.mock
        .on("PolywrightRun", run_reply(run("r1", "RUNNING")))
        .on("PolywrightResult", result_reply("r1", "COMPLETE", "Did it"));
    rig.mock.ws_script(|mut conn| async move {
        conn.open().await;
        conn.expect("ping").await;
        conn.send(json!({ "type": "ping" })).await;
        conn.expect("pong").await;
        conn.frame(json!({ "__typename": "RunCompletedEvent", "runId": "r1", "status": "COMPLETE", "error": null }))
            .await;
        conn.hold().await;
    });
    let (sink, events) = recorder();
    Watcher::new(sidecar.clone(), sink, task(), "r1".into())
        .run(None)
        .await;
    assert_eq!(recorded(&events).last(), Some(&finished_ok()));
    sidecar.stop();
}

#[tokio::test]
async fn a_quiet_run_is_read_again_on_a_timer() {
    let rig = Rig::new(true).await;
    let mut timings = fast();
    timings.reread = Duration::from_millis(30);
    let (sidecar, _serve) = rig.up(timings).await;
    rig.mock
        .on("PolywrightRun", run_reply(run("r1", "RUNNING")))
        .on("PolywrightRun", run_reply(run("r1", "COMPLETE")))
        .on("PolywrightResult", result_reply("r1", "COMPLETE", "Did it"));
    rig.mock.ws_script(|mut conn| async move {
        conn.open().await;
        conn.hold().await;
    });
    let (sink, events) = recorder();
    Watcher::new(sidecar.clone(), sink, task(), "r1".into())
        .run(None)
        .await;
    assert_eq!(recorded(&events), vec![running("implement"), finished_ok()]);
    sidecar.stop();
}

#[test]
fn a_lost_frame_is_warned_about_in_words_that_say_what_happened() {
    let timed_out = GqlError::Graphql {
        code: "REQUEST_TIMEOUT".into(),
        message: "request took longer than 30 s".into(),
    };
    assert_eq!(
        lost_frame_words(&timed_out),
        "Leviath answered an event with an error; reading the run"
    );
    let garbled = GqlError::Decode("invalid type".into());
    assert_eq!(
        lost_frame_words(&garbled),
        "an unreadable frame from Leviath; reading the run"
    );
}

#[tokio::test]
async fn an_event_answered_with_an_error_or_an_unreadable_frame_resyncs() {
    // Neither payload advances the stream, so no replay brings its frame
    // back: the tree and each live run's tool are read at once, as after
    // dropped frames. Nothing is started; the watcher is only handed
    // payloads.
    let _t = polywright_testkit::tracing_guard();
    let sidecar = crate::sidecar::Sidecar::new(crate::sidecar::Ctx {
        workdir_root: "/p".into(),
        lev: None,
        window: "w 1".into(),
        host: Arc::new(crate::mock_tests::FakeHost::plain()),
        spawner: Arc::new(crate::mock_tests::FakeSpawner::default()),
        timings: fast(),
    });
    let (sink, _events) = recorder();
    let mut watcher = Watcher::new(sidecar, sink, task(), "r1".into());
    let timed_out = json!({ "errors": [{
        "message": "request took longer than 30 s",
        "extensions": { "code": "REQUEST_TIMEOUT" }
    }] });
    let garbled = json!({ "data": { "runEvents": 5 } });
    for payload in [timed_out, garbled] {
        watcher.resync = false;
        watcher.next_tree = Instant::now() + Duration::from_secs(3600);
        assert_eq!(watcher.on_payload(&payload), Next::Reread);
        assert!(watcher.resync);
        assert!(watcher.next_tree <= Instant::now());
    }
}

#[tokio::test]
async fn lost_frames_and_bad_frames_mean_reading_the_run() {
    let _t = polywright_testkit::tracing_guard();
    let rig = Rig::new(true).await;
    let (sidecar, _serve) = rig.up(fast()).await;
    let mut parked = run("r1", "WAITING_INPUT");
    parked["waitReason"] =
        json!({ "reason": "TOOL_APPROVAL", "remedy": null, "needsAPerson": true });
    rig.mock
        .on("PolywrightRun", run_reply(run("r1", "RUNNING")))
        .on("PolywrightRun", run_reply(parked))
        .on("PolywrightRun", run_reply(run("r1", "COMPLETE")))
        .on("PolywrightResult", result_reply("r1", "COMPLETE", "Did it"));
    rig.mock.ws_script(|mut conn| async move {
        conn.open().await;
        conn.frame(json!({ "__typename": "EventsDroppedEvent", "seq": 9, "count": 4 }))
            .await;
        conn.send(
            json!({ "type": "next", "id": "1", "payload": { "errors": [{ "message": "m" }] } }),
        )
        .await;
        conn.hold().await;
    });
    let (sink, events) = recorder();
    Watcher::new(sidecar.clone(), sink, task(), "r1".into())
        .run(None)
        .await;
    assert_eq!(
        recorded(&events),
        vec![
            running("implement"),
            TaskEvent::Status {
                task: task(),
                status: TaskStatus::NeedsAttention {
                    reason: "Waiting for approval to run a tool".into()
                }
            },
            finished_ok(),
        ]
    );
    sidecar.stop();
}

#[tokio::test]
async fn a_lost_subscription_is_opened_again() {
    let _t = polywright_testkit::tracing_guard();
    let rig = Rig::new(true).await;
    let (sidecar, _serve) = rig.up(fast()).await;
    rig.mock
        .on("PolywrightRun", run_reply(run("r1", "RUNNING")))
        .on("PolywrightResult", result_reply("r1", "COMPLETE", "Did it"));
    // Refused, then ended by the server, then closed, then it finishes.
    rig.mock.ws(WsPlan::Refuse(503));
    rig.mock.ws_script(|mut conn| async move {
        conn.open().await;
        conn.send(json!({ "type": "complete", "id": "1" })).await;
        conn.hold().await;
    });
    rig.mock.ws_script(|mut conn| async move {
        conn.open().await;
        conn.close().await;
    });
    rig.mock.ws_script(|mut conn| async move {
        conn.open().await;
        conn.frame(json!({ "__typename": "RunCompletedEvent", "runId": "r1", "status": "COMPLETE", "error": null }))
            .await;
        conn.hold().await;
    });
    let (sink, events) = recorder();
    Watcher::new(sidecar.clone(), sink, task(), "r1".into())
        .run(None)
        .await;
    assert_eq!(recorded(&events), vec![running("implement"), finished_ok()]);
    assert_eq!(rig.mock.ws_headers().len(), 4);
    sidecar.stop();
}

#[tokio::test]
async fn a_run_that_cannot_be_read_is_read_again_later() {
    let _t = polywright_testkit::tracing_guard();
    let rig = Rig::new(false).await;
    let (sidecar, _serve) = rig.up(fast()).await;
    rig.mock
        .on("PolywrightRun", gql_error("DAEMON_UNAVAILABLE", "down"))
        .on("PolywrightRun", run_reply(run("r1", "COMPLETE")))
        .on("PolywrightResult", gql_error("DAEMON_UNAVAILABLE", "down"))
        .on(
            "PolywrightResult",
            data(json!({ "run": {
            "id": "r1", "status": "RUNNING", "error": null, "finalOutput": null,
            "artifacts": { "results": [] }, "cost": { "costUsd": null },
        } })),
        )
        .on("PolywrightResult", result_reply("r1", "COMPLETE", "Did it"));
    let (sink, events) = recorder();
    Watcher::new(sidecar.clone(), sink, task(), "r1".into())
        .run(None)
        .await;
    assert_eq!(recorded(&events), vec![finished_ok()]);
    assert_eq!(rig.mock.requests("PolywrightResult").len(), 3);
    sidecar.stop();
}

#[tokio::test]
async fn a_polled_run_is_followed_to_the_end() {
    let rig = Rig::new(false).await;
    let (sidecar, _serve) = rig.up(fast()).await;
    rig.mock
        .on("PolywrightRun", run_reply(run("r1", "RUNNING")))
        .on("PolywrightRun", run_reply(run("r1", "RUNNING")))
        .on("PolywrightRun", run_reply(run("r1", "ERROR")))
        .on(
            "PolywrightResult",
            data(json!({ "run": {
            "id": "r1", "status": "ERROR", "error": "no provider", "finalOutput": null,
            "artifacts": { "results": [] }, "cost": { "costUsd": null },
        } })),
        );
    let (sink, events) = recorder();
    Watcher::new(sidecar.clone(), sink, task(), "r1".into())
        .run(None)
        .await;
    assert_eq!(
        recorded(&events),
        vec![
            running("implement"),
            TaskEvent::Finished {
                task: task(),
                status: TaskStatus::Failed {
                    message: "no provider".into()
                },
                result: Some(TaskResult {
                    summary: "no provider".into(),
                    ..TaskResult::default()
                }),
            }
        ]
    );
    sidecar.stop();
}

#[tokio::test]
async fn a_run_leviath_no_longer_has_ends_the_task() {
    let rig = Rig::new(false).await;
    let (sidecar, _serve) = rig.up(fast()).await;
    rig.mock.on("PolywrightRun", run_reply(json!(null)));
    let (sink, events) = recorder();
    Watcher::new(sidecar.clone(), sink, task(), "r1".into())
        .run(None)
        .await;
    assert_eq!(
        recorded(&events),
        vec![Tracker::new(task(), "r1".into()).vanished()]
    );
    let mock = Mock::start().await;
    let rig = Rig {
        mock,
        spawner: rig.spawner,
    };
    rig.mock
        .on("PolywrightProbe", crate::mock_tests::probe_reply(false))
        .on("PolywrightRun", run_reply(run("r1", "CANCELLED")))
        .on(
            "PolywrightResult",
            Reply::Json(json!({ "data": { "run": null } })),
        );
    let (sidecar, _serve) = rig.up(fast()).await;
    let (sink, events) = recorder();
    Watcher::new(sidecar.clone(), sink, task(), "r1".into())
        .run(None)
        .await;
    assert_eq!(
        recorded(&events),
        vec![Tracker::new(task(), "r1".into()).vanished()]
    );
    sidecar.stop();
}

#[tokio::test]
async fn a_watcher_waits_out_a_failed_sidecar_and_stops_with_the_window() {
    let rig = Rig::new(false).await;
    // The first start fails at the spawn.
    rig.spawner.spawn_next(crate::mock_tests::SpawnScript::Fail(
        std::io::ErrorKind::Other,
    ));
    let sidecar = Sidecar::new(rig.ctx(fast()));
    assert!(sidecar.ensure().await.is_err());
    rig.mock
        .on("PolywrightRun", run_reply(run("r1", "RUNNING")))
        .on("PolywrightRun", run_reply(run("r1", "COMPLETE")))
        .on("PolywrightResult", result_reply("r1", "COMPLETE", "Did it"));
    let (sink, events) = recorder();
    let watching = tokio::spawn(Watcher::new(sidecar.clone(), sink, task(), "r1".into()).run(None));
    eventually("the lost-contact status", &mut || {
        !recorded(&events).is_empty()
    })
    .await;
    let first = recorded(&events)[0].clone();
    assert!(
        format!("{first:?}").contains("Lost contact with Leviath: PolyWright could not start"),
        "{first:?}"
    );
    // Back up: the watcher picks up where the run is.
    let _serve = rig.serve();
    assert!(sidecar.ensure().await.is_ok());
    let all = wait_finished(&events).await;
    assert_eq!(all.last(), Some(&finished_ok()));
    watching.await.expect("joined");
    // A watcher on a closing window stops at once.
    sidecar.stop();
    let (sink, events) = recorder();
    Watcher::new(sidecar.clone(), sink, task(), "r1".into())
        .run(None)
        .await;
    assert!(recorded(&events).is_empty());
}

#[tokio::test]
async fn a_watcher_waits_for_a_sidecar_that_has_not_started() {
    let rig = Rig::new(false).await;
    let _serve = rig.serve();
    let sidecar = Sidecar::new(rig.ctx(fast()));
    rig.mock
        .on("PolywrightRun", run_reply(run("r1", "COMPLETE")))
        .on("PolywrightResult", result_reply("r1", "COMPLETE", "Did it"));
    let (sink, events) = recorder();
    let watching = tokio::spawn(Watcher::new(sidecar.clone(), sink, task(), "r1".into()).run(None));
    tokio::time::sleep(Duration::from_millis(20)).await;
    assert!(recorded(&events).is_empty());
    assert!(sidecar.ensure().await.is_ok());
    watching.await.expect("joined");
    assert_eq!(recorded(&events), vec![finished_ok()]);
    sidecar.stop();
}

#[tokio::test]
async fn a_subscription_that_will_not_open_falls_back_to_reading_the_run() {
    let _t = polywright_testkit::tracing_guard();
    let rig = Rig::new(true).await;
    let (sidecar, _serve) = rig.up(fast()).await;
    rig.mock
        .on("PolywrightRun", run_reply(run("r1", "RUNNING")))
        .on("PolywrightRun", run_reply(run("r1", "COMPLETE")))
        .on("PolywrightResult", result_reply("r1", "COMPLETE", "Did it"));
    // No socket opens: every upgrade is refused.
    let (sink, events) = recorder();
    Watcher::new(sidecar.clone(), sink, task(), "r1".into())
        .run(None)
        .await;
    assert_eq!(recorded(&events), vec![running("implement"), finished_ok()]);
    assert_eq!(rig.mock.ws_headers().len(), 1);
    sidecar.stop();
}

#[tokio::test]
async fn a_stream_lost_five_times_says_so_until_it_opens_again() {
    let _t = polywright_testkit::tracing_guard();
    let rig = Rig::new(true).await;
    let (sidecar, _serve) = rig.up(fast()).await;
    rig.mock
        .on("PolywrightRun", run_reply(run("r1", "RUNNING")))
        .on("PolywrightResult", result_reply("r1", "COMPLETE", "Did it"));
    for _ in 0..STREAM_FAILURES {
        rig.mock.ws(WsPlan::Refuse(503));
    }
    rig.mock.ws_script(|mut conn| async move {
        conn.open().await;
        conn.frame(json!({ "__typename": "RunCompletedEvent", "runId": "r1", "status": "COMPLETE", "error": null }))
            .await;
        conn.hold().await;
    });
    let (sink, events) = recorder();
    Watcher::new(sidecar.clone(), sink, task(), "r1".into())
        .run(None)
        .await;
    assert_eq!(
        recorded(&events),
        vec![
            running("implement"),
            TaskEvent::Status {
                task: task(),
                status: TaskStatus::NeedsAttention {
                    reason: crate::events::STREAM_LOST.into()
                }
            },
            running("implement"),
            finished_ok(),
        ]
    );
    assert_eq!(rig.mock.ws_headers().len(), 6);
    sidecar.stop();
}

#[tokio::test]
async fn a_sub_agent_s_question_is_reported_and_its_run_noted_for_the_answer() {
    let rig = Rig::new(true).await;
    let (sidecar, _serve) = rig.up(fast()).await;
    rig.mock
        .on("PolywrightRun", run_reply(run("r1", "RUNNING")))
        .on("PolywrightResult", result_reply("r1", "COMPLETE", "Did it"));
    rig.mock.ws_script(|mut conn| async move {
        conn.open().await;
        for frame in [
            json!({ "__typename": "RunSpawnedEvent", "runId": "r2", "parentId": "r1", "blueprintName": "write_panel" }),
            json!({ "__typename": "InteractionOpenedEvent", "runId": "r2", "interaction": {
                "id": "r2-approve-1", "kind": "TOOL_APPROVAL", "prompt": "Allow tool call", "options": [],
                "toolName": "shell", "toolCall": null, "answerOptions": [],
            } }),
            json!({ "__typename": "InteractionSettledEvent", "runId": "r2", "settled": { "id": "r2-approve-1" } }),
            json!({ "__typename": "RunCompletedEvent", "runId": "r1", "status": "COMPLETE", "error": null }),
        ] {
            conn.frame(frame).await;
        }
        conn.hold().await;
    });
    let socket = open(
        &endpoint_of(&sidecar),
        &task(),
        None,
        None,
        Duration::from_secs(5),
    )
    .await
    .expect("open");
    let (sink, events) = recorder();
    let watcher = Watcher::new(sidecar.clone(), sink, task(), "r1".into());
    let askers = watcher.askers();
    watcher.run(Some(socket)).await;
    let events = recorded(&events);
    let asked = Interaction {
        id: "r2-approve-1".into(),
        kind: InteractionKind::ToolApproval,
        prompt: "Sub-agent write_panel asks: Allow tool call".into(),
        options: Vec::new(),
        tool: Some("shell".into()),
        call: None,
        answer_options: Vec::new(),
    };
    let needs = TaskEvent::NeedsInput {
        task: task(),
        interaction: asked,
    };
    let settled = TaskEvent::InputSettled {
        task: task(),
        interaction: "r2-approve-1".into(),
    };
    let at = |wanted: &TaskEvent| events.iter().position(|event| event == wanted);
    assert!(
        at(&needs) < at(&settled) && at(&needs).is_some(),
        "{events:?}"
    );
    // Settled, it is forgotten by the one map the backend answers by.
    assert_eq!(askers.get("r2-approve-1"), None);
    sidecar.stop();
}

#[tokio::test]
async fn a_watcher_started_again_finds_a_sub_agent_s_open_request_in_its_read() {
    // Polling (or picked up after a restart): no frame tells of the
    // worker's request; the read of the runs below does.
    let rig = Rig::new(false).await;
    let (sidecar, _serve) = rig.up(fast()).await;
    let parked = data(json!({
        "run": run("r1", "RUNNING"),
        "below": { "total": 1, "results": [{ "id": "r2", "openInteraction": {
            "id": "r2-approve-1", "kind": "TOOL_APPROVAL", "prompt": "Allow tool call",
            "options": [], "toolName": "shell", "toolCall": null, "answerOptions": [],
        } }] },
    }));
    rig.mock
        .on("PolywrightRun", parked.clone())
        .on("PolywrightRun", parked)
        .on("PolywrightRun", run_reply(run("r1", "COMPLETE")))
        .on("PolywrightResult", result_reply("r1", "COMPLETE", "Did it"));
    let (sink, events) = recorder();
    let watcher = Watcher::new(sidecar.clone(), sink, task(), "r1".into());
    let askers = watcher.askers();
    watcher.run(None).await;
    let asked: Vec<TaskEvent> = recorded(&events)
        .into_iter()
        .filter(|event| matches!(event, TaskEvent::NeedsInput { .. }))
        .collect();
    assert_eq!(
        asked,
        [TaskEvent::NeedsInput {
            task: task(),
            interaction: Interaction {
                id: "r2-approve-1".into(),
                kind: InteractionKind::ToolApproval,
                prompt: "Sub-agent r2 asks: Allow tool call".into(),
                options: Vec::new(),
                tool: Some("shell".into()),
                call: None,
                answer_options: Vec::new(),
            },
        }]
    );
    // Its answer goes to the worker's run.
    assert_eq!(askers.get("r2-approve-1").as_deref(), Some("r2"));
    sidecar.stop();
}
