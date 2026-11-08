//! Real turns against Meta's Model API. Opt in, and never part of the normal
//! suite or the coverage gate:
//!
//! ```text
//! POLYWRIGHT_LIVE_META=1 META_AI_API_KEY=... cargo test -p polywright-llm -- --ignored
//! ```
//!
//! `META_AI_BASE_URL` points it elsewhere. The key is read from the
//! environment through an empty in-memory credential store, so no OS
//! keychain item is ever read. Two small turns: the first must call a tool,
//! and the second replays it (reasoning items included) with the tool's
//! result, which is what proves the history round-trips.

use std::sync::{Arc, Mutex};

use polywright_backend::{
    CancelToken, Reasoner, StopReason, ToolSpec, TurnEvent, TurnItem, TurnRequest, TurnSink,
};
use polywright_core::settings::{DEFAULT_MODEL, MemorySettingsStore};
use polywright_llm::{BASE_URL_ENV, DEFAULT_BASE_URL, KeyringCredentials, MetaReasoner};

fn live() -> bool {
    std::env::var("POLYWRIGHT_LIVE_META").as_deref() == Ok("1")
        && std::env::var(polywright_llm::SHARED_KEY_ENV).is_ok()
}

fn turn(history: Vec<TurnItem>) -> TurnRequest {
    TurnRequest {
        instructions: "You are a terse test agent. Follow the user's instruction exactly."
            .to_string(),
        context: Vec::new(),
        history,
        tools: vec![ToolSpec {
            name: "get_time".to_string(),
            description: "The current time, as HH:MM.".to_string(),
            parameters: serde_json::json!({ "type": "object", "properties": {} }),
        }],
        model: DEFAULT_MODEL.to_string(),
        models: Vec::new(),
        input_types: Vec::new(),
        blobs: polywright_backend::BlobSource::default(),
        effort: Some("low".to_string()),
        max_output_tokens: Some(2048),
        cancel: CancelToken::new(),
    }
}

#[tokio::test]
#[ignore = "talks to Meta's Model API: set POLYWRIGHT_LIVE_META=1 and META_AI_API_KEY"]
async fn a_real_tool_turn_and_its_replay() {
    if !live() {
        eprintln!("skipped: POLYWRIGHT_LIVE_META=1 and META_AI_API_KEY are both required");
        return;
    }
    let store = keyring_core::mock::Store::new().expect("an in-memory store");
    let credentials =
        KeyringCredentials::with_store(store, Box::new(|name| std::env::var(name).ok()));
    let base = std::env::var(BASE_URL_ENV).unwrap_or_else(|_| DEFAULT_BASE_URL.to_string());
    let reasoner = MetaReasoner::new(
        Arc::new(credentials),
        Arc::new(MemorySettingsStore::default()),
        base,
    );
    let events = Arc::new(Mutex::new(Vec::new()));
    let seen = Arc::clone(&events);
    let sink: TurnSink = Arc::new(move |event| seen.lock().unwrap().push(event));

    let mut history = vec![TurnItem::user(
        "Call the get_time tool once. Do not answer until you have its result.",
    )];
    let first = reasoner
        .turn(turn(history.clone()), Arc::clone(&sink))
        .await
        .expect("the first turn");
    eprintln!("first turn: {first:#?}");
    assert_eq!(first.stop, StopReason::ToolUse);
    let call = first
        .items
        .iter()
        .find_map(|item| match item {
            TurnItem::ToolCall { id, name, .. } if name == "get_time" => Some(id.clone()),
            _ => None,
        })
        .expect("a get_time call");
    assert!(
        events
            .lock()
            .unwrap()
            .iter()
            .any(|e| matches!(e, TurnEvent::ToolCallStarted { name, .. } if name == "get_time"))
    );

    history.extend(first.items);
    history.push(TurnItem::ToolResult {
        id: call,
        output: "12:34".to_string(),
        is_error: false,
    });
    let second = reasoner
        .turn(turn(history), sink)
        .await
        .expect("the replayed turn");
    eprintln!("second turn: {second:#?}");
    assert_eq!(second.stop, StopReason::EndTurn);
    assert!(
        second
            .items
            .iter()
            .any(|item| matches!(item, TurnItem::Agent { text } if text.contains("12:34"))),
        "the reply uses the tool's result"
    );
    let thinking = events
        .lock()
        .unwrap()
        .iter()
        .filter(|e| matches!(e, TurnEvent::ThinkingDelta(_)))
        .count();
    eprintln!("reasoning-summary deltas streamed: {thinking}");
}
