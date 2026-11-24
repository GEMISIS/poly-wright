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

/// A chunk that says only what was used: `fresh` input, `cached` read
/// from the cache, `written` to it, `output`, and the cost the provider
/// reported, if it did.
fn used(
    fresh: usize,
    cached: usize,
    written: usize,
    output: usize,
    cost: Option<f64>,
) -> StreamChunk {
    StreamChunk {
        tokens: Some(TokenUsage::new(fresh, cached, written, output).with_reported_cost(cost)),
        ..chunk()
    }
}

/// `chunks` applied to a turn whose model `pricing` prices, then finished.
fn billed(pricing: Option<ModelPricing>, chunks: Vec<StreamChunk>) -> Usage {
    let (sink, _) = recording();
    let mut turn = Turn::default().next(pricing);
    for chunk in chunks {
        turn.apply(chunk, &sink);
    }
    turn.apply(finish(FinishReason::Complete, 0, 0), &sink);
    turn.finished().unwrap().usage
}

/// What the turn holds of its call's usage after `tokens` alone.
fn folded(tokens: TokenUsage) -> TokenUsage {
    let (sink, _) = recording();
    let mut turn = Turn::default();
    turn.apply(
        StreamChunk {
            tokens: Some(tokens),
            ..chunk()
        },
        &sink,
    );
    turn.call.expect("a usage")
}

#[test]
fn a_first_usage_chunk_folds_as_leviath_folds_a_stream_s() {
    // A total-only report keeps its total, as Leviath's
    // `collect_stream_keeps_a_total_only_usage_report` has it.
    let total_only = TokenUsage {
        total_tokens: 9,
        ..TokenUsage::new(0, 0, 0, 0)
    };
    assert_eq!(folded(total_only).total_tokens, 9);
    // A total below its parts is raised to them, as Leviath's fold from an
    // empty usage does; kept as it came, it would stay 1.
    let short_total = TokenUsage {
        total_tokens: 1,
        ..TokenUsage::new(5, 1, 0, 3)
    };
    let leviath = TokenUsage::new(0, 0, 0, 0).merged(short_total.clone());
    let ours = folded(short_total);
    assert_eq!(leviath.total_tokens, 9);
    assert_eq!(ours.total_tokens, leviath.total_tokens);
    assert_eq!(ours.prompt_tokens, leviath.prompt_tokens);
    assert_eq!(ours.cached_tokens, leviath.cached_tokens);
    assert_eq!(ours.completion_tokens, leviath.completion_tokens);
}

#[test]
fn the_provider_s_reported_cost_is_the_cost_and_a_later_report_replaces_it() {
    // OpenRouter reports the whole call's cost; rates never recompute it.
    let rates = Some(ModelPricing::flat(1000.0, 1000.0));
    let usage = billed(rates, vec![used(10, 0, 0, 2, Some(0.0004))]);
    assert_eq!(usage.spent.cost_micros(), Some(400));
    let usage = billed(
        None,
        vec![used(10, 0, 0, 2, Some(0.1)), used(5, 0, 0, 1, Some(0.3))],
    );
    assert_eq!(usage.spent.cost_micros(), Some(300_000));
    // A later chunk that reports nothing leaves the reported cost standing.
    let usage = billed(
        None,
        vec![used(10, 0, 0, 2, Some(0.1)), used(5, 0, 0, 1, None)],
    );
    assert_eq!(usage.spent.cost_micros(), Some(100_000));
}

#[test]
fn without_a_reported_cost_the_serving_model_s_rates_price_the_merged_call() {
    // Over three chunks: fresh 10, cached 4, written 4 and 6 out, at $1 per
    // million fresh, $0.5 cached, $2 written and $3 out.
    let rates = ModelPricing {
        cached_input_per_mtok: 0.5,
        cache_write_per_mtok: 2.0,
        ..ModelPricing::flat(1.0, 3.0)
    };
    let usage = billed(
        Some(rates),
        vec![used(6, 3, 0, 2, None), used(4, 0, 2, 4, None)],
    );
    // The finish chunk adds its own: cached 1, written 2.
    assert_eq!(usage.input_tokens, 10 + 4 + 4);
    assert_eq!(usage.cached_tokens, 4);
    assert_eq!(usage.cache_write_tokens, 4);
    assert_eq!(usage.output_tokens, 6);
    assert_eq!(usage.spent.cost_micros(), Some(10 + 2 + 8 + 18));
}

#[test]
fn a_call_nothing_prices_has_an_unknown_cost_never_a_free_one() {
    assert_eq!(
        billed(None, vec![used(10, 0, 0, 2, None)])
            .spent
            .cost_micros(),
        None
    );
    // Answered with no usage at all: billed something nobody said.
    let (sink, _) = recording();
    let mut turn = Turn::default().next(Some(ModelPricing::flat(1.0, 1.0)));
    turn.apply(text("Hi"), &sink);
    assert_eq!(turn.cancelled().usage.spent.cost_micros(), None);
    // A reported figure that is no cost is not one.
    for nonsense in [-1.0, f64::NAN, f64::INFINITY] {
        let usage = billed(None, vec![used(1, 0, 0, 1, Some(nonsense))]);
        assert_eq!(usage.spent.cost_micros(), None, "{nonsense}");
    }
}

#[test]
fn a_turn_that_heard_nothing_spent_nothing() {
    assert_eq!(Turn::default().cancelled().usage, Usage::default());
}

#[test]
fn the_next_candidate_carries_what_the_last_was_billed() {
    let (sink, _) = recording();
    let mut turn = Turn::default().next(Some(ModelPricing::flat(1.0, 1.0)));
    turn.apply(used(100, 0, 0, 0, None), &sink);
    turn.apply(finish(FinishReason::Complete, 0, 0), &sink);
    // A candidate that heard nothing adds nothing.
    let mut turn = turn.next(None).next(Some(ModelPricing::flat(1.0, 1.0)));
    turn.apply(used(10, 0, 0, 5, Some(0.00002)), &sink);
    turn.apply(finish(FinishReason::Complete, 0, 0), &sink);
    let usage = turn.finished().unwrap().usage;
    assert_eq!(usage.input_tokens, 100 + 3 + 10 + 3);
    assert_eq!(usage.output_tokens, 5);
    assert_eq!(usage.spent.cost_micros(), Some(103 + 20));
    assert_eq!(usage.spent.calls, 2);
}

#[test]
fn a_call_that_broke_off_keeps_its_priced_part_as_a_floor_unless_its_cost_was_reported() {
    let rates = Some(ModelPricing::flat(1.0, 1.0));
    let (sink, _) = recording();
    let mut turn = Turn::default().next(rates);
    turn.apply(used(100, 0, 0, 0, None), &sink);
    // Stopped with no finish: what was counted so far is priced, and is a
    // floor.
    let spent = turn.cancelled().usage.spent;
    assert_eq!((spent.priced_micros, spent.unpriced), (100, true));
    // The provider's own figure for the whole call had arrived: exact.
    let mut turn = Turn::default().next(rates);
    turn.apply(used(100, 0, 0, 0, Some(0.0005)), &sink);
    let spent = turn.cancelled().usage.spent;
    assert_eq!((spent.priced_micros, spent.unpriced), (500, false));
}

#[test]
fn a_failure_before_the_stream_opened_is_a_call_only_when_it_may_have_been_billed() {
    use leviath_providers::UnavailableReason;
    let labelled = |kind| ProviderError::labelled(kind, "calling", "it failed");
    let refused = [
        ProviderError::ApiError("[bad-request] HTTP 400".to_string()),
        ProviderError::Unavailable {
            reason: UnavailableReason::AuthFailed,
            detail: "401".to_string(),
        },
        ProviderError::RateLimitExceeded {
            retry_after_secs: None,
        },
        ProviderError::ClientBuild("no roots".to_string()),
        ProviderError::RetentionRefused("zdr".to_string()),
        // Leviath's own window guard, and Ollama answering the overflow.
        ProviderError::TokenLimitExceeded {
            used: 1,
            reply_budget: 1,
            max: 1,
            sent: false,
        },
        ProviderError::TokenLimitExceeded {
            used: 1,
            reply_budget: 1,
            max: 1,
            sent: true,
        },
        labelled(FailureKind::DnsFailure),
        labelled(FailureKind::ConnectionRefused),
        labelled(FailureKind::TlsFailure),
        labelled(FailureKind::BadRequest),
        labelled(FailureKind::NotFound),
        labelled(FailureKind::ServerError),
        labelled(FailureKind::ModelUnavailable),
        // A prompt refused under a provider's content policy is an answer.
        labelled(FailureKind::ContentFiltered),
        // OpenRouter's refusal of an images-only model on chat, as Leviath
        // raises it: an HTTP 404 answer of kind `wrong-endpoint`.
        ProviderError::from_http(reqwest::StatusCode::NOT_FOUND, WRONG_ENDPOINT, None),
        // Leviath says nothing went out: a connect that timed out, a call
        // refused before sending.
        labelled(FailureKind::Timeout).before_send(),
        ProviderError::unsent("the stage gave no input"),
        // An answer stays no call after `after_send`, which writes no tag
        // on an error that already says its request went out.
        ProviderError::ApiError("[bad-request] HTTP 400".to_string()).after_send(),
        ProviderError::Unavailable {
            reason: UnavailableReason::AuthFailed,
            detail: "401".to_string(),
        }
        .after_send(),
        ProviderError::RateLimitExceeded {
            retry_after_secs: None,
        }
        .after_send(),
    ];
    for error in &refused {
        assert!(!may_have_billed(error), "{error}");
    }
    let maybe = [
        labelled(FailureKind::Timeout),
        labelled(FailureKind::ConnectionDropped),
        labelled(FailureKind::Transport),
        ProviderError::RequestFailed("connection reset".to_string()),
        ProviderError::InvalidResponse("garbled".to_string()),
        ProviderError::Other("unplaced".to_string()),
        // Leviath says it went out, whatever kind of failure followed.
        labelled(FailureKind::Transport).after_send(),
        ProviderError::ClientBuild("no roots".to_string()).after_send(),
        // A step that never connected, behind an earlier request of the
        // same call that went out: how that one was answered is not said.
        labelled(FailureKind::DnsFailure).after_send(),
        labelled(FailureKind::ConnectionRefused).after_send(),
        labelled(FailureKind::TlsFailure).after_send(),
    ];
    for error in &maybe {
        assert!(may_have_billed(error), "{error}");
    }
    let wrong = ProviderError::from_http(reqwest::StatusCode::NOT_FOUND, WRONG_ENDPOINT, None);
    assert_eq!(wrong.failure_kind(), Some(FailureKind::WrongEndpoint));
}

/// OpenRouter's answer when chat is asked of an images-only model, as
/// Leviath's own `openrouter/images_tests.rs` has it.
const WRONG_ENDPOINT: &str = r#"{"error":{"message":"black-forest-labs/flux-3-image is an image generation model and cannot be used with the chat/completions endpoint. Use the /api/v1/images endpoint instead.","code":404},"user_id":"u"}"#;
