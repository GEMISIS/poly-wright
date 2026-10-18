//! The framer and the turn assembler, driven as pure functions. The event
//! shapes follow Meta's Responses reference and Leviath's captures.

use std::sync::{Arc, Mutex};

use super::*;

/// A sink that records every event.
fn recorder() -> (TurnSink, Arc<Mutex<Vec<TurnEvent>>>) {
    let events = Arc::new(Mutex::new(Vec::new()));
    let seen = Arc::clone(&events);
    let sink: TurnSink = Arc::new(move |event| seen.lock().unwrap().push(event));
    (sink, events)
}

/// Feed `events` (as JSON) through a fresh turn, returning how the last one
/// left it and everything streamed.
fn run(events: &[Value]) -> (Result<Progress, ReasonerError>, Vec<TurnEvent>, Turn) {
    let (sink, seen) = recorder();
    let mut turn = Turn::default();
    let mut last = Ok(Progress::Continue);
    for event in events {
        last = turn.apply(&event.to_string(), &sink);
    }
    let seen = seen.lock().unwrap().clone();
    (last, seen, turn)
}

fn completed(input: u64, output: u64) -> Value {
    json!({
        "type": "response.completed",
        "response": { "status": "completed", "output": [],
            "usage": { "input_tokens": input, "output_tokens": output,
                "input_tokens_details": { "cached_tokens": 0 },
                "output_tokens_details": { "reasoning_tokens": 3 } } },
    })
}

fn reasoning_item() -> Value {
    json!({
        "id": "rs_1",
        "type": "reasoning",
        "encrypted_content": "sealed-thought",
        "summary": [{ "type": "summary_text", "text": "Thinking" }],
    })
}

#[test]
fn events_are_cut_at_blank_lines_whatever_the_line_ending() {
    let mut sse = SseBuffer::default();
    sse.push(b"event: response.created\ndata: {\"a\":1}\n\nda");
    assert_eq!(sse.next_event().as_deref(), Some("{\"a\":1}"));
    assert_eq!(sse.next_event(), None, "the next event is still arriving");
    sse.push(b"ta:no-space\r\n\r\n: keepalive\n\n");
    assert_eq!(sse.next_event().as_deref(), Some("no-space"));
    assert_eq!(
        sse.next_event().as_deref(),
        Some(""),
        "a comment carries no data"
    );
    assert_eq!(sse.next_event(), None);
}

#[test]
fn several_data_lines_are_one_payload_and_split_characters_survive() {
    let mut sse = SseBuffer::default();
    let text = "data: caf\u{e9}\ndata: two\n\n".as_bytes();
    // Split inside the two-byte character.
    let (head, tail) = text.split_at(9);
    sse.push(head);
    assert_eq!(sse.next_event(), None);
    sse.push(tail);
    assert_eq!(sse.next_event().as_deref(), Some("caf\u{e9}\ntwo"));
}

#[test]
fn a_text_only_turn_streams_its_text_and_keeps_its_reasoning_verbatim() {
    let (last, seen, _) = run(&[
        json!({ "type": "response.created", "response": {} }),
        json!({ "type": "response.output_item.added", "output_index": 0,
            "item": { "id": "rs_1", "type": "reasoning", "summary": [] } }),
        json!({ "type": "response.reasoning_summary_text.delta", "output_index": 0,
            "summary_index": 0, "delta": "Thinking" }),
        json!({ "type": "response.output_item.done", "output_index": 0, "item": reasoning_item() }),
        json!({ "type": "response.output_item.added", "output_index": 1,
            "item": { "id": "msg_1", "type": "message", "role": "assistant", "content": [] } }),
        json!({ "type": "response.output_text.delta", "output_index": 1, "delta": "Hel" }),
        json!({ "type": "response.output_text.delta", "output_index": 1, "delta": "lo" }),
        json!({ "type": "response.output_text.done", "output_index": 1, "text": "Hello" }),
        json!({ "type": "response.output_item.done", "output_index": 1, "item": {
            "id": "msg_1", "type": "message", "role": "assistant", "status": "completed",
            "content": [{ "type": "output_text", "text": "Hello", "annotations": [] }] } }),
        completed(120, 9),
    ]);
    assert_eq!(
        seen,
        vec![
            TurnEvent::ThinkingDelta("Thinking".to_string()),
            TurnEvent::TextDelta("Hel".to_string()),
            TurnEvent::TextDelta("lo".to_string()),
        ]
    );
    assert_eq!(
        last,
        Ok(Progress::Finished(TurnOutcome {
            items: vec![
                TurnItem::Opaque {
                    item: reasoning_item()
                },
                TurnItem::Agent {
                    text: "Hello".to_string()
                },
            ],
            stop: StopReason::EndTurn,
            usage: Usage {
                input_tokens: 120,
                output_tokens: 9
            },
        }))
    );
}

#[test]
fn a_tool_call_turn_announces_the_call_and_parses_its_arguments() {
    let call = |index: u64, id: &str, args: &str| {
        json!({ "type": "response.output_item.done", "output_index": index, "item": {
            "id": format!("fc_{index}"), "type": "function_call", "status": "completed",
            "call_id": id, "name": "read_file", "arguments": args } })
    };
    let (last, seen, _) = run(&[
        json!({ "type": "response.output_item.added", "output_index": 0, "item": {
            "id": "fc_0", "type": "function_call", "status": "in_progress",
            "call_id": "call_a", "name": "read_file", "arguments": "" } }),
        json!({ "type": "response.function_call_arguments.delta", "output_index": 0,
            "item_id": "fc_0", "delta": "{\"path\":" }),
        json!({ "type": "response.function_call_arguments.done", "output_index": 0,
            "item_id": "fc_0", "name": "read_file", "arguments": "{\"path\":\"a\"}" }),
        // Finished out of order: the outcome is still in output order.
        call(2, "call_c", "not json"),
        call(1, "call_b", " "),
        call(0, "call_a", "{\"path\":\"a\"}"),
        completed(10, 4),
    ]);
    assert_eq!(
        seen,
        vec![TurnEvent::ToolCallStarted {
            id: "call_a".to_string(),
            name: "read_file".to_string(),
        }]
    );
    let tool = |id: &str, arguments: Value| TurnItem::ToolCall {
        id: id.to_string(),
        name: "read_file".to_string(),
        arguments,
    };
    assert_eq!(
        last,
        Ok(Progress::Finished(TurnOutcome {
            items: vec![
                tool("call_a", json!({ "path": "a" })),
                tool("call_b", json!({})),
                tool("call_c", json!("not json")),
            ],
            stop: StopReason::ToolUse,
            usage: Usage {
                input_tokens: 10,
                output_tokens: 4
            },
        }))
    );
}

#[test]
fn a_refusal_is_streamed_kept_and_reported() {
    let (last, seen, _) = run(&[
        json!({ "type": "response.refusal.delta", "output_index": 0, "delta": "No." }),
        json!({ "type": "response.output_item.done", "output_index": 0, "item": {
            "type": "message", "role": "assistant",
            "content": [{ "type": "refusal", "refusal": "No." }, { "type": "other" }] } }),
        json!({ "type": "response.completed", "response": {} }),
    ]);
    assert_eq!(seen, vec![TurnEvent::TextDelta("No.".to_string())]);
    assert_eq!(
        last,
        Ok(Progress::Finished(TurnOutcome {
            items: vec![TurnItem::Agent {
                text: "No.".to_string()
            }],
            stop: StopReason::Refusal,
            usage: Usage::default(),
        }))
    );
}

#[test]
fn a_message_without_content_keeps_what_was_streamed_and_an_empty_one_is_dropped() {
    let (last, _, _) = run(&[
        json!({ "type": "response.output_text.delta", "output_index": 0, "delta": "streamed" }),
        json!({ "type": "response.output_item.done", "output_index": 0,
            "item": { "type": "message", "role": "assistant" } }),
        json!({ "type": "response.output_item.done", "output_index": 1,
            "item": { "type": "message", "role": "assistant", "content": [] } }),
        // Nothing this client asked for, and an event with no item at all.
        json!({ "type": "response.output_item.done", "output_index": 2,
            "item": { "type": "web_search_call" } }),
        json!({ "type": "response.output_item.done" }),
        json!({ "type": "something.new" }),
        completed(1, 1),
    ]);
    assert_eq!(
        last,
        Ok(Progress::Finished(TurnOutcome {
            items: vec![TurnItem::Agent {
                text: "streamed".to_string()
            }],
            stop: StopReason::EndTurn,
            usage: Usage {
                input_tokens: 1,
                output_tokens: 1
            },
        }))
    );
}

#[test]
fn an_incomplete_response_says_why_it_stopped() {
    let incomplete = |reason: &str| {
        json!({ "type": "response.incomplete", "response": {
            "status": "incomplete", "incomplete_details": { "reason": reason },
            "usage": { "input_tokens": 5, "output_tokens": 16 } } })
    };
    for (reason, stop) in [
        ("max_output_tokens", StopReason::MaxTokens),
        ("content_filter", StopReason::Refusal),
    ] {
        let (last, _, _) = run(&[incomplete(reason)]);
        assert_eq!(
            last,
            Ok(Progress::Finished(TurnOutcome {
                items: Vec::new(),
                stop,
                usage: Usage {
                    input_tokens: 5,
                    output_tokens: 16
                },
            })),
            "{reason}"
        );
    }
}

#[test]
fn failure_events_become_errors_with_the_providers_message() {
    let cases = [
        (
            json!({ "type": "error", "code": "rate_limit_exceeded", "message": "slow down" }),
            ReasonerError::RateLimited("the model reported an error: slow down".to_string()),
        ),
        (
            json!({ "type": "error", "code": "server_shutting_down", "message": "retry" }),
            ReasonerError::Transport("the model reported an error: retry".to_string()),
        ),
        (
            json!({ "type": "response.failed", "response": {
                "status": "failed", "error": { "code": "server_error", "message": "boom" } } }),
            ReasonerError::Protocol("the model reported an error: boom".to_string()),
        ),
        (
            json!({ "type": "error", "error": { "message": "nested" } }),
            ReasonerError::Protocol("the model reported an error: nested".to_string()),
        ),
        (
            json!({ "type": "response.failed", "response": {} }),
            ReasonerError::Protocol(
                "the model reported an error: the response failed without saying why".to_string(),
            ),
        ),
    ];
    for (event, expected) in cases {
        let (last, _, _) = run(&[event]);
        assert_eq!(last, Err(expected));
    }
}

#[test]
fn keepalives_and_the_done_marker_are_skipped_but_garbage_is_an_error() {
    let (sink, _) = recorder();
    let mut turn = Turn::default();
    assert_eq!(turn.apply("", &sink), Ok(Progress::Continue));
    assert_eq!(turn.apply(" [DONE] ", &sink), Ok(Progress::Continue));
    assert_eq!(
        turn.apply("{\"type\": \"response.output_text.delta\"", &sink),
        Err(ReasonerError::Protocol(
            "the model sent an event that is not JSON (EOF while parsing an object at line 1 \
             column 37): {\"type\": \"response.output_text.delta\""
                .to_string()
        ))
    );
}

#[test]
fn a_cancelled_turn_keeps_what_finished_and_the_text_so_far() {
    let (_, _, turn) = run(&[
        json!({ "type": "response.output_item.done", "output_index": 0, "item": reasoning_item() }),
        json!({ "type": "response.output_text.delta", "output_index": 1, "delta": "Half a rep" }),
        json!({ "type": "response.output_text.delta", "output_index": 2, "delta": "" }),
    ]);
    assert_eq!(
        turn.cancelled(),
        TurnOutcome {
            items: vec![
                TurnItem::Opaque {
                    item: reasoning_item()
                },
                TurnItem::Agent {
                    text: "Half a rep".to_string()
                },
            ],
            stop: StopReason::Cancelled,
            usage: Usage::default(),
        }
    );
}

#[test]
fn a_cancelled_turn_drops_reasoning_that_nothing_followed() {
    let (_, _, turn) = run(&[
        json!({ "type": "response.output_item.done", "output_index": 0, "item": reasoning_item() }),
        json!({ "type": "response.output_item.done", "output_index": 1, "item": {
            "type": "function_call", "call_id": "call_a", "name": "list_dir", "arguments": "{}" } }),
        json!({ "type": "response.output_item.done", "output_index": 2, "item": reasoning_item() }),
    ]);
    assert_eq!(
        turn.cancelled(),
        TurnOutcome {
            items: vec![
                TurnItem::Opaque {
                    item: reasoning_item()
                },
                TurnItem::ToolCall {
                    id: "call_a".to_string(),
                    name: "list_dir".to_string(),
                    arguments: json!({}),
                },
            ],
            stop: StopReason::Cancelled,
            usage: Usage::default(),
        }
    );
}

#[test]
fn every_ending_keeps_the_text_so_far_and_never_ends_on_reasoning() {
    let reasoning = |index: u64| json!({ "type": "response.output_item.done", "output_index": index, "item": reasoning_item() });
    let delta = |index: u64, text: &str| json!({ "type": "response.output_text.delta", "output_index": index, "delta": text });
    let incomplete = json!({ "type": "response.incomplete", "response": {
        "status": "incomplete", "incomplete_details": { "reason": "max_output_tokens" },
        "usage": { "input_tokens": 5, "output_tokens": 8192 } } });
    let cut_short = Usage {
        input_tokens: 5,
        output_tokens: 8192,
    };
    let call = json!({ "type": "response.output_item.done", "output_index": 0, "item": {
        "type": "function_call", "call_id": "call_a", "name": "list_dir", "arguments": "{}" } });
    let cases = [
        (
            "cut short mid-reply: the text so far is the reply",
            vec![
                reasoning(0),
                delta(1, "Here is the start"),
                incomplete.clone(),
            ],
            TurnOutcome {
                items: vec![
                    TurnItem::Opaque {
                        item: reasoning_item(),
                    },
                    TurnItem::Agent {
                        text: "Here is the start".to_string(),
                    },
                ],
                stop: StopReason::MaxTokens,
                usage: cut_short,
            },
        ),
        (
            "cut short while reasoning: nothing is kept",
            vec![reasoning(0), incomplete],
            TurnOutcome {
                items: Vec::new(),
                stop: StopReason::MaxTokens,
                usage: cut_short,
            },
        ),
        (
            "completed with reasoning after the call",
            vec![call, reasoning(1), completed(3, 2)],
            TurnOutcome {
                items: vec![TurnItem::ToolCall {
                    id: "call_a".to_string(),
                    name: "list_dir".to_string(),
                    arguments: json!({}),
                }],
                stop: StopReason::ToolUse,
                usage: Usage {
                    input_tokens: 3,
                    output_tokens: 2,
                },
            },
        ),
        (
            "completed with text whose item never finished",
            vec![delta(0, "streamed"), reasoning(1), completed(3, 2)],
            TurnOutcome {
                items: vec![TurnItem::Agent {
                    text: "streamed".to_string(),
                }],
                stop: StopReason::EndTurn,
                usage: Usage {
                    input_tokens: 3,
                    output_tokens: 2,
                },
            },
        ),
    ];
    for (case, events, expected) in cases {
        let (last, _, _) = run(&events);
        assert_eq!(last, Ok(Progress::Finished(expected)), "{case}");
    }
}

#[test]
fn an_excerpt_is_trimmed_bounded_and_never_empty() {
    assert_eq!(excerpt("  "), "no details");
    assert_eq!(excerpt(" short "), "short");
    assert_eq!(excerpt(&"\u{e9}".repeat(400)).chars().count(), 300);
}
