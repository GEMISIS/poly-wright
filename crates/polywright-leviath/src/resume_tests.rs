//! Tests for taking up a lost stream where it left off, against the mock
//! sidecar: a reconnect that resumes, one served by another process, frames
//! too old to replay, and the reads made once per run rather than per poll.

use std::sync::{Arc, Mutex};

use polywright_core::task::{RunOutput, TaskResult};

use super::*;
use crate::mock_tests::{
    Reply, Rig, data, fast, recorded, result_reply, run, run_reply, sink as recorder, trees,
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

fn running() -> TaskEvent {
    TaskEvent::Status {
        task: task(),
        status: TaskStatus::Running {
            stage: Some("implement".into()),
        },
    }
}

fn tool(name: &str) -> TaskEvent {
    TaskEvent::Tool {
        task: task(),
        tool: name.into(),
    }
}

fn opened(seq: u64, instance: &str) -> Value {
    json!({ "__typename": "SubscriptionOpenedEvent", "seq": seq, "serverInstance": instance })
}

fn completed() -> Value {
    json!({ "__typename": "RunCompletedEvent", "seq": 99, "runId": "r1", "status": "COMPLETE", "error": null })
}

/// `PolywrightLastTools`: `r1` in `tool`, running still, or nothing when
/// `tool` is `None`.
fn last_tools(tool: Option<&str>) -> Reply {
    let executions: Vec<Value> = tool
        .iter()
        .map(|tool| json!({ "call": { "toolName": tool }, "endedAt": null }))
        .collect();
    data(json!({ "runs": { "results": [
        { "id": "r1", "executions": { "results": executions } },
    ] } }))
}

/// The variables each subscription was opened with, in order.
type Subscribed = Arc<Mutex<Vec<Value>>>;

fn subscribed(seen: &Subscribed) -> Vec<Value> {
    seen.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

/// Accept a socket, keep the subscription's variables in `seen`, and open
/// it as `seq` numbered by `instance`.
async fn accept(conn: &mut crate::mock_tests::WsConn, seen: &Subscribed, seq: u64, instance: &str) {
    conn.ack().await;
    let subscribe = conn.expect("subscribe").await;
    let variables = subscribe["payload"]["variables"].clone();
    seen.lock()
        .unwrap_or_else(|e| e.into_inner())
        .push(variables);
    conn.frame(opened(seq, instance)).await;
}

#[tokio::test]
async fn a_reconnect_resumes_where_the_stream_left_off() {
    let _t = polywright_testkit::tracing_guard();
    let rig = Rig::new(true).await;
    let (sidecar, _serve) = rig.up(fast()).await;
    rig.mock
        .on("PolywrightRun", run_reply(run("r1", "RUNNING")))
        .on("PolywrightLastTools", last_tools(Some("shell")))
        .on("PolywrightResult", result_reply("r1", "COMPLETE", "Did it"));
    let seen = Subscribed::default();
    let first = seen.clone();
    rig.mock.ws_script(move |mut conn| async move {
        accept(&mut conn, &first, 5, "s1").await;
        conn.frame(json!({ "__typename": "ToolCallStartedEvent", "seq": 6, "runId": "r1", "tool": "read_file", "arguments": {} }))
            .await;
        // A frame PolyWright has no use for moves the count on too.
        conn.frame(json!({ "__typename": "LogLineWrittenEvent", "seq": 8 }))
            .await;
        conn.close().await;
    });
    let second = seen.clone();
    rig.mock.ws_script(move |mut conn| async move {
        accept(&mut conn, &second, 8, "s1").await;
        conn.frame(completed()).await;
        conn.hold().await;
    });
    let (sink, events) = recorder();
    Watcher::new(sidecar.clone(), sink, task(), "r1".into())
        .run(None)
        .await;
    let opened = subscribed(&seen);
    assert_eq!(opened.len(), 2);
    assert_eq!(
        (opened[0].get("since"), opened[0].get("serverInstance")),
        (None, None)
    );
    assert_eq!(
        (&opened[1]["since"], &opened[1]["serverInstance"]),
        (&json!(8), &json!("s1")),
        "resumed after the last frame read"
    );
    // The tool is read once, as the watcher starts; the replay brings back
    // the rest.
    assert_eq!(rig.mock.requests("PolywrightLastTools").len(), 1);
    let asked = &rig.mock.requests("PolywrightLastTools")[0].variables;
    assert_eq!(asked, &json!({ "filter": { "id": { "in": ["r1"] } } }));
    let actions = TaskEvent::Actions {
        task: task(),
        count: 1,
    };
    assert_eq!(
        recorded(&events),
        vec![
            running(),
            tool("shell"),
            tool("read_file"),
            actions,
            finished_ok()
        ]
    );
    sidecar.stop();
}

#[tokio::test]
async fn another_server_process_reads_the_tools_again() {
    let _t = polywright_testkit::tracing_guard();
    let rig = Rig::new(true).await;
    let (sidecar, _serve) = rig.up(fast()).await;
    rig.mock
        .on("PolywrightRun", run_reply(run("r1", "RUNNING")))
        .on("PolywrightLastTools", last_tools(None))
        .on("PolywrightLastTools", last_tools(Some("edit_file")))
        .on("PolywrightResult", result_reply("r1", "COMPLETE", "Did it"));
    let seen = Subscribed::default();
    let first = seen.clone();
    rig.mock.ws_script(move |mut conn| async move {
        accept(&mut conn, &first, 5, "s1").await;
        conn.close().await;
    });
    let (second, mock) = (seen.clone(), rig.mock.clone());
    rig.mock.ws_script(move |mut conn| async move {
        // The server was restarted: its numbering is its own.
        accept(&mut conn, &second, 2, "s2").await;
        mock.wait_for("PolywrightLastTools", 2).await;
        conn.frame(completed()).await;
        conn.hold().await;
    });
    let (sink, events) = recorder();
    Watcher::new(sidecar.clone(), sink, task(), "r1".into())
        .run(None)
        .await;
    let opened = subscribed(&seen);
    assert_eq!(
        (&opened[1]["since"], &opened[1]["serverInstance"]),
        (&json!(5), &json!("s1"))
    );
    assert_eq!(rig.mock.requests("PolywrightLastTools").len(), 2);
    assert_eq!(
        recorded(&events),
        vec![running(), tool("edit_file"), finished_ok()]
    );
    sidecar.stop();
}

#[tokio::test]
async fn frames_too_old_to_replay_read_the_tools_again() {
    let rig = Rig::new(true).await;
    let (sidecar, _serve) = rig.up(fast()).await;
    rig.mock
        .on("PolywrightRun", run_reply(run("r1", "RUNNING")))
        .on("PolywrightLastTools", last_tools(None))
        .on("PolywrightResult", result_reply("r1", "COMPLETE", "Did it"));
    let (seen, mock) = (Subscribed::default(), rig.mock.clone());
    rig.mock.ws_script(move |mut conn| async move {
        accept(&mut conn, &seen, 5, "s1").await;
        mock.wait_for("PolywrightLastTools", 1).await;
        conn.frame(json!({ "__typename": "EventsDroppedEvent", "count": 40, "seq": 3 }))
            .await;
        mock.wait_for("PolywrightLastTools", 2).await;
        conn.frame(completed()).await;
        conn.hold().await;
    });
    let (sink, events) = recorder();
    Watcher::new(sidecar.clone(), sink, task(), "r1".into())
        .run(None)
        .await;
    assert_eq!(recorded(&events), vec![running(), finished_ok()]);
    assert_eq!(rig.mock.requests("PolywrightLastTools").len(), 2);
    sidecar.stop();
}

/// The tree [`crate::agents::TREE`] reads: `r1`, and two workers below it.
fn tree_reply() -> Reply {
    let agent = |id: &str, parent: Option<&str>| {
        json!({
            "id": id, "parentId": parent, "title": format!("Title of {id}"),
            "blueprintName": "build_panel", "status": "RUNNING", "error": null,
            "currentStage": null, "waitReason": null, "startedAt": 100, "updatedAt": 160,
            "workingSecs": 0, "active": null, "usage": null,
            "cost": { "costUsd": "0.01", "costPricedUsd": "0.01", "unpricedCalls": 0 },
        })
    };
    data(json!({
        "run": agent("r1", None),
        "below": { "cursor": null, "results": [agent("w1", Some("r1")), agent("w2", Some("r1"))] },
    }))
}

#[tokio::test]
async fn a_worker_the_tree_finds_is_named_by_its_work_item_read_once() {
    let rig = Rig::new(false).await;
    let (sidecar, _serve) = rig.up(fast()).await;
    let read = || {
        data(
            json!({ "run": run("r1", "RUNNING"), "below": { "total": 2, "results": [{ "id": "w1" }, { "id": "w2" }] } }),
        )
    };
    rig.mock
        .on("PolywrightRun", read())
        .on("PolywrightRun", read())
        .on("PolywrightRun", run_reply(run("r1", "COMPLETE")))
        .on("PolywrightTree", tree_reply())
        .on(
            "PolywrightPlacements",
            data(json!({ "runs": { "results": [
                { "id": "w1", "spec": { "placement": { "workItem": "build" } } },
                { "id": "w2", "spec": { "placement": { "workItem": null } } },
            ] } })),
        )
        .on(
            "PolywrightLastTools",
            data(json!({ "runs": { "results": [] } })),
        )
        .on("PolywrightResult", result_reply("r1", "COMPLETE", "Did it"));
    let (sink, events) = recorder();
    Watcher::new(sidecar.clone(), sink, task(), "r1".into())
        .run(None)
        .await;
    // The tree is read as the watcher starts and as the run ends; what
    // each worker works on, and the tools, only the once.
    assert_eq!(rig.mock.requests("PolywrightTree").len(), 2);
    assert_eq!(rig.mock.requests("PolywrightPlacements").len(), 1);
    assert_eq!(
        rig.mock.requests("PolywrightPlacements")[0].variables,
        json!({ "filter": { "id": { "in": ["w1", "w2"] } } })
    );
    assert_eq!(rig.mock.requests("PolywrightLastTools").len(), 1);
    let last = trees(&events).pop().expect("a tree");
    let label = |run: &str| last.get(run).map(|node| node.label.clone());
    assert_eq!(label("w1").as_deref(), Some("build"));
    assert_eq!(label("w2").as_deref(), Some("Title of w2"));
    sidecar.stop();
}

#[tokio::test]
async fn a_read_once_that_fails_is_tried_again_with_the_tree() {
    let _t = polywright_testkit::tracing_guard();
    let rig = Rig::new(false).await;
    let (sidecar, _serve) = rig.up(fast()).await;
    let read = || {
        data(
            json!({ "run": run("r1", "RUNNING"), "below": { "total": 2, "results": [{ "id": "w1" }, { "id": "w2" }] } }),
        )
    };
    rig.mock
        .on("PolywrightRun", read())
        .on("PolywrightRun", run_reply(run("r1", "COMPLETE")))
        .on("PolywrightTree", tree_reply())
        .on("PolywrightResult", result_reply("r1", "COMPLETE", "Did it"));
    // Nothing answers the reads made once: each is asked again when the
    // tree is read next, as the run ends.
    let (sink, _events) = recorder();
    Watcher::new(sidecar.clone(), sink, task(), "r1".into())
        .run(None)
        .await;
    assert_eq!(rig.mock.requests("PolywrightPlacements").len(), 2);
    assert_eq!(rig.mock.requests("PolywrightLastTools").len(), 2);
    sidecar.stop();
}
