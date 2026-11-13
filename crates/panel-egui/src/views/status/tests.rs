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
    let mut harness = view_harness(Command, ViewBench::new(slice), egui::vec2(240.0, 400.0));
    assert!(harness.query_by_label(NEVER_RUN).is_none());
    assert!(harness.query_by_label("succeeded").is_some());
    let caption = "exit 0 · Oct 29 14:57 · 4 errors";
    assert!(harness.query_by_label(caption).is_some());
    // A record with no log shows its error lines as its output, each one.
    let errors = "ERROR: No loader found for resource: res://art/hero.png\n\
                  SCRIPT ERROR: Invalid assignment of property 'loop'.\n\
                  ERROR: third\nERROR: fourth";
    assert!(harness.query_by_label(errors).is_some());
    harness.get_by_label(caption).hover();
    harness.run_ok();
    assert!(harness.query_all_by_label(errors).count() >= 1);
    // The whole command line shows, wrapped in the card.
    let whole = argv.join(" ");
    let line = harness.get_by_label(&whole).rect();
    assert!(line.right() <= 240.0, "{line:?}");
    // One that couldn't start says its one error; one that says nothing
    // says nothing more, and that it printed nothing.
    for (last, said) in [
        (
            json!({"status": "failed", "errors": ["godot isn't there"]}),
            Some("1 error"),
        ),
        (json!({"status": "cancelled", "log": " \n"}), None),
    ] {
        let printed = last.get("errors").is_some();
        let slice = ModelSlice::Item {
            item: item("command", "c", json!({"argv": ["x"], "last_run": last})),
        };
        let harness = view_harness(Command, ViewBench::new(slice), size());
        assert_eq!(harness.query_by_label("1 error").is_some(), said.is_some());
        assert_eq!(harness.query_by_label(SAID_NOTHING).is_none(), printed);
    }
}

#[test]
fn a_command_s_card_shows_the_end_of_its_output_with_no_click() {
    // Issue #268: the output sat behind "Show the log", and a run too
    // short to see seemed to do nothing.
    let log = (1..=40)
        .map(|n| format!("[{n}/40] Building CXX object src/part{n}.cpp.o"))
        .chain(["clang++: error: no input files".to_owned()])
        .collect::<Vec<_>>()
        .join("\n");
    let last = json!({
        "status": "failed", "exit": 1,
        "errors": ["clang++: error: no input files"],
        "log": log,
        "said": "Build failed: clang++: error: no input files"
    });
    let card = |last: &serde_json::Value| ModelSlice::Item {
        item: item(
            "command",
            "build",
            json!({"title": "Build", "argv": ["cmake", "--build", "build"], "last_run": last}),
        ),
    };
    let harness = view_harness(Command, ViewBench::new(card(&last)), size());
    assert!(
        harness
            .query_by_label("Build failed: clang++: error: no input files")
            .is_some()
    );
    // The whole log is there, scrolled to its end: its last line shows.
    let shown = harness.get_by_label(&log).rect();
    assert!(shown.height() > output_height(&crate::theme::Theme::light()));
    let job = output_job(
        &crate::theme::Theme::light(),
        &log,
        &["clang++: error: no input files"],
        false,
    );
    let colors: Vec<egui::Color32> = job.sections.iter().map(|s| s.format.color).collect();
    let theme = crate::theme::Theme::light();
    assert_eq!(colors.last(), Some(&theme.error));
    assert_eq!(colors[0], theme.text_secondary);
    assert_eq!(job.text, log);
    let dim = output_job(&theme, "a\nb", &["a"], true);
    assert!(
        dim.sections
            .iter()
            .all(|s| s.format.color == theme.text_tertiary)
    );
    // An error line kept cut short still colors the whole line it starts.
    let long = format!("error: {}", "x".repeat(400));
    let cut: String = long.chars().take(300).collect();
    let job = output_job(&theme, &format!("ok\n{long}"), &[cut.as_str()], false);
    assert_eq!(job.sections[1].format.color, theme.error);
    // While a new run goes, the last one's output stays, dimmed.
    let mut bench = ViewBench::new(card(&last));
    bench.host.actions = vec![panel_spec::Action {
        key: ActionKey::command("command/build"),
        state: ActionState::Running,
        title: String::new(),
        since_ms: 0,
        said: String::new(),
        output: String::new(),
        step: None,
    }];
    let harness = view_harness(Command, bench, size());
    assert!(harness.query_by_label(RUNNING).is_some());
    assert!(harness.query_by_label(&log).is_some());
    // One that worked says so in words, and what it printed.
    let worked = json!({"status": "succeeded", "exit": 0, "log": "[2/2] Linking CXX executable game", "said": "Built in 12 s"});
    let harness = view_harness(Command, ViewBench::new(card(&worked)), size());
    assert!(harness.query_by_label("Built in 12 s").is_some());
    assert!(
        harness
            .query_by_label("[2/2] Linking CXX executable game")
            .is_some()
    );
    // Never run: where its output will be.
    let never = ModelSlice::Item {
        item: item(
            "command",
            "build",
            json!({"title": "Build", "argv": ["make", "all"]}),
        ),
    };
    let harness = view_harness(Command, ViewBench::new(never), size());
    assert!(harness.query_by_label(NEVER_RUN).is_some());
    assert!(harness.query_by_label(NO_OUTPUT).is_some());
    // Running with nothing printed before: what is true now.
    let mut bench = ViewBench::new(never_slice());
    bench.host.actions = vec![panel_spec::Action {
        key: ActionKey::command("command/build"),
        state: ActionState::Running,
        title: String::new(),
        since_ms: 0,
        said: String::new(),
        output: String::new(),
        step: None,
    }];
    let harness = view_harness(Command, bench, size());
    assert!(harness.query_by_label(RUNNING_NO_OUTPUT).is_some());
    assert!(harness.query_by_label(NO_OUTPUT).is_none());
}

/// The build's run going, having printed `output`, on `step`.
fn going(output: &str, step: Option<panel_spec::RunStep>) -> panel_spec::Action {
    panel_spec::Action {
        key: ActionKey::command("command/build"),
        state: ActionState::Running,
        title: String::new(),
        since_ms: 0,
        said: String::new(),
        output: output.to_owned(),
        step,
    }
}

#[test]
fn a_run_going_shows_what_it_printed_so_far_and_its_step() {
    // Issue #284: the card showed a run's output only once it ended.
    let last = json!({"status": "succeeded", "run": "run/build-1", "log": "the last run's line"});
    let card = ModelSlice::Item {
        item: item(
            "command",
            "build",
            json!({"title": "Build", "argv": ["make", "all"], "last_run": last}),
        ),
    };
    let step = panel_spec::RunStep {
        at: 1,
        of: 3,
        argv: "cmake -S . -B build".into(),
    };
    let mut bench = ViewBench::new(card.clone());
    bench.host.actions = vec![going("-- Configuring\n-- Generating", Some(step))];
    let mut harness = view_harness(Command, bench, size());
    assert!(harness.query_by_label(RUNNING).is_some());
    let caption = "Step 1 of 3: cmake -S . -B build";
    assert!(harness.query_by_label(caption).is_some());
    // What it printed takes the last run's place.
    let live = harness.get_by_label("-- Configuring\n-- Generating").rect();
    assert!(harness.query_by_label("the last run's line").is_none());
    harness.get_by_label(caption).hover();
    harness.run_ok();
    assert!(harness.query_all_by_label(caption).count() >= 1);
    // Printed nothing yet, or only blank lines: the last run's, dimmed, in
    // the same place.
    for nothing in ["", "\n\n", " \n\t"] {
        let mut bench = ViewBench::new(card.clone());
        bench.host.actions = vec![going(nothing, None)];
        let harness = view_harness(Command, bench, size());
        let dimmed = harness.get_by_label("the last run's line").rect();
        assert!((dimmed.top() - live.top()).abs() < 0.5, "{nothing:?}");
    }
    let mut bench = ViewBench::new(never_slice());
    bench.host.actions = vec![going("\n\n", None)];
    let harness = view_harness(Command, bench, size());
    assert!(harness.query_by_label(RUNNING_NO_OUTPUT).is_some());
    // Ended, the same place again.
    let harness = view_harness(Command, ViewBench::new(card), size());
    let ended = harness.get_by_label("the last run's line").rect();
    assert!((ended.top() - live.top()).abs() < 0.5);
    // Its text is laid out again when it changes, even at the same length
    // (a full tail that rolls), and only then.
    let width = 300.0;
    let key = |text| output_key(Shown::Live(text), width);
    assert_eq!(key("a\nb"), key("a\nb"));
    assert_ne!(key("a\nb"), key("b\nc"));
    let last = Shown::Last {
        last: None,
        dim: true,
    };
    assert_ne!(output_key(last, width), key(""));
}

/// A build command that never ran.
fn never_slice() -> ModelSlice {
    ModelSlice::Item {
        item: item(
            "command",
            "build",
            json!({"title": "Build", "argv": ["make", "all"]}),
        ),
    }
}

#[test]
fn a_narrow_card_cuts_its_caption_and_keeps_its_height() {
    // Two cards side by side stay level however long the caption is.
    let last = json!({
        "status": "failed", "exit": 1, "ended": "2026-11-12T16:42:00+00:00",
        "errors": ["e1", "e2", "e3", "e4", "e5", "e6", "e7", "e8", "e9", "e10", "e11"],
        "log": "e1"
    });
    let card = ModelSlice::Item {
        item: item(
            "command",
            "build",
            json!({"title": "Build", "argv": ["make", "all"], "last_run": last}),
        ),
    };
    let narrow = egui::vec2(120.0, 400.0);
    let mut harness = view_harness(Command, ViewBench::new(card), narrow);
    let caption = "exit 1 · Nov 12 16:42 · 11 errors";
    let row = harness.get_by_label(caption).rect();
    assert!(row.right() <= 120.5, "{row:?}");
    let never = view_harness(Command, ViewBench::new(never_slice()), narrow);
    let output = |h: &egui_kittest::Harness<'_, _>, text: &str| h.get_by_label(text).rect().top();
    assert!((output(&harness, "e1") - output(&never, NO_OUTPUT)).abs() < 0.5);
    harness.get_by_label(caption).hover();
    harness.run_ok();
    assert!(harness.query_by_label_contains("e11").is_some());
}

#[test]
fn a_run_that_just_ended_says_what_happened_in_the_host_s_words() {
    let slice = ModelSlice::Item {
        item: item(
            "command",
            "build",
            json!({"title": "Build", "argv": ["make", "all"]}),
        ),
    };
    let mut bench = ViewBench::new(slice);
    bench.host.actions = vec![panel_spec::Action {
        key: ActionKey::command("command/build"),
        state: ActionState::Done,
        title: String::new(),
        since_ms: 0,
        said: "Built in under a second".into(),
        output: String::new(),
        step: None,
    }];
    let harness = view_harness(Command, bench, size());
    assert!(harness.query_by_label("Built in under a second").is_some());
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
        said: String::new(),
        output: String::new(),
        step: None,
    }];
    let harness = view_harness(Command, bench, egui::vec2(320.0, 500.0));
    assert!(harness.query_by_label("Failed: 2 error lines").is_some());
    assert!(harness.query_by_label("exit 0 · 2 errors").is_some());
    // Its log shows at once, under its status.
    assert!(
        harness
            .query_by_label("Godot Engine v4\nERROR: No loader found\nERROR: b")
            .is_some()
    );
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
            said: String::new(),
            output: String::new(),
            step: None,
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
