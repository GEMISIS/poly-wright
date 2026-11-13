//! Tests for mapping Leviath's frames and records to task events.

use polywright_core::AnswerChoice;
use serde_json::json;

use super::*;
use crate::ops::{
    Artifact, Artifacts, Cost, FinalOutput, ResultData, StageName, StoredPart, StoredParts,
    ToolCallData, TreeCost,
};

fn task() -> TaskId {
    TaskId("task_1".into())
}

fn wait(reason: &str, remedy: Option<&str>, person: bool) -> WaitReason {
    WaitReason {
        reason: reason.into(),
        remedy: remedy.map(str::to_string),
        needs_a_person: person,
    }
}

fn ask(kind: AskKind) -> Ask {
    Ask {
        id: "i1".into(),
        kind,
        prompt: "May I?".into(),
        options: vec!["Yes".into(), "No".into()],
        answer_options: vec![
            AnswerChoice::new("allow", "Allow once"),
            AnswerChoice::new("allow-run", "Allow for the rest of the run"),
            AnswerChoice::new("deny", "Deny"),
        ],
        tool_name: Some("shell".into()),
        tool_call: Some(ToolCallData {
            tool_name: "shell".into(),
            raw_arguments: json!({ "command": "npm   install\nleft-pad" }),
        }),
    }
}

#[test]
fn run_statuses_become_task_statuses() {
    let stage = Some("implement");
    assert_eq!(
        task_status(RunStatus::Starting, stage, None, None),
        TaskStatus::Starting
    );
    assert_eq!(
        task_status(RunStatus::Running, stage, None, None),
        TaskStatus::Running {
            stage: Some("implement".into())
        }
    );
    assert_eq!(
        task_status(RunStatus::Unknown, Some(""), None, None),
        TaskStatus::Running { stage: None }
    );
    assert_eq!(
        task_status(
            RunStatus::WaitingInput,
            stage,
            Some(&wait("CHILDREN", None, false)),
            None
        ),
        TaskStatus::Running {
            stage: Some("implement".into())
        }
    );
    assert_eq!(
        task_status(RunStatus::WaitingInput, None, None, None),
        TaskStatus::Running { stage: None }
    );
    assert_eq!(
        task_status(
            RunStatus::WaitingInput,
            stage,
            Some(&wait("TOOL_APPROVAL", None, true)),
            None
        ),
        TaskStatus::NeedsAttention {
            reason: "Waiting for approval to run a tool".into()
        }
    );
    assert!(
        format!("{:?}", task_status(RunStatus::Paused, None, None, None)).contains("lev resume")
    );
    assert_eq!(
        task_status(RunStatus::Complete, None, None, None),
        TaskStatus::Succeeded
    );
    assert_eq!(
        task_status(RunStatus::CompleteInteractive, None, None, None),
        TaskStatus::Succeeded
    );
    assert_eq!(
        task_status(RunStatus::Error, None, None, Some("boom")),
        TaskStatus::Failed {
            message: "boom".into()
        }
    );
    assert_eq!(
        task_status(RunStatus::Error, None, None, None),
        TaskStatus::Failed {
            message: "Leviath reported an error".into()
        }
    );
    assert_eq!(
        task_status(RunStatus::Error, None, None, Some(TAGGED)),
        TaskStatus::Failed {
            message: UNTAGGED.into()
        }
    );
    assert_eq!(
        task_status(RunStatus::Cancelled, None, None, None),
        TaskStatus::Cancelled
    );
}

#[test]
fn waits_are_described() {
    assert_eq!(wait_text(&wait("X", Some("Add a key"), true)), "Add a key");
    assert_eq!(
        wait_text(&wait("USER_PROMPT", None, true)),
        "Waiting for an answer"
    );
    assert!(wait_text(&wait("NEEDS_SETUP", None, true)).contains("setting up"));
    assert_eq!(
        wait_text(&wait("TAINT_GATE", None, true)),
        "Waiting for a person"
    );
}

#[test]
fn questions_become_interactions() {
    assert_eq!(
        interaction(&ask(AskKind::ToolApproval)),
        Interaction {
            id: "i1".into(),
            kind: InteractionKind::ToolApproval,
            prompt: "May I?".into(),
            options: vec!["Yes".into(), "No".into()],
            tool: Some("shell: npm install left-pad".into()),
            answer_options: vec![
                AnswerChoice::new("allow", "Allow once"),
                AnswerChoice::new("allow-run", "Allow for the rest of the run"),
                AnswerChoice::new("deny", "Deny"),
            ],
            call: Some(polywright_core::ToolCall {
                name: "shell".into(),
                arguments: "npm   install\nleft-pad".into(),
            }),
        }
    );
    for (kind, expected) in [
        (AskKind::MultipleChoice, InteractionKind::Choice),
        (AskKind::Confirm, InteractionKind::Confirm),
        (AskKind::FreeText, InteractionKind::FreeText),
        (AskKind::EditText, InteractionKind::FreeText),
        (AskKind::Unknown, InteractionKind::FreeText),
    ] {
        let mut question = ask(kind);
        question.tool_call = None;
        let mapped = interaction(&question);
        assert_eq!(mapped.kind, expected);
        assert_eq!(mapped.tool, Some("shell".into()));
    }
    let mut plain = ask(AskKind::FreeText);
    plain.tool_call = None;
    plain.tool_name = None;
    assert_eq!(interaction(&plain).tool, None);
}

#[test]
fn an_approval_carries_the_whole_command() {
    let command = (0..30)
        .map(|n| format!("echo step-{n:02} && sleep 1; true | cat"))
        .collect::<Vec<_>>()
        .join("\n");
    assert!(command.chars().count() > 1000, "{}", command.len());
    let mut long = ask(AskKind::ToolApproval);
    long.tool_call = Some(ToolCallData {
        tool_name: "bash".into(),
        raw_arguments: json!({ "command": command }),
    });
    let asked = interaction(&long);
    // The summary stays the short line; the call is the whole.
    assert!(asked.tool.as_deref().unwrap().ends_with("..."));
    let call = asked.call.expect("the whole call");
    assert_eq!(call.name, "bash");
    assert_eq!(call.arguments, command);
    // No call, no whole command.
    long.tool_call = None;
    assert_eq!(interaction(&long).call, None);
    // Arguments without a usual key are kept as JSON.
    assert_eq!(tool_arguments(&json!({ "n": 1 })), "{\"n\":1}");
}

#[test]
fn tool_calls_summarise_in_one_line() {
    assert_eq!(
        tool_summary("read_file", &json!({ "path": "a.rs" })),
        "read_file: a.rs"
    );
    assert_eq!(tool_summary("x", &json!({ "cmd": 1, "url": "u" })), "x: u");
    assert_eq!(tool_summary("x", &json!({ "n": 1 })), "x: {\"n\":1}");
    assert_eq!(tool_summary("x", &json!(null)), "x");
    assert_eq!(tool_summary("x", &json!("go")), "x: go");
    assert_eq!(tool_summary("x", &json!([1])), "x: [1]");
    let long = tool_summary("x", &json!("a".repeat(300)));
    assert_eq!(long.chars().count(), 203);
    assert!(long.ends_with("..."));
}

#[test]
fn text_is_capped_by_characters() {
    assert_eq!(cap("héllo", 2), "hé...");
    assert_eq!(cap("hi", 2), "hi");
}

fn result(status: RunStatus, output: Option<&str>, error: Option<&str>) -> RunResult {
    RunResult {
        id: "r1".into(),
        status,
        error: error.map(str::to_string),
        final_output: output.map(|content| FinalOutput {
            content: content.into(),
        }),
        artifacts: Artifacts {
            results: vec![Artifact {
                name: "notes".into(),
                path: "out/notes.md".into(),
                mime_type: "text/markdown".into(),
                sha256: Some("ab".repeat(32)),
                size: Some(12),
            }],
        },
        made: StoredParts::default(),
        cost: Cost {
            cost_usd: Some("0.25".into()),
            cost_priced_usd: None,
            unknown_calls: 0,
        },
        tree: None,
    }
}

#[test]
fn a_fan_outs_cost_is_its_whole_trees() {
    // The panel designer's own run spent a little; its writers, runs of
    // their own below it, spent the rest.
    let mut run = result(RunStatus::Complete, Some("Wrote them"), None);
    run.tree = Some(TreeCost {
        cost: Cost {
            cost_usd: Some("0.85".into()),
            cost_priced_usd: None,
            unknown_calls: 0,
        },
    });
    assert_eq!(task_result(&run).cost_micros, Some(850_000));
    // A tree with a call unpriced has no cost, as a run would.
    run.tree = Some(TreeCost {
        cost: Cost {
            cost_usd: None,
            cost_priced_usd: Some("0.5".into()),
            unknown_calls: 1,
        },
    });
    assert_eq!(task_result(&run).cost_micros, None);
    // What its priced calls cost is kept beside it, never lost.
    assert_eq!(task_result(&run).priced_micros, 500_000);
    // As Leviath answers it.
    let data: ResultData = serde_json::from_str(&COMPOSED.replace(
        r#""cost": { "costUsd": "0.189083" }"#,
        r#""cost": { "costUsd": "0.1" }, "tree": { "cost": { "costUsd": "0.189083" } }"#,
    ))
    .expect("result");
    assert_eq!(
        task_result(&data.run.expect("run")).cost_micros,
        Some(189_083)
    );
}

#[test]
fn results_carry_summary_artifacts_and_cost() {
    assert_eq!(
        task_result(&result(RunStatus::Complete, Some("Did it"), None)),
        TaskResult {
            summary: "Did it".into(),
            changed_files: Vec::new(),
            notes: Vec::new(),
            artifacts: vec!["out/notes.md".into()],
            cost_micros: Some(250_000),
            priced_micros: 0,
            outputs: vec![RunOutput {
                name: "notes".into(),
                path: "out/notes.md".into(),
                mime: "text/markdown".into(),
                sha256: Some("ab".repeat(32)),
                size: Some(12),
                part: false,
            }],
            areas: Vec::new(),
            report: None,
        }
    );
    assert_eq!(
        task_result(&result(RunStatus::Error, None, Some("boom"))).summary,
        "boom"
    );
    assert_eq!(
        task_result(&result(RunStatus::Error, None, None)).summary,
        ""
    );
    // A specialist's provider error, as the user's `lev` ends its run with
    // it: Leviath's tag saying whether the request went out is not shown.
    assert_eq!(
        task_result(&result(RunStatus::Error, None, Some(TAGGED))).summary,
        UNTAGGED
    );
}

/// A run's error as `lev` reports one a provider raised, with Leviath's
/// tag saying the request went out.
const TAGGED: &str =
    "stage draw failed on flux: Request failed: [timeout] [sent] calling: no answer";

/// [`TAGGED`] as the user reads it.
const UNTAGGED: &str = "stage draw failed on flux: Request failed: [timeout] calling: no answer";

/// A composer's run as Leviath answered [`crate::ops::RESULT`] for it,
/// trimmed: its report stage's answer is text naming no file, and the music
/// its compose stage made is a part the run holds in PolyWright's region.
const COMPOSED: &str = r###"{ "run": {
    "id": "Music-Composer-1793005905-57702a5df581", "status": "COMPLETE", "error": null,
    "finalOutput": { "content": "## Composed\nWhispering Gate forest music loop." },
    "artifacts": { "results": [] },
    "made": { "results": [
        { "name": "audio-1.mp3", "sha256": "c917a8f7a4de", "mimeType": "audio/mpeg", "size": 744583 }
    ] },
    "cost": { "costUsd": "0.189083" }
} }"###;

#[test]
fn the_parts_a_media_stage_made_are_the_runs_outputs_when_its_answer_names_none() {
    let data: ResultData = serde_json::from_str(COMPOSED).expect("result");
    let result = task_result(&data.run.expect("run"));
    assert_eq!(
        result.outputs,
        vec![RunOutput {
            name: "audio-1.mp3".into(),
            path: "audio-1.mp3".into(),
            mime: "audio/mpeg".into(),
            sha256: Some("c917a8f7a4de".into()),
            size: Some(744_583),
            part: true,
        }]
    );
    assert_eq!(result.artifacts, Vec::<String>::new());
    assert_eq!(result.cost_micros, Some(189_083));
}

#[test]
fn a_made_part_the_answer_handed_back_is_one_output_and_an_unnamed_one_goes_by_its_hash() {
    let mut run = result(RunStatus::Complete, Some("Drew it"), None);
    run.made.results = vec![
        StoredPart {
            name: Some("image-1.png".into()),
            sha256: "ab".repeat(32),
            mime_type: "image/png".into(),
            size: Some(12),
        },
        StoredPart {
            name: None,
            sha256: "cd".repeat(32),
            mime_type: "image/webp".into(),
            size: None,
        },
    ];
    let outputs = task_result(&run).outputs;
    let named: Vec<(String, bool)> = outputs
        .iter()
        .map(|output| (output.name.clone(), output.part))
        .collect();
    assert_eq!(
        named,
        [("notes".to_string(), false), ("cd".repeat(32), true)]
    );
}

#[test]
fn costs_parse_to_micros() {
    assert_eq!(cost_micros("1.5"), Some(1_500_000));
    assert_eq!(cost_micros(" 0 "), Some(0));
    assert_eq!(cost_micros("free"), None);
    assert_eq!(cost_micros("-1"), None);
    assert_eq!(cost_micros("inf"), None);
}

fn acted(count: u32) -> TaskEvent {
    TaskEvent::Actions {
        task: task(),
        count,
    }
}

fn status_frame(run: &str, status: RunStatus, stage: &str) -> Frame {
    Frame::RunStatusChangedEvent {
        run_id: run.into(),
        status,
        stage: stage.into(),
        wait_reason: None,
        title: None,
    }
}

#[test]
fn a_tracker_reports_each_change_once() {
    let mut tracker = Tracker::new(task(), "r1".into());
    assert_eq!(tracker.task(), &task());
    assert_eq!(tracker.run_id(), "r1");
    let mut out = Vec::new();
    let running = status_frame("r1", RunStatus::Running, "plan");
    assert_eq!(tracker.frame(&running, &mut out), Next::Continue);
    assert_eq!(tracker.frame(&running, &mut out), Next::Continue);
    let moved = Frame::StageTransitionedEvent {
        run_id: "r1".into(),
        from: "plan".into(),
        to: "implement".into(),
    };
    // A new stage is read again, for whether it takes messages.
    assert_eq!(tracker.frame(&moved, &mut out), Next::Reread);
    assert_eq!(
        out,
        vec![
            TaskEvent::Status {
                task: task(),
                status: TaskStatus::Running {
                    stage: Some("plan".into())
                }
            },
            TaskEvent::Status {
                task: task(),
                status: TaskStatus::Running {
                    stage: Some("implement".into())
                }
            },
            acted(1),
        ]
    );
}

#[test]
fn a_tracker_ignores_other_runs_and_transport_frames() {
    let mut tracker = Tracker::new(task(), "r1".into());
    let mut out = Vec::new();
    for frame in [
        status_frame("r2", RunStatus::Running, "plan"),
        Frame::SubscriptionOpenedEvent {
            seq: 3,
            server_instance: "s".into(),
        },
        Frame::Other,
        Frame::ToolCallFinishedEvent {
            run_id: "r1".into(),
            tool: "shell".into(),
            ok: true,
            summary: "fine".into(),
        },
    ] {
        assert_eq!(tracker.frame(&frame, &mut out), Next::Continue);
    }
    assert!(out.is_empty());
}

#[test]
fn a_read_of_a_path_that_isn_t_there_yet_is_no_failure() {
    let mut tracker = Tracker::new(task(), "r1".into());
    let mut out = Vec::new();
    let looked = Frame::ToolCallFinishedEvent {
        run_id: "r1".into(),
        tool: "list_dir".into(),
        ok: false,
        summary: "[error] Failed to read directory '.polywright/panels': No such file or \
                  directory (os error 2)"
            .into(),
    };
    assert_eq!(tracker.frame(&looked, &mut out), Next::Continue);
    assert_eq!(
        out,
        vec![TaskEvent::Activity {
            task: task(),
            detail: "Reading the project: .polywright/panels isn't there yet".into()
        }]
    );
    // Windows says it its own way, and a message may name no path.
    assert_eq!(
        missing(
            "Read_File",
            "The system cannot find the file specified. (os error 2)"
        ),
        Some("a path it looked for".to_string())
    );
    assert_eq!(
        missing("read_files", "cannot read \"\": (os error 3)"),
        Some("a path it looked for".to_string())
    );
    // Another failure, or a tool that doesn't only read, is a failure.
    assert_eq!(missing("read_file", "permission denied"), None);
    assert_eq!(missing("shell", "No such file or directory"), None);
}

#[test]
fn a_tracker_reports_tools_and_questions() {
    let mut tracker = Tracker::new(task(), "r1".into());
    let mut out = Vec::new();
    let started = Frame::ToolCallStartedEvent {
        run_id: "r1".into(),
        tool: "shell".into(),
        arguments: json!({}),
    };
    let failed = Frame::ToolCallFinishedEvent {
        run_id: "r1".into(),
        tool: "shell".into(),
        ok: false,
        summary: "exit 1".into(),
    };
    let asked = Frame::InteractionOpenedEvent {
        run_id: "r1".into(),
        interaction: Some(ask(AskKind::ToolApproval)),
    };
    let moved = Frame::StageTransitionedEvent {
        run_id: "r1".into(),
        from: "a".into(),
        to: String::new(),
    };
    for frame in [&started, &failed, &asked, &asked] {
        assert_eq!(tracker.frame(frame, &mut out), Next::Continue);
    }
    assert_eq!(tracker.frame(&moved, &mut out), Next::Reread);
    assert_eq!(
        out,
        vec![
            TaskEvent::Tool {
                task: task(),
                tool: "shell".into()
            },
            acted(1),
            TaskEvent::Activity {
                task: task(),
                detail: "Running a command failed: exit 1".into()
            },
            TaskEvent::NeedsInput {
                task: task(),
                interaction: interaction(&ask(AskKind::ToolApproval))
            },
            TaskEvent::Status {
                task: task(),
                status: TaskStatus::Running { stage: None }
            },
            acted(1),
        ]
    );
}

#[test]
fn a_tracker_says_when_to_reread_and_when_it_ended() {
    let mut tracker = Tracker::new(task(), "r1".into());
    let mut out = Vec::new();
    let unreadable = Frame::InteractionOpenedEvent {
        run_id: "r1".into(),
        interaction: None,
    };
    let link = Frame::DaemonLinkChangedEvent {
        connected: true,
        restarted: true,
        restart_advised: None,
    };
    let dropped = Frame::EventsDroppedEvent { count: 3 };
    for frame in [&unreadable, &link, &dropped] {
        assert_eq!(tracker.frame(frame, &mut out), Next::Reread);
    }
    let done = Frame::RunCompletedEvent {
        run_id: "r1".into(),
        status: RunStatus::Complete,
        error: None,
        at: None,
    };
    assert_eq!(tracker.frame(&done, &mut out), Next::Complete);
    let terminal = status_frame("r1", RunStatus::Cancelled, "plan");
    assert_eq!(tracker.frame(&terminal, &mut out), Next::Complete);
    assert!(out.is_empty());
}

fn record(status: RunStatus) -> RunState {
    RunState {
        id: "r1".into(),
        status,
        error: None,
        title: Some("t".into()),
        accepts_messages: None,
        current_stage: Some(StageName {
            name: "review".into(),
        }),
        wait_reason: Some(wait("TOOL_APPROVAL", Some("Approve the shell call"), true)),
        open_interaction: Some(ask(AskKind::ToolApproval)),
    }
}

#[test]
fn a_snapshot_reports_status_and_the_open_question() {
    let mut tracker = Tracker::new(task(), "r1".into());
    let mut out = Vec::new();
    assert_eq!(
        tracker.snapshot(&record(RunStatus::WaitingInput), None, &mut out),
        Next::Continue
    );
    assert_eq!(
        tracker.snapshot(&record(RunStatus::WaitingInput), None, &mut out),
        Next::Continue
    );
    assert_eq!(out.len(), 2);
    assert_eq!(
        out[0],
        TaskEvent::Status {
            task: task(),
            status: TaskStatus::NeedsAttention {
                reason: "Approve the shell call".into()
            }
        }
    );
    let mut quiet = record(RunStatus::Running);
    quiet.open_interaction = None;
    quiet.current_stage = None;
    out.clear();
    assert_eq!(tracker.snapshot(&quiet, None, &mut out), Next::Continue);
    assert_eq!(
        out,
        vec![TaskEvent::Status {
            task: task(),
            status: TaskStatus::Running { stage: None }
        }]
    );
    assert_eq!(
        tracker.snapshot(&record(RunStatus::Complete), None, &mut out),
        Next::Complete
    );
}

#[test]
fn a_snapshot_says_when_the_run_starts_or_stops_taking_messages() {
    let mut tracker = Tracker::new(task(), "r1".into());
    let mut run = record(RunStatus::Running);
    run.open_interaction = None;
    let messages = |accepts| TaskEvent::Messages {
        task: task(),
        accepts,
    };
    let mut read = |accepts: Option<bool>| {
        run.accepts_messages = accepts;
        let mut out = Vec::new();
        tracker.snapshot(&run, None, &mut out);
        out.into_iter()
            .filter(|event| matches!(event, TaskEvent::Messages { .. }))
            .collect::<Vec<_>>()
    };
    // Unknown until Leviath says, and each change once.
    assert_eq!(read(None), []);
    assert_eq!(read(Some(false)), [messages(Some(false))]);
    assert_eq!(read(Some(false)), []);
    assert_eq!(read(Some(true)), [messages(Some(true))]);
    assert_eq!(read(None), [messages(None)]);
}

#[test]
fn a_lost_event_stream_shows_on_a_moving_run_only() {
    let lost = TaskStatus::NeedsAttention {
        reason: STREAM_LOST.into(),
    };
    let status_of = |tracker: &mut Tracker, status: RunStatus| {
        let mut run = record(status);
        run.open_interaction = None;
        let mut out = Vec::new();
        tracker.snapshot(&run, None, &mut out);
        out
    };
    let mut tracker = Tracker::new(task(), "r1".into());
    tracker.set_stream_lost(true);
    let reported = |status: TaskStatus| {
        vec![TaskEvent::Status {
            task: task(),
            status,
        }]
    };
    assert_eq!(
        status_of(&mut tracker, RunStatus::Starting),
        reported(lost.clone())
    );
    // Running reads the same, so it is not reported again.
    assert!(status_of(&mut tracker, RunStatus::Running).is_empty());
    // A run parked on a person keeps its own reason.
    assert_eq!(
        status_of(&mut tracker, RunStatus::WaitingInput),
        reported(TaskStatus::NeedsAttention {
            reason: "Approve the shell call".into()
        })
    );
    assert_eq!(status_of(&mut tracker, RunStatus::Running), reported(lost));
    // Back with a stream, it reads as it is.
    tracker.set_stream_lost(false);
    assert_eq!(
        status_of(&mut tracker, RunStatus::Running),
        reported(TaskStatus::Running {
            stage: Some("review".into())
        })
    );
}

#[test]
fn the_last_event_is_terminal() {
    let mut tracker = Tracker::new(task(), "r1".into());
    assert_eq!(
        tracker.finished(&result(RunStatus::Complete, Some("ok"), None)),
        TaskEvent::Finished {
            task: task(),
            status: TaskStatus::Succeeded,
            result: Some(task_result(&result(RunStatus::Complete, Some("ok"), None))),
        }
    );
    assert_eq!(
        tracker.vanished(),
        TaskEvent::Finished {
            task: task(),
            status: TaskStatus::Failed {
                message: "Leviath no longer has run r1".into()
            },
            result: None,
        }
    );
}

fn spawn(run: &str, parent: Option<&str>) -> Frame {
    Frame::RunSpawnedEvent {
        run_id: run.into(),
        parent_id: parent.map(str::to_string),
        blueprint_name: String::new(),
        at: None,
        run: None,
    }
}

fn sub_agents(running: u32) -> TaskEvent {
    TaskEvent::SubAgents {
        task: task(),
        running,
    }
}

fn completed(run: &str) -> Frame {
    Frame::RunCompletedEvent {
        run_id: run.into(),
        status: RunStatus::Complete,
        error: None,
        at: None,
    }
}

/// Feed `frames` to `tracker` and return what it reported.
fn feed(tracker: &mut Tracker, frames: &[Frame]) -> Vec<TaskEvent> {
    let mut out = Vec::new();
    for frame in frames {
        assert_eq!(tracker.frame(frame, &mut out), Next::Continue, "{frame:?}");
    }
    out
}

#[test]
fn sub_agents_are_counted_at_any_depth_as_they_spawn_and_end() {
    let mut tracker = Tracker::new(task(), "r1".into());
    let spawned = feed(
        &mut tracker,
        &[
            // The task's own spawn says nothing new.
            spawn("r1", None),
            spawn("r2", Some("r1")),
            spawn("r3", Some("r2")),
        ],
    );
    assert_eq!(
        spawned,
        vec![sub_agents(1), acted(1), sub_agents(2), acted(1)]
    );
    let working = feed(
        &mut tracker,
        &[
            Frame::ToolCallStartedEvent {
                run_id: "r3".into(),
                tool: "read_file".into(),
                arguments: json!({}),
            },
            Frame::StageTransitionedEvent {
                run_id: "r2".into(),
                from: "plan".into(),
                to: "work".into(),
            },
            // Says nothing about the count, and is no new action.
            Frame::ToolCallFinishedEvent {
                run_id: "r3".into(),
                tool: "read_file".into(),
                ok: false,
                summary: "missing".into(),
            },
            status_frame("r3", RunStatus::Running, "work"),
        ],
    );
    assert_eq!(working, vec![acted(1), acted(1)]);
    let ended = feed(
        &mut tracker,
        &[
            status_frame("r3", RunStatus::Error, "work"),
            completed("r2"),
            completed("r2"),
        ],
    );
    assert_eq!(ended, vec![sub_agents(1), sub_agents(0)]);
    // A sub-agent that takes messages again is counted again.
    let again = feed(&mut tracker, &[status_frame("r2", RunStatus::Running, "")]);
    assert_eq!(again, vec![sub_agents(1)]);
}

#[test]
fn runs_that_are_not_below_the_task_s_are_left_out() {
    let mut tracker = Tracker::new(task(), "r1".into());
    let out = feed(
        &mut tracker,
        &[
            spawn("x1", None),
            spawn("x2", Some("elsewhere")),
            status_frame("x2", RunStatus::Running, "plan"),
            completed("x2"),
            Frame::ToolCallStartedEvent {
                run_id: "x2".into(),
                tool: "shell".into(),
                arguments: json!({}),
            },
        ],
    );
    assert_eq!(out, Vec::new());
}

fn listing(total: u32, ids: &[&str]) -> Below {
    Below {
        total,
        results: ids
            .iter()
            .map(|id| crate::ops::RunId {
                id: id.to_string(),
                open_interaction: None,
            })
            .collect(),
    }
}

#[test]
fn a_re_read_replaces_the_running_sub_agents() {
    let mut tracker = Tracker::new(task(), "r1".into());
    let mut run = record(RunStatus::Running);
    run.open_interaction = None;
    run.wait_reason = None;
    let mut out = Vec::new();
    tracker.snapshot(&run, Some(&listing(2, &["r2", "r3"])), &mut out);
    assert_eq!(
        out,
        vec![
            TaskEvent::Status {
                task: task(),
                status: TaskStatus::Running {
                    stage: Some("review".into())
                }
            },
            sub_agents(2),
        ]
    );
    // The same count again says nothing; a listing cut short by its page
    // still counts the runs past it.
    out.clear();
    tracker.snapshot(&run, Some(&listing(2, &["r2", "r3"])), &mut out);
    tracker.snapshot(&run, Some(&listing(5, &["r3"])), &mut out);
    assert_eq!(out, vec![sub_agents(5)]);
    // A run the re-read listed is below the task's: its end is heard.
    out.clear();
    tracker.frame(&completed("r3"), &mut out);
    assert_eq!(out, vec![sub_agents(4)]);
    // A read without the listing leaves the count as it is.
    out.clear();
    tracker.snapshot(&run, None, &mut out);
    assert_eq!(out, Vec::new());
}

/// A `submit_output` call's two frames, its arguments then its result.
fn submission(tool: &str, arguments: serde_json::Value, ok: bool) -> [Frame; 2] {
    [
        Frame::ToolCallStartedEvent {
            run_id: "r1".into(),
            tool: tool.into(),
            arguments,
        },
        Frame::ToolCallFinishedEvent {
            run_id: "r1".into(),
            tool: tool.into(),
            ok,
            summary: "[error] the final output is not valid json".into(),
        },
    ]
}

/// The refusals a tracker of task `r1` reports of `frames`, and no other
/// event.
fn refusals_of(frames: &[Frame]) -> Vec<TaskEvent> {
    let mut tracker = Tracker::new(task(), "r1".into());
    feed(&mut tracker, frames)
        .into_iter()
        .filter(|event| matches!(event, TaskEvent::SubmissionRefused { .. }))
        .collect()
}

#[test]
fn a_refused_submission_is_reported_by_its_argument_names_alone() {
    let prose = "SECRET prose that must not be recorded";
    let arguments = json!({ "content": prose, "files": [], "caveats": [], "blocked": null });
    let reported = refusals_of(&submission("submit_output", arguments, false));
    assert_eq!(
        reported,
        vec![TaskEvent::SubmissionRefused {
            task: task(),
            keys: ["blocked", "caveats", "content", "files"]
                .map(String::from)
                .to_vec(),
        }]
    );
    assert!(!format!("{reported:?}").contains("SECRET"));
}

#[test]
fn only_a_refused_submission_is_reported() {
    let accepted = submission("submit_output", json!({ "content": "{}" }), true);
    assert_eq!(refusals_of(&accepted), Vec::new());
    let other = submission("shell", json!({ "command": "ls" }), false);
    assert_eq!(refusals_of(&other), Vec::new());
    // Arguments that are not an object name nothing.
    assert_eq!(
        refusals_of(&submission("submit_output", json!("text"), false)),
        vec![TaskEvent::SubmissionRefused {
            task: task(),
            keys: Vec::new()
        }]
    );
}

fn worker_spawn(run: &str, parent: &str) -> Frame {
    Frame::RunSpawnedEvent {
        run_id: run.into(),
        parent_id: Some(parent.into()),
        blueprint_name: "write_panel".into(),
        at: None,
        run: None,
    }
}

fn settled(run: &str, id: &str) -> Frame {
    Frame::InteractionSettledEvent {
        run_id: run.into(),
        settled: crate::ops::Settled { id: id.into() },
    }
}

#[test]
fn a_sub_agent_s_question_reaches_the_task_naming_who_asked_and_goes_once_settled() {
    let mut tracker = Tracker::new(task(), "r1".into());
    feed(&mut tracker, &[worker_spawn("r2", "r1")]);
    let child_ask = Ask {
        id: "r2-approve-1".into(),
        ..ask(AskKind::ToolApproval)
    };
    let asked = Frame::InteractionOpenedEvent {
        run_id: "r2".into(),
        interaction: Some(child_ask.clone()),
    };
    // Asked twice (a replay): reported once.
    let out = feed(&mut tracker, &[asked.clone(), asked]);
    let shown = Ask {
        prompt: "Sub-agent write_panel asks: May I?".into(),
        ..child_ask
    };
    assert_eq!(
        out,
        vec![TaskEvent::NeedsInput {
            task: task(),
            interaction: interaction(&shown),
        }]
    );
    // The answer goes to the worker's run, not the task's.
    assert_eq!(tracker.askers().get("r2-approve-1").as_deref(), Some("r2"));
    assert_eq!(tracker.askers().get("i1"), None);
    // Settled (twice, and an unknown one): the prompt goes once.
    let out = feed(
        &mut tracker,
        &[
            settled("r2", "r2-approve-1"),
            settled("r2", "r2-approve-1"),
            settled("r2", "never-asked"),
        ],
    );
    assert_eq!(
        out,
        vec![TaskEvent::InputSettled {
            task: task(),
            interaction: "r2-approve-1".into(),
        }]
    );
    assert_eq!(tracker.askers().get("r2-approve-1"), None);
    // A question this build cannot read says nothing for a worker.
    let unreadable = Frame::InteractionOpenedEvent {
        run_id: "r2".into(),
        interaction: None,
    };
    assert_eq!(feed(&mut tracker, &[unreadable]), Vec::new());
}

#[test]
fn a_question_of_a_run_outside_the_task_is_left_out() {
    let mut tracker = Tracker::new(task(), "r1".into());
    let asked = Frame::InteractionOpenedEvent {
        run_id: "x9".into(),
        interaction: Some(ask(AskKind::ToolApproval)),
    };
    assert_eq!(
        feed(&mut tracker, &[asked, settled("x9", "i1")]),
        Vec::new()
    );
}

#[test]
fn the_task_s_own_settled_question_goes_and_is_never_asked_again() {
    let mut tracker = Tracker::new(task(), "r1".into());
    let asked = Frame::InteractionOpenedEvent {
        run_id: "r1".into(),
        interaction: Some(ask(AskKind::ToolApproval)),
    };
    let out = feed(&mut tracker, &[asked.clone(), settled("r1", "i1"), asked]);
    assert_eq!(
        out,
        vec![
            TaskEvent::NeedsInput {
                task: task(),
                interaction: interaction(&ask(AskKind::ToolApproval)),
            },
            TaskEvent::InputSettled {
                task: task(),
                interaction: "i1".into(),
            },
        ]
    );
}

fn reading_stage(stage: &str) -> RunState {
    RunState {
        current_stage: Some(StageName { name: stage.into() }),
        ..record(RunStatus::Running)
    }
}

#[test]
fn a_re_read_that_lags_a_stage_change_never_replays_the_stage_before_it() {
    let mut tracker = Tracker::new(task(), "r1".into());
    let mut out = Vec::new();
    let moved = |from: &str, to: &str| Frame::StageTransitionedEvent {
        run_id: "r1".into(),
        from: from.into(),
        to: to.into(),
    };
    let running = |stage: &str| TaskEvent::Status {
        task: task(),
        status: TaskStatus::Running {
            stage: Some(stage.into()),
        },
    };
    assert_eq!(
        tracker.frame(&moved("plan", "discover"), &mut out),
        Next::Reread
    );
    assert_eq!(
        tracker.frame(&moved("discover", "plan"), &mut out),
        Next::Reread
    );
    // The re-read the change asked for still names the stage before it.
    tracker.snapshot(&reading_stage("discover"), None, &mut out);
    let statuses: Vec<&TaskEvent> = out
        .iter()
        .filter(|event| matches!(event, TaskEvent::Status { .. }))
        .collect();
    assert_eq!(statuses, [&running("discover"), &running("plan")]);
    // Once frames may have been missed, the read says the stage.
    out.clear();
    let dropped = Frame::EventsDroppedEvent { count: 1 };
    assert_eq!(tracker.frame(&dropped, &mut out), Next::Reread);
    tracker.snapshot(&reading_stage("write"), None, &mut out);
    assert_eq!(out, [running("write")]);
    // And a status frame's stage is a frame's too.
    out.clear();
    let status = status_frame("r1", RunStatus::Running, "summary");
    assert_eq!(tracker.frame(&status, &mut out), Next::Continue);
    tracker.snapshot(&reading_stage("write"), None, &mut out);
    assert_eq!(out, [running("summary")]);
    // A lost stream forgets it.
    out.clear();
    tracker.set_stream_lost(true);
    tracker.set_stream_lost(false);
    tracker.snapshot(&reading_stage("write"), None, &mut out);
    assert_eq!(out, [running("write")]);
}

#[test]
fn a_framed_stage_stands_in_for_one_read_and_never_past_a_reconnect() {
    let mut tracker = Tracker::new(task(), "r1".into());
    let mut out = Vec::new();
    let moved = |to: &str| Frame::StageTransitionedEvent {
        run_id: "r1".into(),
        from: "plan".into(),
        to: to.into(),
    };
    let running = |stage: &str| TaskEvent::Status {
        task: task(),
        status: TaskStatus::Running {
            stage: Some(stage.into()),
        },
    };
    tracker.frame(&moved("write"), &mut out);
    // The read the change asked for lags it; the one after is newer.
    tracker.snapshot(&reading_stage("plan"), None, &mut out);
    tracker.snapshot(&reading_stage("review"), None, &mut out);
    let statuses: Vec<&TaskEvent> = out
        .iter()
        .filter(|event| matches!(event, TaskEvent::Status { .. }))
        .collect();
    assert_eq!(statuses, [&running("write"), &running("review")]);
    // plan -> write, then the socket drops once: the read after the
    // reconnect is newer than the frame, and says where the run got to.
    out.clear();
    tracker.frame(&moved("write"), &mut out);
    tracker.reconnected();
    tracker.snapshot(&reading_stage("summary"), None, &mut out);
    assert_eq!(out.last(), Some(&running("summary")), "{out:?}");
    // A frame naming no stage names none for the read.
    out.clear();
    tracker.frame(&moved(""), &mut out);
    tracker.snapshot(&reading_stage("check"), None, &mut out);
    assert_eq!(out.last(), Some(&running("check")), "{out:?}");
}

#[test]
fn a_sub_agent_s_request_is_learned_from_a_read_when_no_frame_told_of_it() {
    let mut tracker = Tracker::new(task(), "r1".into());
    let mut out = Vec::new();
    let child_ask = Ask {
        id: "r9-approve-1".into(),
        ..ask(AskKind::ToolApproval)
    };
    // Polling, or a watcher started again: the worker's spawn was never
    // heard, and its question is only in the read.
    let below = Below {
        total: 1,
        results: vec![crate::ops::RunId {
            id: "r9".into(),
            open_interaction: Some(child_ask.clone()),
        }],
    };
    let mut quiet = record(RunStatus::Running);
    quiet.open_interaction = None;
    tracker.snapshot(&quiet, Some(&below), &mut out);
    let shown = Ask {
        prompt: "Sub-agent r9 asks: May I?".into(),
        ..child_ask
    };
    let needs = TaskEvent::NeedsInput {
        task: task(),
        interaction: interaction(&shown),
    };
    assert!(out.contains(&needs), "{out:?}");
    assert_eq!(tracker.askers().get("r9-approve-1").as_deref(), Some("r9"));
    // Read again: not asked twice; settled, never raised again.
    out.clear();
    tracker.snapshot(&quiet, Some(&below), &mut out);
    assert!(!out.contains(&needs), "{out:?}");
    feed(&mut tracker, &[settled("r9", "r9-approve-1")]);
    out.clear();
    tracker.snapshot(&quiet, Some(&below), &mut out);
    assert!(!out.contains(&needs), "{out:?}");
    assert_eq!(tracker.askers().get("r9-approve-1"), None);
}
