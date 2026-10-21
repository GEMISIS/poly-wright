//! Turning a [`TurnRequest`] into a Responses request body.
//!
//! The shape mirrors Leviath's working Meta provider:
//!
//! - `instructions` carries the agent's instructions; the context regions
//!   are laid out by Leviath's own assembly ([`assemble_system`]), each block
//!   its own `developer` input item, most stable first, since implicit prefix
//!   caching is the only caching there is;
//! - the stored parts those regions hold (pictures, clips, documents) follow
//!   in one `user` message, each after a line naming its region and key, as
//!   a Leviath run sends them;
//! - the history follows as `message`, `function_call` and
//!   `function_call_output` items, with opaque provider items (sealed
//!   reasoning) replayed exactly as they were received;
//! - tools are flat `function` tools, not Chat Completions' `{function: ..}`
//!   wrapper, with `strict: false` because not every schema meets the strict
//!   subset;
//! - `store: false` with `include: ["reasoning.encrypted_content"]`, Meta's
//!   documented stateless replay: nothing is kept on Meta's servers, and the
//!   reasoning comes back sealed so the next turn can hand it back.
//!
//! What each stored part becomes, in the context or attached to a user
//! message, is Leviath's decision ([`hydrate`]): an `input_image`,
//! `input_video` or `input_file` carrying its bytes as a data URI when the
//! model's input types take its type, and otherwise its stand-in text, such
//! as `[image/png 640x480, 12 KB] cat.png`, which tells the agent the part is
//! there and that it can't see it. The bytes are read here, from the
//! request's [`BlobSource`], and nowhere else.
//!
//! Never sent, because Meta answers 400 or ignores them: `stop`, `logit_bias`,
//! `n`, `logprobs`, `top_logprobs`, `max_tokens`, `max_completion_tokens`,
//! `truncation: "auto"` and a reasoning effort of `none`.

use leviath_core::context::{PartBlock, SystemBlock, assemble_system, labelled};
use leviath_core::mime::hydrate::{
    Family, Hydration, MimeSlot, Outcome, data_uri, family_of, hydrate,
};
use leviath_core::mime::{BlobRef, Delivery, MimeRegistry, Part};
use leviath_core::region::Region;
use polywright_backend::{BlobSource, ToolSpec, TurnItem, TurnRequest, region_text};
use serde_json::{Map, Value, json};

/// The smallest output cap Meta accepts.
const MIN_OUTPUT_TOKENS: u32 = 16;

/// The most bytes of stored media one request carries before the oldest
/// parts become stand-ins: Meta takes 50 MB inline, and base64 makes the
/// bytes a third larger on the wire.
pub(crate) const MAX_MEDIA_BYTES: u64 = 36_000_000;

/// The types Meta takes only as an uploaded file: it answers inline audio
/// with a 200 and drops it unread (meta-model-cookbook#59).
const FILE_ONLY: &[&str] = &["audio/*"];

/// Why a part goes inline rather than by file id.
const WHY_INLINE: &str = "PolyWright sends media inline, never uploaded";

/// The request body for `request`. Reads the bytes of the stored parts it
/// sends natively, so it runs on the blocking pool.
pub(crate) fn body(request: &TurnRequest) -> Value {
    let assembly = assemble_system(&request.context, plain_blocks);
    let mut input: Vec<Value> = assembly
        .blocks
        .iter()
        .map(|block| message("developer", "input_text", &block.text))
        .collect();
    let lifted = assembly.lifted.iter().filter_map(|block| match block {
        PartBlock::Stored(part) => Some(*part),
        PartBlock::Text(_) => None,
    });
    let attached = request.history.iter().flat_map(|item| match item {
        TurnItem::User { parts, .. } => parts.as_slice(),
        _ => &[],
    });
    let stored: Vec<&Part> = lifted.chain(attached).collect();
    let mut outcomes = hydrated(&stored, &request.input_types, &request.blobs).into_iter();
    if !assembly.lifted.is_empty() {
        let content: Vec<Value> = assembly
            .lifted
            .iter()
            .filter_map(|block| match block {
                PartBlock::Text(text) => Some(text_part(text)),
                PartBlock::Stored(part) => native(part, outcomes.next()),
            })
            .collect();
        input.push(json!({ "type": "message", "role": "user", "content": content }));
    }
    input.extend(
        request
            .history
            .iter()
            .map(|item| history_item(item, &mut outcomes)),
    );

    let mut body = Map::new();
    body.insert("model".to_string(), json!(request.model));
    body.insert("store".to_string(), json!(false));
    body.insert("stream".to_string(), json!(true));
    body.insert("instructions".to_string(), json!(request.instructions));
    body.insert("input".to_string(), Value::Array(input));
    body.insert(
        "include".to_string(),
        json!(["reasoning.encrypted_content"]),
    );
    body.insert(
        "reasoning".to_string(),
        reasoning(request.effort.as_deref()),
    );
    if let Some(cap) = request.max_output_tokens {
        body.insert(
            "max_output_tokens".to_string(),
            json!(cap.max(MIN_OUTPUT_TOKENS)),
        );
    }
    if !request.tools.is_empty() {
        body.insert(
            "tools".to_string(),
            Value::Array(request.tools.iter().map(tool_item).collect()),
        );
        // The only choice Meta takes; parallel calls are its default, stated
        // so a turn can fan out reads.
        body.insert("tool_choice".to_string(), json!("auto"));
        body.insert("parallel_tool_calls".to_string(), json!(true));
    }
    Value::Object(body)
}

/// The `reasoning` block: the effort when one worth sending is set, and a
/// summary request so the thinking line has something to show.
///
/// Muse Spark always reasons and refuses an effort of `none`, so that is
/// dropped rather than sent.
fn reasoning(effort: Option<&str>) -> Value {
    let mut reasoning = Map::new();
    if let Some(effort) = effort
        .map(str::trim)
        .filter(|e| !e.is_empty() && *e != "none")
    {
        reasoning.insert("effort".to_string(), json!(effort));
    }
    reasoning.insert("summary".to_string(), json!("auto"));
    Value::Object(reasoning)
}

/// A region Leviath's assembly hands back rather than rendering itself (a
/// conversation or a scripted one), as its text under its name. The history
/// travels as items of its own, so such a region is only ever context here.
fn plain_blocks(region: &Region, blocks: &mut Vec<SystemBlock>) {
    blocks.push(SystemBlock {
        text: labelled(region, &region_text(region)),
        cache_hint: region.kind.cache_hint(),
        region: region.name.clone(),
        volatility: region.volatility,
    });
}

/// What each of `parts` becomes, in order: Leviath decides from the model's
/// `input` types, and the bytes come from `blobs`. A text file (Markdown, a
/// script) goes as its text: Muse takes `text/*`, so Leviath would send it
/// as an `input_file`, which Meta refuses ("Invalid upload request").
fn hydrated(parts: &[&Part], input: &[String], blobs: &BlobSource) -> Vec<Outcome> {
    let registry = MimeRegistry::builtin();
    let slots: Vec<MimeSlot<'_>> = parts
        .iter()
        .filter_map(|part| {
            part.blob().map(|blob| MimeSlot {
                part: blob,
                deliver: part.deliver.or_else(|| {
                    registry
                        .info(&blob.mime_type)
                        .text
                        .then_some(Delivery::Text)
                }),
                remote: false,
            })
        })
        .collect();
    let fetch = |blob: &BlobRef| blobs.fetch(blob);
    let hydration = Hydration {
        input,
        registry: &registry,
        max_media_bytes: MAX_MEDIA_BYTES,
        fetch: &fetch,
        inline_part_bytes: &[],
        file_only: FILE_ONLY,
        why_inline: WHY_INLINE,
    };
    hydrate(&slots, &hydration).0
}

/// A stored part as what it became: its bytes in the Responses part for its
/// family, or text when it became text other than its stand-in, which the
/// line before it already carries. `None` when nothing more is sent.
fn native(part: &Part, outcome: Option<Outcome>) -> Option<Value> {
    let blob = part.blob()?;
    match outcome? {
        Outcome::Data(data) => {
            let uri = data_uri(&blob.mime_type, &data);
            Some(match family_of(&blob.mime_type) {
                Family::Image => json!({ "type": "input_image", "image_url": uri }),
                Family::Video => json!({ "type": "input_video", "video_url": uri }),
                Family::Audio | Family::Document | Family::Other => json!({
                    "type": "input_file",
                    "filename": part.name.as_deref().unwrap_or_else(|| blob.short_sha()),
                    "file_data": uri,
                }),
            })
        }
        Outcome::Text(text) if text != blob.stand_in => Some(text_part(&text)),
        Outcome::Text(_) | Outcome::Remote => None,
    }
}

/// An `input_text` content part.
fn text_part(text: &str) -> Value {
    json!({ "type": "input_text", "text": text })
}

/// One history item, as the Responses input item it stands for. A user
/// message's parts follow its text, each as its stand-in (an inline one as
/// its text) and then what a stored one became, taking their outcomes from
/// `outcomes` in order.
fn history_item(item: &TurnItem, outcomes: &mut impl Iterator<Item = Outcome>) -> Value {
    match item {
        TurnItem::User { text, parts } => {
            let mut content = vec![text_part(text)];
            for part in parts {
                content.push(text_part(&part.stand_in()));
                if part.is_stored() {
                    content.extend(native(part, outcomes.next()));
                }
            }
            json!({ "type": "message", "role": "user", "content": content })
        }
        TurnItem::Agent { text } => message("assistant", "output_text", text),
        TurnItem::ToolCall {
            id,
            name,
            arguments,
        } => json!({
            "type": "function_call",
            // `call_id`, not the item id: only this one may be echoed back.
            "call_id": id,
            "name": name,
            // A JSON string, not an object.
            "arguments": arguments.to_string(),
        }),
        TurnItem::ToolResult {
            id,
            output,
            is_error,
        } => json!({
            "type": "function_call_output",
            "call_id": id,
            "output": tool_output(output, *is_error),
        }),
        TurnItem::Opaque { item } => item.clone(),
    }
}

/// A tool's output. The item has no error flag, so a failure is marked in the
/// text rather than presented to the model as a result.
fn tool_output(output: &str, is_error: bool) -> String {
    match is_error {
        true => format!("[error] {output}"),
        false => output.to_string(),
    }
}

/// A message item. What the model produced is `output_text`; what it is
/// given is `input_text`.
fn message(role: &str, part: &str, text: &str) -> Value {
    json!({
        "type": "message",
        "role": role,
        "content": [{ "type": part, "text": text }],
    })
}

/// A tool definition, in the flat Responses shape.
fn tool_item(tool: &ToolSpec) -> Value {
    json!({
        "type": "function",
        "name": tool.name,
        "description": tool.description,
        "parameters": tool.parameters,
        "strict": false,
    })
}

#[cfg(test)]
mod tests;
