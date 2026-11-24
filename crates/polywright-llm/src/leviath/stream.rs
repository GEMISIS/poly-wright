//! A Leviath provider's chunk stream, read into turn events and a finished
//! turn.
//!
//! Streamed to the sink as they arrive: reply text ([`StreamChunk::delta`]),
//! the reasoning summary ([`StreamChunk::reasoning_delta`]), and a tool call
//! opening (the first delta that names its tool). Kept for the outcome: the
//! text, each call's argument JSON (arriving in fragments, parsed once at
//! the end), the sealed reasoning blob, the finish reason and the usage.
//!
//! The usage is what was billed, priced as Leviath prices a run's calls. A
//! call's usage chunks merge by Leviath's own rule for a stream's
//! ([`TokenUsage::merged`]: the counts add, a reported cost replaces, since
//! it is the whole call's), and the merged call is priced once
//! ([`TokenUsage::priced_cost`]): the provider's own figure when it
//! reported one, else its published rates for the model that served, else
//! unknown. A turn that moved on from a candidate
//! carries what that candidate was billed ([`Turn::next`]), so a route
//! that spent tokens before it failed is counted too, and so is a turn
//! that failed or was stopped.
//!
//! A call counts once its request reached the provider: its stream opened,
//! it was stopped while it was being sent, or it went out and no answer
//! came ([`may_have_billed`]), when nobody can say it was not billed. One
//! the provider answered with an error status (a rejected key, a rate
//! limit, a model it doesn't have) was not billed and is no call, nor is
//! one that never went out. A call that counts with no usage at all was
//! billed something nobody said: unknown, never free; and one that did not
//! end as the provider meant keeps what its usage so far prices at, as a
//! floor ([`Turn::spent`]).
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
    FailureKind, FinishReason, InferenceRequest, ModelPricing, Provider, ProviderError, TokenUsage,
};
use polywright_backend::{StopReason, TurnEvent, TurnItem, TurnOutcome, TurnSink, Usage};
use polywright_core::spend::CallSpend;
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
    /// What the candidates tried before this one were billed.
    usage: Usage,
    /// This call's usage, its chunks merged.
    call: Option<TokenUsage>,
    /// What the model serving this call charges, as its provider says.
    pricing: Option<ModelPricing>,
    /// Whether this call's request reached the provider, or may have.
    sent: bool,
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

    /// A fresh turn for the next candidate, whose model `pricing` prices,
    /// carrying what this one's candidates were billed.
    pub(crate) fn next(self, pricing: Option<ModelPricing>) -> Turn {
        Turn {
            usage: self.spent(),
            pricing,
            ..Turn::default()
        }
    }

    /// What every candidate tried so far was billed, this one's call
    /// included once it reached the provider. A call that did not end as
    /// the provider meant (stopped, broken off, failed mid-stream) keeps
    /// what its usage so far prices at but is a floor: what it was billed
    /// in all nobody said, unless the provider's own figure for the whole
    /// call had arrived.
    pub(crate) fn spent(&self) -> Usage {
        if !self.sent {
            return self.usage;
        }
        let call = self.call.as_ref();
        let counts = |count: fn(&TokenUsage) -> usize| call.map_or(0, |call| count(call) as u64);
        let reported = call.is_some_and(|call| call.reported_cost_usd.is_some());
        let whole = self.finish.is_some() || reported;
        let cost = call
            .and_then(|call| call.priced_cost(self.pricing.as_ref()))
            .and_then(micros);
        self.usage.and(Usage {
            spent: CallSpend {
                priced_micros: cost.unwrap_or(0),
                unpriced: cost.is_none() || !whole,
                calls: 1,
            },
            input_tokens: counts(TokenUsage::input_tokens),
            output_tokens: counts(|call| call.completion_tokens),
            cached_tokens: counts(|call| call.cached_tokens),
            cache_write_tokens: counts(|call| call.cache_write_tokens),
        })
    }

    /// Take in one chunk, streaming what it carries to `sink`.
    pub(crate) fn apply(&mut self, chunk: StreamChunk, sink: &TurnSink) {
        self.sent = true;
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
            // Every chunk, the first included, folds onto an empty usage
            // as Leviath's `collect_stream` folds a stream's: a chunk whose
            // total disagrees with its parts is reconciled the same way.
            self.call = Some(
                self.call
                    .take()
                    .unwrap_or_else(|| TokenUsage::new(0, 0, 0, 0))
                    .merged(tokens),
            );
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

    /// The finished turn, once the stream has ended: [`Turn::ended`], then
    /// [`Turn::closed`], as a candidate's turn is read.
    #[cfg(test)]
    pub(crate) fn finished(self) -> Result<TurnOutcome, ProviderError> {
        let finish = self.ended()?;
        Ok(self.closed(finish))
    }

    /// How the stream ended, or why it ended wrong. A stream that ended
    /// before the model said it had finished broke off, and a call whose
    /// tool was never named makes the reply malformed: both as Leviath reads
    /// them. The turn is left as it was, so a route that failed still counts
    /// what it was billed.
    pub(crate) fn ended(&self) -> Result<FinishReason, ProviderError> {
        let Some(finish) = self.finish.clone() else {
            return Err(ProviderError::labelled(
                FailureKind::ConnectionDropped,
                "reading the response stream",
                "the stream ended before the model said it had finished",
            ));
        };
        if self.calls.values().any(|call| call.name.is_none()) {
            return Err(ProviderError::InvalidResponse(
                "the model called a tool without naming it".to_string(),
            ));
        }
        Ok(finish)
    }

    /// The finished turn, once [`Turn::ended`] said how it ended.
    pub(crate) fn closed(self, finish: FinishReason) -> TurnOutcome {
        let mut calls: Vec<TurnItem> = self
            .calls
            .values()
            .map(|call| TurnItem::ToolCall {
                id: call.id.clone().unwrap_or_else(mint_id),
                name: call.name.clone().unwrap_or_default(),
                arguments: arguments(&call.arguments),
                thought_signature: call.thought_signature.clone(),
            })
            .collect();
        // Cut off at the length cap, a call may be cut off too: the calls
        // stand only when every one of them arrived whole, so the loop never
        // runs a truncated one.
        let cut_short = matches!(finish, FinishReason::TokenLimit);
        if cut_short && !self.calls.values().all(|call| complete(&call.arguments)) {
            calls.clear();
        }
        // Leviath reports a declined answer as an unrecognised finish reason,
        // `refusal` or `content_filter`, which its Responses stream sends.
        let stop = match (cut_short, calls.is_empty(), &finish) {
            (true, _, _) => StopReason::MaxTokens,
            (false, false, _) => StopReason::ToolUse,
            (false, true, FinishReason::Unknown(raw)) if refused(raw) => StopReason::Refusal,
            (false, true, _) => StopReason::EndTurn,
        };
        self.outcome(calls, stop)
    }

    /// What arrived before the turn was cancelled: the reply text, never a
    /// call, whose arguments may be cut off.
    pub(crate) fn cancelled(self) -> TurnOutcome {
        self.outcome(Vec::new(), StopReason::Cancelled)
    }

    /// The outcome with `calls` after the text, and the blob first when
    /// anything follows it.
    fn outcome(self, calls: Vec<TurnItem>, stop: StopReason) -> TurnOutcome {
        let usage = self.spent();
        let mut items = Vec::new();
        if !self.text.is_empty() {
            items.push(TurnItem::Agent { text: self.text });
        }
        items.extend(calls);
        if let Some(blob) = self.reasoning.filter(|_| !items.is_empty()) {
            items.insert(0, TurnItem::Reasoning { blob });
        }
        TurnOutcome { items, stop, usage }
    }
}

/// Run `request` on `provider`, streaming into `turn` until the stream ends.
pub(crate) async fn drive(
    provider: &dyn Provider,
    request: &InferenceRequest,
    sink: &TurnSink,
    turn: &mut Turn,
) -> Result<(), ProviderError> {
    // Sent from here: stopped while it goes out, it may have arrived.
    turn.sent = true;
    let mut stream = provider
        .infer_stream(request)
        .await
        .inspect_err(|error| turn.sent = may_have_billed(error))?;
    while let Some(chunk) = stream.next().await {
        turn.apply(chunk?, sink);
    }
    Ok(())
}

/// Whether a call that failed with `error` before its stream opened may
/// have reached the provider and been billed, as Leviath's error says what
/// happened.
///
/// Not billed, and no call: an answer with an HTTP error status (a key or
/// credits refused, a rate limit, a bad request, an unknown model, a
/// server error, a model on the wrong endpoint), a context window
/// overflow (Leviath's own guard, or Ollama's answer), and a request that
/// never went out. Leviath says which requests went out
/// ([`ProviderError::request_sent`], Leviath #1108): `Some(false)` for no
/// connection, no name, no handshake, no client, a connect that timed
/// out, or a call refused before sending, so a provider's own reasons for
/// not sending count here without being listed. Billed for all anyone can
/// say, so a call of unknown cost: a request that went out and got no
/// answer (a timeout, a connection dropped in flight), and any failure
/// Leviath cannot place: a transport failure of no kind
/// ([`FailureKind::Transport`], or a `RequestFailed` with no label), an
/// answer it could not read ([`ProviderError::InvalidResponse`]), and
/// [`ProviderError::Other`] that does not say it was refused before
/// sending.
///
/// Leviath's "sent" is about the call, not the step that failed: a call
/// that makes several requests (a retry after a refused first attempt, a
/// retry after a refreshed sign-in) says it was sent once any of them went
/// out ([`ProviderError::after_send`]), even when the failing step never
/// connected. So a failure whose own step never connected (no name, a
/// refused connection, a failed handshake) still counts, at an unknown
/// cost, once an earlier request of the same call went out: the error does
/// not say how that one was answered, so it was billed for all anyone can
/// say.
fn may_have_billed(error: &ProviderError) -> bool {
    match error {
        // An answer, or Leviath's own window guard, is never billed, read
        // before whether anything was sent. That order is sound because
        // `after_send` changes nothing on an HTTP error, an unusable
        // provider or a rate limit (each already says its request went out,
        // so no tag is written), and a token limit is no bill whether
        // Ollama answered it or Leviath's guard refused it.
        ProviderError::ApiError(_)
        | ProviderError::Unavailable { .. }
        | ProviderError::RateLimitExceeded { .. }
        | ProviderError::TokenLimitExceeded { .. } => false,
        _ if error.request_sent() == Some(false) => false,
        // Every kind is named, so a kind Leviath adds is a compile error
        // here rather than silently a call of unknown cost.
        _ => match error.failure_kind() {
            None => true,
            Some(
                FailureKind::BadRequest
                | FailureKind::NotFound
                | FailureKind::ServerError
                | FailureKind::ModelUnavailable
                | FailureKind::WrongEndpoint
                | FailureKind::ContentFiltered,
            ) => false,
            Some(
                FailureKind::DnsFailure
                | FailureKind::ConnectionRefused
                | FailureKind::TlsFailure
                | FailureKind::Timeout
                | FailureKind::ConnectionDropped
                | FailureKind::Transport
                | FailureKind::MalformedResponse,
            ) => true,
        },
    }
}

/// `usd` in millionths of a dollar; `None` for a figure that is no cost
/// (negative, or not a number).
fn micros(usd: f64) -> Option<u64> {
    (usd.is_finite() && usd >= 0.0).then(|| (usd * 1_000_000.0).round() as u64)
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
