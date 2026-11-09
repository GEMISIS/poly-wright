//! The requests a turn becomes, for each provider and model.

use std::sync::Arc;

use leviath_core::mime::{Blob, MimeRegistry, MimeType, Part};
use leviath_core::region::{EntryContent, Volatility};
use leviath_providers::files::MediaLimits;
use polywright_backend::{BlobSource, CancelToken, keyed_region, pinned_region, put};
use serde_json::json;

use super::*;
use crate::leviath::fake::FakeProvider;

fn turn(history: Vec<TurnItem>) -> TurnRequest {
    TurnRequest {
        instructions: "You are the Project Agent.".to_string(),
        context: vec![
            pinned_region("files", Volatility::Rewritten, 100, "src/".to_string()),
            pinned_region("project", Volatility::Stable, 100, "name".to_string()),
        ],
        history,
        tools: vec![ToolSpec {
            name: "read_file".to_string(),
            description: "Read a file.".to_string(),
            parameters: json!({ "type": "object" }),
        }],
        models: Vec::new(),
        blobs: BlobSource::default(),
        effort: Some(" low ".to_string()),
        max_output_tokens: Some(8192),
        cancel: CancelToken::new(),
    }
}

fn picture() -> Part {
    let blob = Blob::new(MimeType::parse("image/png").unwrap(), b"png-bytes".to_vec())
        .named("cat.png")
        .describe(&MimeRegistry::builtin());
    Part::stored(blob).named("cat.png")
}

fn blocks(message: &Message) -> &[ContentBlock] {
    match &message.content {
        MessageContent::Blocks(blocks) => blocks,
        MessageContent::Text(text) => panic!("text, not blocks: {text}"),
    }
}

fn text(message: &Message) -> &str {
    match &message.content {
        MessageContent::Text(text) => text,
        MessageContent::Blocks(blocks) => panic!("blocks, not text: {blocks:?}"),
    }
}

#[test]
fn the_instructions_lead_the_system_prompt_and_the_regions_follow_most_stable_first() {
    let provider = FakeProvider::new("openrouter", &["model-a"]);
    let built = inference_request(&turn(vec![TurnItem::user("hi")]), &provider, "model-a");
    assert_eq!(built.model, "model-a");
    assert_eq!(built.system[0].text, "You are the Project Agent.");
    assert_eq!(built.system[0].cache_hint, CacheHint::Always);
    assert_eq!(built.system[0].region, "");
    assert!(built.system[1].text.contains("name"), "{:?}", built.system);
    assert_eq!(built.system[1].region, "project");
    assert_eq!(built.system[2].region, "files");
    assert_eq!(built.messages.len(), 1);
    assert_eq!(built.messages[0].role, "user");
    assert_eq!(text(&built.messages[0]), "hi");
    assert_eq!(built.request_timeout_secs, Some(REQUEST_TIMEOUT_SECS));
    assert_eq!(built.temperature, STAGE_TEMPERATURE);
    assert_eq!(built.tools.len(), 1);
    assert_eq!(built.tools[0].name, "read_file");
    assert_eq!(built.tools[0].description, "Read a file.");
    assert_eq!(built.tools[0].parameters, json!({ "type": "object" }));
    assert_eq!(built.extra, json!({ "reasoning": { "effort": "low" } }));
}

#[test]
fn the_history_becomes_messages_with_an_agent_turn_as_one_assistant_message() {
    let provider = FakeProvider::new("openrouter", &["model-a"]);
    let history = vec![
        TurnItem::user("Read the readme"),
        TurnItem::Reasoning {
            blob: "sealed-1".to_string(),
        },
        TurnItem::Agent {
            text: "Reading it.".to_string(),
        },
        TurnItem::ToolCall {
            id: "call_1".to_string(),
            name: "read_file".to_string(),
            arguments: json!({ "path": "README.md" }),
            thought_signature: None,
        },
        TurnItem::ToolCall {
            id: "call_2".to_string(),
            name: "read_file".to_string(),
            arguments: json!({ "path": "../secret" }),
            thought_signature: None,
        },
        TurnItem::ToolResult {
            id: "call_1".to_string(),
            output: "# Todo".to_string(),
            is_error: false,
        },
        TurnItem::ToolResult {
            id: "call_2".to_string(),
            output: "outside the project".to_string(),
            is_error: true,
        },
        TurnItem::Agent {
            text: "Done.".to_string(),
        },
        TurnItem::user("Thanks"),
    ];
    let built = inference_request(&turn(history), &provider, "model-a");
    let roles: Vec<&str> = built.messages.iter().map(|m| m.role.as_str()).collect();
    assert_eq!(roles, ["user", "assistant", "user", "assistant", "user"]);

    // The model is the one named, so a provider that replays reasoning only to
    // the same concrete model can match it.
    assert_eq!(built.model, "model-a");
    // The blob rides on the assistant message that carries the tool calls.
    let calls = &built.messages[1];
    assert_eq!(calls.reasoning.as_deref(), Some("sealed-1"));
    assert!(
        blocks(calls)
            .iter()
            .any(|block| matches!(block, ContentBlock::ToolUse { .. }))
    );
    assert_eq!(
        blocks(calls),
        [
            ContentBlock::Text {
                text: "Reading it.".to_string()
            },
            ContentBlock::ToolUse {
                id: "call_1".to_string(),
                name: "read_file".to_string(),
                input: json!({ "path": "README.md" }),
                thought_signature: None,
            },
            ContentBlock::ToolUse {
                id: "call_2".to_string(),
                name: "read_file".to_string(),
                input: json!({ "path": "../secret" }),
                thought_signature: None,
            },
        ]
    );
    assert_eq!(
        blocks(&built.messages[2]),
        [
            ContentBlock::ToolResult {
                tool_use_id: "call_1".to_string(),
                content: "# Todo".to_string(),
                is_error: false,
            },
            ContentBlock::ToolResult {
                tool_use_id: "call_2".to_string(),
                content: "outside the project".to_string(),
                is_error: true,
            },
        ]
    );
    assert_eq!(text(&built.messages[3]), "Done.");
    assert_eq!(built.messages[3].reasoning, None);
    assert_eq!(text(&built.messages[4]), "Thanks");
}

#[test]
fn a_history_ending_on_tool_results_ends_on_them() {
    let provider = FakeProvider::new("openrouter", &["model-a"]);
    let history = vec![
        TurnItem::user("Go"),
        TurnItem::ToolCall {
            id: "call_1".to_string(),
            name: "read_file".to_string(),
            arguments: json!({}),
            thought_signature: None,
        },
        TurnItem::ToolResult {
            id: "call_1".to_string(),
            output: "ok".to_string(),
            is_error: false,
        },
    ];
    let built = inference_request(&turn(history), &provider, "model-a");
    assert_eq!(built.messages.len(), 3);
    assert!(matches!(
        blocks(&built.messages[2])[0],
        ContentBlock::ToolResult { .. }
    ));
}

#[test]
fn reasoning_with_nothing_after_it_is_dropped() {
    let provider = FakeProvider::new("openrouter", &["model-a"]);
    let history = vec![
        TurnItem::user("Go"),
        TurnItem::Reasoning {
            blob: "orphan".to_string(),
        },
        TurnItem::user("Again"),
        TurnItem::Reasoning {
            blob: "trailing".to_string(),
        },
    ];
    let built = inference_request(&turn(history), &provider, "model-a");
    let roles: Vec<&str> = built.messages.iter().map(|m| m.role.as_str()).collect();
    assert_eq!(roles, ["user", "user"]);
}

#[test]
fn a_legacy_reasoning_item_is_sealed_for_meta_and_replays_there_only() {
    let provider = FakeProvider::new("openrouter", &["model-a"]);
    let history = vec![
        TurnItem::user("Read it"),
        TurnItem::Opaque {
            item: json!({
                "id": "rs_1",
                "type": "reasoning",
                "encrypted_content": "sealed-by-meta",
                "summary": [],
            }),
        },
        // Not reasoning, or reasoning without its content: nothing to replay.
        TurnItem::Opaque {
            item: json!({ "type": "web_search_call" }),
        },
        TurnItem::Opaque {
            item: json!({ "type": "reasoning" }),
        },
        TurnItem::Agent {
            text: "Read.".to_string(),
        },
        TurnItem::Opaque {
            item: json!({ "type": "message" }),
        },
        TurnItem::Agent {
            text: "Again.".to_string(),
        },
    ];
    let built = inference_request(&turn(history), &provider, "model-a");
    let blob = built.messages[1].reasoning.clone().expect("sealed");
    assert_eq!(reasoning::items_for("meta", &blob), ["sealed-by-meta"]);
    assert!(reasoning::items_for("openrouter", &blob).is_empty());
    assert!(reasoning::items_for("codex", &blob).is_empty());
    // One agent turn: both texts, nothing sealed for the second.
    assert_eq!(built.messages.len(), 2);
    assert_eq!(blocks(&built.messages[1]).len(), 2);
}

#[test]
fn a_stored_picture_goes_as_bytes_to_a_model_that_sees() {
    let provider = FakeProvider::new("openrouter", &["model-a"]).taking(&["text/*", "image/*"]);
    let mut request = turn(vec![TurnItem::User {
        text: "Like this".to_string(),
        parts: vec![picture()],
    }]);
    request.blobs = BlobSource::new(|_| Some(Arc::from(&b"png-bytes"[..])));
    let built = inference_request(&request, &provider, "model-a");
    let sent = blocks(&built.messages[0]);
    assert_eq!(sent.len(), 3, "{sent:?}");
    assert_eq!(
        sent[0],
        ContentBlock::Text {
            text: "Like this".to_string()
        }
    );
    assert_eq!(sent[1].as_text_block(), Some(picture().stand_in().as_str()));
    assert!(sent[2].is_hydrated_mime(), "{:?}", sent[2]);
}

#[test]
fn a_stored_picture_is_only_its_stand_in_to_a_model_that_cannot_see() {
    let provider = FakeProvider::new("openrouter", &["model-a"]);
    let mut request = turn(vec![TurnItem::User {
        text: "Like this".to_string(),
        parts: vec![picture(), Part::text("and a note")],
    }]);
    request.blobs = BlobSource::new(|_| Some(Arc::from(&b"png-bytes"[..])));
    let built = inference_request(&request, &provider, "model-a");
    let sent = blocks(&built.messages[0]);
    let texts: Vec<Option<&str>> = sent.iter().map(ContentBlock::as_text_block).collect();
    assert_eq!(
        texts,
        [
            Some("Like this"),
            Some(picture().stand_in().as_str()),
            Some("and a note"),
        ]
    );
}

#[test]
fn a_regions_stored_parts_lead_the_messages_after_their_pointers() {
    let provider = FakeProvider::new("openrouter", &["model-a"]).taking(&["image/*"]);
    let mut art = keyed_region("art", "Art.", Volatility::Stable, 10_000, None);
    put(&mut art, "cat", EntryContent::from_parts(vec![picture()]));
    let mut request = turn(vec![TurnItem::user("Use it")]);
    request.context.push(art);
    request.blobs = BlobSource::new(|_| Some(Arc::from(&b"png-bytes"[..])));
    let built = inference_request(&request, &provider, "model-a");
    let lifted = blocks(&built.messages[0]);
    assert_eq!(built.messages[0].role, "user");
    assert_eq!(lifted.len(), 2, "{lifted:?}");
    let pointer = lifted[0].as_text_block().unwrap();
    assert!(pointer.starts_with("[art / cat] "), "{pointer}");
    assert!(lifted[1].is_hydrated_mime());
    assert_eq!(text(&built.messages[1]), "Use it");
}

#[test]
fn media_over_the_providers_documented_limit_becomes_its_stand_in() {
    let mut provider = FakeProvider::new("openrouter", &["model-a"]).taking(&["text/*", "image/*"]);
    provider.limits = MediaLimits {
        inline_request_bytes: Some(4),
        ..MediaLimits::NONE
    };
    let mut request = turn(vec![TurnItem::User {
        text: "Like this".to_string(),
        parts: vec![picture()],
    }]);
    request.blobs = BlobSource::new(|_| Some(Arc::from(&b"png-bytes"[..])));
    let built = inference_request(&request, &provider, "model-a");
    let sent = blocks(&built.messages[0]);
    assert!(
        sent.iter().all(|block| !block.is_hydrated_mime()),
        "{sent:?}"
    );
    assert!(sent.len() >= 2, "{sent:?}");
}

#[test]

fn the_output_cap_is_clamped_to_a_known_models_limit_and_defaults_to_it() {
    let mut provider = FakeProvider::new("openrouter", &["model-a"]);
    provider.caps.max_output_tokens = 1000;
    let mut request = turn(vec![TurnItem::user("hi")]);
    let cap = |request: &TurnRequest, provider: &FakeProvider, model: &str| {
        inference_request(request, provider, model).max_tokens
    };
    assert_eq!(cap(&request, &provider, "model-a"), 1000);
    request.max_output_tokens = Some(300);
    assert_eq!(cap(&request, &provider, "model-a"), 300);
    request.max_output_tokens = None;
    assert_eq!(cap(&request, &provider, "model-a"), 1000);
    request.max_output_tokens = Some(0);
    assert_eq!(cap(&request, &provider, "model-a"), 1);
}

#[test]
fn an_unknown_models_placeholder_limit_never_cuts_the_cap() {
    let provider = FakeProvider::new("openrouter", &["model-a"]);
    let mut request = turn(vec![TurnItem::user("hi")]);
    // Leviath's placeholder is 4096; the 8192 asked for goes as asked.
    assert_eq!(
        inference_request(&request, &provider, "unknown").max_tokens,
        8192
    );
    request.max_output_tokens = None;
    assert_eq!(
        inference_request(&request, &provider, "unknown").max_tokens,
        4096
    );
    // A limit read from the provider's listing is known, served or not.
    let mut listed = FakeProvider::new("openrouter", &["model-a"]);
    listed.caps.limits_source = leviath_providers::LimitsSource::Api;
    listed.caps.max_output_tokens = 2000;
    request.max_output_tokens = Some(8192);
    assert_eq!(
        inference_request(&request, &listed, "model-a").max_tokens,
        2000
    );
}

#[test]
fn a_tool_calls_signature_replays_with_it() {
    let provider = FakeProvider::new("openrouter", &["model-a"]);
    let history = vec![
        TurnItem::user("Go"),
        TurnItem::ToolCall {
            id: "call_1".to_string(),
            name: "read_file".to_string(),
            arguments: json!({}),
            thought_signature: Some("sig-1".to_string()),
        },
    ];
    let built = inference_request(&turn(history), &provider, "model-a");
    assert!(matches!(
        &blocks(&built.messages[1])[0],
        ContentBlock::ToolUse { thought_signature: Some(sig), .. } if sig == "sig-1"
    ));
}

#[test]
fn a_model_without_temperature_or_effort_is_sent_neither() {
    let mut provider = FakeProvider::new("openrouter", &["no-effort"]);
    provider.caps.supports_temperature = false;
    let mut request = turn(vec![TurnItem::user("hi")]);
    let built = inference_request(&request, &provider, "no-effort");
    assert_eq!(built.temperature, 0.0);
    assert_eq!(built.extra, Value::Null);
    request.effort = Some("none".to_string());
    assert_eq!(
        inference_request(&request, &provider, "model-a").extra,
        Value::Null
    );
    request.effort = None;
    assert_eq!(
        inference_request(&request, &provider, "model-a").extra,
        Value::Null
    );
}

#[test]
fn a_model_without_tools_gets_the_tool_history_as_prose_and_no_tools() {
    let mut provider = FakeProvider::new("openrouter", &["model-a"]);
    provider.caps.supports_tools = false;
    let history = vec![
        TurnItem::user("Go"),
        TurnItem::ToolCall {
            id: "call_1".to_string(),
            name: "read_file".to_string(),
            arguments: json!({}),
            thought_signature: None,
        },
        TurnItem::ToolResult {
            id: "call_1".to_string(),
            output: "ok".to_string(),
            is_error: false,
        },
    ];
    let built = inference_request(&turn(history), &provider, "model-a");
    assert!(built.tools.is_empty());
    let any_tool_block = built.messages.iter().any(|message| match &message.content {
        MessageContent::Blocks(blocks) => blocks.iter().any(|block| {
            matches!(
                block,
                ContentBlock::ToolUse { .. } | ContentBlock::ToolResult { .. }
            )
        }),
        MessageContent::Text(_) => false,
    });
    assert!(!any_tool_block, "{:?}", built.messages);
}

/// The text a block carries, when it is a text block.
trait AsTextBlock {
    fn as_text_block(&self) -> Option<&str>;
}

impl AsTextBlock for ContentBlock {
    fn as_text_block(&self) -> Option<&str> {
        match self {
            ContentBlock::Text { text } => Some(text),
            _ => None,
        }
    }
}

#[test]
fn a_region_assembly_hands_back_is_sent_as_its_text() {
    let provider = FakeProvider::new("openrouter", &["model-a"]);
    let mut window = Region::new(
        "notes".to_string(),
        leviath_core::region::RegionKind::SlidingWindow {
            max_items: 4,
            eviction_strategy: Default::default(),
        },
        usize::MAX,
    );
    window.add_entry("kept", 1).unwrap();
    let mut request = turn(vec![TurnItem::user("hi")]);
    request.context = vec![window];
    let built = inference_request(&request, &provider, "model-a");
    assert_eq!(built.system[1].text, "## notes\nkept");
    assert_eq!(built.system[1].region, "notes");
}
