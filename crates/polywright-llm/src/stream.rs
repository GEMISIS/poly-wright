//! A Responses event stream, read into turn events and a finished turn.
//!
//! A turn arrives as server-sent events: an output item opens, its text or
//! its argument JSON arrives in slices, the item closes carrying its finished
//! form, and the response ends with usage and a status.
//!
//! `response.output_item.done` is the source of truth for items. Leviath
//! measured that under `store: false` the terminal event's `output` array can
//! be empty, so the terminal event contributes only usage and status, and an
//! item can never be counted twice.
//!
//! Streamed to the sink as they arrive: reply text
//! (`response.output_text.delta`, and `response.refusal.delta` so a refusal
//! is seen too), the reasoning summary
//! (`response.reasoning_summary_text.delta`), and a tool call opening
//! (`response.output_item.added` with a `function_call` item).

use std::collections::BTreeMap;

use polywright_backend::{
    ReasonerError, StopReason, TurnEvent, TurnItem, TurnOutcome, TurnSink, Usage,
};
use serde_json::{Value, json};

/// How much of a provider's text an error quotes.
const EXCERPT_CHARS: usize = 300;

/// Cuts server-sent events out of a byte stream.
///
/// Bytes are buffered as they come and split on line ends, which are ASCII,
/// so a character the transport cut in half is whole again before it is
/// decoded. Only `data:` lines matter here; `event:`, `id:`, `retry:` and
/// comments are read past, since every payload names its own `type`.
#[derive(Debug, Default)]
pub(crate) struct SseBuffer {
    bytes: Vec<u8>,
}

impl SseBuffer {
    /// Append bytes as they arrive.
    pub(crate) fn push(&mut self, chunk: &[u8]) {
        self.bytes.extend_from_slice(chunk);
    }

    /// The data of the next complete event, its `data:` lines joined with
    /// `\n`, or `None` until a whole event has arrived. An event with no data,
    /// such as a keepalive comment, is an empty string.
    pub(crate) fn next_event(&mut self) -> Option<String> {
        let mut data: Option<String> = None;
        let mut start = 0;
        while let Some(len) = self.bytes[start..].iter().position(|b| *b == b'\n') {
            let line = &self.bytes[start..start + len];
            start += len + 1;
            let line = line.strip_suffix(b"\r").unwrap_or(line);
            if line.is_empty() {
                self.bytes.drain(..start);
                return Some(data.unwrap_or_default());
            }
            if let Some(value) = data_field(line) {
                match &mut data {
                    Some(joined) => {
                        joined.push('\n');
                        joined.push_str(&value);
                    }
                    None => data = Some(value),
                }
            }
        }
        None
    }
}

/// The value of a `data:` line, without the one optional leading space.
fn data_field(line: &[u8]) -> Option<String> {
    let value = line.strip_prefix(b"data:")?;
    let value = value.strip_prefix(b" ").unwrap_or(value);
    Some(String::from_utf8_lossy(value).into_owned())
}

/// What an event meant for the turn.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Progress {
    /// More is coming.
    Continue,
    /// The response ended.
    Finished(TurnOutcome),
}

/// Everything one response has produced so far.
#[derive(Debug, Default)]
pub(crate) struct Turn {
    /// Finished items, each with the output index it came from.
    items: Vec<(u64, TurnItem)>,
    /// Reply text streamed for message items that have not finished, by
    /// output index.
    partial: BTreeMap<u64, String>,
    /// Whether the model refused rather than answered.
    refused: bool,
}

impl Turn {
    /// Apply one event's data, streaming what it carries to `sink`.
    pub(crate) fn apply(&mut self, data: &str, sink: &TurnSink) -> Result<Progress, ReasonerError> {
        let data = data.trim();
        // A keepalive, or the end marker a retrieval stream sends.
        if data.is_empty() || data == "[DONE]" {
            return Ok(Progress::Continue);
        }
        let event: Value = serde_json::from_str(data).map_err(|error| {
            ReasonerError::Protocol(format!(
                "the model sent an event that is not JSON ({error}): {}",
                excerpt(data)
            ))
        })?;
        match str_at(&event, "/type") {
            "response.output_text.delta" | "response.refusal.delta" => {
                let delta = str_at(&event, "/delta");
                self.partial
                    .entry(output_index(&event))
                    .or_default()
                    .push_str(delta);
                sink(TurnEvent::TextDelta(delta.to_string()));
            }
            "response.reasoning_summary_text.delta" => {
                sink(TurnEvent::ThinkingDelta(
                    str_at(&event, "/delta").to_string(),
                ));
            }
            "response.output_item.added" => {
                if str_at(&event, "/item/type") == "function_call" {
                    sink(TurnEvent::ToolCallStarted {
                        id: str_at(&event, "/item/call_id").to_string(),
                        name: str_at(&event, "/item/name").to_string(),
                    });
                }
            }
            "response.output_item.done" => self.finish_item(&event),
            "response.completed" => {
                let stop = self.natural_stop();
                return Ok(Progress::Finished(self.finish(stop, usage(&event))));
            }
            "response.incomplete" => {
                let stop = incomplete_stop(&event);
                return Ok(Progress::Finished(self.finish(stop, usage(&event))));
            }
            "response.failed" | "error" => return Err(failure(&event)),
            _ => {}
        }
        Ok(Progress::Continue)
    }

    /// What arrived before the turn was cancelled, finished like any other
    /// ending (see [`Turn::finish`]).
    pub(crate) fn cancelled(mut self) -> TurnOutcome {
        self.finish(StopReason::Cancelled, Usage::default())
    }

    /// The finished turn. Every ending (completed, cut short or cancelled)
    /// comes through here, so each has the same shape:
    ///
    /// - text still streaming for a message that never finished becomes an
    ///   agent item, so the reply the user saw is kept;
    /// - items are in output order;
    /// - a reasoning item with nothing after it is left out: Meta refuses a
    ///   history where reasoning is not followed by a message or a call, so
    ///   keeping it would break the next turn.
    ///
    /// A failure has no outcome: it is an error, and nothing of the turn
    /// reaches the history.
    fn finish(&mut self, stop: StopReason, usage: Usage) -> TurnOutcome {
        for (index, text) in std::mem::take(&mut self.partial) {
            if !text.is_empty() {
                self.items.push((index, TurnItem::Agent { text }));
            }
        }
        let mut items = std::mem::take(&mut self.items);
        items.sort_by_key(|(index, _)| *index);
        let mut items: Vec<TurnItem> = items.into_iter().map(|(_, item)| item).collect();
        while matches!(items.last(), Some(TurnItem::Opaque { .. })) {
            items.pop();
        }
        TurnOutcome { items, stop, usage }
    }

    /// Keep a finished output item, in the form the history replays.
    fn finish_item(&mut self, event: &Value) {
        let index = output_index(event);
        let streamed = self.partial.remove(&index).unwrap_or_default();
        let item = event.get("item").cloned().unwrap_or_default();
        let finished = match str_at(&item, "/type") {
            // Verbatim: the sealed thought is replayed exactly as it came.
            "reasoning" => TurnItem::Opaque { item },
            "message" => {
                let (text, refused) = message_text(&item);
                self.refused |= refused;
                let text = match text.is_empty() {
                    true => streamed,
                    false => text,
                };
                if text.is_empty() {
                    return;
                }
                TurnItem::Agent { text }
            }
            "function_call" => TurnItem::ToolCall {
                id: str_at(&item, "/call_id").to_string(),
                name: str_at(&item, "/name").to_string(),
                arguments: arguments(str_at(&item, "/arguments")),
            },
            // Nothing this client asked for (a hosted tool's call, say).
            _ => return,
        };
        self.items.push((index, finished));
    }

    /// Why a response that completed stopped.
    fn natural_stop(&self) -> StopReason {
        let called = self
            .items
            .iter()
            .any(|(_, item)| matches!(item, TurnItem::ToolCall { .. }));
        match (called, self.refused) {
            (true, _) => StopReason::ToolUse,
            (false, true) => StopReason::Refusal,
            (false, false) => StopReason::EndTurn,
        }
    }
}

/// The text of a finished message item, and whether it was a refusal.
fn message_text(item: &Value) -> (String, bool) {
    let mut text = String::new();
    let mut refused = false;
    let parts = item.get("content").and_then(Value::as_array);
    for part in parts.into_iter().flatten() {
        match str_at(part, "/type") {
            "output_text" => text.push_str(str_at(part, "/text")),
            "refusal" => {
                refused = true;
                text.push_str(str_at(part, "/refusal"));
            }
            _ => {}
        }
    }
    (text, refused)
}

/// A call's arguments. The model is not guaranteed to send valid JSON; what
/// it sent is kept as a string so the agent loop can say what was wrong
/// instead of the whole turn failing.
fn arguments(raw: &str) -> Value {
    match serde_json::from_str(raw) {
        Ok(value) => value,
        Err(_) if raw.trim().is_empty() => json!({}),
        Err(_) => Value::String(raw.to_string()),
    }
}

/// Why a response that ended early stopped.
fn incomplete_stop(event: &Value) -> StopReason {
    match str_at(event, "/response/incomplete_details/reason") {
        "content_filter" => StopReason::Refusal,
        _ => StopReason::MaxTokens,
    }
}

/// The error a failure event reports.
fn failure(event: &Value) -> ReasonerError {
    let message = ["/error/message", "/response/error/message", "/message"]
        .into_iter()
        .map(|pointer| str_at(event, pointer))
        .find(|message| !message.is_empty())
        .unwrap_or("the response failed without saying why");
    let code = ["/error/code", "/response/error/code", "/code"]
        .into_iter()
        .map(|pointer| str_at(event, pointer))
        .find(|code| !code.is_empty())
        .unwrap_or_default();
    let message = format!("the model reported an error: {message}");
    match code {
        "rate_limit_exceeded" => ReasonerError::RateLimited(message),
        // Meta's own advice is to retry the whole request.
        "server_shutting_down" => ReasonerError::Transport(message),
        _ => ReasonerError::Protocol(message),
    }
}

/// The token counts in a terminal event.
fn usage(event: &Value) -> Usage {
    Usage {
        input_tokens: number_at(event, "/response/usage/input_tokens"),
        output_tokens: number_at(event, "/response/usage/output_tokens"),
    }
}

/// Which output item an event belongs to.
fn output_index(event: &Value) -> u64 {
    number_at(event, "/output_index")
}

/// The string at `pointer`, or empty.
fn str_at<'a>(value: &'a Value, pointer: &str) -> &'a str {
    value
        .pointer(pointer)
        .and_then(Value::as_str)
        .unwrap_or_default()
}

/// The number at `pointer`, or zero.
fn number_at(value: &Value, pointer: &str) -> u64 {
    value
        .pointer(pointer)
        .and_then(Value::as_u64)
        .unwrap_or_default()
}

/// The start of `text`, trimmed, for an error message.
pub(crate) fn excerpt(text: &str) -> String {
    let text = text.trim();
    match text.is_empty() {
        true => "no details".to_string(),
        false => text.chars().take(EXCERPT_CHARS).collect(),
    }
}

#[cfg(test)]
mod tests;
