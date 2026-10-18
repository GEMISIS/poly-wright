//! Conversations with the Project Agent.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use crate::decision::{DecisionCategory, Door, Impact};
use crate::{DecisionId, MessageId, QuestionId, TaskId, TaskStatus};

/// Who wrote a message.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Role {
    /// A person.
    User,
    /// The Project Agent.
    Agent,
    /// PolyWright itself: notices, task results, setup problems.
    System,
}

/// One message in a conversation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Message {
    /// The message's id.
    pub id: MessageId,
    /// Who wrote it.
    pub role: Role,
    /// Which person, for user messages. `None` means the local user; the field
    /// exists so several people can share a project later.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub author: Option<String>,
    /// When it was written.
    pub at: DateTime<Utc>,
    /// What it says.
    pub content: MessageContent,
}

/// What a message carries.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "type")]
pub enum MessageContent {
    /// Plain text, as Markdown.
    Text {
        /// The text.
        text: String,
    },
    /// A question the Project Agent needs answered before it can do its best work.
    Question(Question),
    /// The user's answer to a question.
    Answer {
        /// The question answered.
        question: QuestionId,
        /// The answer.
        answer: Answer,
    },
    /// An assumption the Project Agent made on a two-way door, shown so the
    /// user can change it.
    Assumption {
        /// The ledger entry.
        decision: DecisionId,
        /// The assumption, in one sentence.
        text: String,
    },
    /// A specialist task was started.
    TaskStarted {
        /// The task.
        task: TaskId,
        /// The specialist doing it, such as `coder`.
        specialist: String,
        /// The task's title.
        title: String,
    },
    /// A specialist task ended.
    TaskFinished {
        /// The task.
        task: TaskId,
        /// How it ended.
        status: TaskStatus,
        /// What it did, in the specialist's words.
        summary: String,
    },
    /// A notice from PolyWright, such as a setup problem.
    Notice {
        /// The notice.
        text: String,
    },
}

/// A question the Project Agent asks, with options and its recommendation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Question {
    /// The question's id.
    pub id: QuestionId,
    /// The question.
    pub prompt: String,
    /// The options offered, if any.
    #[serde(default)]
    pub options: Vec<QuestionOption>,
    /// The index of the option the Project Agent recommends.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recommended: Option<usize>,
    /// Whether the user may answer in their own words.
    pub allow_free_text: bool,
    /// How reversible the decision behind the question is.
    pub door: Door,
    /// What the decision is about.
    pub category: DecisionCategory,
    /// How much it matters.
    pub impact: Impact,
}

/// One option offered with a question.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct QuestionOption {
    /// The option, in a few words.
    pub label: String,
    /// What choosing it means.
    #[serde(default)]
    pub description: String,
}

/// An answer to a question.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Answer {
    /// The option at this index.
    Option(usize),
    /// An answer in the user's own words.
    Text(String),
}
