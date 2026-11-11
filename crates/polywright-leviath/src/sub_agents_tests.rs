//! Tests for following the runs below a task's run, its specialist's
//! sub-agents, against the mock sidecar: spawned children and grandchildren,
//! their ends, the task's own end, and reconnects that missed frames.

use polywright_core::task::{RunOutput, TaskResult};

use super::*;
use crate::mock_tests::{Reply, Rig, data, fast, recorded, result_reply, run, sink as recorder};

fn task() -> TaskId {
    TaskId("task_1".into())
}

fn running() -> TaskEvent {
    TaskEvent::Status {
        task: task(),
        status: TaskStatus::Running {
            stage: Some("implement".into()),
        },
    }
}

fn sub_agents(running: u32) -> TaskEvent {
    TaskEvent::SubAgents {
        task: task(),
        running,
    }
}

fn acted() -> TaskEvent {
    TaskEvent::Actions {
        task: task(),
        count: 1,
    }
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

/// `{ run, below }` for `PolywrightRun`: `r1` in `status`, with `ids` still
/// going below it out of `total`.
fn read_reply(status: &str, total: u32, ids: &[&str]) -> Reply {
    let results: Vec<Value> = ids.iter().map(|id| json!({ "id": id })).collect();
    data(json!({
        "run": run("r1", status),
        "below": { "total": total, "results": results },
    }))
}

fn spawned(run: &str, parent: &str) -> Value {
    json!({ "__typename": "RunSpawnedEvent", "runId": run, "parentId": parent })
}

fn completed(run: &str) -> Value {
    json!({ "__typename": "RunCompletedEvent", "runId": run, "status": "COMPLETE", "error": null })
}

#[tokio::test]
async fn children_and_grandchildren_are_counted_until_they_end() {
    let rig = Rig::new(true).await;
    let (sidecar, _serve) = rig.up(fast()).await;
    rig.mock
        .on("PolywrightRun", read_reply("RUNNING", 0, &[]))
        .on("PolywrightResult", result_reply("r1", "COMPLETE", "Did it"));
    let mock = rig.mock.clone();
    rig.mock.ws_script(move |mut conn| async move {
        conn.open().await;
        mock.wait_for("PolywrightRun", 1).await;
        for frame in [
            spawned("r2", "r1"),
            spawned("r3", "r2"),
            // Somebody else's run, which the subscription may also carry.
            spawned("x1", "elsewhere"),
            json!({ "__typename": "ToolCallStartedEvent", "runId": "r3", "tool": "read_file", "arguments": {} }),
            json!({ "__typename": "StageTransitionedEvent", "runId": "r2", "from": "plan", "to": "work" }),
            json!({ "__typename": "RunStatusChangedEvent", "runId": "r3", "status": "COMPLETE", "stage": "work", "waitReason": null }),
            completed("r2"),
            completed("r1"),
        ] {
            conn.frame(frame).await;
        }
        conn.hold().await;
    });
    let (sink, events) = recorder();
    Watcher::new(sidecar.clone(), sink, task(), "r1".into())
        .run(None)
        .await;
    assert_eq!(
        recorded(&events),
        vec![
            running(),
            sub_agents(1),
            acted(),
            sub_agents(2),
            acted(),
            acted(),
            acted(),
            sub_agents(1),
            sub_agents(0),
            finished_ok(),
        ]
    );
    sidecar.stop();
}

#[tokio::test]
async fn the_task_can_end_before_its_sub_agents_do() {
    let rig = Rig::new(true).await;
    let (sidecar, _serve) = rig.up(fast()).await;
    rig.mock
        .on("PolywrightRun", read_reply("RUNNING", 0, &[]))
        .on("PolywrightResult", result_reply("r1", "COMPLETE", "Did it"));
    let mock = rig.mock.clone();
    rig.mock.ws_script(move |mut conn| async move {
        conn.open().await;
        mock.wait_for("PolywrightRun", 1).await;
        conn.frame(spawned("r2", "r1")).await;
        conn.frame(completed("r1")).await;
        conn.hold().await;
    });
    let (sink, events) = recorder();
    Watcher::new(sidecar.clone(), sink, task(), "r1".into())
        .run(None)
        .await;
    // The last event is the task's end; what it ran is over with it.
    assert_eq!(
        recorded(&events),
        vec![running(), sub_agents(1), acted(), finished_ok()]
    );
    sidecar.stop();
}

#[tokio::test]
async fn a_reconnect_mends_the_count_and_hears_the_runs_already_below() {
    let _t = polywright_testkit::tracing_guard();
    let rig = Rig::new(true).await;
    let (sidecar, _serve) = rig.up(fast()).await;
    // Read once on the first subscription, then every time after it: by
    // then r3 ended and r4 spawned unheard, and one more runs past the
    // page.
    rig.mock
        .on("PolywrightRun", read_reply("RUNNING", 0, &[]))
        .on("PolywrightRun", read_reply("RUNNING", 3, &["r2", "r4"]))
        .on("PolywrightResult", result_reply("r1", "COMPLETE", "Did it"));
    let mock = rig.mock.clone();
    rig.mock.ws_script(move |mut conn| async move {
        conn.open().await;
        mock.wait_for("PolywrightRun", 1).await;
        conn.frame(spawned("r2", "r1")).await;
        conn.frame(spawned("r3", "r1")).await;
        conn.close().await;
    });
    let (payload_tx, payload_rx) = tokio::sync::oneshot::channel();
    let mock = rig.mock.clone();
    rig.mock.ws_script(move |mut conn| async move {
        let payload = conn.open().await;
        let _ = payload_tx.send(payload);
        mock.wait_for("PolywrightRun", 2).await;
        conn.frame(completed("r4")).await;
        conn.frame(completed("r1")).await;
        conn.hold().await;
    });
    let (sink, events) = recorder();
    Watcher::new(sidecar.clone(), sink, task(), "r1".into())
        .run(None)
        .await;
    assert_eq!(
        recorded(&events),
        vec![
            running(),
            sub_agents(1),
            acted(),
            sub_agents(2),
            acted(),
            sub_agents(3),
            sub_agents(2),
            finished_ok(),
        ]
    );
    // The new subscription names the runs already below the task's, which
    // Leviath would otherwise leave out of it.
    let payload = payload_rx.await.expect("resubscribed");
    assert_eq!(
        payload["variables"]["filter"]["or"][1],
        json!({ "ancestorIds": { "has": "r1" } })
    );
    assert!(
        payload["query"]
            .as_str()
            .expect("query")
            .contains("includeDescendants: true")
    );
    sidecar.stop();
}

#[tokio::test]
async fn a_polled_run_counts_its_sub_agents_from_each_read() {
    let rig = Rig::new(false).await;
    let (sidecar, _serve) = rig.up(fast()).await;
    rig.mock
        .on("PolywrightRun", read_reply("RUNNING", 1, &["r2"]))
        .on("PolywrightRun", read_reply("RUNNING", 2, &["r2", "r3"]))
        .on("PolywrightRun", read_reply("RUNNING", 0, &[]))
        .on("PolywrightRun", read_reply("COMPLETE", 0, &[]))
        .on("PolywrightResult", result_reply("r1", "COMPLETE", "Did it"));
    let (sink, events) = recorder();
    Watcher::new(sidecar.clone(), sink, task(), "r1".into())
        .run(None)
        .await;
    assert_eq!(
        recorded(&events),
        vec![
            running(),
            sub_agents(1),
            sub_agents(2),
            sub_agents(0),
            finished_ok(),
        ]
    );
    let read = rig.mock.requests("PolywrightRun");
    assert_eq!(
        read[0].variables["below"],
        crate::inputs::running_below("r1")
    );
    sidecar.stop();
}
