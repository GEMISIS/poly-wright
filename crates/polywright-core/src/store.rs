//! Project state on disk: the `.polywright/` directory.
//!
//! ```text
//! .polywright/
//!   project.toml          the manifest (commit it)
//!   workspace.toml        the panels' order, and which are accepted (commit it)
//!   panels/               one JSON file per panel (commit it)
//!   decisions.jsonl       the decision ledger, append-only (commit it)
//!   agents/               one TOML file per project specialist (commit it)
//!   kinds/                one TOML file per project kind (commit it)
//!   items/<kind>/         one TOML record per item of that kind (commit it)
//!   mime_types.toml       the project's own mime rows, `[mime_types]` (commit it)
//!   .gitignore            ignores the entries below, and worktrees/
//!   conversations/        transcripts, append-only JSONL (may hold sensitive text)
//!   tasks/                one JSON record per task
//!   local/panels/         panels kept on this machine only
//!   local/blobs/<sha256>  bytes not yet kept as a project file, such as
//!                         what was dropped into a conversation
//!   local/creation.json   setting the project up, while it runs
//!   local/jobs.json       the jobs that recur in the project (crate::jobs)
//!   local/panel-versions/ the last versions of each panel (crate::panel_versions)
//!   local/agent-versions/ the last versions of each project agent
//!                         (crate::agent_versions)
//! ```
//!
//! [`StateStore`] keeps what PolyWright itself runs on; [`ItemStore`] keeps
//! the project's kinds and items (see [`crate::kind`] and [`crate::item`])
//! and the blob cache.
//!
//! Tasks work in workspaces outside the project
//! (`polywright_landing::FsLander`). Older versions kept git worktrees in
//! `worktrees/`; [`GITIGNORE`] still lists it, so a project's leftover
//! folder stays ignored.
//!
//! Nothing writes here until the user agrees to [`StateStore::init`].

use std::collections::BTreeMap;
use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::SystemTime;

use serde::{Deserialize, Serialize};

use crate::conversation::{ConversationKind, CreatorMode, Message};
use crate::creation::{CREATION_FILE, CreationRecord};
use crate::decision::DecisionRecord;
use crate::files;
use crate::item::{ItemKey, ItemRecord};
use crate::jobs::{JOBS_FILE, Jobs};
use crate::kind::{KindDef, KindId};
use crate::manifest::ProjectManifest;
use crate::pipeline::{PIPELINES_DIR, PanelPlan};
use crate::specialist::ProjectSpecialist;
use crate::task::TaskRecord;
use crate::workspace::{WorkspaceFile, WorkspaceManifest};
use crate::{ConversationId, MARKER_DIR, TaskId};
use pipeui_core::path::ProjectPath;

mod adopted;
mod items;
mod panels;

pub use adopted::MAX_ADOPTED_BYTES;
pub use items::blob_path;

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
            },
            ConversationKind::Creator(mode) => Self::Opened {
                creator: true,
                mode: Some(mode),
            },
        }
    }

    /// The kind of conversation an [`TranscriptRecord::Opened`] record
    /// starts; `None` for any other record.
    pub fn kind(&self) -> Option<ConversationKind> {
        match self {
            Self::Opened { creator: false, .. } => Some(ConversationKind::ProjectAgent),
            Self::Opened {
                creator: true,
                mode,
            } => Some(ConversationKind::Creator(mode.unwrap_or_default())),
            Self::Message { .. } | Self::ModelItems { .. } => None,
        }
    }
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
    /// Remove the project specialist with `id`. Removing one that is not
    /// there is not an error.
    fn remove_specialist(&self, id: &str) -> Result<(), StoreError>;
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
    /// Every panel designer task's plan still kept, by task id.
    fn load_panel_plans(&self) -> Result<Vec<PanelPlan>, StoreError>;
    /// Write or replace a panel designer task's plan, keyed by its task.
    fn save_panel_plan(&self, plan: &PanelPlan) -> Result<(), StoreError>;
    /// Forget the plan of the panel designer task `task`, which has ended.
    /// Forgetting one that is not there is not an error.
    fn remove_panel_plan(&self, task: &TaskId) -> Result<(), StoreError>;
}

/// Reads and writes a project's kinds, items, blob cache and mime rows.
pub trait ItemStore: Send + Sync {
    /// The project's own kinds, by id; none before any is saved. A file
    /// that does not parse, or holds a kind other than the one it is named
    /// after, is skipped with a warning. They are not checked against each
    /// other here: [`crate::kind::KindCatalog::with_project`] does that.
    fn load_kinds(&self) -> Result<Vec<KindDef>, StoreError>;
    /// Write or replace a project kind, keyed by its id.
    fn save_kind(&self, kind: &KindDef) -> Result<(), StoreError>;
    /// Remove the project kind `id`; its items stay. Removing one that is
    /// not there is not an error.
    fn remove_kind(&self, id: &KindId) -> Result<(), StoreError>;
    /// The item `key`, or `None` when it has no record.
    fn load_item(&self, key: &ItemKey) -> Result<Option<ItemRecord>, StoreError>;
    /// Every item of `kind`, by id. A record that does not parse, or is
    /// not the item its file is named after, is skipped with a warning.
    fn load_items(&self, kind: &KindId) -> Result<Vec<ItemRecord>, StoreError>;
    /// Every item of every kind, by kind and then id.
    fn load_all_items(&self) -> Result<Vec<ItemRecord>, StoreError>;
    /// Write or replace an item's record, keyed by its kind and id. The
    /// record is not checked against its kind here.
    fn save_item(&self, item: &ItemRecord) -> Result<(), StoreError>;
    /// Remove the item `key`'s record; its parts' files stay. Removing one
    /// that is not there is not an error.
    fn remove_item(&self, key: &ItemKey) -> Result<(), StoreError>;
    /// Keep `bytes` in the blob cache under `sha256`, which must be their
    /// SHA-256 in lowercase hex, and say where they are. Keeping bytes the
    /// cache has already is not an error, and does not write them again.
    fn put_blob(&self, sha256: &str, bytes: &[u8]) -> Result<ProjectPath, StoreError>;
    /// The bytes the blob cache keeps under `sha256`, or `None` when it
    /// has none. Bytes that no longer hash to `sha256` are refused.
    fn load_blob(&self, sha256: &str) -> Result<Option<Vec<u8>>, StoreError>;
    /// The project's own mime rows: the `[mime_types]` table of
    /// [`MIME_TYPES_FILE`], laid out as in a Leviath config or blueprint.
    /// Empty when there is none.
    fn load_mime_rows(&self) -> Result<toml::Table, StoreError>;
    /// Replace the project's own mime rows.
    fn save_mime_rows(&self, rows: &toml::Table) -> Result<(), StoreError>;
}

/// The manifest's file name in `.polywright/`.
pub const MANIFEST_FILE: &str = "project.toml";
/// The generated workspace's file name in `.polywright/`.
pub const WORKSPACE_FILE: &str = "workspace.toml";
/// The decision ledger's file name in `.polywright/`.
pub const DECISIONS_FILE: &str = "decisions.jsonl";
/// The ignore file that keeps local state out of git.
pub const GITIGNORE_FILE: &str = ".gitignore";
/// The transcripts' directory in `.polywright/`.
pub const CONVERSATIONS_DIR: &str = "conversations";
/// The task records' directory in `.polywright/`.
pub const TASKS_DIR: &str = "tasks";
/// The project specialists' directory in `.polywright/`, committed with the
/// project's code.
pub const AGENTS_DIR: &str = "agents";
/// The project kinds' directory in `.polywright/`, committed with the
/// project.
pub const KINDS_DIR: &str = "kinds";
/// The item records' directory in `.polywright/`, one folder per kind,
/// committed with the project.
pub const ITEMS_DIR: &str = "items";
/// The blob cache's directory in `.polywright/`, on this machine only.
pub const BLOBS_DIR: &str = "local/blobs";
/// The project's own mime rows' file name in `.polywright/`.
pub const MIME_TYPES_FILE: &str = "mime_types.toml";
/// What [`GITIGNORE_FILE`] holds: transcripts may carry sensitive text, and
/// task records and local panels belong to this machine, as do the git
/// worktrees older versions left in `worktrees/`.
pub const GITIGNORE: &str = "conversations/\ntasks/\nworktrees/\nlocal/\n";

/// A transcript's file extension.
const TRANSCRIPT_EXTENSION: &str = "jsonl";
/// A task record's file extension.
const TASK_EXTENSION: &str = "json";
/// A project specialist's file extension.
const SPECIALIST_EXTENSION: &str = "toml";
/// A panel plan's file extension.
const PLAN_EXTENSION: &str = "json";

/// State in a project's `.polywright/` directory.
///
/// Whole files are replaced atomically (a temporary file in the same
/// directory, then a rename), and the ledger and transcripts are append-only
/// JSONL written one line per write. A line or task file that does not parse
/// is skipped with a warning rather than hiding everything else.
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

    /// `workspace.toml` and the panel files together; panels still inline
    /// in an older `workspace.toml` are read as they are.
    fn load_workspace(&self) -> Result<WorkspaceManifest, StoreError> {
        let path = self.file(WORKSPACE_FILE);
        let file: WorkspaceFile = match files::read_if_exists(&path).map_err(io(&path))? {
            Some(text) => toml::from_str(&text).map_err(|e| invalid(&path, &e))?,
            None => WorkspaceFile::default(),
        };
        Ok(file.assemble(panels::found(&self.root)?))
    }

    /// `workspace.toml` first, then the panel files that changed, then the
    /// removal of the ones the workspace no longer has, so inline panels
    /// move to their files. Makes sure `.gitignore` keeps local panels out
    /// of git.
    fn save_workspace(&self, workspace: &WorkspaceManifest) -> Result<(), StoreError> {
        self.require()?;
        panels::ignore_local(&self.dir())?;
        let path = self.file(WORKSPACE_FILE);
        // Each panel is an id and a flag; nothing in it can fail to serialize.
        let text = toml::to_string_pretty(&WorkspaceFile::of(workspace))
            .expect("a workspace file holds only strings and bools");
        files::write_atomic(&path, text.as_bytes()).map_err(io(&path))?;
        panels::write(&self.root, workspace)
    }

    /// Every project specialist, sorted by id. A file that does not parse is
    /// skipped with a warning.
    fn load_specialists(&self) -> Result<Vec<ProjectSpecialist>, StoreError> {
        let mut specialists = Vec::new();
        for path in list_files(&self.file(AGENTS_DIR), SPECIALIST_EXTENSION)? {
            let text = std::fs::read_to_string(&path).map_err(io(&path))?;
            match toml::from_str::<ProjectSpecialist>(&text) {
                Ok(specialist) => specialists.push(specialist),
                Err(error) => {
                    let file = path.display();
                    tracing::warn!(%file, %error, "skipped a specialist that does not parse");
                }
            }
        }
        specialists.sort_by(|a, b| a.id.cmp(&b.id));
        Ok(specialists)
    }

    fn save_specialist(&self, specialist: &ProjectSpecialist) -> Result<(), StoreError> {
        self.require()?;
        let path = self.record_path(AGENTS_DIR, &specialist.id, SPECIALIST_EXTENSION)?;
        // Strings, bools, a timestamp and lists of plain tables; the graph is
        // stored as JSON text. Nothing in it can fail to serialize.
        let text = toml::to_string_pretty(specialist)
            .expect("a project specialist holds only TOML-representable values");
        files::write_atomic(&path, text.as_bytes()).map_err(io(&path))
    }

    fn remove_specialist(&self, id: &str) -> Result<(), StoreError> {
        self.require()?;
        let path = self.record_path(AGENTS_DIR, id, SPECIALIST_EXTENSION)?;
        match std::fs::remove_file(&path) {
            Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(io(&path)(error)),
            _ => Ok(()),
        }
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

    /// Every plan, by task id. A file that does not parse is skipped with a
    /// warning.
    fn load_panel_plans(&self) -> Result<Vec<PanelPlan>, StoreError> {
        let mut plans = Vec::new();
        for path in list_files(&self.file(PIPELINES_DIR), PLAN_EXTENSION)? {
            let text = std::fs::read_to_string(&path).map_err(io(&path))?;
            match serde_json::from_str::<PanelPlan>(&text) {
                Ok(plan) => plans.push(plan),
                Err(error) => {
                    let file = path.display();
                    tracing::warn!(%file, %error, "skipped a panel plan that does not parse");
                }
            }
        }
        Ok(plans)
    }

    fn save_panel_plan(&self, plan: &PanelPlan) -> Result<(), StoreError> {
        self.require()?;
        let path = self.record_path(PIPELINES_DIR, &plan.task.0, PLAN_EXTENSION)?;
        // Strings, ids, lists and JSON values: nothing in it can fail.
        let mut text = serde_json::to_string_pretty(plan).expect("a panel plan always serializes");
        text.push('\n');
        files::write_atomic(&path, text.as_bytes()).map_err(io(&path))
    }

    fn remove_panel_plan(&self, task: &TaskId) -> Result<(), StoreError> {
        let path = self.record_path(PIPELINES_DIR, &task.0, PLAN_EXTENSION)?;
        match std::fs::remove_file(&path) {
            Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(io(&path)(error)),
            _ => Ok(()),
        }
    }
}

/// Whether `id` is safe as a file name: ASCII letters, digits, `-` and `_`,
/// as every generated id is. Anything else (a separator, `..`) is refused.
pub(crate) fn is_record_id(id: &str) -> bool {
    !id.is_empty()
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

/// Maps an I/O error on `path` to a [`StoreError::Io`].
fn io(path: &Path) -> impl FnOnce(std::io::Error) -> StoreError + '_ {
    move |source| StoreError::Io {
        path: path.to_path_buf(),
        source,
    }
}

fn invalid(path: &Path, error: &dyn std::fmt::Display) -> StoreError {
    StoreError::Invalid {
        path: path.to_path_buf(),
        message: error.to_string().trim().to_string(),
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

/// The entries of `dir` with `extension`, sorted by name; none when `dir`
/// does not exist.
fn list_files(dir: &Path, extension: &str) -> Result<Vec<PathBuf>, StoreError> {
    let entries = match std::fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(io(dir)(error)),
    };
    let mut paths: Vec<PathBuf> = entries
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.extension() == Some(OsStr::new(extension)))
        .collect();
    paths.sort();
    Ok(paths)
}

fn modified(path: &Path) -> SystemTime {
    std::fs::metadata(path)
        .and_then(|metadata| metadata.modified())
        .unwrap_or(SystemTime::UNIX_EPOCH)
}

fn file_stem(path: &Path) -> String {
    path.file_stem()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned()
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
    creation: Option<CreationRecord>,
    jobs: Option<Jobs>,
    plans: BTreeMap<TaskId, PanelPlan>,
    kinds: BTreeMap<KindId, KindDef>,
    items: BTreeMap<ItemKey, ItemRecord>,
    blobs: BTreeMap<String, Vec<u8>>,
    mime_rows: toml::Table,
}

/// State held in memory: for tests, and for a session the user chose not to
/// persist. [`MemoryStateStore::default`] is empty and uninitialized.
#[derive(Default)]
pub struct MemoryStateStore {
    state: Mutex<Memory>,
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
            m.specialists
                .insert(specialist.id.clone(), specialist.clone())
        });
        Ok(())
    }
    fn remove_specialist(&self, id: &str) -> Result<(), StoreError> {
        self.with(|m| m.specialists.remove(id));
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
    fn load_panel_plans(&self) -> Result<Vec<PanelPlan>, StoreError> {
        Ok(self.with(|m| m.plans.values().cloned().collect()))
    }
    fn save_panel_plan(&self, plan: &PanelPlan) -> Result<(), StoreError> {
        self.with(|m| m.plans.insert(plan.task.clone(), plan.clone()));
        Ok(())
    }
    fn remove_panel_plan(&self, task: &TaskId) -> Result<(), StoreError> {
        self.with(|m| m.plans.remove(task));
        Ok(())
    }
}

#[cfg(test)]
mod tests;
