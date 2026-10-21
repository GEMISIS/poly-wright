//! A task's Agents tree, in its details in the drawer: a panel designer's
//! Planner and Builder, the Builder's workers and theirs, one worker open
//! on what it handed in and the end of its log.

use std::time::{SystemTime, UNIX_EPOCH};

use polywright_core::agents::{AgentDetail, AgentNode, AgentState, AgentTree};
use polywright_core::{Event, TaskId, TaskStatus};

use super::common::{self, Startup};
use super::{Launch, Scene};
use crate::fixtures;
use crate::stage::Stage;

/// The tree's scenes.
pub fn scenes() -> Vec<Scene> {
    vec![Scene::app("task-agents-tree", Launch::Project, tree_scene)]
}

/// The wall clock, in unix seconds.
fn now() -> u64 {
    let since = SystemTime::now().duration_since(UNIX_EPOCH);
    since.map_or(0, |since| since.as_secs())
}

/// An agent `run` called `label` below `parent`, in `state`, started
/// `secs_ago`.
fn agent(
    run: &str,
    parent: Option<&str>,
    label: &str,
    state: AgentState,
    secs_ago: u64,
) -> AgentNode {
    AgentNode {
        state,
        started_at: Some(now() - secs_ago),
        working_secs: secs_ago * 2 / 3,
        ..AgentNode::new(run, parent, label)
    }
}

/// Planner (done in 1m 12s), and a Builder with three workers: `roadmap`
/// checking, `docs` done with its reviewer, `metrics` waiting for you.
fn tree() -> AgentTree {
    let mut planner = agent("p", None, "Planner", AgentState::Done, 420);
    planner.ended_at = planner.started_at.map(|start| start + 72);
    planner.working_secs = 61;
    planner.tokens = 18_400;
    planner.cost_micros = Some(31_000);
    let mut builder = agent("b", None, "Builder", AgentState::Waiting, 340);
    builder.stage = Some("build".to_string());
    builder.note = Some("Waiting on its 3 workers".to_string());
    builder.tokens = 2_100;
    builder.cost_micros = Some(4_000);
    let mut roadmap = agent("w1", Some("b"), "roadmap", AgentState::Running, 300);
    roadmap.stage = Some("check".to_string());
    roadmap.tool = Some("read_files".to_string());
    roadmap.tokens = 42_800;
    roadmap.cost_micros = Some(96_000);
    let mut lint = agent("w1a", Some("w1"), "schema check", AgentState::Running, 40);
    lint.stage = Some("verify".to_string());
    lint.tool = Some("shell".to_string());
    lint.tokens = 3_900;
    let mut docs = agent("w2", Some("b"), "docs", AgentState::Done, 300);
    docs.ended_at = docs.started_at.map(|start| start + 140);
    docs.tokens = 21_300;
    docs.cost_micros = Some(44_000);
    let mut reviewer = agent("w2a", Some("w2"), "reviewer", AgentState::Done, 200);
    reviewer.ended_at = reviewer.started_at.map(|start| start + 38);
    reviewer.tokens = 6_100;
    let mut metrics = agent("w3", Some("b"), "metrics", AgentState::NeedsYou, 290);
    metrics.note = Some("Wants to run npm install".to_string());
    metrics.tokens = 9_700;
    AgentTree {
        nodes: vec![planner, builder, roadmap, lint, docs, reviewer, metrics],
    }
}

fn tree_scene(stage: &mut Stage) {
    let task = TaskId("t1".to_string());
    let mut record = fixtures::task(
        "t1",
        "Panels for magic-game-demo",
        "panel_designer",
        TaskStatus::Running {
            stage: Some("build".to_string()),
        },
        7,
    );
    record.sub_agents = 3;
    common::answer(
        stage,
        Startup {
            tasks: vec![record],
            ..Startup::default()
        },
    );
    stage.emit(Event::TaskAgents {
        task: task.clone(),
        tree: tree(),
    });
    stage.settle();
    stage.click("Tasks, 1 running");
    stage.click("Panels for magic-game-demo");
    stage.click("roadmap");
    let log = [
        "read_files src/panels/roadmap.json",
        "checking bindings against roadmap.csv",
        "3 columns bound: status, owner, due",
        "verify: schema check started",
    ]
    .join("\n");
    stage.emit(Event::AgentDetail {
        task: task.clone(),
        run: "b".to_string(),
        detail: Ok(AgentDetail {
            output: None,
            output_cut: false,
            log: "fan-out: 3 workers started".to_string(),
        }),
    });
    stage.emit(Event::AgentDetail {
        task,
        run: "w1".to_string(),
        detail: Ok(AgentDetail {
            output: Some("Built **Roadmap**: a board of milestones by status.".to_string()),
            output_cut: false,
            log,
        }),
    });
    stage.settle();
    // The header's sub-agents link brings the tree into view.
    stage.click("+3 sub-agents");
}
