//! A task's agents: the tree the backend sends for each of its runs,
//! grafted into one tree per task (a panel designer's Planner and Builder
//! under one task), what an agent wrote read for an open row, and Stop on
//! one agent cancelling only its run.

use polywright_backend::fake::FakeBackendCall;
use polywright_backend::tools::DISPATCH_SPECIALIST;
use polywright_backend::{BackendError, TaskEvent};
use polywright_core::agents::{AgentDetail, AgentNode, AgentState, AgentTree};
use polywright_core::setup::BackendStatus;
use polywright_core::store::StateStore;
use polywright_core::task::TaskStatus;
use polywright_core::{Command, Event, Subject, TaskId};
use serde_json::json;

use super::designer::{finish, plan, running_in, with_designer};
use super::support::*;
use crate::agents::{BUILDER, NOT_STOPPED, PLANNER};
use crate::panels::PANEL_DESIGNER;

fn ready() -> BackendStatus {
    BackendStatus::Ready {
        version: "lev 1.0".to_string(),
    }
}

/// A coder task, started; the harness and its id.
fn started() -> (Harness, TaskId) {
    let rig = Rig::with(
        vec![
            calls(vec![call("d", DISPATCH_SPECIALIST, dispatch_args("coder"))]),
            reply("Started it."),
        ],
        Vec::new(),
        ready(),
    );
    let mut h = rig.start();
    let conversation = h.open();
    h.say(&conversation, "Do it");
    let task = h.task_started();
    (h, task)
}

/// An agent `run` below `parent`, in `state`.
fn agent(run: &str, parent: Option<&str>, state: AgentState) -> AgentNode {
    AgentNode {
        state,
        ..AgentNode::new(run, parent, run)
    }
}

/// The tree of the run `root`: a worker below it, a reviewer below that,
/// and a checker below the reviewer.
fn deep(root: &str) -> AgentTree {
    AgentTree {
        nodes: vec![
            agent(root, None, AgentState::Running),
            agent("w1", Some(root), AgentState::Running),
            agent("rv1", Some("w1"), AgentState::Running),
            agent("ck1", Some("rv1"), AgentState::Starting),
        ],
    }
}

/// The next tree shown for `task`.
fn shown(h: &mut Harness, task: &TaskId) -> AgentTree {
    match h.next(
        "the task's agents",
        &|e| matches!(e, Event::TaskAgents { task: t, .. } if t == task),
    ) {
        Event::TaskAgents { tree, .. } => tree,
        other => unreachable!("{other:?}"),
    }
}

fn runs(nodes: &[&AgentNode]) -> Vec<String> {
    nodes.iter().map(|node| node.run.clone()).collect()
}

#[test]
fn a_task_s_agents_are_shown_as_one_tree_and_stopped_one_at_a_time() {
    let (mut h, task) = started();
    h.rig.backend.emit(
        &task,
        TaskEvent::Agents {
            task: task.clone(),
            tree: deep("run_1"),
        },
    );
    let tree = shown(&mut h, &task);
    assert_eq!(runs(&tree.subtree("run_1")), ["run_1", "w1", "rv1", "ck1"]);
    // The run's tree again: the checker finished.
    let mut later = deep("run_1");
    later.nodes[3].state = AgentState::Done;
    h.rig.backend.emit(
        &task,
        TaskEvent::Agents {
            task: task.clone(),
            tree: later,
        },
    );
    let tree = shown(&mut h, &task);
    assert_eq!(tree.nodes.len(), 4);
    assert_eq!(
        tree.get("ck1").map(|node| node.state),
        Some(AgentState::Done)
    );
    // Stopping the reviewer cancels its run alone; the task goes on.
    h.send(Command::StopAgent {
        task: task.clone(),
        run: "rv1".to_string(),
    });
    wait_for_call(&h, &FakeBackendCall::CancelRun("rv1".to_string()));
    let calls = h.rig.backend.calls();
    assert!(
        !calls.contains(&FakeBackendCall::Cancel(task.clone())),
        "{calls:?}"
    );
    let saved = h.rig.store.inner.load_tasks().unwrap();
    assert!(!saved[0].status.is_terminal());
    h.stop();
}

/// Wait until the backend was called with `call`.
fn wait_for_call(h: &Harness, call: &FakeBackendCall) {
    polywright_testkit::wait_until("the call", &mut || h.rig.backend.calls().contains(call));
}

#[test]
fn an_agent_that_cannot_be_stopped_says_why_on_its_task() {
    let (mut h, task) = started();
    let offline = BackendError::Transport("offline".to_string());
    h.rig.backend.inner.on_cancel_run(Err(offline.clone()));
    h.send(Command::StopAgent {
        task: task.clone(),
        run: "w1".to_string(),
    });
    let refused = h.refused(&Subject::Task(task.clone()));
    assert_eq!(refused, format!("{NOT_STOPPED}{offline}"));
    h.stop();
}

#[test]
fn what_an_agent_wrote_is_read_only_when_asked_for() {
    let (mut h, task) = started();
    assert!(
        !h.rig
            .backend
            .calls()
            .iter()
            .any(|call| matches!(call, FakeBackendCall::AgentDetail(_)))
    );
    let read = AgentDetail {
        output: Some("Reviewed it.".to_string()),
        output_cut: false,
        log: "reading app.js\n".to_string(),
    };
    let down = BackendError::Unavailable("lev is not running".to_string());
    h.rig
        .backend
        .inner
        .on_agent_detail(Ok(read.clone()))
        .on_agent_detail(Err(down.clone()));
    for answer in [Ok(read), Err(down.to_string())] {
        h.send(Command::LoadAgentDetail {
            task: task.clone(),
            run: "rv1".to_string(),
        });
        let got = h.next("the agent's detail", &|e| {
            matches!(e, Event::AgentDetail { .. })
        });
        assert_eq!(
            got,
            Event::AgentDetail {
                task: task.clone(),
                run: "rv1".to_string(),
                detail: answer,
            }
        );
    }
    h.stop();
}

#[test]
fn a_panel_designer_s_planner_and_builder_are_named_under_its_one_task() {
    let rig = with_designer(Rig::new(vec![
        calls(vec![call(
            "d",
            DISPATCH_SPECIALIST,
            json!({
                "specialist": PANEL_DESIGNER,
                "title": "Make a test panel",
                "task": "One panel that shows how the tests stand."
            }),
        )]),
        reply("I started the panel."),
    ]))
    .with_lander();
    let mut h = rig.start();
    let conversation = h.open();
    h.say(&conversation, "Make a panel that shows the tests");
    let task = h.task_started();
    h.rig.backend.wait_started(1);
    running_in(&h, &task, "run_plan", "plan");
    let planner = AgentTree {
        nodes: vec![agent("run_plan", None, AgentState::Running)],
    };
    h.rig.backend.emit(
        &task,
        TaskEvent::Agents {
            task: task.clone(),
            tree: planner,
        },
    );
    let tree = shown(&mut h, &task);
    assert_eq!(
        tree.get("run_plan").map(|node| node.label.as_str()),
        Some(PLANNER)
    );
    finish(&h, &task, TaskStatus::Succeeded, &plan(&["tests"]));
    h.rig.backend.wait_started(2);
    running_in(&h, &task, "run_build", "build");
    h.rig.backend.emit(
        &task,
        TaskEvent::Agents {
            task: task.clone(),
            tree: deep("run_build"),
        },
    );
    let tree = shown(&mut h, &task);
    assert_eq!(runs(&tree.roots()), ["run_plan", "run_build"]);
    let labels: Vec<&str> = tree
        .roots()
        .iter()
        .map(|node| node.label.as_str())
        .collect();
    assert_eq!(labels, [PLANNER, BUILDER]);
    assert_eq!(runs(&tree.subtree("run_build")).len(), 4);
    assert_eq!(tree.sub_agents_running(), 3);
    h.stop();
}
