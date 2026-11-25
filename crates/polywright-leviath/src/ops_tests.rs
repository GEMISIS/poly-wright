//! Every document is validated against Leviath's committed SDL, and every
//! answer shape is read from a realistic answer.

use apollo_compiler::{ExecutableDocument, Schema};
use serde_json::json;

use super::*;
use crate::catalog_ops::{self, VALIDATE as VALIDATE_SPAWN};

/// Leviath's SDL, copied from `../leviath/docs/schema/leviath.graphql`.
const SDL: &str = include_str!("../tests/fixtures/leviath.graphql");

#[test]
fn every_document_is_valid_against_leviath_s_schema() {
    let schema = Schema::parse_and_validate(SDL, "leviath.graphql").expect("the SDL is valid");
    for (name, document) in [
        ("probe", PROBE),
        ("spawn", SPAWN),
        ("run", RUN),
        ("result", RESULT),
        ("cancel", CANCEL),
        ("answer", ANSWER),
        ("events", EVENTS),
        ("validate", VALIDATE_SPAWN),
        ("models", catalog_ops::MODELS),
        ("catalog", catalog_ops::CATALOG),
        ("config", catalog_ops::CONFIG),
        ("update config", catalog_ops::UPDATE_CONFIG),
        ("upsert script", catalog_ops::UPSERT_SCRIPT),
        ("delete script", catalog_ops::DELETE_SCRIPT),
        ("refresh", catalog_ops::REFRESH),
        ("sign in", catalog_ops::SIGN_IN),
        ("provider", catalog_ops::PROVIDER),
        ("sign out", crate::sign_ins::SIGN_OUT),
        ("provider states", crate::sign_ins::PROVIDERS),
        ("bundled tools", catalog_ops::BUNDLED_TOOLS),
        ("install tool", catalog_ops::INSTALL_TOOL),
        ("mcp servers", catalog_ops::MCP_SERVERS),
        ("mime rows", catalog_ops::MIME_ROWS),
        ("upsert mime row", catalog_ops::UPSERT_MIME_ROW),
        ("workers", crate::workers::WORKERS),
        ("run outputs", crate::outputs::RUN_OUTPUTS),
        ("child outputs", crate::outputs::CHILD_OUTPUTS),
        ("blueprints", crate::blueprints::BLUEPRINTS),
        ("create blueprint", crate::blueprints::CREATE_BLUEPRINT),
        ("update blueprint", crate::blueprints::UPDATE_BLUEPRINT),
        ("installed agents", crate::blueprint_agents::AGENTS),
        (
            "delete blueprint",
            crate::blueprint_agents::DELETE_BLUEPRINT,
        ),
        ("region", crate::inspect::REGION),
        ("stage times", crate::inspect::STAGE_TIMES),
        ("answered by", crate::inspect::ANSWERED_BY),
        ("last try", crate::inspect::LAST_TRY),
        ("send message", crate::messages::SEND),
        ("continue run", crate::messages::CONTINUE),
        ("run status", crate::messages::STATUS),
        ("progress", crate::messages::PROGRESS),
        ("tree", crate::agents::TREE),
        ("agent detail", crate::agents::DETAIL),
        ("placements", crate::agent_reads::PLACEMENTS),
        ("last tools", crate::agent_reads::LAST_TOOLS),
        ("admin probe", crate::admin::ADMIN_PROBE),
    ] {
        if let Err(errors) = ExecutableDocument::parse_and_validate(&schema, document, name) {
            panic!("{name} does not match Leviath's schema:\n{errors}");
        }
    }
}

#[test]
fn leviath_s_schema_has_every_required_field_and_none_retired() {
    let schema = Schema::parse_and_validate(SDL, "leviath.graphql").expect("the SDL is valid");
    let has = |ty: &str, field: &str| {
        schema
            .get_object(ty)
            .is_some_and(|object| object.fields.contains_key(field))
    };
    for (ty, field) in REQUIRED_FIELDS {
        assert!(has(ty, field), "{ty}.{field} is required");
    }
    for (ty, field, _) in RETIRED_FIELDS {
        assert!(schema.get_object(ty).is_some(), "{ty} is served");
        assert!(!has(ty, field), "{ty}.{field} is retired");
    }
}

#[test]
fn the_result_reads_the_parts_in_the_region_polywright_routes_media_to() {
    let made = format!(
        "regions: {{ has: \"{}\" }}",
        polywright_core::task::MADE_REGION
    );
    assert!(RESULT.contains(&made), "{RESULT}");
}

#[test]
fn the_event_types_and_capabilities_are_the_schema_s_words() {
    // A Windows checkout may end the fixture's lines with CRLF.
    let sdl = SDL.replace("\r\n", "\n");
    for word in EVENT_TYPES {
        assert!(sdl.contains(&format!("\t{word}\n")), "{word}");
    }
    assert!(sdl.contains("enum RunEventType"));
    assert_eq!(CAP_GRAPHQL, "graphql");
    assert_eq!(CAP_SUBSCRIPTIONS, "graphql.subscriptions");
}

#[test]
fn run_statuses_read_with_an_unknown_fallback() {
    let read = |s: &str| serde_json::from_value::<RunStatus>(json!(s)).expect("status");
    assert_eq!(read("WAITING_INPUT"), RunStatus::WaitingInput);
    assert_eq!(read("COMPLETE_INTERACTIVE"), RunStatus::CompleteInteractive);
    assert_eq!(read("UNKNOWN"), RunStatus::Unknown);
    assert_eq!(read("SOMETHING_NEW"), RunStatus::Unknown);
    for (status, terminal) in [
        (RunStatus::Starting, false),
        (RunStatus::Running, false),
        (RunStatus::WaitingInput, false),
        (RunStatus::Paused, false),
        (RunStatus::Unknown, false),
        (RunStatus::Complete, true),
        (RunStatus::CompleteInteractive, true),
        (RunStatus::Error, true),
        (RunStatus::Cancelled, true),
    ] {
        assert_eq!(status.is_terminal(), terminal, "{status:?}");
    }
}

#[test]
fn a_run_record_reads() {
    let run: RunData = serde_json::from_value(json!({ "run": {
        "id": "r1", "status": "WAITING_INPUT", "error": null, "title": "Fix it",
        "currentStage": { "name": "implement" },
        "waitReason": { "reason": "TOOL_APPROVAL", "remedy": null, "needsAPerson": true },
        "openInteraction": {
            "id": "i1", "kind": "TOOL_APPROVAL", "prompt": "Run shell?", "options": [],
            "toolName": "shell",
            "toolCall": { "toolName": "shell", "rawArguments": { "command": "npm test" } },
        },
    } }))
    .expect("run");
    // An answer without the runs below reads as not knowing them.
    assert_eq!(run.below, None);
    let run = run.run.expect("some");
    // Without `acceptsMessages`, whether it takes messages is not known.
    assert_eq!(run.accepts_messages, None);
    assert_eq!(run.current_stage.expect("stage").name, "implement");
    assert!(run.wait_reason.expect("wait").needs_a_person);
    let ask = run.open_interaction.expect("ask");
    assert_eq!(ask.kind, AskKind::ToolApproval);
    assert_eq!(
        ask.tool_call.expect("call").raw_arguments,
        json!({ "command": "npm test" })
    );
    let kind = |s: &str| serde_json::from_value::<AskKind>(json!(s)).expect("kind");
    assert_eq!(kind("EDIT_TEXT"), AskKind::EditText);
    assert_eq!(kind("DRAWING"), AskKind::Unknown);
}

#[test]
fn the_runs_below_a_run_read_with_it() {
    let read: RunData = serde_json::from_value(json!({
        "run": null,
        "below": { "total": 3, "results": [{ "id": "r2" }, { "id": "r3" }] },
    }))
    .expect("read");
    assert_eq!(read.run, None);
    assert_eq!(
        read.below,
        Some(Below {
            total: 3,
            results: vec![
                RunId {
                    id: "r2".into(),
                    open_interaction: None
                },
                RunId {
                    id: "r3".into(),
                    open_interaction: None
                }
            ],
        })
    );
}

#[test]
fn spawn_answers_read_both_ways() {
    let ok: SpawnData = serde_json::from_value(json!({ "spawnRun": {
        "__typename": "SpawnedOutput", "runId": "r1",
        "warnings": [{ "path": "", "code": "MAY_NEVER_FINISH", "message": "m", "hint": null }],
        "run": null,
    } }))
    .expect("spawned");
    assert_eq!(
        ok.spawn_run,
        SpawnOutcome::SpawnedOutput {
            run_id: "r1".into(),
            warnings: vec![Issue {
                path: String::new(),
                code: "MAY_NEVER_FINISH".into(),
                message: "m".into(),
                hint: None,
            }],
            run: None,
        }
    );
    let refused: SpawnData = serde_json::from_value(json!({ "spawnRun": {
        "__typename": "SpawnRejectedOutput",
        "issues": [{ "path": "inputs.extra", "code": "UNKNOWN", "message": "no such input", "hint": "known: task" }],
    } }))
    .expect("refused");
    let SpawnOutcome::SpawnRejectedOutput { issues } = refused.spawn_run else {
        unreachable!("a refusal")
    };
    assert_eq!(
        issues[0].describe(),
        "inputs.extra: no such input (known: task)"
    );
    let bare = Issue {
        path: String::new(),
        code: "X".into(),
        message: "m".into(),
        hint: None,
    };
    assert_eq!(bare.describe(), "m");
}

#[test]
fn frames_read_by_their_typename() {
    let read = |v: serde_json::Value| -> Frame {
        serde_json::from_value::<EventData>(json!({ "runEvents": v }))
            .expect("frame")
            .run_events
    };
    assert_eq!(
        read(json!({ "__typename": "SubscriptionOpenedEvent", "seq": 3, "serverInstance": "s" })),
        Frame::SubscriptionOpenedEvent {
            seq: 3,
            server_instance: "s".into(),
        }
    );
    assert_eq!(
        read(json!({
            "__typename": "RunSpawnedEvent", "runId": "r2", "parentId": "r1",
            "blueprintName": "coder", "at": 1_700_000_000u64,
            "run": { "spec": { "placement": { "workItem": "docs" } } },
        })),
        Frame::RunSpawnedEvent {
            run_id: "r2".into(),
            parent_id: Some("r1".into()),
            blueprint_name: "coder".into(),
            at: Some(1_700_000_000),
            run: Some(Specced {
                spec: Some(Spec {
                    placement: Placement {
                        work_item: Some("docs".into()),
                    },
                }),
            }),
        }
    );
    assert_eq!(
        read(json!({ "__typename": "RunSpawnedEvent", "runId": "r1", "parentId": null })),
        Frame::RunSpawnedEvent {
            run_id: "r1".into(),
            parent_id: None,
            blueprint_name: String::new(),
            at: None,
            run: None,
        }
    );
    assert_eq!(
        read(
            json!({ "__typename": "RunStatusChangedEvent", "runId": "r", "status": "RUNNING", "stage": "plan", "waitReason": null })
        ),
        Frame::RunStatusChangedEvent {
            run_id: "r".into(),
            status: RunStatus::Running,
            stage: "plan".into(),
            wait_reason: None,
            title: None,
        }
    );
    assert_eq!(
        read(
            json!({ "__typename": "DaemonLinkChangedEvent", "connected": false, "restarted": false, "restartAdvised": null })
        ),
        Frame::DaemonLinkChangedEvent {
            connected: false,
            restarted: false,
            restart_advised: None
        }
    );
    assert_eq!(
        read(json!({ "__typename": "LogLineWrittenEvent", "runId": "r", "line": "x" })),
        Frame::Other
    );
}

#[test]
fn a_spec_says_the_work_item_a_worker_runs_and_a_frame_its_number() {
    let read = |v: serde_json::Value| serde_json::from_value::<Specced>(v).expect("spec");
    let worker = read(json!({ "spec": { "placement": { "workItem": "build" } } }));
    assert_eq!(worker.work_item(), Some("build"));
    for other in [
        json!({ "spec": { "placement": { "workItem": "" } } }),
        json!({ "spec": { "placement": {} } }),
        json!({ "spec": null }),
        json!({}),
    ] {
        assert_eq!(read(other.clone()).work_item(), None, "{other}");
    }
    assert_eq!(
        frame_seq(&json!({ "runEvents": { "__typename": "X", "seq": 9 } })),
        Some(9)
    );
    assert_eq!(
        frame_seq(&json!({ "runEvents": { "__typename": "X" } })),
        None
    );
    assert_eq!(frame_seq(&json!({})), None);
    let cost: Cost = serde_json::from_value(json!({
        "costUsd": null, "costPricedUsd": "0.5", "unknownCalls": 2,
    }))
    .expect("cost");
    assert_eq!(
        (cost.cost_priced_usd.as_deref(), cost.unknown_calls),
        (Some("0.5"), 2)
    );
    assert!(cost.is_unknown());
    // Either the missing total or a count of unknown calls says so.
    let read = |value| serde_json::from_value::<Cost>(value).expect("cost");
    assert!(read(json!({ "costUsd": "0.5", "unknownCalls": 1 })).is_unknown());
    assert!(read(json!({ "costUsd": null })).is_unknown());
    // A call still in flight leaves the cost whole so far, not unknown.
    assert!(!read(json!({ "costUsd": "0.5", "unknownCalls": 0, "callsInFlight": 2 })).is_unknown());
}

#[test]
fn probe_answer_and_result_shapes_read() {
    let probe: ProbeData = serde_json::from_value(json!({
        "config": { "server": { "apiVersion": "0.6.4", "capabilities": ["graphql"] } },
        "daemon": { "reachable": true, "version": "0.6.4", "build": "abc", "restartAdvised": null },
    }))
    .expect("probe");
    assert_eq!(probe.config.server.api_version, "0.6.4");
    let answered: AnswerData = serde_json::from_value(
        json!({ "answerInteraction": { "interactionId": "i", "outcome": "ACCEPTED" } }),
    )
    .expect("answer");
    assert_eq!(answered.answer_interaction.outcome, "ACCEPTED");
    let result: ResultData = serde_json::from_value(json!({ "run": {
        "id": "r", "status": "COMPLETE", "error": null,
        "finalOutput": { "content": "done" },
        "artifacts": { "results": [
            { "name": "a", "path": "out/a.md" },
            { "name": "frame", "path": "image-1.png", "mimeType": "image/png", "sha256": "ab", "size": 9 },
        ] },
        "cost": { "costUsd": null },
    } }))
    .expect("result");
    let result = result.run.expect("run");
    let artifacts = &result.artifacts.results;
    assert_eq!(
        (artifacts[0].mime_type.as_str(), artifacts[0].size),
        ("", None)
    );
    assert_eq!(
        artifacts[1],
        Artifact {
            name: "frame".into(),
            path: "image-1.png".into(),
            mime_type: "image/png".into(),
            sha256: Some("ab".into()),
            size: Some(9),
        }
    );
    assert_eq!(result.final_output.expect("output").content, "done");
    assert_eq!(result.cost.cost_usd, None);
}

#[test]
fn the_events_subscription_asks_for_a_tool_call_s_arguments() {
    assert!(EVENTS.contains("... on ToolCallStartedEvent { runId tool arguments }"));
    let frame: Frame = serde_json::from_value(json!({
        "__typename": "ToolCallStartedEvent",
        "runId": "r1",
        "tool": "submit_output",
        "arguments": { "content": "prose", "files": [] },
    }))
    .expect("a frame");
    assert!(matches!(
        frame,
        Frame::ToolCallStartedEvent { arguments, .. } if arguments["content"] == "prose"
    ));
}
