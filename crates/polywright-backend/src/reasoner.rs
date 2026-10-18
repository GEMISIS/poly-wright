//! Reasoners: where the Project Agent's turns run (Meta's Model API, at first).

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use serde::{Deserialize, Serialize};

use crate::BoxFuture;

/// A named piece of context for a turn, such as the project manifest or the
/// file tree. Blocks are sent in order; keep the stable ones first so
/// providers can cache the prefix.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContextBlock {
    /// What it is, such as `project`.
    pub label: String,
    /// Its text.
    pub text: String,
}

/// A tool the model may call.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolSpec {
    /// The tool's name; see [`crate::tools`].
    pub name: String,
    /// What it does, for the model.
    pub description: String,
    /// Its arguments, as a JSON Schema object.
    pub parameters: serde_json::Value,
}

/// One item of a conversation's model history. Serializable, so a transcript
/// can store it verbatim and replay it unchanged.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "type")]
pub enum TurnItem {
    /// The user said this.
    User {
        /// The text.
        text: String,
    },
    /// The agent said this.
    Agent {
        /// The text.
        text: String,
    },
    /// The agent called a tool.
    ToolCall {
        /// The provider's id for the call.
        id: String,
        /// The tool.
        name: String,
        /// Its arguments.
        arguments: serde_json::Value,
    },
    /// A tool's result, sent back to the agent.
    ToolResult {
        /// The call it answers.
        id: String,
        /// What the tool returned.
        output: String,
        /// Whether the tool failed.
        is_error: bool,
    },
    /// A provider item to replay exactly as received, such as a sealed
    /// reasoning item. Never edited: histories are append-only.
    Opaque {
        /// The item, verbatim.
        item: serde_json::Value,
    },
}

/// A signal to stop a turn, shared between the caller and the reasoner.
#[derive(Debug, Clone, Default)]
pub struct CancelToken(Arc<AtomicBool>);

impl CancelToken {
    /// A token that is not cancelled.
    pub fn new() -> Self {
        Self::default()
    }

    /// Ask the turn to stop.
    pub fn cancel(&self) {
        self.0.store(true, Ordering::SeqCst);
    }

    /// Whether the turn was asked to stop.
    pub fn is_cancelled(&self) -> bool {
        self.0.load(Ordering::SeqCst)
    }
}

impl PartialEq for CancelToken {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

impl Eq for CancelToken {}

/// Everything a reasoner needs for one turn.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TurnRequest {
    /// The agent's instructions.
    pub instructions: String,
    /// Context, stable blocks first.
    pub context: Vec<ContextBlock>,
    /// The conversation so far, oldest first, ending with the newest input.
    pub history: Vec<TurnItem>,
    /// The tools the agent may call.
    pub tools: Vec<ToolSpec>,
    /// The model to use.
    pub model: String,
    /// The reasoning effort, such as `low`.
    pub effort: Option<String>,
    /// A cap on the reply's length.
    pub max_output_tokens: Option<u32>,
    /// Stops the turn when cancelled.
    pub cancel: CancelToken,
}

/// Something that happened during a turn, streamed as it happens.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TurnEvent {
    /// More reply text.
    TextDelta(String),
    /// More of the reasoning summary.
    ThinkingDelta(String),
    /// The agent began calling a tool.
    ToolCallStarted {
        /// The provider's id for the call.
        id: String,
        /// The tool.
        name: String,
    },
}

/// Where a reasoner streams a turn's events, from any thread.
pub type TurnSink = Arc<dyn Fn(TurnEvent) + Send + Sync>;

/// Why a turn ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum StopReason {
    /// The agent finished its reply.
    EndTurn,
    /// The agent called tools and waits for their results.
    ToolUse,
    /// The reply hit the length cap.
    MaxTokens,
    /// The provider declined the request.
    Refusal,
    /// The caller cancelled it.
    Cancelled,
}

/// Token counts for a turn.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct Usage {
    /// Tokens read.
    pub input_tokens: u64,
    /// Tokens written.
    pub output_tokens: u64,
}

/// A finished turn.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TurnOutcome {
    /// Everything the agent produced this turn, in order: opaque reasoning
    /// items, text, and tool calls. Append these to the history unchanged.
    pub items: Vec<TurnItem>,
    /// Why it ended.
    pub stop: StopReason,
    /// What it cost in tokens.
    pub usage: Usage,
}

/// Why a turn failed.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ReasonerError {
    /// No API key is configured.
    #[error("no API key: {0}")]
    NoCredentials(String),
    /// The provider rejected the key.
    #[error("the API key was rejected: {0}")]
    Unauthorized(String),
    /// The provider is rate-limiting; try again later.
    #[error("rate limited: {0}")]
    RateLimited(String),
    /// The connection failed.
    #[error("could not reach the model: {0}")]
    Transport(String),
    /// The provider answered with something this client does not understand.
    #[error("unexpected response from the model: {0}")]
    Protocol(String),
}

/// Runs the Project Agent's turns.
pub trait Reasoner: Send + Sync {
    /// Run one turn, streaming its events to `sink`, and resolve with the
    /// finished turn.
    fn turn(
        &self,
        request: TurnRequest,
        sink: TurnSink,
    ) -> BoxFuture<'_, Result<TurnOutcome, ReasonerError>>;
}
