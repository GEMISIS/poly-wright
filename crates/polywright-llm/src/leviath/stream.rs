//! A Leviath provider's chunk stream, read into turn events and a finished
//! turn.
//!
//! Streamed to the sink as they arrive: reply text ([`StreamChunk::delta`]),
//! the reasoning summary ([`StreamChunk::reasoning_delta`]), and a tool call
//! opening (the first delta that names its tool). Kept for the outcome: the
//! text, each call's argument JSON (arriving in fragments, parsed once at
//! the end), the sealed reasoning blob, the finish reason and the usage.
//!
//! A finished turn's items are `[Reasoning?, Agent?, ToolCall…]`: the blob
//! first, because it belongs to the turn it precedes; and only with
//! something after it, because a provider refuses reasoning that is not
//! followed by a message or a call.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicU64, Ordering};

use futures_util::StreamExt;
use leviath_providers::provider::{StreamChunk, ToolCallDelta};
use leviath_providers::{
    FailureKind, FinishReason, InferenceRequest, Provider, ProviderError, TokenUsage,
};
use polywright_backend::{StopReason, TurnEvent, TurnItem, TurnOutcome, TurnSink, Usage};
use serde_json::Value;

/// What a finish reason Leviath does not recognise says when the provider
/// declined to answer.
const REFUSAL_SIGNALS: [&str; 2] = ["content_filter", "refusal"];

/// Counts the ids minted for calls that arrived without one.
static MINTED: AtomicU64 = AtomicU64::new(0);

/// Everything one response has produced so far.
#[derive(Debug, Default)]
pub(crate) struct Turn {
    /// Reply text.
    text: String,
    /// Tool calls being assembled, by the index the provider gave them.
    calls: BTreeMap<usize, Call>,
    /// The sealed reasoning blob, when one arrived.
    reasoning: Option<String>,
    /// Token counts so far.
    usage: Usage,
    /// Why the response ended, once it said.
    finish: Option<FinishReason>,
    /// Whether anything reached the sink.
    started: bool,
}

/// One tool call being assembled from its deltas.
#[derive(Debug, Default)]
struct Call {
    /// The provider's id for it, once one arrived.
    id: Option<String>,
    /// The tool, once named.
    name: Option<String>,
    /// Argument JSON as text: each fragment is invalid on its own.
    arguments: String,
    /// The provider's signature for the call, when it sent one.
    thought_signature: Option<String>,
    /// Whether its opening was streamed.
    announced: bool,
}

impl Turn {
    /// Whether any event of this turn reached the sink, after which the turn
    /// can no longer move to another provider.
    pub(crate) fn started(&self) -> bool {
        self.started
    }

    /// Take in one chunk, streaming what it carries to `sink`.
    pub(crate) fn apply(&mut self, chunk: StreamChunk, sink: &TurnSink) {
        if !chunk.delta.is_empty() {
            self.text.push_str(&chunk.delta);
            self.emit(sink, TurnEvent::TextDelta(chunk.delta));
        }
        if let Some(thinking) = chunk.reasoning_delta.filter(|text| !text.is_empty()) {
            self.emit(sink, TurnEvent::ThinkingDelta(thinking));
        }
        for delta in chunk.tool_calls {
            self.call_delta(delta, sink);
        }
        if chunk.reasoning.is_some() {
            self.reasoning = chunk.reasoning;
        }
        if let Some(tokens) = chunk.tokens {
            self.add_usage(&tokens);
        }
        if chunk.finish_reason.is_some() {
            self.finish = chunk.finish_reason;
        }
    }

    /// Stream `event`, marking the turn as started.
    fn emit(&mut self, sink: &TurnSink, event: TurnEvent) {
        self.started = true;
        sink(event);
    }

    /// Take in one tool call fragment. A call is announced on the first
    /// fragment that names its tool, under the id it has by then, minted when
    /// the provider sent none.
    fn call_delta(&mut self, delta: ToolCallDelta, sink: &TurnSink) {
        let call = self.calls.entry(delta.index).or_default();
        if call.id.is_none() {
            call.id = delta.id.filter(|id| !id.is_empty());
        }
        if call.name.is_none() {
            call.name = delta.name.filter(|name| !name.is_empty());
        }
        if call.thought_signature.is_none() {
            call.thought_signature = delta.thought_signature;
        }
        call.arguments.push_str(&delta.arguments_delta);
        let Some(name) = call.name.clone().filter(|_| !call.announced) else {
            return;
        };
        call.announced = true;
        let id = call.id.get_or_insert_with(mint_id).clone();
        self.emit(sink, TurnEvent::ToolCallStarted { id, name });
    }

    /// Add a usage chunk to the running counts: every input count, fresh,
    /// cached and written to the cache, is input.
    fn add_usage(&mut self, tokens: &TokenUsage) {
        let input = tokens
            .prompt_tokens
            .saturating_add(tokens.cached_tokens)
            .saturating_add(tokens.cache_write_tokens);
        self.usage.input_tokens = self.usage.input_tokens.saturating_add(input as u64);
        self.usage.output_tokens = self
            .usage
            .output_tokens
            .saturating_add(tokens.completion_tokens as u64);
    }

    /// The finished turn, once the stream has ended. A stream that ended
    /// before the model said it had finished broke off, and a call whose tool
    /// was never named makes the reply malformed: both as Leviath reads them.
    pub(crate) fn finished(self) -> Result<TurnOutcome, ProviderError> {
        let Some(finish) = self.finish.clone() else {
            return Err(ProviderError::labelled(
                FailureKind::ConnectionDropped,
                "reading the response stream",
                "the stream ended before the model said it had finished",
            ));
        };
        let mut calls = Vec::new();
        for call in self.calls.values() {
            let Some(name) = call.name.clone() else {
                return Err(ProviderError::InvalidResponse(
                    "the model called a tool without naming it".to_string(),
                ));
            };
            calls.push(TurnItem::ToolCall {
                id: call.id.clone().unwrap_or_else(mint_id),
                name,
                arguments: arguments(&call.arguments),
                thought_signature: call.thought_signature.clone(),
            });
        }
        // Cut off at the length cap, a call may be cut off too: the calls
        // stand only when every one of them arrived whole, so the loop never
        // runs a truncated one.
        let cut_short = matches!(finish, FinishReason::TokenLimit);
        if cut_short && !self.calls.values().all(|call| complete(&call.arguments)) {
            calls.clear();
        }
        // Leviath reports a declined answer as an unrecognised finish reason,
        // `refusal` or `content_filter`; its Responses stream is being taught
        // to send both (the Leviath change after 112d0fce).
        let stop = match (cut_short, calls.is_empty(), &finish) {
            (true, _, _) => StopReason::MaxTokens,
            (false, false, _) => StopReason::ToolUse,
            (false, true, FinishReason::Unknown(raw)) if refused(raw) => StopReason::Refusal,
            (false, true, _) => StopReason::EndTurn,
        };
        Ok(self.outcome(calls, stop))
    }

    /// What arrived before the turn was cancelled: the reply text, never a
    /// call, whose arguments may be cut off.
    pub(crate) fn cancelled(self) -> TurnOutcome {
        self.outcome(Vec::new(), StopReason::Cancelled)
    }

    /// The outcome with `calls` after the text, and the blob first when
    /// anything follows it.
    fn outcome(self, calls: Vec<TurnItem>, stop: StopReason) -> TurnOutcome {
        let mut items = Vec::new();
        if !self.text.is_empty() {
            items.push(TurnItem::Agent { text: self.text });
        }
        items.extend(calls);
        if let Some(blob) = self.reasoning.filter(|_| !items.is_empty()) {
            items.insert(0, TurnItem::Reasoning { blob });
        }
        TurnOutcome {
            items,
            stop,
            usage: self.usage,
        }
    }
}

/// Run `request` on `provider`, streaming into `turn` until the stream ends.
pub(crate) async fn drive(
    provider: &dyn Provider,
    request: &InferenceRequest,
    sink: &TurnSink,
    turn: &mut Turn,
) -> Result<(), ProviderError> {
    let mut stream = provider.infer_stream(request).await?;
    while let Some(chunk) = stream.next().await {
        turn.apply(chunk?, sink);
    }
    Ok(())
}

/// Whether an unrecognised finish reason says the provider declined.
fn refused(raw: &str) -> bool {
    let raw = raw.to_ascii_lowercase();
    REFUSAL_SIGNALS.iter().any(|signal| raw.contains(signal))
}

/// A call's arguments, parsed. The model is not guaranteed to send valid
/// JSON; what it sent is kept as text so the agent loop can say what was
/// wrong instead of the whole turn failing. No text at all is no arguments.
fn arguments(raw: &str) -> Value {
    let raw = raw.trim();
    if raw.is_empty() {
        return Value::Object(serde_json::Map::new());
    }
    serde_json::from_str(raw).unwrap_or_else(|_| Value::String(raw.to_string()))
}

/// Whether a call's argument text arrived whole: JSON, and not nothing.
fn complete(raw: &str) -> bool {
    !raw.trim().is_empty() && serde_json::from_str::<Value>(raw).is_ok()
}

/// An id for a call that arrived without one: unique in this process, and
/// across sessions by the time it was minted, since a transcript outlives
/// the process that wrote it.
fn mint_id() -> String {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    format!("call_pw_{now:x}_{}", MINTED.fetch_add(1, Ordering::Relaxed))
}

#[cfg(test)]
mod tests;
