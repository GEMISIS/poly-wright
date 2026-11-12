//! Tests for a task's tree of agents: the book that frames, re-reads and
//! tree reads build, the reads themselves, and a watcher sending the tree
//! from a fake event stream several levels deep.

use polywright_backend::TaskEvent;
use polywright_core::TaskId;
use polywright_core::agents::{AgentNode, AgentState, AgentTree, SubtreeTotals};
use polywright_core::task::{RunOutput, TaskResult, TaskStatus};
use serde_json::Value;

use super::*;
use crate::events::Tracker;
use crate::gql::Endpoint;
use crate::mock_tests::{
    Mock, Reply, Rig, data, fast, gql_error, recorded, result_reply, run, sink, trees,
};
use crate::ops::{Frame, RunId};
use crate::watch::Watcher;

const T: Duration = Duration::from_secs(5);

fn task() -> TaskId {
    TaskId("task_1".into())
}

fn frame(value: Value) -> Frame {
    serde_json::from_value(value).expect("a frame")
}

fn spawned(run: &str, parent: &str, blueprint: &str, at: u64) -> Frame {
    frame(json!({
        "__typename": "RunSpawnedEvent", "runId": run, "parentId": parent,
        "blueprintName": blueprint, "at": at,
    }))
}

fn status(run: &str, status: &str, stage: &str) -> Frame {
    frame(json!({
        "__typename": "RunStatusChangedEvent", "runId": run, "status": status,
        "stage": stage, "waitReason": null,
    }))
}

fn tool(run: &str, tool: &str) -> Frame {
    frame(
        json!({ "__typename": "ToolCallStartedEvent", "runId": run, "tool": tool, "arguments": {} }),
    )
}

fn stage(run: &str, to: &str) -> Frame {
    frame(json!({ "__typename": "StageTransitionedEvent", "runId": run, "from": "x", "to": to }))
}

fn completed(run: &str, status: &str, error: Option<&str>) -> Frame {
    frame(json!({
        "__typename": "RunCompletedEvent", "runId": run, "status": status,
        "error": error, "at": 500,
    }))
}

fn wait(person: bool, remedy: Option<&str>) -> WaitReason {
    WaitReason {
        reason: "TOOL_APPROVAL".into(),
        remedy: remedy.map(str::to_string),
        needs_a_person: person,
    }
}

/// The node `run` of `tree`.
fn node<'a>(tree: &'a AgentTree, run: &str) -> &'a AgentNode {
    tree.get(run).expect("the node")
}

fn runs(nodes: &[&AgentNode]) -> Vec<String> {
    nodes.iter().map(|node| node.run.clone()).collect()
}

#[test]
fn a_run_s_state_reads_as_an_agent_s() {
    let person = wait(true, None);
    let workers = wait(false, None);
    let cases = [
        (RunStatus::Starting, None, AgentState::Starting),
        (RunStatus::Running, None, AgentState::Running),
        (RunStatus::Unknown, None, AgentState::Running),
        (RunStatus::WaitingInput, Some(&person), AgentState::NeedsYou),
        (RunStatus::WaitingInput, Some(&workers), AgentState::Waiting),
        (RunStatus::WaitingInput, None, AgentState::Waiting),
        (RunStatus::Paused, None, AgentState::Waiting),
        (RunStatus::Complete, None, AgentState::Done),
        (RunStatus::CompleteInteractive, None, AgentState::Done),
        (RunStatus::Error, None, AgentState::Failed),
        (RunStatus::Cancelled, None, AgentState::Stopped),
    ];
    for (status, wait, state) in cases {
        assert_eq!(agent_state(status, wait), state, "{status:?}");
    }
}

#[test]
fn a_run_is_called_by_its_title_then_its_graph_then_its_id() {
    assert_eq!(
        label(None, Some(" Build docs "), "builder", "r"),
        "Build docs"
    );
    assert_eq!(label(None, Some("  "), "builder", "r"), "builder");
    assert_eq!(label(None, None, " ", "r"), "r");
}

#[test]
fn frames_build_a_tree_four_levels_deep() {
    let mut tracker = Tracker::new(task(), "r1".into());
    let mut out = Vec::new();
    for frame in [
        spawned("r2", "r1", "builder", 110),
        spawned("r3", "r2", "worker", 120),
        spawned("r4", "r3", "reviewer", 130),
        // Somebody else's run, and a frame about it.
        spawned("x1", "elsewhere", "other", 1),
        tool("x1", "shell"),
        status("r4", "WAITING_INPUT", "review"),
        tool("r3", "read_files"),
        tool("r1", "write_file"),
        stage("r1", "build"),
    ] {
        tracker.frame(&frame, &mut out);
    }
    let book = tracker.agents();
    assert!(book.dirty());
    let tree = book.take();
    assert!(!book.dirty());
    assert_eq!(runs(&tree.roots()), ["r1"]);
    assert_eq!(runs(&tree.subtree("r1")), ["r1", "r2", "r3", "r4"]);
    assert_eq!(tree.get("x1"), None);
    let deep = node(&tree, "r4");
    assert_eq!(
        (deep.label.as_str(), deep.parent.as_deref(), deep.started_at),
        ("reviewer", Some("r3"), Some(130))
    );
    assert_eq!(
        (deep.state, deep.stage.as_deref()),
        (AgentState::Waiting, Some("review"))
    );
    assert_eq!(node(&tree, "r3").tool.as_deref(), Some("read_files"));
    // The task's own run moved on to a stage, which forgets its last tool.
    let top = node(&tree, "r1");
    assert_eq!(
        (top.stage.as_deref(), top.tool.as_deref()),
        (Some("build"), None)
    );
    assert_eq!(tree.sub_agents_running(), 3);
    assert_eq!(
        out.iter()
            .filter(|event| matches!(event, TaskEvent::SubAgents { .. }))
            .count(),
        3
    );
    // A stage change and a tool call that change nothing leave it as it was.
    tracker.frame(&stage("r1", "build"), &mut out);
    tracker.frame(&tool("r3", "read_files"), &mut out);
    assert!(!tracker.agents().dirty());
}

#[test]
fn sub_agents_end_by_status_or_completion_with_what_went_wrong() {
    let mut tracker = Tracker::new(task(), "r1".into());
    let mut out = Vec::new();
    for frame in [
        spawned("r2", "r1", "a", 1),
        spawned("r3", "r1", "b", 1),
        spawned("r4", "r1", "c", 1),
        tool("r2", "shell"),
        status("r2", "COMPLETE", "work"),
        completed("r3", "ERROR", Some("the model gave up")),
        // Leviath sends a completion with a terminal status; one without
        // reads as done all the same.
        completed("r4", "RUNNING", None),
    ] {
        tracker.frame(&frame, &mut out);
    }
    let tree = tracker.agents().take();
    let done = node(&tree, "r2");
    assert_eq!((done.state, done.tool.as_deref()), (AgentState::Done, None));
    let failed = node(&tree, "r3");
    assert_eq!(failed.state, AgentState::Failed);
    assert_eq!(failed.note.as_deref(), Some("the model gave up"));
    assert_eq!(failed.ended_at, Some(500));
    assert_eq!(node(&tree, "r4").state, AgentState::Done);
    assert_eq!(tree.sub_agents_running(), 0);
    assert_eq!(
        out.last(),
        Some(&TaskEvent::SubAgents {
            task: task(),
            running: 0
        })
    );
    // A run spawned again starts again, unless it has ended.
    tracker.frame(&spawned("r2", "r1", "a", 1), &mut out);
    assert_eq!(node(&tracker.agents().take(), "r2").state, AgentState::Done);
    let mut book = AgentBook::new("r1");
    book.spawned("r2", "r1", "a", None, None);
    book.status("r2", RunStatus::Running, "", None, None);
    book.spawned("r2", "r1", "a", None, None);
    assert_eq!(node(&book.take(), "r2").state, AgentState::Starting);
}

#[test]
fn a_parked_run_says_what_it_waits_for_and_a_title_names_it() {
    let mut book = AgentBook::new("r1");
    book.spawned("r2", "r1", "worker", None, None);
    let long = "x".repeat(300);
    let remedy = wait(true, Some(&long));
    book.status(
        "r2",
        RunStatus::WaitingInput,
        "ask",
        Some(&remedy),
        Some(" Docs "),
    );
    let tree = book.take();
    let parked = node(&tree, "r2");
    assert_eq!(parked.state, AgentState::NeedsYou);
    assert_eq!(parked.label, "Docs");
    assert_eq!(
        parked.note.as_ref().map(|note| note.chars().count()),
        Some(203)
    );
    book.status("r2", RunStatus::Running, "ask", None, Some(" "));
    let tree = book.take();
    assert_eq!(
        (
            node(&tree, "r2").label.as_str(),
            node(&tree, "r2").note.as_ref()
        ),
        ("Docs", None)
    );
    let quiet = wait(false, None);
    book.status("r2", RunStatus::WaitingInput, "ask", Some(&quiet), None);
    assert_eq!(node(&book.take(), "r2").note, None);
    // Nothing happens to a run the tree does not hold.
    book.status("gone", RunStatus::Running, "x", None, None);
    assert!(!book.dirty());
}

#[test]
fn the_task_s_own_run_takes_its_reads_and_its_end() {
    let mut tracker = Tracker::new(task(), "r1".into());
    let mut out = Vec::new();
    let mut read: RunState = serde_json::from_value(run("r1", "RUNNING")).expect("run");
    read.title = Some("Add a button".into());
    tracker.snapshot(&read, None, &mut out);
    let tree = tracker.agents().take();
    let top = node(&tree, "r1");
    assert_eq!(
        (top.label.as_str(), top.state, top.stage.as_deref()),
        ("Add a button", AgentState::Running, Some("implement"))
    );
    read.current_stage = None;
    read.status = RunStatus::Error;
    read.error = Some("boom".into());
    tracker.snapshot(&read, None, &mut out);
    let tree = tracker.agents().take();
    let top = node(&tree, "r1");
    assert_eq!(
        (top.state, top.note.as_deref()),
        (AgentState::Failed, Some("boom"))
    );
    // Leviath's tag saying whether a provider's request went out is not
    // shown beside a failed agent.
    read.error = Some("API error: [bad-request] [sent] HTTP 400: no".into());
    tracker.snapshot(&read, None, &mut out);
    let tree = tracker.agents().take();
    assert_eq!(
        node(&tree, "r1").note.as_deref(),
        Some("API error: [bad-request] HTTP 400: no")
    );
    let mut tracker = Tracker::new(task(), "r1".into());
    tracker.frame(&status("r1", "RUNNING", "plan"), &mut out);
    let result: crate::ops::RunResult = serde_json::from_value(json!({
        "id": "r1", "status": "CANCELLED", "error": null, "finalOutput": null,
        "artifacts": { "results": [] }, "cost": { "costUsd": null },
    }))
    .expect("result");
    tracker.finished(&result);
    assert_eq!(
        node(&tracker.agents().take(), "r1").state,
        AgentState::Stopped
    );
}

fn below(total: u32, ids: &[&str]) -> Below {
    Below {
        total,
        results: ids
            .iter()
            .map(|id| RunId {
                id: (*id).into(),
                open_interaction: None,
            })
            .collect(),
    }
}

#[test]
fn a_re_read_says_which_runs_below_are_still_going() {
    let mut book = AgentBook::new("r1");
    book.spawned("r2", "r1", "a", None, None);
    book.spawned("r3", "r1", "b", None, None);
    book.completed("r2", RunStatus::Complete, None, None);
    // r2 is going after all, r4 was missed, and r3 is past the page.
    book.listed(&below(3, &["r2", "r4"]));
    let tree = book.take();
    assert_eq!(node(&tree, "r2").state, AgentState::Running);
    let missed = node(&tree, "r4");
    assert_eq!(
        (missed.parent.as_deref(), missed.state),
        (Some("r1"), AgentState::Running)
    );
    assert_eq!(node(&tree, "r3").state, AgentState::Starting);
    assert_eq!(book.running_below(), 3);
    // Two more past the page that the tree does not hold.
    book.listed(&below(5, &["r2", "r4"]));
    assert_eq!(book.running_below(), 5);
    // Every one listed: those left out have ended.
    book.listed(&below(1, &["r4"]));
    let tree = book.take();
    assert_eq!(node(&tree, "r2").state, AgentState::Done);
    assert_eq!(node(&tree, "r3").state, AgentState::Done);
    assert_eq!(book.running_below(), 1);
    // Ended runs left out again stay as they are.
    book.listed(&below(1, &["r4"]));
    assert!(!book.dirty());
    assert_eq!(book.running_below(), 1);
}

/// A run as [`TREE`] reads it.
fn agent(id: &str, parent: Option<&str>, status: &str) -> Value {
    json!({
        "id": id, "parentId": parent, "title": null, "blueprintName": format!("bp-{id}"),
        "status": status, "error": null, "currentStage": { "name": "work" },
        "waitReason": null, "startedAt": 100, "updatedAt": 160, "workingSecs": 40,
        "active": { "bankedSecs": 30, "since": 150 },
        "usage": { "promptTokens": 1000, "completionTokens": 200 },
        "cost": { "costUsd": "0.012" },
    })
}

fn fetched(root: Value, below: Vec<Value>, whole: bool) -> Fetched {
    Fetched {
        root: serde_json::from_value(root).expect("root"),
        below: below
            .into_iter()
            .map(|run| serde_json::from_value(run).expect("run"))
            .collect(),
        whole,
        read_at: 190,
    }
}

#[test]
fn a_tree_read_fills_in_what_no_frame_carries() {
    let mut tracker = Tracker::new(task(), "r1".into());
    let mut out = Vec::new();
    tracker.frame(&spawned("r2", "r1", "a", 90), &mut out);
    tracker.frame(&tool("r2", "read_files"), &mut out);
    tracker.agents().listed(&below(4, &["r2"]));
    let mut ended = agent("r3", Some("r2"), "COMPLETE");
    ended["title"] = json!("Review the docs");
    ended["usage"] = Value::Null;
    ended["cost"] = json!({ "costUsd": null });
    let mut orphan = agent("r4", None, "ERROR");
    orphan["error"] = json!("it broke");
    let mut root = agent("r1", None, "RUNNING");
    root["treeStatus"] = json!({
        "rollup": { "promptTokens": 9000, "completionTokens": 1000 },
        "cost": { "costUsd": null, "costPricedUsd": "0.5", "unpricedCalls": 1 },
        "workingSecs": 700, "workingNow": 2,
    });
    let read = fetched(
        root,
        vec![agent("r2", Some("r1"), "RUNNING"), ended, orphan],
        false,
    );
    tracker.fetched(&read, &mut out);
    let tree = tracker.agents().take();
    assert_eq!(runs(&tree.subtree("r1")), ["r1", "r2", "r3", "r4"]);
    let top = node(&tree, "r1");
    assert_eq!((top.parent.as_ref(), top.label.as_str()), (None, "bp-r1"));
    // The task's run carries Leviath's sums over its whole subtree.
    assert_eq!(
        top.subtree,
        Some(SubtreeTotals {
            working_secs: 700,
            working_now: 2,
            read_at: 190,
            tokens: 10_000,
            cost_micros: None,
            priced_micros: 500_000,
            unpriced: true,
        })
    );
    assert_eq!(tree.rollup("r1", 200).working_secs, 720);
    assert_eq!(node(&tree, "r2").subtree, None);
    let worker = node(&tree, "r2");
    assert_eq!(
        (worker.started_at, worker.working_secs, worker.working_since),
        (Some(100), 30, Some(150))
    );
    assert_eq!((worker.tokens, worker.cost_micros), (1200, Some(12_000)));
    assert_eq!(worker.tool.as_deref(), None, "a new stage forgets the tool");
    let review = node(&tree, "r3");
    assert_eq!(review.label, "Review the docs");
    assert_eq!(
        (review.ended_at, review.working_secs, review.working_since),
        (Some(160), 40, None)
    );
    assert_eq!((review.tokens, review.cost_micros), (0, None));
    let broken = node(&tree, "r4");
    assert_eq!(
        broken.parent.as_deref(),
        Some("r1"),
        "no parent: below the task's"
    );
    assert_eq!(broken.note.as_deref(), Some("it broke"));
    // Not every page was read: the run past it still counts.
    assert_eq!(tracker.agents().running_below(), 4);
    let read = fetched(Value::Null, vec![agent("r2", Some("r1"), "RUNNING")], true);
    tracker.fetched(&read, &mut out);
    assert_eq!(tracker.agents().running_below(), 1);
    // A run read again unchanged changes nothing; a running one whose end
    // is known forgets it.
    tracker.agents().take();
    tracker.fetched(&read, &mut out);
    assert!(!tracker.agents().dirty());
    let mut stale = agent("r2", Some("r1"), "RUNNING");
    stale["active"] = Value::Null;
    tracker.fetched(&fetched(Value::Null, vec![stale], true), &mut out);
    let worker = node(&tracker.agents().take(), "r2").clone();
    assert_eq!(
        (worker.working_secs, worker.working_since, worker.ended_at),
        (40, None, None)
    );
}

async fn mock() -> (Mock, Client) {
    let mock = Mock::start().await;
    let client = Client::new(Endpoint {
        url: mock.url.clone(),
        token: polywright_core::Secret::new("token".into()),
        subscriptions: false,
    });
    (mock, client)
}

fn page(cursor: Option<&str>, results: Vec<Value>) -> Reply {
    data(
        json!({ "run": agent("r1", None, "RUNNING"), "below": { "cursor": cursor, "results": results } }),
    )
}

#[tokio::test]
async fn a_tree_is_read_page_by_page_oldest_first() {
    let (mock, client) = mock().await;
    mock.on(
        "PolywrightTree",
        page(Some("c1"), vec![agent("r2", Some("r1"), "RUNNING")]),
    )
    .on(
        "PolywrightTree",
        page(None, vec![agent("r3", Some("r2"), "RUNNING")]),
    );
    let read = fetch(&client, "r1", T).await.expect("the tree");
    assert!(read.whole);
    assert!(read.read_at > 1_700_000_000, "{}", read.read_at);
    assert_eq!(read.root.map(|run| run.id), Some("r1".into()));
    let below: Vec<&str> = read.below.iter().map(|run| run.id.as_str()).collect();
    assert_eq!(below, ["r2", "r3"]);
    let asked = mock.requests("PolywrightTree");
    assert_eq!(
        asked[0].variables,
        json!({ "id": "r1", "below": { "ancestorIds": { "has": "r1" } }, "after": null })
    );
    assert_eq!(asked[1].variables["after"], "c1");
}

#[tokio::test]
async fn a_tree_too_big_to_read_whole_says_so_and_a_failed_read_is_an_error() {
    let (mock, client) = mock().await;
    mock.on("PolywrightTree", page(Some("more"), vec![]));
    let read = fetch(&client, "r1", T).await.expect("the tree");
    assert!(!read.whole);
    assert_eq!(mock.requests("PolywrightTree").len(), MAX_TREE_PAGES);
    let (mock, client) = self::mock().await;
    mock.on("PolywrightTree", gql_error("INTERNAL", "down"));
    assert!(fetch(&client, "r1", T).await.is_err());
    let (mock, client) = self::mock().await;
    mock.on("PolywrightTree", data(json!({ "run": null, "below": 3 })));
    assert!(fetch(&client, "r1", T).await.is_err());
}

#[tokio::test]
async fn a_detail_is_an_agent_s_answer_and_the_end_of_its_log() {
    let (mock, client) = mock().await;
    let long = "y".repeat(OUTPUT_CHARS + 5);
    mock.on(
        "PolywrightAgentDetail",
        data(json!({ "run": { "finalOutput": { "content": "Built it", "truncated": false }, "logs": "one\ntwo\n" } })),
    )
    .on(
        "PolywrightAgentDetail",
        data(json!({ "run": { "finalOutput": { "content": "cut", "truncated": true }, "logs": "" } })),
    )
    .on(
        "PolywrightAgentDetail",
        data(json!({ "run": { "finalOutput": { "content": long }, "logs": "" } })),
    )
    .on("PolywrightAgentDetail", data(json!({ "run": { "finalOutput": null } })));
    assert_eq!(
        detail(&client, "r2", T).await,
        Ok(AgentDetail {
            output: Some("Built it".into()),
            output_cut: false,
            log: "one\ntwo\n".into(),
        })
    );
    assert_eq!(
        mock.requests("PolywrightAgentDetail")[0].variables,
        json!({ "id": "r2", "tail": LOG_BYTES })
    );
    let cut = detail(&client, "r2", T).await.expect("detail");
    assert_eq!((cut.output.as_deref(), cut.output_cut), (Some("cut"), true));
    let long = detail(&client, "r2", T).await.expect("detail");
    assert!(long.output_cut);
    assert_eq!(
        long.output.map(|text| text.chars().count()),
        Some(OUTPUT_CHARS + 3)
    );
    assert_eq!(detail(&client, "r2", T).await, Ok(AgentDetail::default()));
}

#[tokio::test]
async fn a_detail_of_a_run_leviath_lacks_or_cannot_give_is_an_error() {
    let (mock, client) = mock().await;
    mock.on("PolywrightAgentDetail", data(json!({ "run": null })));
    assert_eq!(
        detail(&client, "r9", T).await,
        Err(BackendError::NotFound("no Leviath run r9".into()))
    );
    let (mock, client) = self::mock().await;
    mock.on("PolywrightAgentDetail", gql_error("INTERNAL", "down"));
    assert!(detail(&client, "r9", T).await.is_err());
}

fn spawn_json(run: &str, parent: &str) -> Value {
    json!({ "__typename": "RunSpawnedEvent", "runId": run, "parentId": parent, "blueprintName": format!("bp-{run}"), "at": 100 })
}

fn run_read() -> Reply {
    data(json!({ "run": run("r1", "RUNNING"), "below": { "total": 0, "results": [] } }))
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

#[tokio::test]
async fn a_watcher_sends_a_tree_three_levels_deep_as_it_grows_and_once_more_at_the_end() {
    let rig = Rig::new(true).await;
    let (sidecar, _serve) = rig.up(fast()).await;
    let whole = data(json!({
        "run": agent("r1", None, "COMPLETE"),
        "below": { "cursor": null, "results": [
            agent("r2", Some("r1"), "COMPLETE"),
            agent("r3", Some("r2"), "COMPLETE"),
            agent("r4", Some("r3"), "CANCELLED"),
        ] },
    }));
    rig.mock
        .on("PolywrightRun", run_read())
        // The read as the watcher starts fails; the one at the end works.
        .on("PolywrightTree", gql_error("INTERNAL", "not yet"))
        .on("PolywrightTree", whole)
        .on("PolywrightResult", result_reply("r1", "COMPLETE", "Did it"));
    let mock = rig.mock.clone();
    rig.mock.ws_script(move |mut conn| async move {
        conn.open().await;
        mock.wait_for("PolywrightTree", 1).await;
        for frame in [
            spawn_json("r2", "r1"),
            spawn_json("r3", "r2"),
            spawn_json("r4", "r3"),
            json!({ "__typename": "ToolCallStartedEvent", "runId": "r4", "tool": "read_files", "arguments": {} }),
            json!({ "__typename": "RunCompletedEvent", "runId": "r1", "status": "COMPLETE", "error": null }),
        ] {
            conn.frame(frame).await;
        }
        conn.hold().await;
    });
    let (sink, events) = sink();
    Watcher::new(sidecar.clone(), sink, task(), "r1".into())
        .run(None)
        .await;
    let sent = trees(&events);
    let deepest = sent
        .iter()
        .find(|tree| tree.get("r4").is_some_and(|node| node.tool.is_some()))
        .expect("the tree with r4 at work");
    assert_eq!(runs(&deepest.subtree("r1")), ["r1", "r2", "r3", "r4"]);
    assert_eq!(deepest.sub_agents_running(), 3);
    let last = sent.last().expect("a last tree");
    assert_eq!(node(last, "r4").state, AgentState::Stopped);
    assert_eq!(node(last, "r1").state, AgentState::Done);
    assert_eq!(last.sub_agents_running(), 0);
    // The last tree comes just before the task's last event.
    let all = crate::mock_tests::recorded_all(&events);
    let at = all.len() - 2;
    assert_eq!(all[at + 1], finished_ok());
    assert_eq!(
        all[at],
        TaskEvent::Agents {
            task: task(),
            tree: last.clone()
        }
    );
    assert_eq!(recorded(&events).last(), Some(&finished_ok()));
    sidecar.stop();
}

#[tokio::test]
async fn a_watcher_sends_the_tree_at_most_once_a_flush_and_reads_it_on_a_timer() {
    let mut timings = fast();
    timings.agents = Duration::from_millis(20);
    timings.agents_flush = Duration::from_secs(600);
    let rig = Rig::new(true).await;
    let (sidecar, _serve) = rig.up(timings).await;
    rig.mock
        .on("PolywrightRun", run_read())
        .on("PolywrightTree", page(None, vec![]))
        .on("PolywrightResult", result_reply("r1", "COMPLETE", "Did it"));
    let mock = rig.mock.clone();
    rig.mock.ws_script(move |mut conn| async move {
        conn.open().await;
        mock.wait_for("PolywrightTree", 1).await;
        for run in ["r2", "r3", "r4"] {
            conn.frame(spawn_json(run, "r1")).await;
        }
        // The tree is read again on its timer meanwhile.
        mock.wait_for("PolywrightTree", 3).await;
        conn.frame(json!({ "__typename": "RunCompletedEvent", "runId": "r1", "status": "COMPLETE", "error": null })).await;
        conn.hold().await;
    });
    let (sink, events) = sink();
    Watcher::new(sidecar.clone(), sink, task(), "r1".into())
        .run(None)
        .await;
    // The first read's tree, then nothing until the end forces the last.
    let sent = trees(&events);
    assert_eq!(sent.len(), 2, "{sent:?}");
    assert_eq!(runs(&sent[0].roots()), ["r1"]);
    assert_eq!(sent[1].nodes.len(), 4);
    sidecar.stop();
}

#[tokio::test]
async fn a_polled_run_s_tree_is_read_and_sent_between_reads() {
    let rig = Rig::new(false).await;
    let (sidecar, _serve) = rig.up(fast()).await;
    rig.mock
        .on("PolywrightRun", run_read())
        .on("PolywrightRun", run_read())
        .on(
            "PolywrightRun",
            data(json!({ "run": run("r1", "COMPLETE"), "below": { "total": 0, "results": [] } })),
        )
        .on(
            "PolywrightTree",
            page(None, vec![agent("r2", Some("r1"), "RUNNING")]),
        )
        .on("PolywrightResult", result_reply("r1", "COMPLETE", "Did it"));
    let (sink, events) = sink();
    Watcher::new(sidecar.clone(), sink, task(), "r1".into())
        .run(None)
        .await;
    let sent = trees(&events);
    assert!(
        sent.first().is_some_and(|tree| tree.get("r2").is_some()),
        "{sent:?}"
    );
    assert_eq!(recorded(&events).last(), Some(&finished_ok()));
    sidecar.stop();
}

#[test]
fn a_subtree_priced_whole_has_a_whole_cost() {
    let status: TreeStatus = serde_json::from_value(json!({
        "rollup": { "promptTokens": 1, "completionTokens": 2 },
        "cost": { "costUsd": "0.25", "costPricedUsd": "0.25", "unpricedCalls": 0 },
        "workingSecs": 5, "workingNow": 0,
    }))
    .expect("a tree status");
    let totals = subtree(&status, 9);
    assert_eq!(
        (totals.cost_micros, totals.unpriced, totals.tokens),
        (Some(250_000), false, 3)
    );
}
