//! Turning a [`TurnRequest`] into a Responses request body.
//!
//! The shape mirrors Leviath's working Meta provider:
//!
//! - `instructions` carries the agent's instructions; each context block is
//!   its own `developer` input item, in the order given (stable first), since
//!   implicit prefix caching is the only caching there is;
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
//! Never sent, because Meta answers 400 or ignores them: `stop`, `logit_bias`,
//! `n`, `logprobs`, `top_logprobs`, `max_tokens`, `max_completion_tokens`,
//! `truncation: "auto"` and a reasoning effort of `none`.

use polywright_backend::{ContextBlock, ToolSpec, TurnItem, TurnRequest};
use serde_json::{Map, Value, json};

/// The smallest output cap Meta accepts.
const MIN_OUTPUT_TOKENS: u32 = 16;

/// The request body for `request`.
pub(crate) fn body(request: &TurnRequest) -> Value {
    let mut input: Vec<Value> = request.context.iter().map(context_item).collect();
    input.extend(request.history.iter().map(history_item));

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

/// A context block, as a `developer` item headed by its label.
fn context_item(block: &ContextBlock) -> Value {
    message(
        "developer",
        "input_text",
        &format!("## {}\n\n{}", block.label, block.text),
    )
}

/// One history item, as the Responses input item it stands for.
fn history_item(item: &TurnItem) -> Value {
    match item {
        TurnItem::User { text } => message("user", "input_text", text),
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
