//! Project state on disk: the `.polywright/` directory.
//!
//! ```text
//! .polywright/
//!   project.toml          the manifest (commit it)
//!   workspace.toml        generated views (commit it)
//!   decisions.jsonl       the decision ledger, append-only (commit it)
//!   .gitignore            ignores the three entries below
//!   conversations/        transcripts, append-only JSONL (may hold sensitive text)
//!   tasks/                one JSON record per task
//!   worktrees/            git worktrees where specialist tasks work
//! ```
//!
//! Nothing writes here until the user agrees to [`StateStore::init`].

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use serde::{Deserialize, Serialize};

use crate::conversation::Message;
use crate::decision::DecisionRecord;
use crate::manifest::ProjectManifest;
use crate::task::TaskRecord;
use crate::workspace::WorkspaceManifest;
use crate::{ConversationId, MARKER_DIR, TaskId};

/// One line of a conversation transcript.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "record")]
pub enum TranscriptRecord {
    /// A message shown in the conversation.
    Message {
        /// The message.
        message: Message,
    },
    /// Items exchanged with the model, kept exactly as sent and received so a
    /// later turn can replay them unchanged (the history must be append-only).
    ModelItems {
        /// The provider's items, verbatim.
        items: Vec<serde_json::Value>,
    },
}

/// Why project state could not be read or written.
#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    /// The project has no `.polywright/` directory yet.
    #[error("this project has no {MARKER_DIR} directory yet")]
    NotInitialized,
    /// A file could not be read or written.
    #[error("could not access {}: {source}", path.display())]
    Io {
        /// The file.
        path: PathBuf,
        /// The underlying error.
        #[source]
        source: std::io::Error,
    },
    /// A file's contents are not valid.
    #[error("{} is not valid: {message}", path.display())]
    Invalid {
        /// The file.
        path: PathBuf,
        /// What is wrong with it.
        message: String,
    },
}

/// Reads and writes a project's state.
pub trait StateStore: Send + Sync {
    /// Whether the project has state yet.
    fn exists(&self) -> bool;
    /// Create the state directory with `manifest`. Idempotent: an existing
    /// manifest is kept.
    fn init(&self, manifest: &ProjectManifest) -> Result<(), StoreError>;
    /// The manifest, or `None` before [`StateStore::init`].
    fn load_manifest(&self) -> Result<Option<ProjectManifest>, StoreError>;
    /// Replace the manifest.
    fn save_manifest(&self, manifest: &ProjectManifest) -> Result<(), StoreError>;
    /// Append one record to the decision ledger.
    fn append_decision(&self, record: &DecisionRecord) -> Result<(), StoreError>;
    /// The ledger, in order. Later records for the same id supersede earlier ones.
    fn load_decisions(&self) -> Result<Vec<DecisionRecord>, StoreError>;
    /// Append one record to a conversation's transcript.
    fn append_transcript(
        &self,
        conversation: &ConversationId,
        record: &TranscriptRecord,
    ) -> Result<(), StoreError>;
    /// A conversation's transcript, in order.
    fn load_transcript(
        &self,
        conversation: &ConversationId,
    ) -> Result<Vec<TranscriptRecord>, StoreError>;
    /// The most recently started conversation, if any.
    fn latest_conversation(&self) -> Result<Option<ConversationId>, StoreError>;
    /// Write or replace a task's record.
    fn save_task(&self, record: &TaskRecord) -> Result<(), StoreError>;
    /// Every task record, oldest first.
    fn load_tasks(&self) -> Result<Vec<TaskRecord>, StoreError>;
    /// The generated workspace; empty before any view is added.
    fn load_workspace(&self) -> Result<WorkspaceManifest, StoreError>;
    /// Replace the generated workspace.
    fn save_workspace(&self, workspace: &WorkspaceManifest) -> Result<(), StoreError>;
    /// Where a task's git worktree lives.
    fn worktree_path(&self, task: &TaskId) -> PathBuf;
}

/// State in a project's `.polywright/` directory.
pub struct FsStateStore {
    root: PathBuf,
}

impl FsStateStore {
    /// The store for the project at `root`.
    pub fn new(root: &Path) -> Self {
        Self {
            root: root.to_path_buf(),
        }
    }

    /// The `.polywright/` directory.
    pub fn dir(&self) -> PathBuf {
        self.root.join(MARKER_DIR)
    }
}

impl StateStore for FsStateStore {
    fn exists(&self) -> bool {
        unimplemented!("work package A implements the file store")
    }
    fn init(&self, manifest: &ProjectManifest) -> Result<(), StoreError> {
        let _ = manifest;
        unimplemented!("work package A implements the file store")
    }
    fn load_manifest(&self) -> Result<Option<ProjectManifest>, StoreError> {
        unimplemented!("work package A implements the file store")
    }
    fn save_manifest(&self, manifest: &ProjectManifest) -> Result<(), StoreError> {
        let _ = manifest;
        unimplemented!("work package A implements the file store")
    }
    fn append_decision(&self, record: &DecisionRecord) -> Result<(), StoreError> {
        let _ = record;
        unimplemented!("work package A implements the file store")
    }
    fn load_decisions(&self) -> Result<Vec<DecisionRecord>, StoreError> {
        unimplemented!("work package A implements the file store")
    }
    fn append_transcript(
        &self,
        conversation: &ConversationId,
        record: &TranscriptRecord,
    ) -> Result<(), StoreError> {
        let _ = (conversation, record);
        unimplemented!("work package A implements the file store")
    }
    fn load_transcript(
        &self,
        conversation: &ConversationId,
    ) -> Result<Vec<TranscriptRecord>, StoreError> {
        let _ = conversation;
        unimplemented!("work package A implements the file store")
    }
    fn latest_conversation(&self) -> Result<Option<ConversationId>, StoreError> {
        unimplemented!("work package A implements the file store")
    }
    fn save_task(&self, record: &TaskRecord) -> Result<(), StoreError> {
        let _ = record;
        unimplemented!("work package A implements the file store")
    }
    fn load_tasks(&self) -> Result<Vec<TaskRecord>, StoreError> {
        unimplemented!("work package A implements the file store")
    }
    fn load_workspace(&self) -> Result<WorkspaceManifest, StoreError> {
        unimplemented!("work package A implements the file store")
    }
    fn save_workspace(&self, workspace: &WorkspaceManifest) -> Result<(), StoreError> {
        let _ = workspace;
        unimplemented!("work package A implements the file store")
    }
    fn worktree_path(&self, task: &TaskId) -> PathBuf {
        self.dir().join("worktrees").join(&task.0)
    }
}

#[derive(Default)]
struct Memory {
    manifest: Option<ProjectManifest>,
    decisions: Vec<DecisionRecord>,
    transcripts: BTreeMap<ConversationId, Vec<TranscriptRecord>>,
    latest: Option<ConversationId>,
    tasks: Vec<TaskRecord>,
    workspace: WorkspaceManifest,
}

/// State held in memory: for tests, and for a session the user chose not to
/// persist.
pub struct MemoryStateStore {
    root: PathBuf,
    state: Mutex<Memory>,
}

impl MemoryStateStore {
    /// An empty, uninitialized store for a project at `root`.
    pub fn new(root: &Path) -> Self {
        Self {
            root: root.to_path_buf(),
            state: Mutex::new(Memory::default()),
        }
    }

    fn with<T>(&self, f: impl FnOnce(&mut Memory) -> T) -> T {
        f(&mut self.state.lock().unwrap_or_else(|e| e.into_inner()))
    }
}

impl StateStore for MemoryStateStore {
    fn exists(&self) -> bool {
        self.with(|m| m.manifest.is_some())
    }
    fn init(&self, manifest: &ProjectManifest) -> Result<(), StoreError> {
        self.with(|m| {
            if m.manifest.is_none() {
                m.manifest = Some(manifest.clone());
            }
        });
        Ok(())
    }
    fn load_manifest(&self) -> Result<Option<ProjectManifest>, StoreError> {
        Ok(self.with(|m| m.manifest.clone()))
    }
    fn save_manifest(&self, manifest: &ProjectManifest) -> Result<(), StoreError> {
        self.with(|m| m.manifest = Some(manifest.clone()));
        Ok(())
    }
    fn append_decision(&self, record: &DecisionRecord) -> Result<(), StoreError> {
        self.with(|m| m.decisions.push(record.clone()));
        Ok(())
    }
    fn load_decisions(&self) -> Result<Vec<DecisionRecord>, StoreError> {
        Ok(self.with(|m| m.decisions.clone()))
    }
    fn append_transcript(
        &self,
        conversation: &ConversationId,
        record: &TranscriptRecord,
    ) -> Result<(), StoreError> {
        self.with(|m| {
            m.transcripts
                .entry(conversation.clone())
                .or_default()
                .push(record.clone());
            m.latest = Some(conversation.clone());
        });
        Ok(())
    }
    fn load_transcript(
        &self,
        conversation: &ConversationId,
    ) -> Result<Vec<TranscriptRecord>, StoreError> {
        Ok(self.with(|m| m.transcripts.get(conversation).cloned().unwrap_or_default()))
    }
    fn latest_conversation(&self) -> Result<Option<ConversationId>, StoreError> {
        Ok(self.with(|m| m.latest.clone()))
    }
    fn save_task(&self, record: &TaskRecord) -> Result<(), StoreError> {
        self.with(|m| match m.tasks.iter_mut().find(|t| t.id == record.id) {
            Some(existing) => *existing = record.clone(),
            None => m.tasks.push(record.clone()),
        });
        Ok(())
    }
    fn load_tasks(&self) -> Result<Vec<TaskRecord>, StoreError> {
        Ok(self.with(|m| m.tasks.clone()))
    }
    fn load_workspace(&self) -> Result<WorkspaceManifest, StoreError> {
        Ok(self.with(|m| m.workspace.clone()))
    }
    fn save_workspace(&self, workspace: &WorkspaceManifest) -> Result<(), StoreError> {
        self.with(|m| m.workspace = workspace.clone());
        Ok(())
    }
    fn worktree_path(&self, task: &TaskId) -> PathBuf {
        self.root.join(MARKER_DIR).join("worktrees").join(&task.0)
    }
}
