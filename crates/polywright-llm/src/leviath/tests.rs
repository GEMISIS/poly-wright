//! Turns on scripted providers: routing, failover, cancelling, errors.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use leviath_core::mime::{Blob, MimeRegistry, MimeType, Part};
use leviath_core::region::{EntryContent, Volatility};
use leviath_providers::FinishReason;
use polywright_backend::{BlobSource, StopReason, TurnEvent, Usage, keyed_region, put};

use super::*;
use crate::leviath::fake::{
    FakeProvider, Script, call, defaults, finish, registry, reply, sealed, text,
};
use leviath_providers::Provider;

/// A sink that keeps what it is sent.
fn recording() -> (TurnSink, Arc<Mutex<Vec<TurnEvent>>>) {
    let events = Arc::new(Mutex::new(Vec::new()));
    let kept = Arc::clone(&events);
    let sink: TurnSink = Arc::new(move |event| kept.lock().unwrap().push(event));
    (sink, events)
}

fn request(models: &[&str]) -> TurnRequest {
    TurnRequest {
        instructions: "Be helpful.".to_string(),
        context: Vec::new(),
        history: vec![TurnItem::user("hi")],
        tools: Vec::new(),
        models: models.iter().map(|model| model.to_string()).collect(),
        blobs: BlobSource::default(),
        effort: None,
        max_output_tokens: Some(100),
        cancel: CancelToken::new(),
    }
}

fn reasoner(providers: &[Arc<FakeProvider>], order: &[&str]) -> LeviathReasoner {
    LeviathReasoner::with_registry(
        registry(providers),
        defaults(order),
        vec![Secret::new("sk-secret".to_string())],
    )
}

fn built(providers: &[Arc<FakeProvider>], order: &[&str]) -> Built {
    let registry = registry(providers);
    Built {
        defaults: ordered(defaults(order), &registry),
        registry: Arc::new(registry),
        secrets: Vec::new(),
        connected: true,
    }
}

fn candidates(found: &Routes) -> Vec<String> {
    names(&found.run)
}

fn names(found: &[Candidate]) -> Vec<String> {
    found
        .iter()
        .map(|candidate| format!("{}/{}", candidate.provider, candidate.model))
        .collect()
}

fn picture() -> Part {
    let blob = Blob::new(MimeType::parse("image/png").unwrap(), b"png".to_vec())
        .describe(&MimeRegistry::builtin());
    Part::stored(blob)
}

#[tokio::test]
async fn a_turn_streams_its_reply_from_the_first_candidate() {
    let openrouter = Arc::new(FakeProvider::new("openrouter", &["model-a"]));
    openrouter.script(Script::Chunks(vec![
        Ok(sealed("blob")),
        Ok(text("Hi")),
        Ok(finish(FinishReason::Complete, 10, 2)),
    ]));
    let reasoner = reasoner(&[Arc::clone(&openrouter)], &[]);
    let (sink, events) = recording();
    let outcome = reasoner.turn(request(&["model-a"]), sink).await.unwrap();
    assert_eq!(
        outcome.items,
        [
            TurnItem::Reasoning {
                blob: "blob".to_string()
            },
            TurnItem::Agent {
                text: "Hi".to_string()
            },
        ]
    );
    assert_eq!(outcome.stop, StopReason::EndTurn);
    assert_eq!(outcome.usage.output_tokens, 2);
    assert_eq!(
        *events.lock().unwrap(),
        [TurnEvent::TextDelta("Hi".to_string())]
    );
    let sent = openrouter.requests();
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].model, "model-a");
    assert_eq!(sent[0].system[0].text, "Be helpful.");
}

#[tokio::test]
async fn a_turn_naming_no_model_has_no_model() {
    let openrouter = Arc::new(FakeProvider::new("openrouter", &["model-a"]));
    let reasoner = reasoner(&[Arc::clone(&openrouter)], &[]);
    let (sink, _) = recording();
    let error = reasoner.turn(request(&[]), sink).await.unwrap_err().error;
    assert_eq!(
        error,
        ReasonerError::NoModel("the turn named no model to run on".to_string())
    );
    assert!(openrouter.requests().is_empty());
}

#[tokio::test]
async fn a_tool_calling_turn_ends_in_tool_use() {
    let openrouter = Arc::new(FakeProvider::new("openrouter", &["model-a"]));
    openrouter.script(Script::Chunks(vec![
        Ok(call(0, Some("call_1"), Some("read_file"), "{\"path\":")),
        Ok(call(0, None, None, "\"a\"}")),
        Ok(finish(FinishReason::ToolCall, 1, 1)),
    ]));
    let reasoner = reasoner(&[Arc::clone(&openrouter)], &[]);
    let (sink, events) = recording();
    let outcome = reasoner.turn(request(&["model-a"]), sink).await.unwrap();
    assert_eq!(outcome.stop, StopReason::ToolUse);
    assert_eq!(
        outcome.items,
        [TurnItem::ToolCall {
            id: "call_1".to_string(),
            name: "read_file".to_string(),
            arguments: serde_json::json!({ "path": "a" }),
            thought_signature: None,
        }]
    );
    assert_eq!(
        *events.lock().unwrap(),
        [TurnEvent::ToolCallStarted {
            id: "call_1".to_string(),
            name: "read_file".to_string(),
        }]
    );
}

#[tokio::test]
async fn a_stop_mid_reply_keeps_the_text_that_arrived() {
    let openrouter = Arc::new(FakeProvider::new("openrouter", &["model-a"]));
    openrouter.script(Script::Hang(vec![text("Half")]));
    let reasoner = reasoner(&[Arc::clone(&openrouter)], &[]);
    let asked = request(&["model-a"]);
    let cancel = asked.cancel.clone();
    let sink: TurnSink = Arc::new(move |_| cancel.cancel());
    let outcome = reasoner.turn(asked, sink).await.unwrap();
    assert_eq!(outcome.stop, StopReason::Cancelled);
    assert_eq!(
        outcome.items,
        [TurnItem::Agent {
            text: "Half".to_string()
        }]
    );
}

#[tokio::test]
async fn a_turn_stopped_before_it_starts_sends_nothing() {
    let openrouter = Arc::new(FakeProvider::new("openrouter", &["model-a"]));
    let reasoner = reasoner(&[Arc::clone(&openrouter)], &[]);
    let asked = request(&["model-a"]);
    asked.cancel.cancel();
    let (sink, _) = recording();
    let outcome = reasoner.turn(asked, sink).await.unwrap();
    assert_eq!(outcome.stop, StopReason::Cancelled);
    assert!(outcome.items.is_empty());
    assert!(openrouter.requests().is_empty());
    assert_eq!(outcome.usage, Usage::default(), "never sent: no call");
}

#[tokio::test]
async fn a_failure_after_a_stop_is_the_stop() {
    let openrouter = Arc::new(FakeProvider::new("openrouter", &["model-a"]));
    openrouter.script(Script::Chunks(vec![
        Ok(text("Half")),
        Err(ProviderError::InvalidResponse("cut".to_string())),
    ]));
    let reasoner = reasoner(&[Arc::clone(&openrouter)], &[]);
    let asked = request(&["model-a"]);
    let cancel = asked.cancel.clone();
    let sink: TurnSink = Arc::new(move |_| cancel.cancel());
    let outcome = reasoner.turn(asked, sink).await.unwrap();
    assert_eq!(outcome.stop, StopReason::Cancelled);
    assert_eq!(outcome.items.len(), 1);
}

#[tokio::test]
async fn an_unavailable_or_busy_provider_moves_the_turn_to_the_next_candidate() {
    let refusals = [
        ProviderError::Unavailable {
            reason: UnavailableReason::AuthFailed,
            detail: "401".to_string(),
        },
        ProviderError::Unavailable {
            reason: UnavailableReason::CreditsExhausted,
            detail: "402".to_string(),
        },
        ProviderError::RequestFailed("connection refused".to_string()),
        ProviderError::RateLimitExceeded {
            retry_after_secs: Some(3),
        },
        ProviderError::ApiError("HTTP 500 internal server error".to_string()),
        ProviderError::ApiError("[not-found] no such model".to_string()),
        ProviderError::ApiError("[bad-request] this model does not support images".to_string()),
    ];
    for refusal in refusals {
        let described = refusal.to_string();
        let first = Arc::new(FakeProvider::new("openrouter", &["model-a"]));
        let second = Arc::new(FakeProvider::new("codex", &["model-a"]));
        first.script(Script::Refuse(refusal));
        second.script(reply("from codex"));
        let reasoner = reasoner(&[Arc::clone(&first), Arc::clone(&second)], &[]);
        let (sink, events) = recording();
        let outcome = reasoner.turn(request(&["model-a"]), sink).await.unwrap();
        assert_eq!(
            outcome.items,
            [TurnItem::Agent {
                text: "from codex".to_string()
            }],
            "{described}"
        );
        assert_eq!(first.requests().len(), 1);
        assert_eq!(second.requests().len(), 1);
        assert_eq!(events.lock().unwrap().len(), 1);
    }
}

#[tokio::test]
async fn a_failure_the_next_candidate_would_share_ends_the_turn_at_once() {
    let refusals = [
        ProviderError::TokenLimitExceeded {
            used: 10,
            reply_budget: 5,
            max: 12,
            sent: false,
        },
        ProviderError::InvalidResponse("garbled".to_string()),
        ProviderError::RetentionRefused("keeps prompts".to_string()),
        ProviderError::ApiError("HTTP 400 malformed".to_string()),
    ];
    for refusal in refusals {
        let first = Arc::new(FakeProvider::new("openrouter", &["model-a"]));
        let second = Arc::new(FakeProvider::new("codex", &["model-a"]));
        first.script(Script::Refuse(refusal));
        let reasoner = reasoner(&[Arc::clone(&first), Arc::clone(&second)], &[]);
        let (sink, _) = recording();
        reasoner
            .turn(request(&["model-a"]), sink)
            .await
            .unwrap_err();
        assert!(second.requests().is_empty());
    }
}

#[tokio::test]
async fn when_every_candidate_moves_on_the_first_failure_is_reported() {
    // Each hop is logged; the subscriber makes its fields count.
    let _trace = polywright_testkit::tracing_guard();
    let first = Arc::new(FakeProvider::new("openrouter", &["model-a"]));
    let second = Arc::new(FakeProvider::new("codex", &["model-a"]));
    first.script(Script::Refuse(ProviderError::RateLimitExceeded {
        retry_after_secs: None,
    }));
    second.script(Script::Refuse(ProviderError::RequestFailed(
        "refused".to_string(),
    )));
    let reasoner = reasoner(&[first, second], &[]);
    let (sink, _) = recording();
    let error = reasoner
        .turn(request(&["model-a"]), sink)
        .await
        .unwrap_err()
        .error;
    assert_eq!(
        error,
        ReasonerError::RateLimited("model-a on OpenRouter: Rate limit exceeded".to_string())
    );
}

#[tokio::test]
async fn once_the_reply_began_a_failure_ends_the_turn_there() {
    let first = Arc::new(FakeProvider::new("openrouter", &["model-a"]));
    let second = Arc::new(FakeProvider::new("codex", &["model-a"]));
    first.script(Script::Chunks(vec![
        Ok(text("Half")),
        Err(ProviderError::RequestFailed("reset".to_string())),
    ]));
    let reasoner = reasoner(&[Arc::clone(&first), Arc::clone(&second)], &[]);
    let (sink, _) = recording();
    let error = reasoner
        .turn(request(&["model-a"]), sink)
        .await
        .unwrap_err()
        .error;
    let ReasonerError::Transport(text) = &error else {
        panic!("{error:?}");
    };
    assert!(
        text.starts_with("the reply broke off after it began (model-a on OpenRouter)"),
        "{text}"
    );
    assert!(second.requests().is_empty());
}

#[tokio::test]
async fn a_reply_that_broke_off_before_anything_streamed_moves_on() {
    let first = Arc::new(FakeProvider::new("openrouter", &["model-a"]));
    let second = Arc::new(FakeProvider::new("codex", &["model-a"]));
    first.script(Script::Chunks(vec![Ok(sealed("blob"))]));
    second.script(reply("whole"));
    let reasoner = reasoner(&[first, Arc::clone(&second)], &[]);
    let (sink, _) = recording();
    let outcome = reasoner.turn(request(&["model-a"]), sink).await.unwrap();
    assert_eq!(outcome.items.len(), 1);
}

#[tokio::test]
async fn a_rejected_key_is_unauthorized_and_scrubbed() {
    let openrouter = Arc::new(FakeProvider::new("openrouter", &["model-a"]));
    openrouter.script(Script::Refuse(ProviderError::Unavailable {
        reason: UnavailableReason::AuthFailed,
        detail: "bad key sk-secret".to_string(),
    }));
    let reasoner = reasoner(&[openrouter], &[]);
    let (sink, _) = recording();
    let error = reasoner
        .turn(request(&["model-a"]), sink)
        .await
        .unwrap_err()
        .error;
    let ReasonerError::Unauthorized(text) = &error else {
        panic!("{error:?}");
    };
    assert!(text.contains("bad key [redacted]"), "{text}");
    assert!(!text.contains("sk-secret"), "{text}");
}

#[tokio::test]
async fn no_connected_provider_asks_the_user_to_connect_one() {
    let reasoner = reasoner(&[], &[]);
    let (sink, _) = recording();
    let error = reasoner
        .turn(request(&["model-a"]), sink)
        .await
        .unwrap_err()
        .error;
    assert_eq!(
        error,
        ReasonerError::NoCredentials(NOT_CONNECTED.to_string())
    );
}

#[tokio::test]
async fn no_provider_serving_the_models_names_the_shown_providers_only() {
    let openrouter = Arc::new(FakeProvider::new("openrouter", &["other"]));
    let meta = Arc::new(FakeProvider::new("meta", &["other"]));
    let reasoner = reasoner(&[openrouter, Arc::clone(&meta)], &[]);
    let (sink, _) = recording();
    let error = reasoner
        .turn(request(&["model-a", "model-b"]), sink)
        .await
        .unwrap_err()
        .error;
    assert_eq!(
        error,
        ReasonerError::NoModel("OpenRouter does not serve model-a, model-b".to_string())
    );

    let hidden_only = LeviathReasoner::with_registry(registry(&[meta]), defaults(&[]), Vec::new());
    let (sink, _) = recording();
    let error = hidden_only
        .turn(request(&["model-a"]), sink)
        .await
        .unwrap_err()
        .error;
    assert_eq!(
        error,
        ReasonerError::NoModel("no connected provider serves model-a".to_string())
    );
}

#[tokio::test]
async fn a_model_that_answers_in_no_text_is_never_called_and_the_next_runs() {
    // OpenRouter would draw this one on its paid Images API.
    let drawer = Arc::new(FakeProvider::new("openrouter", &["flux"]).answering(&["image/*"]));
    let codex = Arc::new(FakeProvider::new("codex", &["model-a"]));
    codex.script(reply("Hi"));
    let reasoner = reasoner(&[Arc::clone(&drawer), Arc::clone(&codex)], &[]);
    let (sink, _) = recording();
    let outcome = reasoner
        .turn(request(&["flux", "model-a"]), sink)
        .await
        .unwrap();
    assert_eq!(
        outcome.items,
        [TurnItem::Agent {
            text: "Hi".to_string()
        }]
    );
    assert!(drawer.requests().is_empty(), "never called");
    assert_eq!(codex.requests().len(), 1);
}

#[tokio::test]
async fn a_lone_model_that_answers_in_no_text_says_so() {
    let drawer = Arc::new(FakeProvider::new("openrouter", &["flux"]).answering(&["image/png"]));
    let alone = reasoner(&[Arc::clone(&drawer)], &[]);
    let (sink, _) = recording();
    let error = alone
        .turn(request(&["flux"]), sink)
        .await
        .unwrap_err()
        .error;
    assert_eq!(
        error,
        ReasonerError::NoModel(
            "flux makes pictures, sound or files and cannot hold a conversation; the Project \
             Agent needs a model that answers in text"
                .to_string()
        )
    );
    assert!(drawer.requests().is_empty());

    // Each model is named once, however many providers serve it.
    let painter =
        Arc::new(FakeProvider::new("codex", &["flux", "chirp"]).answering(&["image/*", "audio/*"]));
    let reasoner = reasoner(&[drawer, painter], &[]);
    let (sink, _) = recording();
    let error = reasoner
        .turn(request(&["flux", "chirp"]), sink)
        .await
        .unwrap_err()
        .error;
    assert_eq!(
        error,
        ReasonerError::NoModel(
            "flux and chirp make pictures, sound or files and cannot hold a conversation; the \
             Project Agent needs a model that answers in text"
                .to_string()
        )
    );
}

#[test]
fn a_model_nothing_described_or_that_also_answers_in_text_is_kept() {
    let providers = [
        Arc::new(FakeProvider::new("openrouter", &["unknown"]).answering(&[])),
        Arc::new(FakeProvider::new("codex", &["both"]).answering(&["text/*", "image/*"])),
        Arc::new(FakeProvider::new("zeta", &["flux"]).answering(&["image/*"])),
    ];
    let found = route(
        &[
            "unknown".to_string(),
            "both".to_string(),
            "flux".to_string(),
        ],
        &[],
        &built(&providers, &[]),
    );
    assert_eq!(candidates(&found), ["openrouter/unknown", "codex/both"]);
    assert_eq!(names(&found.silent), ["zeta/flux"]);
}

#[test]
fn candidates_follow_the_users_order_then_polywrights_ranking() {
    let providers = [
        Arc::new(FakeProvider::new("meta", &["model-a"])),
        Arc::new(FakeProvider::new("zeta", &["model-a"])),
        Arc::new(FakeProvider::new("codex", &["model-a"])),
        Arc::new(FakeProvider::new("openrouter", &["model-a", "model-b"])),
    ];
    let found = route(
        &["model-a".to_string(), "model-b".to_string()],
        &[],
        &built(&providers, &["meta", "missing"]),
    );
    assert_eq!(
        candidates(&found),
        [
            "meta/model-a",
            "openrouter/model-a",
            "codex/model-a",
            "zeta/model-a",
            "openrouter/model-b",
        ]
    );
}

#[test]
fn a_provider_qualified_model_is_pinned_and_a_gateway_spells_its_own_id() {
    let providers = [
        Arc::new(
            FakeProvider::new("openrouter", &["model-a"])
                .serving_as("claude-x", "anthropic/claude-x"),
        ),
        Arc::new(FakeProvider::new("codex", &["model-a"])),
    ];
    let found = route(
        &[
            "codex/model-a".to_string(),
            "openrouter/anthropic/claude-x".to_string(),
            "codex/unlisted".to_string(),
            "anthropic/claude-x".to_string(),
            "model-a".to_string(),
        ],
        &[],
        &built(&providers, &[]),
    );
    assert_eq!(
        candidates(&found),
        [
            "codex/model-a",
            "openrouter/anthropic/claude-x",
            "codex/unlisted",
            "openrouter/model-a",
        ]
    );
}

#[test]
fn a_model_that_takes_the_attached_types_moves_ahead() {
    let providers = [
        Arc::new(FakeProvider::new("openrouter", &["blind"])),
        Arc::new(FakeProvider::new("codex", &["seeing"]).taking(&["text/*", "image/*"])),
    ];
    let models = ["blind".to_string(), "seeing".to_string()];
    let built = built(&providers, &[]);
    let png = ["image/png".to_string()];
    assert_eq!(
        candidates(&route(&models, &png, &built)),
        ["codex/seeing", "openrouter/blind"]
    );
    assert_eq!(
        candidates(&route(&models, &["*/*".to_string()], &built)),
        ["openrouter/blind", "codex/seeing"]
    );
    let blind_only = ["blind".to_string()];
    assert_eq!(
        candidates(&route(&blind_only, &png, &built)),
        ["openrouter/blind"]
    );
}

#[tokio::test]
async fn an_attached_picture_routes_to_the_model_that_sees_it() {
    let blind = Arc::new(FakeProvider::new("openrouter", &["blind"]));
    let seeing = Arc::new(FakeProvider::new("codex", &["seeing"]).taking(&["text/*", "image/*"]));
    seeing.script(reply("I see a cat"));
    let reasoner = reasoner(&[blind, Arc::clone(&seeing)], &[]);
    let mut asked = request(&["blind", "seeing"]);
    asked.history = vec![
        TurnItem::Agent {
            text: "Hello".to_string(),
        },
        TurnItem::User {
            text: "Look".to_string(),
            parts: vec![picture(), Part::text("a note"), picture()],
        },
    ];
    let (sink, _) = recording();
    reasoner.turn(asked, sink).await.unwrap();
    assert_eq!(seeing.requests().len(), 1);
}

#[tokio::test]
async fn an_early_picture_never_moves_a_later_text_turn_off_the_head() {
    let blind = Arc::new(FakeProvider::new("openrouter", &["blind"]));
    let seeing = Arc::new(FakeProvider::new("codex", &["seeing"]).taking(&["text/*", "image/*"]));
    blind.script(Script::Chunks(vec![
        Ok(call(0, Some("call_1"), Some("read_file"), "{}")),
        Ok(finish(FinishReason::ToolCall, 1, 1)),
    ]));
    let reasoner = reasoner(&[Arc::clone(&blind), Arc::clone(&seeing)], &[]);
    let mut asked = request(&["blind", "seeing"]);
    asked.history = vec![
        TurnItem::User {
            text: "Look".to_string(),
            parts: vec![picture()],
        },
        TurnItem::Agent {
            text: "A cat.".to_string(),
        },
        TurnItem::user("Now read the readme"),
        TurnItem::ToolCall {
            id: "call_0".to_string(),
            name: "read_file".to_string(),
            arguments: serde_json::json!({}),
            thought_signature: None,
        },
        TurnItem::ToolResult {
            id: "call_0".to_string(),
            output: "# Todo".to_string(),
            is_error: false,
        },
    ];
    // A picture in the context does not steer the turn either.
    let mut art = keyed_region("art", "Art.", Volatility::Stable, 10_000, None);
    put(&mut art, "cat", EntryContent::from_parts(vec![picture()]));
    asked.context.push(art);
    let (sink, _) = recording();
    reasoner.turn(asked, sink).await.unwrap();
    assert!(seeing.requests().is_empty());
    // The early picture still goes, as its stand-in, to the blind model.
    let sent = &blind.requests()[0];
    let first = format!("{:?}", sent.messages[1].content);
    assert!(first.contains("image/png"), "{first}");
}

/// What a mapped error must be.
type Expect = fn(&ReasonerError) -> bool;

#[test]
fn every_provider_failure_maps_to_a_reasoner_error() {
    let route = "m on OpenRouter";
    let cases: Vec<(ProviderError, Expect)> = vec![
        (
            ProviderError::Unavailable {
                reason: UnavailableReason::AuthFailed,
                detail: "x".to_string(),
            },
            |e| matches!(e, ReasonerError::Unauthorized(_)),
        ),
        (
            ProviderError::Unavailable {
                reason: UnavailableReason::Forbidden,
                detail: "x".to_string(),
            },
            |e| matches!(e, ReasonerError::Unavailable(_)),
        ),
        (
            ProviderError::ApiError(format!(
                "[{}] upstream down",
                FailureKind::ModelUnavailable.label()
            )),
            |e| matches!(e, ReasonerError::Unavailable(_)),
        ),
        (
            ProviderError::RateLimitExceeded {
                retry_after_secs: None,
            },
            |e| matches!(e, ReasonerError::RateLimited(_)),
        ),
        (
            ProviderError::ApiError("HTTP 529 overloaded".to_string()),
            |e| matches!(e, ReasonerError::RateLimited(_)),
        ),
        (
            ProviderError::TokenLimitExceeded {
                used: 1,
                reply_budget: 1,
                max: 1,
                sent: false,
            },
            |e| matches!(e, ReasonerError::Protocol(text) if text.contains("context window")),
        ),
        (ProviderError::InvalidResponse("x".to_string()), |e| {
            matches!(e, ReasonerError::Protocol(_))
        }),
        (ProviderError::RetentionRefused("x".to_string()), |e| {
            matches!(e, ReasonerError::NoModel(_))
        }),
        (
            ProviderError::ApiError("[not-found] gone".to_string()),
            |e| matches!(e, ReasonerError::NoModel(_)),
        ),
        (
            ProviderError::ApiError("[bad-request] model does not support audio".to_string()),
            |e| matches!(e, ReasonerError::NoModel(_)),
        ),
        (ProviderError::RequestFailed("x".to_string()), |e| {
            matches!(e, ReasonerError::Transport(_))
        }),
        (ProviderError::ClientBuild("x".to_string()), |e| {
            matches!(e, ReasonerError::Transport(_))
        }),
        (
            ProviderError::ApiError("HTTP 502 bad gateway".to_string()),
            |e| matches!(e, ReasonerError::Transport(_)),
        ),
        (ProviderError::ApiError("HTTP 400 nope".to_string()), |e| {
            matches!(e, ReasonerError::Protocol(_))
        }),
        (ProviderError::Other("x".to_string()), |e| {
            matches!(e, ReasonerError::Protocol(_))
        }),
    ];
    for (error, expected) in cases {
        let mapped = reasoner_error(&error, route);
        assert!(expected(&mapped), "{error} became {mapped:?}");
        let text = mapped.to_string();
        assert!(text.contains("m on OpenRouter: "), "{text}");
    }
}

#[test]
fn a_hidden_provider_is_never_named_in_a_route() {
    let hidden = Candidate {
        provider: "meta".to_string(),
        model: "muse".to_string(),
    };
    assert_eq!(route_name(&hidden), "muse");
}

#[test]
fn every_secret_is_scrubbed_from_every_kind_of_error() {
    let secrets = [
        Secret::new("sk-one".to_string()),
        Secret::new("  ".to_string()),
        Secret::new("tok-two".to_string()),
    ];
    let errors: [fn(String) -> ReasonerError; 8] = [
        ReasonerError::NoCredentials,
        ReasonerError::Unauthorized,
        ReasonerError::RateLimited,
        ReasonerError::Transport,
        ReasonerError::Protocol,
        ReasonerError::Unavailable,
        ReasonerError::NoModel,
        ReasonerError::Bug,
    ];
    for make in errors {
        let scrubbed = redacted(make("sk-one and tok-two".to_string()), &secrets);
        assert_eq!(scrubbed, make("[redacted] and [redacted]".to_string()));
    }
}

/// A builder that counts what it is asked, and fails on demand.
#[derive(Default)]
struct Counting {
    built: AtomicUsize,
    forgotten: AtomicUsize,
    fails: bool,
    registry: Vec<Arc<FakeProvider>>,
}

impl Build for Counting {
    fn built(&self) -> BoxFuture<'_, Result<Arc<Built>, ReasonerError>> {
        self.built.fetch_add(1, Ordering::SeqCst);
        let built = match self.fails {
            true => Err(ReasonerError::Unavailable("no registry".to_string())),
            false => Ok(Arc::new(built(&self.registry, &[]))),
        };
        Box::pin(std::future::ready(built))
    }

    fn forget(&self) {
        self.forgotten.fetch_add(1, Ordering::SeqCst);
    }

    /// A token that refreshed since the build.
    fn keys(&self) -> BoxFuture<'_, Vec<Secret>> {
        Box::pin(std::future::ready(vec![Secret::new(
            "tok-fresh".to_string(),
        )]))
    }
}

#[tokio::test]
async fn a_key_that_refreshed_since_the_build_is_scrubbed_too() {
    let openrouter = Arc::new(FakeProvider::new("openrouter", &["model-a"]));
    openrouter.script(Script::Refuse(ProviderError::InvalidResponse(
        "echoed tok-fresh".to_string(),
    )));
    let reasoner = LeviathReasoner {
        build: Arc::new(Counting {
            registry: vec![openrouter],
            ..Counting::default()
        }),
    };
    let (sink, _) = recording();
    let error = reasoner
        .turn(request(&["model-a"]), sink)
        .await
        .unwrap_err()
        .error;
    assert!(error.to_string().contains("echoed [redacted]"), "{error}");
}

#[tokio::test]
async fn a_rejected_key_forgets_the_build_even_when_another_route_answered() {
    let openrouter = Arc::new(FakeProvider::new("openrouter", &["model-a"]));
    let codex = Arc::new(FakeProvider::new("codex", &["model-a"]));
    openrouter.script(Script::Refuse(ProviderError::Unavailable {
        reason: UnavailableReason::AuthFailed,
        detail: "401".to_string(),
    }));
    codex.script(reply("from codex"));
    let build = Arc::new(Counting {
        registry: vec![openrouter, codex],
        ..Counting::default()
    });
    let reasoner = LeviathReasoner {
        build: Arc::clone(&build) as Arc<dyn Build>,
    };
    let (sink, _) = recording();
    let outcome = reasoner.turn(request(&["model-a"]), sink).await.unwrap();
    assert_eq!(outcome.items.len(), 1);
    assert_eq!(build.forgotten.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn a_rejected_key_and_a_stored_one_both_forget_what_was_built() {
    let openrouter = Arc::new(FakeProvider::new("openrouter", &["model-a"]));
    openrouter.script(Script::Refuse(ProviderError::Unavailable {
        reason: UnavailableReason::AuthFailed,
        detail: "401".to_string(),
    }));
    openrouter.script(reply("ok"));
    let build = Arc::new(Counting {
        registry: vec![openrouter],
        ..Counting::default()
    });
    let reasoner = LeviathReasoner {
        build: Arc::clone(&build) as Arc<dyn Build>,
    };
    let (sink, _) = recording();
    reasoner
        .turn(request(&["model-a"]), Arc::clone(&sink))
        .await
        .unwrap_err();
    assert_eq!(build.forgotten.load(Ordering::SeqCst), 1);
    reasoner.turn(request(&["model-a"]), sink).await.unwrap();
    assert_eq!(build.forgotten.load(Ordering::SeqCst), 1);
    assert_eq!(build.built.load(Ordering::SeqCst), 2);
    reasoner.forget_credentials();
    assert_eq!(build.forgotten.load(Ordering::SeqCst), 2);
}

#[tokio::test]
async fn a_registry_that_cannot_be_built_fails_the_turn() {
    let failing = LeviathReasoner {
        build: Arc::new(Counting {
            fails: true,
            ..Counting::default()
        }),
    };
    let (sink, _) = recording();
    let error = failing
        .turn(request(&["model-a"]), sink)
        .await
        .unwrap_err()
        .error;
    assert_eq!(error, ReasonerError::Unavailable("no registry".to_string()));
}

#[tokio::test]
async fn a_keyless_local_provider_alone_asks_the_user_to_connect_one() {
    let ollama = Arc::new(FakeProvider::new("ollama", &["model-a"]));
    let mut alone = built(&[ollama], &[]);
    alone.connected = false;
    let reasoner = LeviathReasoner {
        build: Arc::new(Fixed(Arc::new(alone))),
    };
    let (sink, _) = recording();
    let error = reasoner
        .turn(request(&["model-a"]), sink)
        .await
        .unwrap_err()
        .error;
    assert_eq!(
        error,
        ReasonerError::NoCredentials(NOT_CONNECTED.to_string())
    );
}

#[tokio::test]
async fn a_request_that_cannot_be_built_is_a_bug() {
    let mut provider = FakeProvider::new("openrouter", &["model-a"]);
    provider.panics = true;
    let reasoner = reasoner(&[Arc::new(provider)], &[]);
    let (sink, _) = recording();
    let error = reasoner
        .turn(request(&["model-a"]), sink)
        .await
        .unwrap_err()
        .error;
    assert!(matches!(error, ReasonerError::Bug(_)), "{error:?}");
}

#[tokio::test]
async fn the_fixed_registry_forgets_nothing_and_the_fake_only_streams() {
    let openrouter = Arc::new(FakeProvider::new("openrouter", &["model-a"]));
    let reasoner = reasoner(&[Arc::clone(&openrouter)], &[]);
    reasoner.forget_credentials();
    let request = leviath_providers::InferenceRequest {
        system: Vec::new(),
        messages: Vec::new(),
        model: "model-a".to_string(),
        max_tokens: 1,
        temperature: 0.0,
        tools: Vec::new(),
        extra: serde_json::Value::Null,
        request_timeout_secs: None,
    };
    assert!(openrouter.infer(&request).await.is_err());
    assert_eq!(openrouter.count_tokens("four", "model-a").await, 4);
    assert_eq!(openrouter.max_context_tokens("model-a"), 8192);
    assert_eq!(openrouter.name(), "openrouter");
}

#[tokio::test]
async fn a_rejected_key_says_the_provider_s_answer_and_no_lev_advice() {
    let openrouter = Arc::new(FakeProvider::new("openrouter", &["model-a"]));
    openrouter.script(Script::Refuse(ProviderError::Unavailable {
        reason: UnavailableReason::AuthFailed,
        detail: "HTTP 401: No auth credentials found".to_string(),
    }));
    let build = Arc::new(Counting {
        registry: vec![openrouter],
        ..Counting::default()
    });
    let reasoner = LeviathReasoner {
        build: Arc::clone(&build) as Arc<dyn Build>,
    };
    let (sink, _) = recording();
    let error = reasoner
        .turn(request(&["model-a"]), sink)
        .await
        .unwrap_err()
        .error;
    assert_eq!(
        error,
        ReasonerError::Unauthorized(
            "model-a on OpenRouter: HTTP 401: No auth credentials found".to_string()
        )
    );
    assert!(!error.to_string().contains("lev "), "{error}");
}

/// A provider called `name` serving `model-a` at $1 a million tokens in
/// and $2 out.
fn priced(name: &str) -> Arc<FakeProvider> {
    let mut provider = FakeProvider::new(name, &["model-a"]);
    provider.pricing = Some(leviath_providers::ModelPricing::flat(1.0, 2.0));
    Arc::new(provider)
}

#[tokio::test]
async fn a_turn_is_priced_by_the_route_that_served_it() {
    let (first, second) = (priced("openrouter"), priced("codex"));
    // Never reached it: nothing was billed.
    first.script(Script::Refuse(ProviderError::labelled(
        FailureKind::ConnectionRefused,
        "connecting",
        "refused",
    )));
    second.script(reply("from codex"));
    let reasoner = reasoner(&[first, second], &[]);
    let (sink, _) = recording();
    let outcome = reasoner.turn(request(&["model-a"]), sink).await.unwrap();
    // 10 fresh, 1 cached and 2 written at $1, and 5 out at $2.
    assert_eq!(outcome.usage.spent.cost_micros(), Some(13 + 10));
    assert_eq!(
        outcome.usage.spent.calls, 1,
        "the refused route was billed nothing"
    );
    assert_eq!(outcome.usage.cached_tokens, 1);
    assert_eq!(outcome.usage.cache_write_tokens, 2);
}

#[tokio::test]
async fn a_route_billed_before_it_broke_off_is_counted_with_the_one_that_served() {
    let (first, second) = (priced("openrouter"), priced("codex"));
    let spent = leviath_providers::provider::StreamChunk {
        tokens: Some(leviath_providers::TokenUsage::new(100, 0, 0, 0)),
        ..crate::leviath::fake::chunk()
    };
    first.script(Script::Chunks(vec![Ok(spent)]));
    second.script(reply("whole"));
    let reasoner = reasoner(&[first, second], &[]);
    let (sink, _) = recording();
    let outcome = reasoner.turn(request(&["model-a"]), sink).await.unwrap();
    assert_eq!(outcome.usage.input_tokens, 100 + 13);
    // The route that broke off said nothing of its whole cost: a floor.
    assert_eq!(outcome.usage.spent.cost_micros(), None);
    assert_eq!(outcome.usage.spent.priced_micros, 100 + 23);
    assert_eq!(outcome.usage.spent.calls, 2);
}

#[tokio::test]
async fn a_request_sent_and_never_answered_is_a_call_of_unknown_cost() {
    let (first, second) = (priced("openrouter"), priced("codex"));
    first.script(Script::Refuse(ProviderError::labelled(
        FailureKind::Timeout,
        "waiting for the answer",
        "timed out",
    )));
    second.script(reply("from codex"));
    let reasoner = reasoner(&[first, second], &[]);
    let (sink, _) = recording();
    let outcome = reasoner.turn(request(&["model-a"]), sink).await.unwrap();
    let spent = outcome.usage.spent;
    assert_eq!(
        (spent.calls, spent.priced_micros, spent.unpriced),
        (2, 23, true)
    );
}

#[tokio::test]
async fn a_route_that_answered_without_usage_leaves_the_turn_s_cost_unknown() {
    let (first, second) = (priced("openrouter"), priced("codex"));
    first.script(Script::Chunks(vec![Ok(sealed("blob"))]));
    second.script(reply("whole"));
    let reasoner = reasoner(&[first, second], &[]);
    let (sink, _) = recording();
    let outcome = reasoner.turn(request(&["model-a"]), sink).await.unwrap();
    assert_eq!(outcome.usage.output_tokens, 5);
    assert_eq!(outcome.usage.spent.cost_micros(), None);
}

/// A chunk that only says the call used `fresh` input tokens.
fn used(fresh: usize) -> leviath_providers::provider::StreamChunk {
    leviath_providers::provider::StreamChunk {
        tokens: Some(leviath_providers::TokenUsage::new(fresh, 0, 0, 0)),
        ..crate::leviath::fake::chunk()
    }
}

#[tokio::test]
async fn a_failed_turn_carries_what_its_calls_were_billed() {
    let only = priced("openrouter");
    only.script(Script::Chunks(vec![
        Ok(used(100)),
        Err(ProviderError::InvalidResponse("garbled".to_string())),
    ]));
    let reasoner = reasoner(&[only], &[]);
    let (sink, _) = recording();
    let failure = reasoner
        .turn(request(&["model-a"]), sink)
        .await
        .unwrap_err();
    assert!(matches!(failure.error, ReasonerError::Protocol(_)));
    let spent = failure.usage.spent;
    assert_eq!(
        (spent.calls, spent.priced_micros, spent.unpriced),
        (1, 100, true)
    );
}

#[tokio::test]
async fn a_turn_stopped_mid_stream_counts_what_its_call_was_billed() {
    let only = priced("openrouter");
    only.script(Script::Hang(vec![used(100), text("Half")]));
    let reasoner = reasoner(&[only], &[]);
    let asked = request(&["model-a"]);
    let cancel = asked.cancel.clone();
    let sink: TurnSink = Arc::new(move |_| cancel.cancel());
    let outcome = reasoner.turn(asked, sink).await.unwrap();
    assert_eq!(outcome.stop, StopReason::Cancelled);
    let spent = outcome.usage.spent;
    assert_eq!(
        (spent.calls, spent.priced_micros, spent.unpriced),
        (1, 100, true)
    );
}

#[tokio::test]
async fn a_turn_stopped_once_sent_but_before_any_answer_is_a_call_of_unknown_cost() {
    let only = priced("openrouter");
    only.script(Script::Hang(Vec::new()));
    let reasoner = reasoner(&[Arc::clone(&only)], &[]);
    let asked = request(&["model-a"]);
    let cancel = asked.cancel.clone();
    let sent = Arc::clone(&only);
    let stop = tokio::spawn(async move {
        while sent.requests().is_empty() {
            tokio::task::yield_now().await;
        }
        cancel.cancel();
    });
    let (sink, _) = recording();
    let outcome = reasoner.turn(asked, sink).await.unwrap();
    stop.await.unwrap();
    assert_eq!(outcome.stop, StopReason::Cancelled);
    assert_eq!(
        (outcome.usage.spent.calls, outcome.usage.spent.cost_micros()),
        (1, None)
    );
}

#[test]
fn leviath_s_sent_tags_never_reach_the_user() {
    let labelled = |kind| ProviderError::labelled(kind, "calling", "it failed");
    let tagged = [
        (labelled(FailureKind::Timeout).after_send(), "[sent] "),
        (labelled(FailureKind::Timeout).before_send(), "[not-sent] "),
        (
            ProviderError::unsent("the stage gave no input"),
            "[not-sent] ",
        ),
        (
            ProviderError::Unavailable {
                reason: UnavailableReason::AuthFailed,
                detail: "HTTP 401: no".to_string(),
            }
            .before_send(),
            "[not-sent] ",
        ),
        // What Leviath's crate-private `with_request_sent(None)` writes on
        // an error whose kind would otherwise answer.
        (
            ProviderError::ApiError("[bad-request] [sent-unknown] HTTP 400: no".to_string()),
            "[sent-unknown] ",
        ),
    ];
    for (error, tag) in &tagged {
        let raw = error.to_string();
        assert!(raw.contains(tag), "{raw}");
        assert_eq!(shown(error), raw.replacen(tag, "", 1), "{raw}");
        let said = format!("{:?}", reasoner_error(error, "m on OpenRouter"));
        assert!(!said.contains(tag.trim()), "{said}");
    }
    // The kind's label stays, and so does a provider's own bracketed word.
    let error = ProviderError::ApiError("[bad-request] HTTP 400: field [sent] is bad".to_string())
        .after_send();
    assert_eq!(
        shown(&error),
        "API error: [bad-request] HTTP 400: field [sent] is bad"
    );
}

#[tokio::test]
async fn a_reply_that_broke_off_says_so_without_the_sent_tag() {
    let first = Arc::new(FakeProvider::new("openrouter", &["model-a"]));
    first.script(Script::Chunks(vec![
        Ok(text("Half")),
        Err(
            ProviderError::labelled(FailureKind::ConnectionDropped, "reading", "reset")
                .after_send(),
        ),
    ]));
    let reasoner = reasoner(&[first], &[]);
    let (sink, _) = recording();
    let error = reasoner
        .turn(request(&["model-a"]), sink)
        .await
        .unwrap_err()
        .error;
    let ReasonerError::Transport(text) = &error else {
        panic!("{error:?}");
    };
    assert!(text.contains("[connection-dropped] reading"), "{text}");
    assert!(!text.contains("[sent]"), "{text}");
}
