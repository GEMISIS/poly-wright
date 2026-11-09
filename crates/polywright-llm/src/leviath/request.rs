//! Turning a [`TurnRequest`] into a Leviath [`InferenceRequest`] for one
//! provider and model.
//!
//! The layout is a Leviath run's own:
//!
//! - the system prompt is the agent's instructions, then the context regions
//!   as Leviath's assembly lays them out ([`assemble_system`]): labelled,
//!   most stable first, each its own block with its cache hint;
//! - the stored parts those regions hold travel in one user message ahead of
//!   the conversation, each after a pointer naming its region and key;
//! - the history follows as messages: what the user said (with the parts
//!   they attached), what the agent said, the agent's tool calls, and the
//!   tools' results. An agent turn's text and its calls are one assistant
//!   message, as every provider expects them; consecutive results are one
//!   user message;
//! - a sealed reasoning blob rides on the assistant message it precedes
//!   ([`Message::reasoning`]), and only the provider that sealed it replays
//!   it. A reasoning item from before this client ran on Leviath (an
//!   [`TurnItem::Opaque`] Responses item from Meta) is sealed for Meta, so it
//!   replays there and nowhere else.
//!
//! What each stored part becomes is Leviath's decision
//! ([`hydrate_request`]), from what the model takes ([`Provider::mime`]) and
//! what its provider documents ([`Provider::media_limits`]): its bytes when
//! the model takes its type, and otherwise its stand-in text. The bytes are
//! read here, from the request's [`BlobSource`](polywright_backend::BlobSource),
//! so this runs on the blocking pool.

use leviath_core::Effort;
use leviath_core::context::{PartBlock, SystemBlock, assemble_system, labelled};
use leviath_core::mime::{BlobRef, MimeRegistry, Part};
use leviath_core::region::Region;
use leviath_core::{CacheHint, Volatility};
use leviath_providers::mime::{Hydration, hydrate_request};
use leviath_providers::responses::reasoning;
use leviath_providers::{
    ContentBlock, InferenceRequest, LimitsSource, Message, MessageContent, ModelCapabilities,
    Provider, flatten_tool_turns,
};
use leviath_runtime::pipeline::with_effort;
use polywright_backend::{ToolSpec, TurnItem, TurnRequest, region_text};
use serde_json::Value;

/// The most bytes of stored media one request carries before the oldest
/// parts become stand-ins, unless the provider documents less: Leviath's own
/// default for a run.
pub(crate) const MAX_MEDIA_BYTES: u64 = 20 * 1024 * 1024;

/// Why a part goes inline rather than by file id.
const WHY_INLINE: &str = "PolyWright sends media inline, never uploaded";

/// The sampling temperature a Leviath stage runs at when it names none.
pub(crate) const STAGE_TEMPERATURE: f32 = 0.7;

/// How long one call may take, end to end: a high effort can think for
/// minutes before it answers.
pub(crate) const REQUEST_TIMEOUT_SECS: u64 = 600;

/// The provider a legacy Responses reasoning item came from: every one in a
/// transcript was made by Meta's Model API.
const LEGACY_REASONING_PROVIDER: &str = "meta";

/// The request for `request` on `provider`'s `model`. Reads the bytes of the
/// stored parts it sends natively, so it runs on the blocking pool.
pub(crate) fn inference_request(
    request: &TurnRequest,
    provider: &dyn Provider,
    model: &str,
) -> InferenceRequest {
    let caps = provider.capabilities(model);
    let assembly = assemble_system(&request.context, plain_blocks);
    let mut system = vec![SystemBlock {
        text: request.instructions.clone(),
        cache_hint: CacheHint::Always,
        region: String::new(),
        volatility: Volatility::Stable,
    }];
    system.extend(assembly.blocks);

    let mut messages = Vec::new();
    if !assembly.lifted.is_empty() {
        let blocks = assembly
            .lifted
            .iter()
            .filter_map(|block| match block {
                PartBlock::Text(text) => Some(ContentBlock::Text { text: text.clone() }),
                PartBlock::Stored(part) => ContentBlock::mime(part),
            })
            .collect();
        messages.push(message("user", MessageContent::Blocks(blocks)));
    }
    messages.extend(history(&request.history));

    let mut tools: Vec<leviath_core::Tool> = request.tools.iter().map(tool).collect();
    if !caps.supports_tools {
        // Refused for any function call, the history's included: what the
        // tools did reaches the model as prose instead.
        messages = flatten_tool_turns(messages);
        tools.clear();
    }

    // Clamped to the model's own limit only when that limit is known; for a
    // model the provider knows nothing of, its limit is a placeholder, and
    // the cap asked for goes as asked.
    let cap = caps.max_output_tokens.max(1);
    let known = limits_known(provider, &caps);
    let max_tokens = request
        .max_output_tokens
        .map_or(cap, |wanted| match known {
            true => (wanted as usize).min(cap),
            false => wanted as usize,
        })
        .max(1);
    let temperature = match caps.supports_temperature {
        true => STAGE_TEMPERATURE,
        false => 0.0,
    };
    // The effort in this provider's own spelling for this model, as a
    // Leviath stage sends it; nothing for a model that takes no such control.
    let effort = request
        .effort
        .as_deref()
        .and_then(|effort| Effort::parse(effort.trim()));
    let params = with_effort(serde_json::Map::new(), provider, model, effort);
    let extra = match params.is_empty() {
        true => Value::Null,
        false => Value::Object(params),
    };

    let mut built = InferenceRequest {
        system,
        messages,
        model: model.to_string(),
        max_tokens,
        temperature,
        tools,
        extra,
        request_timeout_secs: Some(REQUEST_TIMEOUT_SECS),
    };
    hydrate(&mut built, request, provider, model);
    built
}

/// A model name no provider serves, for asking a provider what it answers
/// when it knows nothing of the model.
const NO_SUCH_MODEL: &str = "\u{0}no-such-model\u{0}";

/// Whether `caps` are what the provider knows of the model rather than its
/// placeholder for one it does not know: read from its listing or set by the
/// operator, or a table row that differs from its answer for no model at
/// all (the test Leviath's own `serves_model` makes).
fn limits_known(provider: &dyn Provider, caps: &ModelCapabilities) -> bool {
    caps.limits_source != LimitsSource::Builtin || *caps != provider.capabilities(NO_SUCH_MODEL)
}

/// A region Leviath's assembly hands back rather than rendering itself (a
/// conversation or a scripted one), as its text under its name. The history
/// travels as messages of its own, so such a region is only ever context.
fn plain_blocks(region: &Region, blocks: &mut Vec<SystemBlock>) {
    blocks.push(SystemBlock {
        text: labelled(region, &region_text(region)),
        cache_hint: region.kind.cache_hint(),
        region: region.name.clone(),
        volatility: region.volatility,
    });
}

/// Fill the stored parts of `built` with what `model` should get, and drop
/// what became nothing more than the stand-in its pointer already says.
fn hydrate(
    built: &mut InferenceRequest,
    request: &TurnRequest,
    provider: &dyn Provider,
    model: &str,
) {
    let stand_ins = mime_stand_ins(&built.messages);
    if stand_ins.is_empty() {
        return;
    }
    let mime = provider.mime(model);
    let limits = provider.media_limits(model);
    let registry = MimeRegistry::builtin();
    let blobs = request.blobs.clone();
    let fetch = move |blob: &BlobRef| blobs.fetch(blob);
    let hydration = Hydration {
        mime: &mime,
        registry: &registry,
        max_media_bytes: limits
            .inline_request_bytes
            .map_or(MAX_MEDIA_BYTES, |bytes| bytes.min(MAX_MEDIA_BYTES)),
        fetch: &fetch,
        limits,
        why_inline: WHY_INLINE,
    };
    hydrate_request(built, &hydration);
    // Back to front, so the positions still to visit stay where they were.
    for (message, block, stand_in) in stand_ins.into_iter().rev() {
        if let MessageContent::Blocks(blocks) = &mut built.messages[message].content
            && matches!(&blocks[block], ContentBlock::Text { text } if *text == stand_in)
        {
            blocks.remove(block);
        }
    }
}

/// Where every mime block in `messages` is, with its stand-in text.
fn mime_stand_ins(messages: &[Message]) -> Vec<(usize, usize, String)> {
    let mut found = Vec::new();
    for (index, message) in messages.iter().enumerate() {
        let MessageContent::Blocks(blocks) = &message.content else {
            continue;
        };
        for (position, block) in blocks.iter().enumerate() {
            if let Some(stand_in) = block.stand_in() {
                found.push((index, position, stand_in.to_string()));
            }
        }
    }
    found
}

/// The conversation so far, as messages.
fn history(items: &[TurnItem]) -> Vec<Message> {
    let mut messages = Vec::new();
    let mut turn = AgentTurn::default();
    let mut results: Vec<ContentBlock> = Vec::new();
    for item in items {
        if !matches!(item, TurnItem::ToolResult { .. }) {
            flush_results(&mut results, &mut messages);
        }
        match item {
            TurnItem::User { text, parts } => {
                turn.flush(&mut messages);
                messages.push(user(text, parts));
            }
            TurnItem::ToolResult {
                id,
                output,
                is_error,
            } => {
                turn.flush(&mut messages);
                results.push(ContentBlock::ToolResult {
                    tool_use_id: id.clone(),
                    content: output.clone(),
                    is_error: *is_error,
                });
            }
            TurnItem::Reasoning { blob } => turn.blob = Some(blob.clone()),
            TurnItem::Opaque { item } => turn.legacy(item),
            TurnItem::Agent { text } => turn.blocks.push(ContentBlock::Text { text: text.clone() }),
            TurnItem::ToolCall {
                id,
                name,
                arguments,
                thought_signature,
            } => turn.blocks.push(ContentBlock::ToolUse {
                id: id.clone(),
                name: name.clone(),
                input: arguments.clone(),
                thought_signature: thought_signature.clone(),
            }),
        }
    }
    flush_results(&mut results, &mut messages);
    turn.flush(&mut messages);
    messages
}

/// The tool results gathered so far, as one user message.
fn flush_results(results: &mut Vec<ContentBlock>, messages: &mut Vec<Message>) {
    if !results.is_empty() {
        messages.push(message(
            "user",
            MessageContent::Blocks(std::mem::take(results)),
        ));
    }
}

/// One agent turn being gathered: its sealed reasoning, its text and its
/// tool calls, which become one assistant message.
#[derive(Default)]
struct AgentTurn {
    /// The sealed blob the turn carries, when one came with it.
    blob: Option<String>,
    /// The encrypted content of legacy Responses reasoning items.
    legacy: Vec<String>,
    /// Its text and its calls, in order.
    blocks: Vec<ContentBlock>,
}

impl AgentTurn {
    /// Keep a legacy provider item's sealed reasoning; any other item is one
    /// this client can no longer replay, and is dropped.
    fn legacy(&mut self, item: &Value) {
        if item.get("type").and_then(Value::as_str) == Some("reasoning")
            && let Some(content) = item.get("encrypted_content").and_then(Value::as_str)
        {
            self.legacy.push(content.to_string());
        }
    }

    /// The turn as an assistant message, if it said or did anything. A
    /// reasoning blob with nothing after it is dropped: a provider refuses
    /// reasoning that is not followed by a message or a call.
    fn flush(&mut self, messages: &mut Vec<Message>) {
        let blob = self.blob.take();
        let legacy = std::mem::take(&mut self.legacy);
        let blocks = std::mem::take(&mut self.blocks);
        if blocks.is_empty() {
            return;
        }
        let content = match blocks.as_slice() {
            [ContentBlock::Text { text }] => MessageContent::Text(text.clone()),
            _ => MessageContent::Blocks(blocks),
        };
        let mut assistant = message("assistant", content);
        assistant.reasoning = blob.or_else(|| reasoning::seal(LEGACY_REASONING_PROVIDER, &legacy));
        messages.push(assistant);
    }
}

/// What the user said, with what they attached: each part's stand-in after
/// the text, and a stored part's reference after its stand-in, for
/// hydration to fill.
fn user(text: &str, parts: &[Part]) -> Message {
    if parts.is_empty() {
        return message("user", MessageContent::Text(text.to_string()));
    }
    let mut blocks = vec![ContentBlock::Text {
        text: text.to_string(),
    }];
    for part in parts {
        blocks.push(ContentBlock::Text {
            text: part.stand_in(),
        });
        blocks.extend(ContentBlock::mime(part));
    }
    message("user", MessageContent::Blocks(blocks))
}

/// A message from `role`.
fn message(role: &str, content: MessageContent) -> Message {
    Message {
        role: role.to_string(),
        content,
        cache_breakpoint: false,
        reasoning: None,
    }
}

/// A tool, as Leviath declares one.
fn tool(spec: &ToolSpec) -> leviath_core::Tool {
    leviath_core::Tool {
        name: spec.name.clone(),
        description: spec.description.clone(),
        parameters: spec.parameters.clone(),
    }
}

#[cfg(test)]
mod tests;
