//! Project state on disk: the `.polywright/` directory.
//!
//! ```text
//! .polywright/
//!   project.toml          the manifest (commit it)
//!   workspace.yaml        the panels' order, and which are accepted (commit it)
//!   panels/               one YAML spec per panel (commit it)
//!   decisions.jsonl       the decision ledger, append-only (commit it)
//!   agents/               one TOML file per project agent: a whole graph
//!                         (crate::specialist) or a hookup (crate::hookup; commit it)
//!   old-agents/           the whole-graph file of each agent converted to a
//!                         hookup, kept so the change can be undone (commit it)
//!   kinds/                one YAML file per project kind (commit it)
//!   items/<kind>/         one YAML record per item of that kind (commit it)
//!   mime_types.toml       the project's own mime rows, `[mime_types]` (commit it)
//!   reads.json            where the code reads each bound value, the binding
//!                         manifest (polywright_context::bound::reads; commit it)
//!   .gitignore            ignores the entries below, and worktrees/
//!   conversations/        transcripts, append-only JSONL (may hold sensitive text)
//!   tasks/                one JSON record per task
//!   local/panels/         panels kept on this machine only
//!   local/blobs/<sha256>  bytes not yet kept as a project file, such as
//!                         what was dropped into a conversation
//!   local/log/            the mutation log (polywright_context::log)
//!   local/creation.json   setting the project up, while it runs
//!   local/jobs.json       the jobs that recur in the project (crate::jobs)
//!   local/panel-versions/ the last versions of each panel (crate::panel_versions)
//!   local/agent-versions/ the last versions of each project agent
//!                         (crate::agent_versions)
//! ```
//!
//! [`StateStore`] keeps what PolyWright itself runs on; [`ItemStore`] keeps
//! the project's kinds and items (see [`crate::kind`] and [`crate::item`])
//! and the blob cache. Both live in `polywright-context`, which is the one
//! writer of kinds and items (`polywright_context::Store::apply`).
//!
//! Tasks work in workspaces outside the project
//! (`polywright_landing::FsLander`). Older versions kept git worktrees in
//! `worktrees/`; [`GITIGNORE`] still lists it, so a project's leftover
//! folder stays ignored.
//!
//! Nothing writes here until the user agrees to [`StateStore::init`].

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::SystemTime;

use serde::{Deserialize, Serialize};

use crate::conversation::{ConversationKind, CreatorMode, Message};
use crate::creation::{CREATION_FILE, CreationRecord};
use crate::decision::DecisionRecord;
use crate::files;
use crate::hookup::{Hookup, SavedAgent};
use crate::item::{ItemKey, ItemRecord};
use crate::jobs::{JOBS_FILE, Jobs};
use crate::kind::{KindDef, KindId};
use crate::manifest::ProjectManifest;
use crate::specialist::ProjectSpecialist;
use crate::task::TaskRecord;
use crate::workspace::{WorkspaceFile, WorkspaceManifest};
use crate::{ConversationId, MARKER_DIR};
use panel_spec::path::ProjectPath;
use polywright_context::backend::{FsItems, MemoryItems, WriteToken, file_stem, invalid, io};
pub(crate) use polywright_context::backend::{is_record_id, list_files};
use polywright_context::bound::reads::{CodeReads, READS_FILE};

mod panels;

pub use polywright_context::backend::{
    BLOBS_DIR, GITIGNORE, GITIGNORE_FILE, ITEMS_DIR, ItemStore, KINDS_DIR, LOG_DIR,
    MAX_ADOPTED_BYTES, MIME_TYPES_FILE, StoreError, blob_path,
};

/// One line of a conversation transcript.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", tag = "record")]
pub enum TranscriptRecord {
    /// The conversation started. Always the first record. Build it with
    /// [`TranscriptRecord::opened`] and read it with
    /// [`TranscriptRecord::kind`].
    Opened {
        /// Whether it is the Project Creator's interview.
        creator: bool,
        /// The creator's mode, for its interview. Transcripts written before
        /// there were modes have none: they are new projects.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        mode: Option<CreatorMode>,
        /// Whether it is the retired Panel Proposer's, about a panel
        /// proposal: kept so an older transcript still reads.
        #[serde(default, skip_serializing_if = "std::ops::Not::not")]
        proposal: bool,
    },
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

impl TranscriptRecord {
    /// The first record of a conversation of `kind`.
    pub fn opened(kind: ConversationKind) -> Self {
        match kind {
            ConversationKind::ProjectAgent => Self::Opened {
                creator: false,
                mode: None,
                proposal: false,
            },
            ConversationKind::Creator(mode) => Self::Opened {
                creator: true,
                mode: Some(mode),
                proposal: false,
            },
            ConversationKind::PanelProposal => Self::Opened {
                creator: false,
                mode: None,
                proposal: true,
            },
        }
    }

    /// The kind of conversation an [`TranscriptRecord::Opened`] record
    /// starts; `None` for any other record.
    pub fn kind(&self) -> Option<ConversationKind> {
        match self {
            Self::Opened { proposal: true, .. } => Some(ConversationKind::PanelProposal),
            Self::Opened { creator: false, .. } => Some(ConversationKind::ProjectAgent),
            Self::Opened {
                creator: true,
                mode,
                ..
            } => Some(ConversationKind::Creator(mode.unwrap_or_default())),
            Self::Message { .. } | Self::ModelItems { .. } => None,
        }
    }
}

/// Reads and writes a project's state, its kinds and items included.
pub trait StateStore: ItemStore + Send + Sync {
    /// Whether the project has state yet.
    fn exists(&self) -> bool;
    /// Create the state directory with `manifest`. Idempotent: an existing
    /// manifest is kept as it is, and whatever else is missing (as in a
    /// fresh clone of a project that commits `.polywright/`, which has no
    /// git-ignored directories) is restored.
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
    /// Every conversation with a transcript, oldest first by id (ids are
    /// time-ordered); none before any is started.
    fn list_conversations(&self) -> Result<Vec<ConversationId>, StoreError>;
    /// Write or replace a task's record.
    fn save_task(&self, record: &TaskRecord) -> Result<(), StoreError>;
    /// Every task record, oldest first.
    fn load_tasks(&self) -> Result<Vec<TaskRecord>, StoreError>;
    /// The generated workspace; empty before any view is added.
    fn load_workspace(&self) -> Result<WorkspaceManifest, StoreError>;
    /// Replace the generated workspace.
    fn save_workspace(&self, workspace: &WorkspaceManifest) -> Result<(), StoreError>;
    /// The project's own specialists, by id; none before any is saved.
    fn load_specialists(&self) -> Result<Vec<ProjectSpecialist>, StoreError>;
    /// Write or replace a project specialist, keyed by its id.
    fn save_specialist(&self, specialist: &ProjectSpecialist) -> Result<(), StoreError>;
    /// Remove the project agent with `id`, a specialist or a hookup: both
    /// are the file named after it. Removing one that is not there is not
    /// an error.
    fn remove_specialist(&self, id: &str) -> Result<(), StoreError>;
    /// The project's hookups ([`crate::hookup`]), by id; none before any is
    /// saved. They are kept beside the specialists, one file per agent, so
    /// an id names one or the other.
    fn load_hookups(&self) -> Result<Vec<Hookup>, StoreError>;
    /// Write or replace a hookup, keyed by its id. It takes the place of a
    /// specialist with the same id.
    fn save_hookup(&self, hookup: &Hookup) -> Result<(), StoreError>;
    /// The blueprint of the project's own agent `id`, as it was saved
    /// beside its hookup (`agents/<id>/agent.toml`); `None` for an agent
    /// with none.
    fn load_agent_manifest(&self, id: &str) -> Result<Option<String>, StoreError>;
    /// Write or replace the blueprint of the project's own agent `id`,
    /// kept as it is written. [`StateStore::remove_specialist`] removes it
    /// with the agent.
    fn save_agent_manifest(&self, id: &str, manifest: &str) -> Result<(), StoreError>;
    /// The whole-graph agents kept from before each was converted to a
    /// hookup, by id; none before any was converted. They are kept apart
    /// from the project's agents ([`OLD_AGENTS_DIR`]), so no id names two.
    fn load_old_agents(&self) -> Result<Vec<ProjectSpecialist>, StoreError>;
    /// Keep `specialist`, the whole-graph agent a hookup is about to take
    /// the place of, so the change can be undone.
    fn keep_old_agent(&self, specialist: &ProjectSpecialist) -> Result<(), StoreError>;
    /// Forget the kept whole-graph agent `id`. Forgetting one that is not
    /// kept is not an error.
    fn remove_old_agent(&self, id: &str) -> Result<(), StoreError>;
    /// Setting the project up, as far as it came, or `None` when it was
    /// never recorded (a project set up before records were kept).
    fn load_creation(&self) -> Result<Option<CreationRecord>, StoreError>;
    /// Write or replace the record of setting the project up.
    fn save_creation(&self, record: &CreationRecord) -> Result<(), StoreError>;
    /// The jobs that recur in the project, or `None` before they were
    /// worked out.
    fn load_jobs(&self) -> Result<Option<Jobs>, StoreError>;
    /// Write or replace the project's jobs.
    fn save_jobs(&self, jobs: &Jobs) -> Result<(), StoreError>;
    /// The project's binding manifest: where its code reads each bound
    /// value (empty before any is kept).
    fn load_reads(&self) -> Result<CodeReads, StoreError>;
    /// Write or replace the project's binding manifest.
    fn save_reads(&self, reads: &CodeReads) -> Result<(), StoreError>;
}

/// The manifest's file name in `.polywright/`.
pub const MANIFEST_FILE: &str = "project.toml";
/// The generated workspace's file name in `.polywright/`.
pub const WORKSPACE_FILE: &str = "workspace.yaml";
/// The decision ledger's file name in `.polywright/`.
pub const DECISIONS_FILE: &str = "decisions.jsonl";
/// The transcripts' directory in `.polywright/`.
pub const CONVERSATIONS_DIR: &str = "conversations";
/// The task records' directory in `.polywright/`.
pub const TASKS_DIR: &str = "tasks";
/// The project specialists' directory in `.polywright/`, committed with the
/// project's code.
pub const AGENTS_DIR: &str = "agents";
/// Where the whole-graph file of each agent converted to a hookup is kept,
/// in `.polywright/`, so the change can be undone. A folder of its own,
/// never one inside [`AGENTS_DIR`], whose folders an agent's own blueprint
/// may take.
pub const OLD_AGENTS_DIR: &str = "old-agents";

/// The file a project agent's own blueprint is kept in, in the folder
/// `agents/<id>/`: a directory Leviath reads a blueprint from.
pub const AGENT_MANIFEST_FILE: &str = "agent.toml";

/// A transcript's file extension.
const TRANSCRIPT_EXTENSION: &str = "jsonl";
/// A task record's file extension.
const TASK_EXTENSION: &str = "json";
/// A project specialist's file extension.
const SPECIALIST_EXTENSION: &str = "toml";

/// State in a project's `.polywright/` directory.
///
/// Whole files are replaced atomically (a temporary file in the same
/// directory, then a rename), and the ledger and transcripts are append-only
/// JSONL written one line per write. A line or task file that does not parse
/// is skipped with a warning rather than hiding everything else.
pub struct FsStateStore {
    root: PathBuf,
    /// Its kinds, items, blobs and mime rows.
    items: FsItems,
}

impl FsStateStore {
    /// The store for the project at `root`.
    pub fn new(root: &Path) -> Self {
        Self {
            root: root.to_path_buf(),
            items: FsItems::new(root),
        }
    }

    /// The `.polywright/` directory.
    pub fn dir(&self) -> PathBuf {
        self.root.join(MARKER_DIR)
    }

    fn file(&self, name: &str) -> PathBuf {
        self.dir().join(name)
    }

    /// [`StoreError::NotInitialized`] until the user agreed to keep state here.
    fn require(&self) -> Result<(), StoreError> {
        if self.exists() {
            Ok(())
        } else {
            Err(StoreError::NotInitialized)
        }
    }

    /// Every file of `agents/` that holds an agent, in either format. A file
    /// that does not parse is skipped with a warning.
    fn saved_agents(&self) -> Result<Vec<SavedAgent>, StoreError> {
        let mut agents = Vec::new();
        for path in list_files(&self.file(AGENTS_DIR), SPECIALIST_EXTENSION)? {
            let text = std::fs::read_to_string(&path).map_err(io(&path))?;
            match SavedAgent::parse(&text) {
                Ok(agent) => agents.push(agent),
                Err(error) => {
                    let file = path.display();
                    tracing::warn!(%file, %error, "skipped a specialist that does not parse");
                }
            }
        }
        Ok(agents)
    }

    /// The file the project agent `id`'s own blueprint is kept in, refusing
    /// an id that could name a path outside `agents/`.
    fn agent_manifest_path(&self, id: &str) -> Result<PathBuf, StoreError> {
        let record = self.record_path(AGENTS_DIR, id, SPECIALIST_EXTENSION)?;
        Ok(record.with_extension("").join(AGENT_MANIFEST_FILE))
    }

    /// Write `specialist` as its file in the directory `dir`.
    fn write_specialist(
        &self,
        dir: &str,
        specialist: &ProjectSpecialist,
    ) -> Result<(), StoreError> {
        self.require()?;
        let path = self.record_path(dir, &specialist.id, SPECIALIST_EXTENSION)?;
        // Strings, bools, a timestamp and lists of plain tables; the graph is
        // stored as JSON text. Nothing in it can fail to serialize.
        let text = toml::to_string_pretty(specialist)
            .expect("a project specialist holds only TOML-representable values");
        files::write_atomic(&path, text.as_bytes()).map_err(io(&path))
    }

    /// Remove the agent file `id` of the directory `dir`; one that is not
    /// there is not an error.
    fn remove_record(&self, dir: &str, id: &str) -> Result<(), StoreError> {
        self.require()?;
        let path = self.record_path(dir, id, SPECIALIST_EXTENSION)?;
        match std::fs::remove_file(&path) {
            Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(io(&path)(error)),
            _ => Ok(()),
        }
    }

    /// The file for record `id` in the directory `kind`, refusing an id that
    /// could name a path outside it.
    fn record_path(&self, kind: &str, id: &str, extension: &str) -> Result<PathBuf, StoreError> {
        let path = self.dir().join(kind).join(format!("{id}.{extension}"));
        if is_record_id(id) {
            Ok(path)
        } else {
            Err(StoreError::Invalid {
                path,
                message: format!("{id:?} is not a valid record id"),
            })
        }
    }
}

impl StateStore for FsStateStore {
    fn exists(&self) -> bool {
        self.dir().is_dir()
    }

    fn init(&self, manifest: &ProjectManifest) -> Result<(), StoreError> {
        let dir = self.dir();
        for name in [CONVERSATIONS_DIR, TASKS_DIR] {
            let path = dir.join(name);
            std::fs::create_dir_all(&path).map_err(io(&path))?;
        }
        let manifest = manifest_toml(manifest);
        for (name, contents) in [(GITIGNORE_FILE, GITIGNORE), (MANIFEST_FILE, &manifest)] {
            let path = dir.join(name);
            if !path.is_file() {
                files::write_atomic(&path, contents.as_bytes()).map_err(io(&path))?;
            }
        }
        Ok(())
    }

    fn load_manifest(&self) -> Result<Option<ProjectManifest>, StoreError> {
        let path = self.file(MANIFEST_FILE);
        match files::read_if_exists(&path).map_err(io(&path))? {
            Some(text) => toml::from_str(&text)
                .map(Some)
                .map_err(|e| invalid(&path, &e)),
            None => Ok(None),
        }
    }

    fn save_manifest(&self, manifest: &ProjectManifest) -> Result<(), StoreError> {
        self.require()?;
        let path = self.file(MANIFEST_FILE);
        files::write_atomic(&path, manifest_toml(manifest).as_bytes()).map_err(io(&path))
    }

    fn append_decision(&self, record: &DecisionRecord) -> Result<(), StoreError> {
        self.require()?;
        let path = self.file(DECISIONS_FILE);
        let line = serde_json::to_string(record).expect("a decision record always serializes");
        files::append_line(&path, &line).map_err(io(&path))
    }

    fn load_decisions(&self) -> Result<Vec<DecisionRecord>, StoreError> {
        let mut records = Vec::new();
        read_jsonl(&self.file(DECISIONS_FILE), &mut |line| {
            serde_json::from_str(line).map(|record| records.push(record))
        })?;
        Ok(records)
    }

    fn append_transcript(
        &self,
        conversation: &ConversationId,
        record: &TranscriptRecord,
    ) -> Result<(), StoreError> {
        self.require()?;
        let path = self.record_path(CONVERSATIONS_DIR, &conversation.0, TRANSCRIPT_EXTENSION)?;
        let line = serde_json::to_string(record).expect("a transcript record always serializes");
        files::append_line(&path, &line).map_err(io(&path))
    }

    fn load_transcript(
        &self,
        conversation: &ConversationId,
    ) -> Result<Vec<TranscriptRecord>, StoreError> {
        self.require()?;
        let path = self.record_path(CONVERSATIONS_DIR, &conversation.0, TRANSCRIPT_EXTENSION)?;
        let mut records = Vec::new();
        read_jsonl(&path, &mut |line| {
            serde_json::from_str(line).map(|record| records.push(record))
        })?;
        Ok(records)
    }

    /// The conversation whose transcript was modified last; on a tie, the
    /// later id, which for generated ids is the later conversation.
    fn latest_conversation(&self) -> Result<Option<ConversationId>, StoreError> {
        let latest = list_files(&self.file(CONVERSATIONS_DIR), TRANSCRIPT_EXTENSION)?
            .into_iter()
            .map(|path| (modified(&path), path))
            .max();
        Ok(latest.map(|(_, path)| ConversationId(file_stem(&path))))
    }

    fn list_conversations(&self) -> Result<Vec<ConversationId>, StoreError> {
        let files = list_files(&self.file(CONVERSATIONS_DIR), TRANSCRIPT_EXTENSION)?;
        Ok(files
            .iter()
            .map(|path| ConversationId(file_stem(path)))
            .collect())
    }

    fn save_task(&self, record: &TaskRecord) -> Result<(), StoreError> {
        self.require()?;
        let path = self.record_path(TASKS_DIR, &record.id.0, TASK_EXTENSION)?;
        let mut text = serde_json::to_string_pretty(record).map_err(|e| invalid(&path, &e))?;
        text.push('\n');
        files::write_atomic(&path, text.as_bytes()).map_err(io(&path))
    }

    /// Every task record, oldest first by creation time (then by id). A file
    /// that does not parse is skipped with a warning.
    fn load_tasks(&self) -> Result<Vec<TaskRecord>, StoreError> {
        let mut tasks = Vec::new();
        for path in list_files(&self.file(TASKS_DIR), TASK_EXTENSION)? {
            let text = std::fs::read_to_string(&path).map_err(io(&path))?;
            match serde_json::from_str::<TaskRecord>(&text) {
                Ok(task) => tasks.push(task),
                Err(error) => {
                    let file = path.display();
                    tracing::warn!(%file, %error, "skipped a task record that does not parse");
                }
            }
        }
        tasks.sort_by_cached_key(|task| (task.created_at, task.id.clone()));
        Ok(tasks)
    }

    /// `workspace.yaml` and the panel files together.
    fn load_workspace(&self) -> Result<WorkspaceManifest, StoreError> {
        let path = self.file(WORKSPACE_FILE);
        let file: WorkspaceFile = match files::read_if_exists(&path).map_err(io(&path))? {
            Some(text) => panel_spec::from_yaml(&text).map_err(|e| invalid(&path, &e))?,
            None => WorkspaceFile::default(),
        };
        Ok(file.assemble(panels::found(&self.root)?))
    }

    /// `workspace.yaml` first, then the panel files that changed, then the
    /// removal of the ones the workspace no longer has. Makes sure `.gitignore` keeps local panels out
    /// of git.
    fn save_workspace(&self, workspace: &WorkspaceManifest) -> Result<(), StoreError> {
        self.require()?;
        panels::ignore_local(&self.dir())?;
        let path = self.file(WORKSPACE_FILE);
        let text = panel_spec::yaml::to_yaml(&WorkspaceFile::of(workspace));
        files::write_atomic(&path, text.as_bytes()).map_err(io(&path))?;
        panels::write(&self.root, workspace)
    }

    /// Every project specialist, sorted by id. A file that does not parse is
    /// skipped with a warning; a hookup is left to [`Self::load_hookups`].
    fn load_specialists(&self) -> Result<Vec<ProjectSpecialist>, StoreError> {
        let mut specialists = Vec::new();
        for agent in self.saved_agents()? {
            if let SavedAgent::Graph(specialist) = agent {
                specialists.push(*specialist);
            }
        }
        specialists.sort_by(|a, b| a.id.cmp(&b.id));
        Ok(specialists)
    }

    /// Every hookup, sorted by id.
    fn load_hookups(&self) -> Result<Vec<Hookup>, StoreError> {
        let mut hookups = Vec::new();
        for agent in self.saved_agents()? {
            if let SavedAgent::Hooked(hookup) = agent {
                hookups.push(hookup);
            }
        }
        hookups.sort_by(|a, b| a.id.cmp(&b.id));
        Ok(hookups)
    }

    fn save_hookup(&self, hookup: &Hookup) -> Result<(), StoreError> {
        self.require()?;
        let path = self.record_path(AGENTS_DIR, &hookup.id, SPECIALIST_EXTENSION)?;
        files::write_atomic(&path, hookup.to_toml().as_bytes()).map_err(io(&path))
    }

    fn save_specialist(&self, specialist: &ProjectSpecialist) -> Result<(), StoreError> {
        self.write_specialist(AGENTS_DIR, specialist)
    }

    fn remove_specialist(&self, id: &str) -> Result<(), StoreError> {
        self.require()?;
        let path = self.record_path(AGENTS_DIR, id, SPECIALIST_EXTENSION)?;
        let own = path.with_extension("").join(AGENT_MANIFEST_FILE);
        for path in [path, own] {
            match std::fs::remove_file(&path) {
                Err(error) if error.kind() != std::io::ErrorKind::NotFound => {
                    return Err(io(&path)(error));
                }
                _ => {}
            }
        }
        // Its folder goes with it when nothing else is in it.
        let _ = std::fs::remove_dir(self.dir().join(AGENTS_DIR).join(id));
        Ok(())
    }

    fn load_agent_manifest(&self, id: &str) -> Result<Option<String>, StoreError> {
        let path = self.agent_manifest_path(id)?;
        files::read_if_exists(&path).map_err(io(&path))
    }

    fn save_agent_manifest(&self, id: &str, manifest: &str) -> Result<(), StoreError> {
        self.require()?;
        let path = self.agent_manifest_path(id)?;
        let dir = self.dir().join(AGENTS_DIR).join(id);
        std::fs::create_dir_all(&dir).map_err(io(&dir))?;
        files::write_atomic(&path, manifest.as_bytes()).map_err(io(&path))
    }

    /// Every file of `old-agents/` that holds a whole-graph agent, by id. A
    /// file that does not parse as one is skipped with a warning.
    fn load_old_agents(&self) -> Result<Vec<ProjectSpecialist>, StoreError> {
        let mut kept = Vec::new();
        for path in list_files(&self.file(OLD_AGENTS_DIR), SPECIALIST_EXTENSION)? {
            let text = std::fs::read_to_string(&path).map_err(io(&path))?;
            match SavedAgent::parse(&text) {
                Ok(SavedAgent::Graph(specialist)) => kept.push(*specialist),
                _ => {
                    let file = path.display();
                    tracing::warn!(%file, "skipped a kept agent that is no whole-graph agent");
                }
            }
        }
        kept.sort_by(|a, b| a.id.cmp(&b.id));
        Ok(kept)
    }

    fn keep_old_agent(&self, specialist: &ProjectSpecialist) -> Result<(), StoreError> {
        self.write_specialist(OLD_AGENTS_DIR, specialist)
    }

    fn remove_old_agent(&self, id: &str) -> Result<(), StoreError> {
        self.remove_record(OLD_AGENTS_DIR, id)
    }

    fn load_creation(&self) -> Result<Option<CreationRecord>, StoreError> {
        let path = self.file(CREATION_FILE);
        match files::read_if_exists(&path).map_err(io(&path))? {
            Some(text) => serde_json::from_str(&text)
                .map(Some)
                .map_err(|e| invalid(&path, &e)),
            None => Ok(None),
        }
    }

    fn save_creation(&self, record: &CreationRecord) -> Result<(), StoreError> {
        self.require()?;
        let path = self.file(CREATION_FILE);
        // Strings, ids, lists and JSON values: nothing in it can fail.
        let mut text =
            serde_json::to_string_pretty(record).expect("a creation record always serializes");
        text.push('\n');
        files::write_atomic(&path, text.as_bytes()).map_err(io(&path))
    }

    fn load_jobs(&self) -> Result<Option<Jobs>, StoreError> {
        let path = self.file(JOBS_FILE);
        match files::read_if_exists(&path).map_err(io(&path))? {
            Some(text) => serde_json::from_str(&text)
                .map(Some)
                .map_err(|e| invalid(&path, &e)),
            None => Ok(None),
        }
    }

    fn save_jobs(&self, jobs: &Jobs) -> Result<(), StoreError> {
        self.require()?;
        let path = self.file(JOBS_FILE);
        // Strings and lists: nothing in it can fail.
        let mut text = serde_json::to_string_pretty(jobs).expect("jobs always serialize");
        text.push('\n');
        files::write_atomic(&path, text.as_bytes()).map_err(io(&path))
    }

    fn load_reads(&self) -> Result<CodeReads, StoreError> {
        let path = self.file(READS_FILE);
        match files::read_if_exists(&path).map_err(io(&path))? {
            Some(text) => serde_json::from_str(&text).map_err(|e| invalid(&path, &e)),
            None => Ok(CodeReads::default()),
        }
    }

    fn save_reads(&self, reads: &CodeReads) -> Result<(), StoreError> {
        self.require()?;
        let path = self.file(READS_FILE);
        // Strings and numbers: nothing in it can fail.
        let mut text = serde_json::to_string_pretty(reads).expect("read sites always serialize");
        text.push('\n');
        files::write_atomic(&path, text.as_bytes()).map_err(io(&path))
    }
}

fn manifest_toml(manifest: &ProjectManifest) -> String {
    toml::to_string_pretty(manifest).expect("a project manifest always serializes to TOML")
}

/// Hand every line of the JSONL file at `path` to `parse`, skipping (with a
/// warning) the lines it rejects. A missing file has no lines.
fn read_jsonl(
    path: &Path,
    parse: &mut dyn FnMut(&str) -> serde_json::Result<()>,
) -> Result<(), StoreError> {
    let text = files::read_if_exists(path).map_err(io(path))?;
    for (index, record) in text.unwrap_or_default().lines().enumerate() {
        if let Err(error) = parse(record) {
            // Fields are plain identifiers: with tracing's `log` feature on, an
            // expression in a field is also evaluated in a branch that never
            // runs under a subscriber, and reads as uncovered.
            let file = path.display();
            let line = index + 1;
            tracing::warn!(%file, line, %error, "skipped a line that is not a valid record");
        }
    }
    Ok(())
}

fn modified(path: &Path) -> SystemTime {
    std::fs::metadata(path)
        .and_then(|metadata| metadata.modified())
        .unwrap_or(SystemTime::UNIX_EPOCH)
}

#[derive(Default)]
struct Memory {
    manifest: Option<ProjectManifest>,
    decisions: Vec<DecisionRecord>,
    transcripts: BTreeMap<ConversationId, Vec<TranscriptRecord>>,
    latest: Option<ConversationId>,
    tasks: Vec<TaskRecord>,
    workspace: WorkspaceManifest,
    specialists: BTreeMap<String, ProjectSpecialist>,
    hookups: BTreeMap<String, Hookup>,
    manifests: BTreeMap<String, String>,
    old_agents: BTreeMap<String, ProjectSpecialist>,
    creation: Option<CreationRecord>,
    jobs: Option<Jobs>,
    reads: CodeReads,
}

/// State held in memory: for tests, and for a session the user chose not to
/// persist. [`MemoryStateStore::default`] is empty and uninitialized.
#[derive(Default)]
pub struct MemoryStateStore {
    state: Mutex<Memory>,
    /// Its kinds, items, blobs and mime rows.
    items: MemoryItems,
}

impl MemoryStateStore {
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
    fn list_conversations(&self) -> Result<Vec<ConversationId>, StoreError> {
        Ok(self.with(|m| m.transcripts.keys().cloned().collect()))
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
    fn load_specialists(&self) -> Result<Vec<ProjectSpecialist>, StoreError> {
        Ok(self.with(|m| m.specialists.values().cloned().collect()))
    }
    fn save_specialist(&self, specialist: &ProjectSpecialist) -> Result<(), StoreError> {
        self.with(|m| {
            m.hookups.remove(&specialist.id);
            m.specialists
                .insert(specialist.id.clone(), specialist.clone())
        });
        Ok(())
    }
    fn remove_specialist(&self, id: &str) -> Result<(), StoreError> {
        self.with(|m| {
            m.specialists.remove(id);
            m.hookups.remove(id);
            m.manifests.remove(id);
        });
        Ok(())
    }
    fn load_agent_manifest(&self, id: &str) -> Result<Option<String>, StoreError> {
        Ok(self.with(|m| m.manifests.get(id).cloned()))
    }
    fn save_agent_manifest(&self, id: &str, manifest: &str) -> Result<(), StoreError> {
        self.with(|m| m.manifests.insert(id.to_string(), manifest.to_string()));
        Ok(())
    }
    fn load_hookups(&self) -> Result<Vec<Hookup>, StoreError> {
        Ok(self.with(|m| m.hookups.values().cloned().collect()))
    }
    fn save_hookup(&self, hookup: &Hookup) -> Result<(), StoreError> {
        self.with(|m| {
            m.specialists.remove(&hookup.id);
            m.hookups.insert(hookup.id.clone(), hookup.clone())
        });
        Ok(())
    }
    fn load_old_agents(&self) -> Result<Vec<ProjectSpecialist>, StoreError> {
        Ok(self.with(|m| m.old_agents.values().cloned().collect()))
    }
    fn keep_old_agent(&self, specialist: &ProjectSpecialist) -> Result<(), StoreError> {
        self.with(|m| {
            m.old_agents
                .insert(specialist.id.clone(), specialist.clone())
        });
        Ok(())
    }
    fn remove_old_agent(&self, id: &str) -> Result<(), StoreError> {
        self.with(|m| m.old_agents.remove(id));
        Ok(())
    }
    fn load_creation(&self) -> Result<Option<CreationRecord>, StoreError> {
        Ok(self.with(|m| m.creation.clone()))
    }
    fn save_creation(&self, record: &CreationRecord) -> Result<(), StoreError> {
        self.with(|m| m.creation = Some(record.clone()));
        Ok(())
    }
    fn load_jobs(&self) -> Result<Option<Jobs>, StoreError> {
        Ok(self.with(|m| m.jobs.clone()))
    }
    fn save_jobs(&self, jobs: &Jobs) -> Result<(), StoreError> {
        self.with(|m| m.jobs = Some(jobs.clone()));
        Ok(())
    }
    fn load_reads(&self) -> Result<CodeReads, StoreError> {
        Ok(self.with(|m| m.reads.clone()))
    }
    fn save_reads(&self, reads: &CodeReads) -> Result<(), StoreError> {
        self.with(|m| m.reads = reads.clone());
        Ok(())
    }
}

/// Forwards [`ItemStore`] to the store's kinds and items.
macro_rules! forward_items {
    ($store:ty) => {
        impl ItemStore for $store {
            fn load_kinds(&self) -> Result<Vec<KindDef>, StoreError> {
                self.items.load_kinds()
            }
            fn write_kind(&self, kind: &KindDef, token: WriteToken) -> Result<(), StoreError> {
                self.items.write_kind(kind, token)
            }
            fn delete_kind(&self, id: &KindId, token: WriteToken) -> Result<(), StoreError> {
                self.items.delete_kind(id, token)
            }
            fn load_item(&self, key: &ItemKey) -> Result<Option<ItemRecord>, StoreError> {
                self.items.load_item(key)
            }
            fn load_items(&self, kind: &KindId) -> Result<Vec<ItemRecord>, StoreError> {
                self.items.load_items(kind)
            }
            fn load_all_items(&self) -> Result<Vec<ItemRecord>, StoreError> {
                self.items.load_all_items()
            }
            fn write_item(&self, item: &ItemRecord, token: WriteToken) -> Result<(), StoreError> {
                self.items.write_item(item, token)
            }
            fn delete_item(&self, key: &ItemKey, token: WriteToken) -> Result<(), StoreError> {
                self.items.delete_item(key, token)
            }
            fn put_blob(&self, sha256: &str, bytes: &[u8]) -> Result<ProjectPath, StoreError> {
                self.items.put_blob(sha256, bytes)
            }
            fn load_blob(&self, sha256: &str) -> Result<Option<Vec<u8>>, StoreError> {
                self.items.load_blob(sha256)
            }
            fn load_mime_rows(&self) -> Result<toml::Table, StoreError> {
                self.items.load_mime_rows()
            }
            fn save_mime_rows(&self, rows: &toml::Table) -> Result<(), StoreError> {
                self.items.save_mime_rows(rows)
            }
            fn project_root(&self) -> Option<PathBuf> {
                self.items.project_root()
            }
        }
    };
}

forward_items!(FsStateStore);
forward_items!(MemoryStateStore);

#[cfg(test)]
mod tests;
