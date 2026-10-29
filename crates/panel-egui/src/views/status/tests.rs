use egui_kittest::kittest::Queryable;
use serde_json::json;

use super::*;
use crate::tests::{ViewBench, item, view_harness};

fn size() -> egui::Vec2 {
    egui::vec2(420.0, 300.0)
}

fn agent(fields: serde_json::Value) -> ModelSlice {
    ModelSlice::Item {
        item: item("agent", "maker", fields),
    }
}

#[test]
fn an_agent_shows_its_name_its_status_and_what_it_is_doing() {
    let harness = view_harness(
        AgentStatus,
        ViewBench::new(agent(
            json!({"name": "Brand Asset Maker", "status": "working", "now": "Making the logo"}),
        )),
        size(),
    );
    assert!(harness.query_by_label("Brand Asset Maker:").is_some());
    assert!(harness.query_by_label("working").is_some());
    assert!(harness.query_by_label("Making the logo").is_some());
    // Its activity may be under another name, and a status may be missing.
    let harness = view_harness(
        AgentStatus,
        ViewBench::new(agent(json!({"state": "ready", "activity": "Idle"}))),
        size(),
    );
    assert!(harness.query_by_label("ready").is_some());
    assert!(harness.query_by_label("Idle").is_some());
    // An agent that says nothing is there to ask; another item, unknown.
    let harness = view_harness(AgentStatus, ViewBench::new(agent(json!({}))), size());
    assert!(harness.query_by_label(READY).is_some());
    let other = ModelSlice::Item {
        item: item("robot", "r2", json!({})),
    };
    let harness = view_harness(AgentStatus, ViewBench::new(other), size());
    assert!(harness.query_by_label(UNKNOWN).is_some());
}

#[test]
fn an_agent_shows_where_its_newest_task_leaves_it() {
    use panel_spec::ActionState;
    let shown = |state: ActionState| {
        let mut bench = ViewBench::new(agent(json!({"name": "Maker", "status": "setting up"})));
        bench.host.agents.insert("maker".into(), state);
        view_harness(AgentStatus, bench, size())
    };
    let harness = shown(ActionState::Running);
    assert!(harness.query_by_label("running").is_some());
    let harness = shown(ActionState::Waiting);
    assert!(harness.query_by_label("waiting").is_some());
    // Idle once its last task ended well, or was stopped.
    for ended in [ActionState::Done, ActionState::Stopped] {
        let harness = shown(ended);
        assert!(harness.query_by_label(READY).is_some());
    }
    let mut harness = shown(ActionState::Failed {
        reason: "no model".into(),
    });
    let badge = harness.get_by_label("failed");
    badge.hover();
    harness.run_ok();
    assert!(harness.query_by_label_contains("no model").is_some());
    // Which task failed is said: live run 6's Characters panel showed the
    // artist failed for a tileset's task.
    let mut bench = ViewBench::new(agent(json!({"name": "Maker"})));
    let failed = ActionState::Failed {
        reason: "no model".into(),
    };
    bench.host.agents.insert("maker".into(), failed);
    bench
        .host
        .agent_tasks
        .insert("maker".into(), "Slice: tileset/pond".into());
    let harness = view_harness(AgentStatus, bench, size());
    assert!(
        harness
            .query_by_label("Slice: tileset/pond failed")
            .is_some()
    );
    // With no task, what the item says: an agent still being set up.
    let harness = view_harness(
        AgentStatus,
        ViewBench::new(agent(json!({"name": "Maker", "status": "setting up"}))),
        size(),
    );
    assert!(harness.query_by_label("setting up").is_some());
}

#[test]
fn a_command_shows_what_it_runs_and_how_it_last_went() {
    let slice = ModelSlice::Item {
        item: item(
            "command",
            "test",
            json!({"title": "Run the tests", "argv": ["cargo", "test", 3], "last_status": "passed"}),
        ),
    };
    let harness = view_harness(Command, ViewBench::new(slice), size());
    assert!(harness.query_by_label("Run the tests").is_some());
    assert!(harness.query_by_label("passed").is_some());
    let slice = ModelSlice::Item {
        item: item(
            "command",
            "lint",
            json!({"name": "Lint", "command": "cargo clippy", "last_run": {"status": "failed"}}),
        ),
    };
    let harness = view_harness(Command, ViewBench::new(slice), size());
    assert!(harness.query_by_label("Lint").is_some());
    assert!(harness.query_by_label("failed").is_some());
    let slice = ModelSlice::Item {
        item: item("command", "bare", json!({"title": "Bare"})),
    };
    let harness = view_harness(Command, ViewBench::new(slice), size());
    assert!(harness.query_by_label(NEVER_RUN).is_some());
}

#[test]
fn a_command_shows_its_last_runs_status_exit_code_and_error_lines() {
    // Live run 13: Godot exited 0 having said errors, and the card said
    // "Never run"; its command line was cut at the card's edge.
    let argv = ["godot", "--headless", "--editor", "--path", ".", "--quit"];
    let slice = ModelSlice::Item {
        item: item(
            "command",
            "check",
            json!({"title": "Check", "argv": argv, "last_run": {
                "run": "run/check-1", "status": "succeeded", "exit": 0,
                "ended": "2026-10-29T14:57:33+00:00",
                "errors": [
                    "ERROR: No loader found for resource: res://art/hero.png",
                    "SCRIPT ERROR: Invalid assignment of property 'loop'.",
                    "ERROR: third", "ERROR: fourth"
                ]
            }}),
        ),
    };
    let harness = view_harness(Command, ViewBench::new(slice), egui::vec2(240.0, 400.0));
    assert!(harness.query_by_label(NEVER_RUN).is_none());
    assert!(harness.query_by_label("succeeded").is_some());
    assert!(
        harness
            .query_by_label("exit 0 · Oct 29 14:57 · 4 errors")
            .is_some()
    );
    for line in [
        "ERROR: No loader found for resource: res://art/hero.png",
        "SCRIPT ERROR: Invalid assignment of property 'loop'.",
        "ERROR: third",
    ] {
        assert!(harness.query_by_label(line).is_some(), "{line}");
    }
    assert!(harness.query_by_label("ERROR: fourth").is_none());
    assert!(harness.query_by_label("1 more on hover").is_some());
    // The whole command line shows, wrapped in the card.
    let whole = argv.join(" ");
    let line = harness.get_by_label(&whole).rect();
    assert!(line.right() <= 240.0, "{line:?}");
    // One that couldn't start says its one error; one that says nothing
    // says nothing more.
    for (last, said) in [
        (
            json!({"status": "failed", "errors": ["godot isn't there"]}),
            Some("1 error"),
        ),
        (json!({"status": "cancelled"}), None),
    ] {
        let slice = ModelSlice::Item {
            item: item("command", "c", json!({"argv": ["x"], "last_run": last})),
        };
        let harness = view_harness(Command, ViewBench::new(slice), size());
        assert_eq!(harness.query_by_label("1 error").is_some(), said.is_some());
    }
}

#[test]
fn a_run_that_exited_0_saying_errors_reads_failed_and_shows_its_log() {
    // Live run 13's Playtest said `No loader found` and exited 0.
    let slice = ModelSlice::Item {
        item: item(
            "command",
            "play",
            json!({"title": "Playtest", "argv": ["godot"], "last_run": {
                "status": "failed", "exit": 0,
                "errors": ["ERROR: No loader found", "ERROR: b"],
                "log": "Godot Engine v4\nERROR: No loader found\nERROR: b"
            }}),
        ),
    };
    let mut bench = ViewBench::new(slice);
    // A run that just ended says so too; the record says it whole.
    bench.host.actions = vec![panel_spec::Action {
        key: ActionKey::command("command/play"),
        state: ActionState::Failed {
            reason: "Failed: 2 error lines".into(),
        },
        title: String::new(),
        since_ms: 0,
    }];
    let mut harness = view_harness(Command, bench, egui::vec2(320.0, 500.0));
    assert!(harness.query_by_label("Failed: 2 error lines").is_some());
    assert!(harness.query_by_label("exit 0 · 2 errors").is_some());
    assert!(
        harness
            .query_by_label("Godot Engine v4\nERROR: No loader found\nERROR: b")
            .is_none()
    );
    harness.get_by_label(SHOW_LOG).click();
    harness.run();
    assert!(
        harness
            .query_by_label("Godot Engine v4\nERROR: No loader found\nERROR: b")
            .is_some()
    );
    harness.get_by_label(HIDE_LOG).click();
    harness.run();
    assert!(harness.query_by_label(SHOW_LOG).is_some());
    assert_eq!(status_words("succeeded", 0), "succeeded");
    assert_eq!(status_words("failed", 1), "Failed: 1 error line");
    assert_eq!(status_words("failed", 0), "failed");
}

#[test]
fn an_asset_slice_is_the_item_it_came_from() {
    let slice = ModelSlice::Asset {
        item: item(
            "agent",
            "maker",
            json!({"name": "Maker", "status": "ready"}),
        ),
        slot: "avatar".into(),
    };
    let harness = view_harness(AgentStatus, ViewBench::new(slice.clone()), size());
    assert!(harness.query_by_label("Maker:").is_some());
    let harness = view_harness(Command, ViewBench::new(slice), size());
    assert!(harness.query_by_label("Maker").is_some());
}

#[test]
fn a_command_says_how_its_run_just_ended_over_how_it_last_went() {
    let slice = || ModelSlice::Item {
        item: item(
            "command",
            "test",
            json!({"title": "Tests", "argv": ["cargo", "test"], "last_status": "passed"}),
        ),
    };
    for (state, word) in [
        (
            ActionState::Failed {
                reason: "exit 101".into(),
            },
            "failed",
        ),
        (ActionState::Stopped, "stopped"),
    ] {
        let mut bench = ViewBench::new(slice());
        bench.host.actions = vec![panel_spec::Action {
            key: ActionKey::command("command/test"),
            state,
            title: String::new(),
            since_ms: 0,
        }];
        let harness = view_harness(Command, bench, size());
        assert!(harness.query_by_label(word).is_some(), "{word}");
        assert!(harness.query_by_label("passed").is_none());
    }
}

#[test]
fn the_summary_and_last_status_read_the_usual_fields() {
    let one = item(
        "command",
        "x",
        json!({"argv": ["a", "b"], "run": "ignored"}),
    );
    assert_eq!(argv_summary(&one), "a b");
    let two = item("command", "y", json!({"run": "make"}));
    assert_eq!(argv_summary(&two), "make");
    assert_eq!(argv_summary(&item("command", "z", json!({}))), "");
    assert_eq!(
        last_status(&item("c", "a", json!({"last_status": "ok"}))),
        Some("ok")
    );
    assert_eq!(
        last_status(&item("c", "a", json!({"last_run": {"status": "failed"}}))),
        Some("failed")
    );
    assert_eq!(last_status(&item("c", "a", json!({"last_run": {}}))), None);
}

#[test]
fn pending_empty_and_wrong_slices_say_so() {
    for view in [0, 1] {
        let bench = |slice| ViewBench::new(slice);
        let pending = if view == 0 {
            view_harness(AgentStatus, bench(ModelSlice::Pending), size())
        } else {
            view_harness(Command, bench(ModelSlice::Pending), size())
        };
        assert!(pending.query_by_label("Working on it...").is_some());
        let wrong = if view == 0 {
            view_harness(
                AgentStatus,
                bench(ModelSlice::Value { value: json!(1) }),
                size(),
            )
        } else {
            view_harness(
                Command,
                bench(ModelSlice::Value { value: json!(1) }),
                size(),
            )
        };
        assert!(
            wrong
                .query_by_label_contains("cannot show a value")
                .is_some()
        );
    }
}

#[test]
fn an_agent_no_model_runs_says_it_can_t_and_why_unless_its_work_goes_on() {
    use panel_spec::ActionState;
    let why = "no model you set up handles audio/* for its generate stage";
    let shown = |state: Option<ActionState>| {
        let mut bench = ViewBench::new(agent(json!({"name": "Sound Designer"})));
        bench.host.unavailable.insert("maker".into(), why.into());
        if let Some(state) = state {
            bench.host.agents.insert("maker".into(), state);
        }
        view_harness(AgentStatus, bench, size())
    };
    for state in [None, Some(ActionState::Done)] {
        let harness = shown(state);
        assert!(harness.query_by_label(CANT_RUN).is_some());
        assert!(harness.query_by_label(why).is_some());
        assert!(harness.query_by_label(READY).is_none());
    }
    let harness = shown(Some(ActionState::Running));
    assert!(harness.query_by_label("running").is_some());
    assert!(harness.query_by_label(CANT_RUN).is_none());
}
