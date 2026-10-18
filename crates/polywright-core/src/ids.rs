//! Stable, time-ordered identifiers.
//!
//! Every entity PolyWright persists carries an id that is unique across
//! machines and sorts by creation time (UUID v7), so transcripts, tasks and
//! decisions from several people can later be merged without renumbering.

use serde::{Deserialize, Serialize};

/// A fresh time-ordered id with `prefix`, such as `task_0190f2...`.
pub fn new_id(prefix: &str) -> String {
    format!("{prefix}_{}", uuid::Uuid::now_v7().simple())
}

/// Identifies one Project Agent conversation.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct ConversationId(pub String);

/// Identifies one message in a conversation.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct MessageId(pub String);

/// Identifies one specialist task.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct TaskId(pub String);

/// Identifies one question the Project Agent asked.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct QuestionId(pub String);

/// Identifies one entry in the decision ledger.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct DecisionId(pub String);

/// Identifies one reasoning turn of the Project Agent.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
pub struct TurnId(pub String);

impl ConversationId {
    /// A new conversation id.
    pub fn generate() -> Self {
        Self(new_id("conv"))
    }
}

impl MessageId {
    /// A new message id.
    pub fn generate() -> Self {
        Self(new_id("msg"))
    }
}

impl TaskId {
    /// A new task id.
    pub fn generate() -> Self {
        Self(new_id("task"))
    }
}

impl QuestionId {
    /// A new question id.
    pub fn generate() -> Self {
        Self(new_id("q"))
    }
}

impl DecisionId {
    /// A new decision id.
    pub fn generate() -> Self {
        Self(new_id("dec"))
    }
}

impl TurnId {
    /// A new turn id.
    pub fn generate() -> Self {
        Self(new_id("turn"))
    }
}
