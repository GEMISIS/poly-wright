//! Specialist tasks: one bounded piece of work, done by one specialist agent.

use std::path::PathBuf;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use crate::{ConversationId, TaskId};

/// Where a task stands.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "state")]
pub enum TaskStatus {
    /// Accepted by PolyWright, not yet handed to the backend.
    Queued,
    /// The backend is starting it.
    Starting,
    /// It is working.
    Running {
        /// The stage it is in, such as `implement`.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        stage: Option<String>,
    },
    /// It is waiting for the user: an approval, a question, or setup.
    NeedsAttention {
        /// What it is waiting for.
        reason: String,
    },
    /// It finished and did what it set out to do.
    Succeeded,
    /// It stopped with an error.
    Failed {
        /// What went wrong.
        message: String,
    },
    /// It was cancelled.
    Cancelled,
}

impl TaskStatus {
    /// Whether the task can no longer change.
    pub fn is_terminal(&self) -> bool {
        matches!(
            self,
            Self::Succeeded | Self::Failed { .. } | Self::Cancelled
        )
    }
}

/// What happened to the work a task produced.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TaskDisposition {
    /// Not decided yet: the changes wait on the task's branch.
    Pending,
    /// Merged into the project's working branch.
    Applied,
    /// Thrown away.
    Discarded,
}

/// A file a task changed.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct ChangedFile {
    /// The path, relative to the project root.
    pub path: String,
    /// How it changed.
    pub change: FileChange,
}

/// How a file changed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FileChange {
    /// Created.
    Added,
    /// Edited.
    Modified,
    /// Deleted.
    Deleted,
    /// Renamed or otherwise changed.
    Other,
}

/// What a finished task produced.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct TaskResult {
    /// What the specialist says it did.
    pub summary: String,
    /// The files that changed, computed by PolyWright from git, not taken on
    /// the specialist's word.
    #[serde(default)]
    pub changed_files: Vec<ChangedFile>,
    /// Artifacts the specialist named, relative to the task's working copy.
    #[serde(default)]
    pub artifacts: Vec<String>,
    /// What it cost, in millionths of a US dollar, when the backend reports it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cost_micros: Option<u64>,
}

/// Everything PolyWright records about a task, `.polywright/tasks/<id>.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TaskRecord {
    /// The task's id.
    pub id: TaskId,
    /// The conversation that started it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub conversation: Option<ConversationId>,
    /// The specialist doing it, such as `coder`.
    pub specialist: String,
    /// A short title.
    pub title: String,
    /// The bounded request the specialist was given.
    pub instructions: String,
    /// Constraints it must respect.
    #[serde(default)]
    pub constraints: Vec<String>,
    /// The working copy it runs in: the task's git worktree.
    pub workdir: PathBuf,
    /// The git branch holding its changes.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub branch: Option<String>,
    /// When it was created.
    pub created_at: DateTime<Utc>,
    /// Where it stands.
    pub status: TaskStatus,
    /// The backend's own id for the run, such as a Leviath run id.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub run_id: Option<String>,
    /// What it produced, once finished.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub result: Option<TaskResult>,
    /// What happened to its changes.
    pub disposition: TaskDisposition,
}
