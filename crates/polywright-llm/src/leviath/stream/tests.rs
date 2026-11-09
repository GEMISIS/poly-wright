//! Chunks into events and a finished turn.

use std::sync::{Arc, Mutex};

use serde_json::json;

use super::*;
use crate::leviath::fake::{
    FakeProvider, Script, call, chunk, finish, reply, sealed, text, thinking,
};

/// A sink that keeps what it is sent.
fn recording() -> (TurnSink, Arc<Mutex<Vec<TurnEvent>>>) {
    let events = Arc::new(Mutex::new(Vec::new()));
    let kept = Arc::clone(&events);
    let sink: TurnSink = Arc::new(move |event| kept.lock().unwrap().push(event));
    (sink, events)
}

/// `chunks` applied to a fresh turn.
fn applied(chunks: Vec<StreamChunk>) -> (Turn, Vec<TurnEvent>) {
    let (sink, events) = recording();
    let mut turn = Turn::default();
    for chunk in chunks {
        turn.apply(chunk, &sink);
    }
    let events = events.lock().unwrap().clone();
    (turn, events)
}

#[test]
fn text_streams_as_it_arrives_and_finishes_as_one_agent_item() {
    let (turn, events) = applied(vec![
        text("Hel"),
        chunk(),
        text("lo"),
        finish(FinishReason::Complete, 10, 5),
        finish(FinishReason::Stop, 3, 1),
    ]);
    assert!(turn.started());
    assert_eq!(
        events,
        [
            TurnEvent::TextDelta("Hel".to_string()),
            TurnEvent::TextDelta("lo".to_string()),
        ]
    );
    let outcome = turn.finished().unwrap();
    assert_eq!(
        outcome.items,
        [TurnItem::Agent {
            text: "Hello".to_string()
        }]
    );
    assert_eq!(outcome.stop, StopReason::EndTurn);
    // Every input count is input: fresh, cached and written, on each chunk.
    assert_eq!(outcome.usage.input_tokens, 13 + 3 + 3);
    assert_eq!(outcome.usage.output_tokens, 6);
}

#[test]
fn the_reasoning_summary_streams_and_the_blob_leads_the_items() {
    let (turn, events) = applied(vec![
        thinking("Looking"),
        thinking(""),
        sealed("blob-1"),
        text("Done"),
        finish(FinishReason::Complete, 1, 1),
    ]);
    assert_eq!(
        events,
        [
            TurnEvent::ThinkingDelta("Looking".to_string()),
            TurnEvent::TextDelta("Done".to_string()),
        ]
    );
    assert_eq!(
        turn.finished().unwrap().items,
        [
            TurnItem::Reasoning {
                blob: "blob-1".to_string()
            },
            TurnItem::Agent {
                text: "Done".to_string()
            },
        ]
    );
}

#[test]
fn a_blob_with_nothing_after_it_is_left_out() {
    let (turn, events) = applied(vec![sealed("blob"), finish(FinishReason::Complete, 1, 1)]);
    assert!(events.is_empty());
    assert!(!turn.started());
    let outcome = turn.finished().unwrap();
    assert!(outcome.items.is_empty());
    assert_eq!(outcome.stop, StopReason::EndTurn);
}

#[test]
fn tool_calls_are_assembled_from_their_fragments_and_announced_once() {
    let (turn, events) = applied(vec![
        text("Reading."),
        call(0, Some("call_a"), None, ""),
        call(0, None, Some("read_file"), "{\"pa"),
        call(1, Some("call_b"), Some("list"), ""),
        call(0, Some("ignored"), Some("ignored"), "th\": \"a\"}"),
        call(2, Some(""), Some("broken"), "{not json"),
        finish(FinishReason::ToolCall, 1, 1),
    ]);
    let ids: Vec<(String, String)> = events
        .iter()
        .filter_map(|event| match event {
            TurnEvent::ToolCallStarted { id, name } => Some((id.clone(), name.clone())),
            _ => None,
        })
        .collect();
    assert_eq!(ids[0], ("call_a".to_string(), "read_file".to_string()));
    assert_eq!(ids[1], ("call_b".to_string(), "list".to_string()));
    assert!(ids[2].0.starts_with("call_pw_"), "{:?}", ids[2]);
    assert_eq!(ids.len(), 3);
    let outcome = turn.finished().unwrap();
    assert_eq!(outcome.stop, StopReason::ToolUse);
    assert_eq!(
        outcome.items[..3],
        [
            TurnItem::Agent {
                text: "Reading.".to_string()
            },
            TurnItem::ToolCall {
                id: "call_a".to_string(),
                name: "read_file".to_string(),
                arguments: json!({ "path": "a" }),
                thought_signature: None,
            },
            TurnItem::ToolCall {
                id: "call_b".to_string(),
                name: "list".to_string(),
                arguments: json!({}),
                thought_signature: None,
            },
        ]
    );
    assert_eq!(
        outcome.items[3],
        TurnItem::ToolCall {
            id: ids[2].0.clone(),
            name: "broken".to_string(),
            arguments: json!("{not json"),
            thought_signature: None,
        }
    );
}

#[test]
fn minted_ids_differ() {
    assert_ne!(mint_id(), mint_id());
}

#[test]
fn a_call_never_named_makes_the_reply_malformed() {
    let (turn, events) = applied(vec![
        call(0, Some("call_a"), None, "{}"),
        finish(FinishReason::ToolCall, 1, 1),
    ]);
    assert!(events.is_empty());
    let error = turn.finished().unwrap_err();
    assert!(
        matches!(error, ProviderError::InvalidResponse(_)),
        "{error}"
    );
}

#[test]
fn a_stream_that_ends_without_saying_it_finished_broke_off() {
    let (turn, _) = applied(vec![text("Hal")]);
    let error = turn.finished().unwrap_err();
    assert_eq!(error.failure_kind(), Some(FailureKind::ConnectionDropped));
}

#[test]
fn finish_reasons_become_stop_reasons() {
    let stop = |reason| {
        let (turn, _) = applied(vec![text("x"), finish(reason, 1, 1)]);
        turn.finished().unwrap().stop
    };
    assert_eq!(stop(FinishReason::TokenLimit), StopReason::MaxTokens);
    assert_eq!(stop(FinishReason::Stop), StopReason::EndTurn);
    assert_eq!(stop(FinishReason::ToolCall), StopReason::EndTurn);
    assert_eq!(
        stop(FinishReason::Unknown("content_filter".to_string())),
        StopReason::Refusal
    );
    assert_eq!(
        stop(FinishReason::Unknown("REFUSAL".to_string())),
        StopReason::Refusal
    );
    // Exactly what Leviath's Responses stream is being taught to send.
    for raw in ["refusal", "content_filter"] {
        assert_eq!(
            stop(FinishReason::Unknown(raw.to_string())),
            StopReason::Refusal,
            "{raw}"
        );
    }
    assert_eq!(
        stop(FinishReason::Unknown("gateway_stop".to_string())),
        StopReason::EndTurn
    );
}

#[test]
fn a_reply_cut_off_at_the_length_cap_keeps_its_calls_only_when_all_are_whole() {
    let (cut, _) = applied(vec![
        call(0, Some("call_a"), Some("read_file"), "{\"path\": \"a\"}"),
        call(1, Some("call_b"), Some("read_file"), "{\"pa"),
        finish(FinishReason::TokenLimit, 1, 1),
    ]);
    let outcome = cut.finished().unwrap();
    assert_eq!(outcome.stop, StopReason::MaxTokens);
    assert!(outcome.items.is_empty(), "{:?}", outcome.items);

    let (empty, _) = applied(vec![
        call(0, Some("call_a"), Some("list"), ""),
        finish(FinishReason::TokenLimit, 1, 1),
    ]);
    assert!(empty.finished().unwrap().items.is_empty());

    let (whole, _) = applied(vec![
        call(0, Some("call_a"), Some("read_file"), "{\"path\": \"a\"}"),
        finish(FinishReason::TokenLimit, 1, 1),
    ]);
    let outcome = whole.finished().unwrap();
    assert_eq!(outcome.stop, StopReason::MaxTokens);
    assert_eq!(outcome.items.len(), 1);
}

#[test]
fn a_calls_signature_is_kept_from_the_fragment_that_brought_it() {
    let mut opening = call(0, Some("call_a"), Some("read_file"), "{");
    opening.tool_calls[0].thought_signature = Some("sig-1".to_string());
    let mut later = call(0, None, None, "}");
    later.tool_calls[0].thought_signature = Some("ignored".to_string());
    let (turn, _) = applied(vec![opening, later, finish(FinishReason::ToolCall, 1, 1)]);
    assert_eq!(
        turn.finished().unwrap().items,
        [TurnItem::ToolCall {
            id: "call_a".to_string(),
            name: "read_file".to_string(),
            arguments: json!({}),
            thought_signature: Some("sig-1".to_string()),
        }]
    );
}

#[test]
fn a_cancelled_turn_keeps_its_text_and_reasoning_but_never_a_call() {
    let (turn, _) = applied(vec![
        sealed("blob"),
        text("Half a"),
        call(0, Some("call_a"), Some("read_file"), "{\"pa"),
    ]);
    let outcome = turn.cancelled();
    assert_eq!(outcome.stop, StopReason::Cancelled);
    assert_eq!(
        outcome.items,
        [
            TurnItem::Reasoning {
                blob: "blob".to_string()
            },
            TurnItem::Agent {
                text: "Half a".to_string()
            },
        ]
    );
}

#[test]
fn arguments_parse_or_are_kept_as_text() {
    assert_eq!(arguments(" "), json!({}));
    assert_eq!(arguments("{\"a\": 1}"), json!({ "a": 1 }));
    assert_eq!(arguments(" {\"a\": "), json!("{\"a\":"));
}

#[tokio::test]
async fn drive_plays_the_providers_stream_into_the_turn() {
    let provider = FakeProvider::new("openrouter", &["model-a"]);
    provider.script(reply("Hi"));
    let request = InferenceRequest {
        system: Vec::new(),
        messages: Vec::new(),
        model: "model-a".to_string(),
        max_tokens: 10,
        temperature: 0.0,
        tools: Vec::new(),
        extra: Value::Null,
        request_timeout_secs: None,
    };
    let (sink, events) = recording();
    let mut turn = Turn::default();
    drive(&provider, &request, &sink, &mut turn).await.unwrap();
    assert_eq!(events.lock().unwrap().len(), 1);
    assert_eq!(turn.finished().unwrap().items.len(), 1);

    provider.script(Script::Refuse(ProviderError::Other("no".to_string())));
    let mut turn = Turn::default();
    let refused = drive(&provider, &request, &sink, &mut turn).await;
    assert!(matches!(refused, Err(ProviderError::Other(_))));

    provider.script(Script::Chunks(vec![
        Ok(text("a")),
        Err(ProviderError::InvalidResponse("bad".to_string())),
    ]));
    let mut turn = Turn::default();
    let failed = drive(&provider, &request, &sink, &mut turn).await;
    assert!(matches!(failed, Err(ProviderError::InvalidResponse(_))));
    assert!(turn.started());
}

/// OpenRouter seals its reasoning on one last chunk, after the finish reason
/// and the usage, so the blob must survive the chunks that came before it.
#[tokio::test]
async fn a_reasoning_only_chunk_after_the_finish_chunk_is_kept() {
    let provider = FakeProvider::new("openrouter", &["model-a"]);
    provider.script(Script::Chunks(vec![
        Ok(text("Hel")),
        Ok(text("lo")),
        Ok(finish(FinishReason::Complete, 7, 2)),
        Ok(finish(FinishReason::Stop, 0, 0)),
        Ok(sealed("late-blob")),
    ]));
    let request = InferenceRequest {
        system: Vec::new(),
        messages: Vec::new(),
        model: "model-a".to_string(),
        max_tokens: 10,
        temperature: 0.0,
        tools: Vec::new(),
        extra: Value::Null,
        request_timeout_secs: None,
    };
    let (sink, _) = recording();
    let mut turn = Turn::default();
    drive(&provider, &request, &sink, &mut turn).await.unwrap();
    let outcome = turn.finished().unwrap();
    assert_eq!(
        outcome.items,
        [
            TurnItem::Reasoning {
                blob: "late-blob".to_string()
            },
            TurnItem::Agent {
                text: "Hello".to_string()
            },
        ]
    );
    assert_eq!(outcome.stop, StopReason::EndTurn);
}

#[test]
fn reasoning_deltas_become_thinking_deltas() {
    let (_, events) = applied(vec![thinking("Let me "), thinking("think"), text("Ok")]);
    assert_eq!(
        events,
        [
            TurnEvent::ThinkingDelta("Let me ".to_string()),
            TurnEvent::ThinkingDelta("think".to_string()),
            TurnEvent::TextDelta("Ok".to_string()),
        ]
    );
}
