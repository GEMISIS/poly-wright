//! The background worker: the only place PolyWright does I/O for the shell.
//!
//! The UI holds a [`WorkerLink`] and never blocks on it: it queues
//! [`Command`]s and, once per frame, drains whatever [`Event`]s have arrived.
//! The worker holds the matching [`WorkerEndpoint`], does the slow work, and
//! wakes the UI through a [`Repaint`] callback after every event so results
//! appear on the next frame instead of waiting for the next input.

use std::collections::{BTreeMap, VecDeque};
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, Sender};

use serde::{Deserialize, Serialize};

use crate::activity::{ActivityIds, ActivityKind, ActivityOutcome};
use crate::agents::{AgentDetail, AgentTree};
use crate::attachment::{AttachmentSource, StagedAttachment};
use crate::capability::resolve::Scope;
use crate::capability::routing::{RouteRule, RoutingLevel, RoutingView};
use crate::capability::{
    CapabilityStatus, ConnectHow, ContentNeed, Direction, ModelInfo, ModelRoute, ProviderInfo,
    ScoutFinding,
};
use crate::conversation::{Answer, ConversationKind, CreatorMode, FileContext, Message};
use crate::decision::{AutonomyLevel, DecisionRecord, Door};
use crate::diagnostics::{BugDraft, BundleResult};
use crate::landing::LandRecord;
use crate::manifest::ProjectManifest;
use crate::panel::PanelStorage;
use crate::panel_versions::PanelVersion;
use crate::progress::Doing;
use crate::project_file::{FileContent, PictureLoad};
use crate::secret::Secret;
use crate::settings::CredentialSource;
use crate::setup::SetupReport;
use crate::specialist::{AgentSummary, ProjectSpecialist};
use crate::task::{AnswerChoice, ConflictChoice, MessageDelivery, TaskAnswer, TaskRecord};
use crate::workspace::WorkspaceManifest;
use crate::{
    ActivityId, CapabilityRequestId, ConversationId, DecisionId, Project, ProjectSummary,
    QuestionId, SpecialistProposalId, TaskId, TurnId,
};

mod browse;
mod pipe;

pub use browse::{BrowseCommand, BrowseEvent};
pub use pipe::{DecodedImage, ImageSource, PipeCommand, PipePanel, PipeSurfaces, PipeVerdict};

/// Wakes the UI so it repaints and drains new events.
///
/// In the app this wraps `egui::Context::request_repaint`; tests pass a no-op
/// or a counter.
pub type Repaint = Arc<dyn Fn() + Send + Sync>;

/// A request from the UI to the worker.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Command {
    /// Read the project's summary.
    LoadSummary,
    /// Cancel an activity, if it is still running and can be cancelled.
    Cancel(ActivityId),
    /// Check what PolyWright needs (API key, Leviath, git, project state) and
    /// answer with [`Event::Setup`].
    LoadSetup,
    /// The user agreed to let PolyWright keep state in `.polywright/`.
    InitProjectState,
    /// The user agreed to make the project a git repository (a one-way door).
    InitGit,
    /// Choose where the API key comes from.
    SetCredentialSource(CredentialSource),
    /// Store an API key, for PolyWright only or shared with Leviath.
    StoreApiKey {
        /// The key.
        key: Secret,
        /// Store it where Leviath reads it too.
        share_with_leviath: bool,
    },
    /// The user confirmed letting specialists use their Meta key: add Meta
    /// to the end of Leviath's provider preference (a one-way door that
    /// changes their Leviath setup), then answer with [`Event::Setup`].
    LetSpecialistsUseMeta,
    /// Change the default autonomy level.
    SetAutonomy(AutonomyLevel),
    /// Let specialists run commands without asking, or stop them: a user
    /// setting that applies to runs started afterwards. Turning it on also
    /// allows, for the rest of their task, the tool approvals running tasks
    /// are waiting on, and those they ask for later, without showing them;
    /// questions and the Project Agent's own decisions still go to the
    /// user. Answers with [`Event::Setup`].
    SetRunWithoutAsking(bool),
    /// Change the Project Agent's model. A `-contributor` model lets Meta
    /// train on what is sent (a one-way door), so the service refuses one
    /// unless `allow_data_sharing` records the user's explicit consent.
    SetModel {
        /// The model id.
        model: String,
        /// The user confirmed that the model's provider may train on their data.
        allow_data_sharing: bool,
    },
    /// Set this project's own autonomy level, or `None` to follow the user's
    /// default. Stored in the project manifest.
    SetProjectAutonomy(Option<AutonomyLevel>),
    /// Open the latest conversation, or start one; answers with
    /// [`Event::ConversationOpened`].
    OpenConversation,
    /// Start a fresh conversation.
    NewConversation,
    /// The user wrote to the Project Agent.
    SendMessage {
        /// The conversation.
        conversation: ConversationId,
        /// What they wrote.
        text: String,
        /// The id of the panel they asked from, if they asked from one; the
        /// Project Agent is told which panel it is.
        panel: Option<String>,
        /// What they attached, as the worker staged it: each becomes an
        /// `attachment` item, and the Project Agent is sent its bytes when
        /// its model takes them.
        attachments: Vec<StagedAttachment>,
    },
    /// The user added something to the composer: keep its bytes in the blob
    /// cache, off the UI thread. Answers with [`Event::AttachmentStaged`],
    /// and [`Event::AttachmentPicture`] too for a picture.
    StageAttachment {
        /// The window's id for it, which the answer carries.
        id: u64,
        /// Where its bytes come from.
        source: AttachmentSource,
    },
    /// Decode the picture an attachment holds, to show; answers with
    /// [`Event::AttachmentPicture`].
    LoadAttachmentPicture {
        /// Its bytes' SHA-256.
        sha256: String,
        /// Where they are kept, relative to the project root.
        path: String,
    },
    /// The user answered a question.
    AnswerQuestion {
        /// The conversation.
        conversation: ConversationId,
        /// The question.
        question: QuestionId,
        /// The answer.
        answer: Answer,
    },
    /// The user changed an assumption the Project Agent made.
    ChangeAssumption {
        /// The conversation.
        conversation: ConversationId,
        /// The assumption's ledger entry.
        decision: DecisionId,
        /// What they want instead.
        correction: String,
    },
    /// Stop the Project Agent's current turn.
    StopTurn(ConversationId),
    /// Answer a specialist's request for input, such as a tool approval.
    AnswerTask {
        /// The task.
        task: TaskId,
        /// The backend's id for the request.
        interaction: String,
        /// The answer.
        answer: TaskAnswer,
    },
    /// Cancel a specialist task: the same as [`Command::StopTask`].
    CancelTask(TaskId),
    /// Stop a task cleanly, as the user confirmed on its card or asked the
    /// Project Agent: its run is cancelled, its workspace closed, and it
    /// reads as stopped; nothing it did reaches the project. A task that
    /// already ended without landing has its workspace closed the same way.
    /// The task's updated record follows, or a refusal with [`Subject::Task`].
    StopTask(TaskId),
    /// Tell a running task something, such as "use port 3000 instead", for
    /// its agents to read on their next turn. Answers with
    /// [`Event::TaskMessaged`], or a refusal with [`Subject::Task`] when it
    /// could not be sent.
    MessageTask {
        /// The task.
        task: TaskId,
        /// What to tell it.
        text: String,
    },
    /// Read what one of a task's agents handed in and the end of its log,
    /// for its open row in the task's Agents tree; answers with
    /// [`Event::AgentDetail`]. Sent again while the row stays open, for a live tail.
    LoadAgentDetail {
        /// The task.
        task: TaskId,
        /// The agent's run.
        run: String,
    },
    /// Stop one of a task's agents, as the user confirmed on its row: only
    /// that run is cancelled, and the task goes on. A refusal comes back
    /// with [`Subject::Task`].
    StopAgent {
        /// The task.
        task: TaskId,
        /// The agent's run.
        run: String,
    },
    /// Read every task record; answers with [`Event::Tasks`].
    LoadTasks,
    /// Read what a task changed; answers with [`Event::Diff`]: what its
    /// landing did, or for a task that has not landed, what its workspace changed.
    LoadDiff(TaskId),
    /// Land a finished task whose changes did not land on their own: a
    /// failed task's ("Land anyway", after the user confirms), or one whose
    /// landing went wrong ("Try again").
    LandTask(TaskId),
    /// Undo a landed task: its files go back as they were, merged with
    /// anything changed since.
    UndoTask(TaskId),
    /// Settle a file the conflict resolver could not, as the user chose.
    ResolveConflict {
        /// The task whose landing (or undo) it belongs to.
        task: TaskId,
        /// The file, relative to the project root.
        path: String,
        /// Which version wins.
        choice: ConflictChoice,
    },
    /// Read every landed task; answers with [`Event::History`].
    LoadHistory,
    /// Commit each landed task to git, on the project's current branch, or
    /// stop: a user setting, offered only in a project that uses git.
    /// Answers with [`Event::Setup`].
    SetCommitLanded(bool),
    /// Run open agent work, and the setup interview, on Meta's deeper Muse Wonder, or keep
    /// everything on Muse Spark: a user setting. Answers with [`Event::Setup`].
    SetDeeperModel(bool),
    /// Read the decision ledger; answers with [`Event::Decisions`].
    LoadDecisions,
    /// Read the generated workspace; answers with [`Event::Workspace`].
    LoadWorkspace,
    /// Accept a proposed view.
    AcceptView(String),
    /// Remove a view.
    RemoveView(String),
    /// Give a view a new title.
    RenameView {
        /// The view.
        view: String,
        /// The new title: not blank, and at most 60 characters.
        title: String,
    },
    /// Move a view to a place in the list. An index past the end moves it to
    /// the end.
    MoveView {
        /// The view.
        view: String,
        /// Its new place, counting from 0.
        index: usize,
    },
    /// Keep a panel's file committed with the project, or on this machine
    /// only, moving it there. `files` are those of the files it binds the
    /// user chose to move with it, each from under `docs/` or `.polywright/`
    /// to the same place under `.polywright/local/`, or back; the panel then
    /// binds them where they went. Answers with [`Event::Workspace`], or
    /// refuses with [`Subject::View`].
    MovePanel {
        /// The panel.
        view: String,
        /// Where its file goes.
        storage: PanelStorage,
        /// The bound files to move with it, as the panel names them.
        files: Vec<String>,
    },
    /// Read a panel's kept versions; answers with [`Event::PanelVersions`].
    LoadPanelVersions(String),
    /// Read what restoring one of a panel's versions would change; answers
    /// with [`Event::PanelVersionPreview`].
    LoadPanelVersion {
        /// The panel.
        panel: String,
        /// The version's number.
        seq: u64,
    },
    /// Put one of a panel's versions back. The panel as it was is kept as
    /// a version first, so a restore can be undone. Answers with
    /// [`Event::Workspace`] and [`Event::PanelVersions`], or refuses with
    /// [`Subject::View`].
    RestorePanelVersion {
        /// The panel.
        panel: String,
        /// The version's number.
        seq: u64,
    },
    /// Keep new panels' files committed with the project, or on this machine
    /// only: the user's default, for projects that do not choose for
    /// themselves. Answers with [`Event::Setup`].
    SetPanelStorage(PanelStorage),
    /// Read the project's own configuration; answers with
    /// [`Event::ProjectConfig`].
    LoadProjectConfig,
    /// Save the project's own configuration to `.polywright/project.toml`;
    /// answers with [`Event::ProjectConfig`], or refuses with
    /// [`Subject::Settings`].
    SaveProjectConfig(ProjectManifest),
    /// Start the Project Creator interview for this folder: a new product,
    /// or a codebase that already exists. Refused once the project is set up.
    StartCreator(CreatorMode),
    /// List the built-in and project specialists; answers with
    /// [`Event::Agents`].
    LoadAgents,
    /// Save a proposed project specialist to `.polywright/agents/<id>.toml`;
    /// answers with [`Event::Agents`], or refuses with [`Subject::Specialist`].
    AcceptSpecialist(SpecialistProposalId),
    /// Drop a proposed project specialist.
    DeclineSpecialist(SpecialistProposalId),
    /// Remove a project specialist, by its id; answers with [`Event::Agents`].
    RemoveSpecialist(String),
    /// Read the routing tables, the user's and the project's, and what is
    /// in effect; answers with [`Event::Routing`].
    LoadRouting,
    /// Set a rule in one table, as the user's own: an automatic choice
    /// never overwrites it. Answers with [`Event::Routing`], or refuses
    /// with [`Subject::Settings`].
    SetRouteRule {
        /// Which table.
        level: RoutingLevel,
        /// The rule.
        rule: RouteRule,
    },
    /// Take a rule out of one table; answers with [`Event::Routing`].
    ClearRouteRule {
        /// Which table.
        level: RoutingLevel,
        /// Its content type.
        mime: String,
        /// Its direction.
        direction: Direction,
        /// Its use.
        scope: Scope,
    },
    /// List every model Leviath knows that could handle a content type, set
    /// up or not; answers with [`Event::RouteCandidates`].
    ListRouteCandidates {
        /// The content type.
        mime: String,
        /// The direction.
        direction: Direction,
        /// The use.
        scope: Scope,
    },
    /// Connect a provider for the routing settings, the key passed straight
    /// through; answers [`Event::ProviderConnected`], refuses as Settings.
    ConnectRouteProvider {
        /// How: [`ConnectHow::ApiKey`] or [`ConnectHow::SignIn`].
        how: ConnectHow,
        /// Its key, for a provider that takes one.
        key: Option<Secret>,
    },
    /// Connect a provider in Leviath, passing the key straight through:
    /// PolyWright stores nothing. Refusals use [`Subject::Capability`].
    ConnectProvider {
        /// The request it answers.
        request: CapabilityRequestId,
        /// How to connect it.
        how: ConnectHow,
        /// Its key, for a provider that takes one.
        key: Option<Secret>,
    },
    /// The user's answer to whether the provider scout may research the web.
    /// Allowing it installs Leviath's web tools for every agent (a one-way
    /// door).
    AllowWebResearch {
        /// The request it answers.
        request: CapabilityRequestId,
        /// Whether research may go ahead.
        allow: bool,
        /// A Brave Search key for Leviath's `web_search`, passed through.
        brave_key: Option<Secret>,
    },
    /// The user's answer to a provider script the scout found, after reading
    /// it whole: code that runs on their machine, so a one-way door.
    ApproveScript {
        /// The request it answers.
        request: CapabilityRequestId,
        /// Whether to connect it.
        approve: bool,
    },
    /// Stop pursuing a capability request.
    DismissCapability(CapabilityRequestId),
    /// File the report the user confirmed, exactly as shown to them, on
    /// GitHub through the task runner's GitHub tools. Answers with
    /// [`Event::BugReportFiled`], or a refusal about [`Subject::BugReport`].
    FileBugReport {
        /// The report's title and description, as the user confirmed them.
        draft: BugDraft,
        /// The bundle built for it, whose summary is the issue's body.
        bundle: BundleResult,
    },
    /// Open a project file in the editor: read it, and watch it while it is
    /// open. Answers with [`Event::FileOpened`], or refuses with
    /// [`Subject::File`].
    OpenFile(String),
    /// The editor closed a file: stop watching it.
    CloseFile(String),
    /// Save the editor's text of a file. When the file on disk is no longer
    /// `base`, nothing is written: the newer version arrives as
    /// [`Event::FileChanged`], and the save is refused with
    /// [`Subject::File`]. Answers with [`Event::FileSaved`].
    SaveFile {
        /// The file, relative to the project root.
        path: String,
        /// What to save.
        text: String,
        /// The file as the editor last read or saved it.
        base: String,
    },
    /// Compare the editor's text of a file with a newer version of it;
    /// answers with [`Event::FileCompared`].
    CompareFile {
        /// The file, relative to the project root.
        path: String,
        /// The editor's text.
        mine: String,
        /// The newer version.
        theirs: String,
    },
    /// The user wrote to the Project Agent about part of a project file,
    /// from the editor; the Project Agent is told which file, lines and
    /// text.
    AskAboutFile {
        /// The conversation.
        conversation: ConversationId,
        /// What they wrote.
        text: String,
        /// What it is about.
        file: FileContext,
        /// What they attached, as for [`Command::SendMessage`].
        attachments: Vec<StagedAttachment>,
    },
    /// A request to the project's pipeui driver.
    Pipe(PipeCommand),
    /// A request from the file browser.
    Browse(BrowseCommand),
}

/// One step of setting a project up after the user accepts the Project
/// Creator's proposal, in the order they run.
///
/// Version control is not one of them: the Project Creator asks about it
/// during the interview, and only when the evidence says it is needed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CreationStep {
    /// Saving the project's configuration with its code.
    SaveConfig,
    /// The scaffolder creating a new project's first files.
    Scaffold,
    /// The Project Agent choosing the workspace's first panels.
    Panels,
}

/// Where a [`CreationStep`] stands.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StepState {
    /// Not started yet.
    Pending,
    /// Working now.
    Running,
    /// Finished.
    Done,
    /// It failed, for this reason in plain words.
    Failed(String),
    /// Not needed for this project.
    Skipped,
}

/// News about one step of setting a project up.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct CreationProgress {
    /// The step.
    pub step: CreationStep,
    /// Where it stands.
    pub state: StepState,
    /// More about it: what a running step is doing now, what a finished one
    /// came to (such as "3 panels"), or the technical detail behind a failure.
    pub detail: Option<String>,
}

/// How prominent a notice is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum NoticeLevel {
    /// For information.
    Info,
    /// Something the user should know about.
    Warning,
    /// Something failed.
    Error,
}

/// What comes between a notice's plain sentence and its technical details
/// (what git or a tool said, an OS error), which the UI keeps behind a
/// Details toggle. Raw output never leads a notice.
pub const DETAILS: &str = "\n\nDetails:\n";

/// A notice or refusal that says `plain` and keeps `details` behind
/// Details; just `plain` when there are none.
pub fn with_details(plain: &str, details: &str) -> String {
    match details.trim() {
        "" => plain.to_string(),
        details => format!("{plain}{DETAILS}{details}"),
    }
}

/// A notice's plain sentence, and its details when it has any.
pub fn split_details(text: &str) -> (&str, Option<&str>) {
    match text.split_once(DETAILS) {
        Some((plain, details)) => (plain, Some(details)),
        None => (text, None),
    }
}

/// What a [`Event::Refused`] is about, so the UI can clear exactly the
/// pending state it showed for the refused command.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Subject {
    /// A task command: stop, answer, land, undo, resolve, diff.
    Task(TaskId),
    /// An answer to a question.
    Question(QuestionId),
    /// A change to a recorded decision.
    Decision(DecisionId),
    /// A view command: accept, remove, rename, move, action.
    View(String),
    /// Cancelling an activity.
    Activity(ActivityId),
    /// A settings or setup command.
    Settings,
    /// A message, stop, or other conversation command.
    Conversation(ConversationId),
    /// A capability request: connecting, web research, a script approval.
    Capability(CapabilityRequestId),
    /// A proposed project specialist: accepting or declining it.
    Specialist(SpecialistProposalId),
    /// Filing a bug report.
    BugReport,
    /// Opening or saving a project file in the editor, by its path.
    File(String),
}

/// Something the worker reports back to the UI.
#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    /// A command was refused, or failed, and will not produce its usual
    /// answer. Always sent for a command the UI shows as pending, so that
    /// state never sticks.
    Refused {
        /// What the command was about.
        subject: Subject,
        /// Why, in words the user can act on.
        message: String,
    },
    /// A running activity has news, such as a task entering a new stage.
    ActivityUpdated {
        /// The activity.
        id: ActivityId,
        /// What it is doing now, in a few words.
        detail: String,
    },
    /// The agent behind a running activity moved on: a new stage, or a tool
    /// call. The UI words it as the user chose to watch agents work, and
    /// never shows the raw names.
    ActivityDoing {
        /// The activity.
        id: ActivityId,
        /// The task the activity runs, when it is one.
        task: Option<TaskId>,
        /// What its agent is doing now.
        doing: Doing,
    },
    /// How many things agents did since the last of these: each Project
    /// Agent tool call, and each tool call, stage change and sub-agent spawn a
    /// specialist's backend reported. Never 0, and coalesced to a few a
    /// second, so the UI can show the pace of work.
    Actions(u32),
    /// What PolyWright needs, and what is missing.
    Setup(SetupReport),
    /// `.polywright/` now exists.
    ProjectStateReady,
    /// The project's own configuration, or `None` when the project has no
    /// `.polywright/` yet.
    ProjectConfig(Option<ProjectManifest>),
    /// A conversation is open, with its history so far.
    ConversationOpened {
        /// The conversation.
        conversation: ConversationId,
        /// Its messages, oldest first.
        messages: Vec<Message>,
        /// Which agent it is with.
        kind: ConversationKind,
    },
    /// A step of setting the project up moved on.
    CreationProgress(CreationProgress),
    /// The agent behind a running step of setting the project up moved on.
    CreationDoing {
        /// The step.
        step: CreationStep,
        /// What its agent is doing now.
        doing: Doing,
    },
    /// Setting the project up was under way when PolyWright last closed, and
    /// carries on now: these are its steps so far. The window shows its
    /// progress until [`Event::CreationFinished`].
    CreationResumed {
        /// Which Project Creator set it up.
        mode: CreatorMode,
        /// Each step's latest news, in the order they run.
        steps: Vec<CreationProgress>,
    },
    /// Setting the project up is over: the Project Agent's conversation is
    /// open and the workspace is ready, even if a step failed.
    CreationFinished {
        /// The Project Agent's conversation.
        conversation: ConversationId,
    },
    /// A message was added to a conversation.
    MessageAdded {
        /// The conversation.
        conversation: ConversationId,
        /// The message.
        message: Message,
    },
    /// The Project Agent started a turn; the UI shows it as thinking.
    TurnStarted {
        /// The conversation.
        conversation: ConversationId,
        /// The turn.
        turn: TurnId,
    },
    /// More of the Project Agent's reply, streamed as it is written.
    ReplyDelta {
        /// The conversation.
        conversation: ConversationId,
        /// The turn.
        turn: TurnId,
        /// The new text.
        text: String,
    },
    /// More of the Project Agent's reasoning summary, streamed.
    ThinkingDelta {
        /// The conversation.
        conversation: ConversationId,
        /// The turn.
        turn: TurnId,
        /// The new text.
        text: String,
    },
    /// The turn ended. Its final reply arrives as a [`Event::MessageAdded`].
    TurnFinished {
        /// The conversation.
        conversation: ConversationId,
        /// The turn.
        turn: TurnId,
    },
    /// A task's record changed. Boxed, because a record is far larger than
    /// any other event.
    TaskUpdated(Box<TaskRecord>),
    /// Every task record.
    Tasks(Vec<TaskRecord>),
    /// A task's agents as they stand: its runs, their sub-agents and
    /// theirs. Sent whole, at most four times a second while they change.
    TaskAgents {
        /// The task.
        task: TaskId,
        /// Its agents.
        tree: AgentTree,
    },
    /// What one of a task's agents handed in and the end of its log, or why
    /// they could not be read.
    AgentDetail {
        /// The task.
        task: TaskId,
        /// The agent's run.
        run: String,
        /// What it wrote.
        detail: Result<AgentDetail, String>,
    },
    /// A message went to a running task, from the user or the Project
    /// Agent, and this became of it.
    TaskMessaged {
        /// The task.
        task: TaskId,
        /// What it was told.
        text: String,
        /// Whether it got there.
        delivery: MessageDelivery,
    },
    /// Whether a running task takes messages where it stands now: its
    /// current step decides. `None` when the backend cannot say, which is
    /// not a no. Sent when it changes.
    TaskTakesMessages {
        /// The task.
        task: TaskId,
        /// Whether it takes them.
        accepts: Option<bool>,
    },
    /// A specialist needs the user: a tool approval or a question.
    TaskNeedsInput {
        /// The task.
        task: TaskId,
        /// The backend's id for the request.
        interaction: String,
        /// What it is asking.
        prompt: String,
        /// The decision class behind it, from the decision policy.
        door: Door,
        /// The answers it offers, in the backend's order; empty for a
        /// request answered in words, or by a backend that does not list
        /// them.
        options: Vec<AnswerChoice>,
    },
    /// Every landed task, newest first, for History.
    History(Vec<LandRecord>),
    /// A task's changes as a unified diff, or why they could not be read.
    Diff {
        /// The task.
        task: TaskId,
        /// The diff.
        diff: Result<String, String>,
    },
    /// The decision ledger, current state of each decision.
    Decisions(Vec<DecisionRecord>),
    /// A decision was recorded or changed.
    DecisionRecorded(DecisionRecord),
    /// The generated workspace.
    Workspace(WorkspaceManifest),
    /// The project files a panel binds, read again because one of them (or
    /// the panel) changed. A file that does not exist is left out; one too
    /// large to show is named in `too_large`, with its size in bytes,
    /// instead.
    PanelFiles {
        /// The panel.
        view: String,
        /// Each file's text, by its path relative to the project root.
        files: BTreeMap<String, String>,
        /// The files too large to show, by path, with their sizes.
        too_large: BTreeMap<String, u64>,
    },
    /// A running task's workspace has its own version of a panel's files,
    /// or of the panel itself: the panel's files as the task is leaving
    /// them, to preview ("Being changed by “Add auth”"). Sent again when
    /// that changes; empty `files` means the task no longer changes the
    /// panel (it landed or stopped, say).
    PanelPending {
        /// The panel. A panel the task adds is not in the workspace yet.
        view: String,
        /// The task.
        task: TaskId,
        /// The task's title, such as "Add auth".
        title: String,
        /// Each bound file's text, by path, and the panel file's own text
        /// when the task changes it, under the committed panel file's path
        /// (`.polywright/panels/<id>.json`) wherever the panel is kept.
        files: BTreeMap<String, String>,
    },
    /// A panel's kept versions, newest first.
    PanelVersions {
        /// The panel.
        panel: String,
        /// Its versions.
        versions: Vec<PanelVersion>,
    },
    /// What restoring one of a panel's versions would change, as a unified
    /// diff from the panel as it is to that version (empty when they are
    /// the same); `None` when the version is gone.
    PanelVersionPreview {
        /// The panel.
        panel: String,
        /// The version's number.
        seq: u64,
        /// The diff.
        diff: Option<String>,
    },
    /// A panel designer task's panels as they are built: how many it
    /// planned, and which have landed in the project so far. Sent when its
    /// builders start, and again each time a panel lands or cannot be used,
    /// so the UI can count down ("2 of 4 left") and show each panel as it
    /// arrives.
    PanelsBuilding {
        /// The task.
        task: TaskId,
        /// How many panels it planned; 0 when that is not known (a task
        /// picked up after a restart).
        planned: usize,
        /// How many of them are built so far.
        built: usize,
        /// The panels built that are in the project so far, as their id and
        /// title, in the order they landed. Without a landing engine, built
        /// panels arrive with their task instead.
        landed: Vec<(String, String)>,
        /// How many of the planned panels could not be built or used.
        failed: usize,
        /// Whether the user asked for them in this session (the Project
        /// Agent dispatched the task), rather than PolyWright making a new
        /// project's starting panels.
        asked: bool,
    },
    /// Something the user should see, outside any conversation.
    Notice {
        /// How prominent it is.
        level: NoticeLevel,
        /// What to say.
        text: String,
    },
    /// An activity started.
    ActivityStarted {
        /// The new activity's id.
        id: ActivityId,
        /// A short description, such as "Scanning todo-web".
        label: String,
        /// What kind of work it is.
        kind: ActivityKind,
        /// Whether [`Command::Cancel`] can stop it.
        cancellable: bool,
    },
    /// An activity finished.
    ActivityFinished {
        /// The activity that finished.
        id: ActivityId,
        /// How it ended.
        outcome: ActivityOutcome,
    },
    /// The project summary was read, or the reason it could not be.
    SummaryLoaded(Result<ProjectSummary, String>),
    /// Every specialist: the built-in ones, then the project's own.
    Agents(Vec<AgentSummary>),
    /// The routing tables and what is in effect.
    Routing(Box<RoutingView>),
    /// The provider the routing settings asked for was connected, or waits
    /// for the user to finish signing in in their browser.
    ProviderConnected(crate::capability::ConnectOutcome),
    /// The models that could handle a content type, set up ones first, with
    /// the providers they come from (how each connects).
    RouteCandidates {
        /// The content type.
        mime: String,
        /// The direction.
        direction: Direction,
        /// The use.
        scope: Scope,
        /// The models.
        models: Vec<ModelInfo>,
        /// Their providers.
        providers: Vec<ProviderInfo>,
    },
    /// The agent creator designed a project specialist for the user to accept
    /// or decline.
    SpecialistProposed {
        /// The proposal.
        proposal: SpecialistProposalId,
        /// The specialist it would save.
        specialist: ProjectSpecialist,
        /// What Leviath's validation of its graph found; empty when valid.
        issues: Vec<String>,
    },
    /// A task needs a model that can handle some content, and this is where
    /// that stands.
    CapabilityNeeded {
        /// The request.
        request: CapabilityRequestId,
        /// What it is for, such as "Mesh checker".
        for_what: String,
        /// The content types needed.
        needs: Vec<ContentNeed>,
        /// What the capability check found.
        status: CapabilityStatus,
    },
    /// The provider scout started researching the web.
    ScoutStarted {
        /// The request.
        request: CapabilityRequestId,
    },
    /// The provider scout finished: what it found, or `None` for nothing.
    ScoutFinished {
        /// The request.
        request: CapabilityRequestId,
        /// What it found.
        finding: Option<ScoutFinding>,
    },
    /// Connecting a provider needs the user to sign in in their browser.
    CapabilitySignIn {
        /// The request.
        request: CapabilityRequestId,
        /// Where to send them.
        url: String,
        /// A code to enter there, for a provider that asks for one.
        code: Option<String>,
    },
    /// A capability request is met: tasks route to this model.
    CapabilityResolved {
        /// The request.
        request: CapabilityRequestId,
        /// The model.
        route: ModelRoute,
    },
    /// The Project Agent drafted a bug report: open the Report dialog with
    /// it, for the user to check before anything is filed.
    BugReportDraft(BugDraft),
    /// A bug report was filed.
    BugReportFiled {
        /// The issue's address.
        url: String,
    },
    /// What the user's task runner can reach beyond running specialists.
    Integrations {
        /// Whether it has a GitHub MCP server configured, so the Project
        /// Agent can file a bug report itself.
        github_mcp: bool,
    },
    /// A file the editor opened, as it was read.
    FileOpened {
        /// The file, relative to the project root.
        path: String,
        /// What it holds.
        content: FileContent,
    },
    /// A file open in the editor changed on disk.
    FileChanged {
        /// The file, relative to the project root.
        path: String,
        /// What it holds now.
        content: FileContent,
        /// The title of the task whose changes landed in it, such as "Add
        /// auth", when a task's did.
        by: Option<String>,
    },
    /// The editor's text of a file was saved.
    FileSaved {
        /// The file, relative to the project root.
        path: String,
        /// The text saved.
        text: String,
    },
    /// The answer to a [`Command::CompareFile`]: a unified diff from the
    /// editor's text to the newer version.
    FileCompared {
        /// The file, relative to the project root.
        path: String,
        /// The diff.
        diff: String,
    },
    /// The answer to a [`Command::StageAttachment`]: what was kept, or why
    /// nothing could be.
    AttachmentStaged {
        /// The window's id for it.
        id: u64,
        /// What was kept, or why not, in words for the user.
        attachment: Result<StagedAttachment, String>,
    },
    /// The picture an attachment holds, by its bytes' SHA-256.
    AttachmentPicture {
        /// Its bytes' SHA-256.
        sha256: String,
        /// The picture, or why there is none.
        picture: PictureLoad,
    },
    /// News for the file browser.
    Browse(BrowseEvent),
    /// What the project's pipeui driver reports: updates, approvals,
    /// diagnostics, agent messages and notifications.
    Pipe(pipeui_core::driver::DriverEvent),
    /// Every pipeui panel, on project open and whenever a panel file
    /// changes.
    PipePanels(Vec<PipePanel>),
    /// The answer to a [`PipeCommand::DecodeImage`].
    PipeImage {
        /// The panel.
        panel: String,
        /// The renderer's key for the image.
        key: String,
        /// The pixels, or why there are none.
        image: Result<DecodedImage, String>,
    },
    /// Project files changed, relative to the project root: web surfaces
    /// serving them reload.
    PipeFilesChanged {
        /// The files.
        paths: Vec<String>,
    },
    /// The project's live app views, once, when its pipeui starts.
    PipeSurfaces(PipeSurfaces),
}

/// The UI's end of the worker channel. No method ever waits.
pub struct WorkerLink {
    commands: Sender<Command>,
    events: Receiver<Event>,
}

impl WorkerLink {
    /// Queue `command` for the worker. Returns `false` if the worker has stopped.
    pub fn send(&self, command: Command) -> bool {
        self.commands.send(command).is_ok()
    }

    /// Every event that has arrived since the last call, without waiting.
    /// Returns an empty `Vec` (which does not allocate) when nothing is pending.
    pub fn drain(&self) -> Vec<Event> {
        self.events.try_iter().collect()
    }
}

/// The worker's end of the channel.
pub struct WorkerEndpoint {
    commands: Receiver<Command>,
    events: Sender<Event>,
    repaint: Repaint,
}

impl WorkerEndpoint {
    /// Wait for the next command. Returns `None` once the UI's link is gone.
    pub fn recv(&self) -> Option<Command> {
        self.commands.recv().ok()
    }

    /// The next command if one is already queued, without waiting.
    pub fn try_recv(&self) -> Option<Command> {
        self.commands.try_recv().ok()
    }

    /// Send `event` to the UI and wake it. Returns `false` if the UI has gone.
    pub fn emit(&self, event: Event) -> bool {
        let sent = self.events.send(event).is_ok();
        (self.repaint)();
        sent
    }
}

/// The worker end's command half, after [`WorkerEndpoint::split`]: owned by
/// the one thread that waits for commands.
pub struct CommandReceiver {
    commands: Receiver<Command>,
}

impl CommandReceiver {
    /// Wait for the next command. Returns `None` once the UI's link is gone.
    pub fn recv(&self) -> Option<Command> {
        self.commands.recv().ok()
    }

    /// The next command if one is already queued, without waiting.
    pub fn try_recv(&self) -> Option<Command> {
        self.commands.try_recv().ok()
    }
}

/// The worker end's event half, after [`WorkerEndpoint::split`]: cheap to
/// clone, and usable from any thread.
#[derive(Clone)]
pub struct EventSender {
    events: Sender<Event>,
    repaint: Repaint,
}

impl EventSender {
    /// Send `event` to the UI and wake it. Returns `false` if the UI has gone.
    pub fn emit(&self, event: Event) -> bool {
        let sent = self.events.send(event).is_ok();
        (self.repaint)();
        sent
    }

    /// Wake the UI with no event: something it shares with the worker
    /// changed (a live view's frame landed).
    pub fn wake(&self) {
        (self.repaint)();
    }
}

impl WorkerEndpoint {
    /// Split into a command receiver for one thread and an event sender any
    /// number of threads can share, so a worker can wait on commands without
    /// polling while other threads report events.
    pub fn split(self) -> (CommandReceiver, EventSender) {
        (
            CommandReceiver {
                commands: self.commands,
            },
            EventSender {
                events: self.events,
                repaint: self.repaint,
            },
        )
    }
}

/// Create a connected link and endpoint.
///
/// [`spawn_worker`] uses this for the real worker; UI tests use it to stand in
/// for the worker, reading commands from the endpoint and emitting events.
pub fn channel(repaint: Repaint) -> (WorkerLink, WorkerEndpoint) {
    let (command_tx, command_rx) = mpsc::channel();
    let (event_tx, event_rx) = mpsc::channel();
    let link = WorkerLink {
        commands: command_tx,
        events: event_rx,
    };
    let endpoint = WorkerEndpoint {
        commands: command_rx,
        events: event_tx,
        repaint,
    };
    (link, endpoint)
}

/// Serve `endpoint` for `project` on the current thread, until the UI's link
/// is dropped.
pub fn run_worker(project: &Project, endpoint: &WorkerEndpoint) {
    let mut ids = ActivityIds::default();
    // Commands that arrived while a long activity was checking for its own
    // cancellation, kept in arrival order.
    let mut pending = VecDeque::new();
    while let Some(command) = pending.pop_front().or_else(|| endpoint.recv()) {
        handle(project, endpoint, &mut ids, &mut pending, command);
    }
    // Tracing fields are plain identifiers (see `crate::store`'s `read_jsonl`).
    let project = &project.name;
    tracing::debug!(%project, "worker stopped: the UI closed its link");
}

/// Start the worker on its own named thread and return the UI's link.
///
/// The thread stops by itself when the link is dropped, so the app never has
/// to join it on exit.
pub fn spawn_worker(project: Project, repaint: Repaint) -> WorkerLink {
    let (link, endpoint) = channel(repaint);
    std::thread::Builder::new()
        .name("polywright-worker".to_string())
        .spawn(move || run_worker(&project, &endpoint))
        .expect("the OS refused to start PolyWright's worker thread");
    link
}

/// What the UI is told when the user cancels a scan.
pub const SCAN_CANCELLED: &str = "Scan cancelled";

fn handle(
    project: &Project,
    endpoint: &WorkerEndpoint,
    ids: &mut ActivityIds,
    pending: &mut VecDeque<Command>,
    command: Command,
) {
    match command {
        Command::LoadSummary => {
            let id = ids.allocate();
            endpoint.emit(Event::ActivityStarted {
                id,
                label: format!("Scanning {}", project.name),
                kind: ActivityKind::Background,
                cancellable: true,
            });
            let mut cancelled = || cancel_requested(endpoint, id, pending);
            let (result, outcome) = match project.summary_unless(&mut cancelled) {
                Ok(Some(summary)) => (Ok(summary), ActivityOutcome::Succeeded),
                Ok(None) => (Err(SCAN_CANCELLED.to_string()), ActivityOutcome::Cancelled),
                Err(e) => {
                    let message = e.to_string();
                    (Err(message.clone()), ActivityOutcome::Failed { message })
                }
            };
            endpoint.emit(Event::SummaryLoaded(result));
            endpoint.emit(Event::ActivityFinished { id, outcome });
        }
        Command::Cancel(activity) => {
            let id = activity.0;
            tracing::debug!(id, "cancel ignored: nothing cancellable is running");
        }
        other => {
            tracing::debug!(?other, "the basic worker only scans the project");
        }
    }
}

/// Take every command that arrived while `running` works: report whether one
/// cancels it, and keep the rest, in order, to handle once it finishes.
fn cancel_requested(
    endpoint: &WorkerEndpoint,
    running: ActivityId,
    pending: &mut VecDeque<Command>,
) -> bool {
    let mut cancel = false;
    while let Some(command) = endpoint.try_recv() {
        if command == Command::Cancel(running) {
            cancel = true;
        } else {
            pending.push_back(command);
        }
    }
    cancel
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};

    use super::*;
    use polywright_testkit::{TempProject, tracing_guard, wait_until};

    fn counting_repaint() -> (Repaint, Arc<AtomicUsize>) {
        let count = Arc::new(AtomicUsize::new(0));
        let seen = Arc::clone(&count);
        let repaint: Repaint = Arc::new(move || {
            seen.fetch_add(1, Ordering::SeqCst);
        });
        (repaint, count)
    }

    fn noop() -> Repaint {
        Arc::new(|| {})
    }

    #[test]
    fn an_event_sender_wakes_the_ui_without_an_event() {
        let (repaint, count) = counting_repaint();
        let (link, endpoint) = channel(repaint);
        let (_commands, events) = endpoint.split();
        events.wake();
        assert_eq!(count.load(Ordering::SeqCst), 1);
        assert!(link.drain().is_empty());
    }

    #[test]
    fn load_summary_reports_an_activity_around_the_result() {
        let _trace = tracing_guard();
        let temp = TempProject::named("demo").with_file("index.html", "");
        let project = Project::open(temp.path()).unwrap();
        let (repaint, repaints) = counting_repaint();
        let (link, endpoint) = channel(repaint);
        let WorkerLink { commands, events } = link;

        commands.send(Command::LoadSummary).unwrap();
        commands.send(Command::Cancel(ActivityId(42))).unwrap();
        drop(commands);
        run_worker(&project, &endpoint);

        let got: Vec<Event> = events.try_iter().collect();
        assert_eq!(got.len(), 3, "{got:?}");
        assert_eq!(
            got[0],
            Event::ActivityStarted {
                id: ActivityId(1),
                label: "Scanning demo".to_string(),
                kind: ActivityKind::Background,
                cancellable: true,
            }
        );
        assert_eq!(got[1], Event::SummaryLoaded(Ok(project.summary().unwrap())));
        assert_eq!(
            got[2],
            Event::ActivityFinished {
                id: ActivityId(1),
                outcome: ActivityOutcome::Succeeded,
            }
        );
        assert_eq!(repaints.load(Ordering::SeqCst), 3);
    }

    #[test]
    fn a_failed_scan_finishes_its_activity_as_failed() {
        let temp = TempProject::new();
        let project = Project {
            root: temp.path().join("gone"),
            name: "gone".to_string(),
        };
        let (link, endpoint) = channel(noop());
        let mut ids = ActivityIds::default();
        let mut pending = VecDeque::new();
        handle(
            &project,
            &endpoint,
            &mut ids,
            &mut pending,
            Command::LoadSummary,
        );

        let got = link.drain();
        let message = project.summary().unwrap_err().to_string();
        assert!(message.ends_with("does not exist"), "{message}");
        assert_eq!(got[1], Event::SummaryLoaded(Err(message.clone())));
        assert_eq!(
            got[2],
            Event::ActivityFinished {
                id: ActivityId(1),
                outcome: ActivityOutcome::Failed { message },
            }
        );
    }

    #[test]
    fn commands_the_basic_worker_does_not_serve_are_logged_and_dropped() {
        let _trace = tracing_guard();
        let temp = TempProject::named("idle");
        let project = Project::open(temp.path()).unwrap();
        let (link, endpoint) = channel(noop());
        let mut ids = ActivityIds::default();
        let mut pending = VecDeque::new();
        handle(
            &project,
            &endpoint,
            &mut ids,
            &mut pending,
            Command::LoadSetup,
        );
        assert_eq!(link.drain(), vec![]);
        assert_eq!(pending, VecDeque::new());
        assert_eq!(ids.allocate(), ActivityId(1), "no activity was started");
    }

    #[test]
    fn the_link_reports_a_stopped_worker() {
        let (link, endpoint) = channel(noop());
        assert!(link.send(Command::LoadSummary));
        assert_eq!(endpoint.try_recv(), Some(Command::LoadSummary));
        assert_eq!(endpoint.try_recv(), None);
        drop(endpoint);
        assert!(!link.send(Command::LoadSummary));
    }

    #[test]
    fn the_endpoint_reports_a_closed_ui() {
        let (link, endpoint) = channel(noop());
        drop(link);
        assert!(!endpoint.emit(Event::SummaryLoaded(Err("x".to_string()))));
        assert_eq!(endpoint.recv(), None);
    }

    #[test]
    fn a_split_endpoint_receives_commands_in_order() {
        let (link, endpoint) = channel(noop());
        let (commands, _events) = endpoint.split();
        assert_eq!(commands.try_recv(), None, "nothing queued yet");
        assert!(link.send(Command::LoadSummary));
        assert!(link.send(Command::LoadSetup));
        assert_eq!(commands.recv(), Some(Command::LoadSummary));
        assert_eq!(commands.try_recv(), Some(Command::LoadSetup));
        assert_eq!(commands.try_recv(), None);
    }

    #[test]
    fn a_split_receiver_waits_for_a_command_from_another_thread() {
        let (link, endpoint) = channel(noop());
        let (commands, _events) = endpoint.split();
        let sender = std::thread::spawn(move || {
            assert!(link.send(Command::LoadTasks));
            link
        });
        assert_eq!(commands.recv(), Some(Command::LoadTasks));
        drop(sender.join().unwrap());
        assert_eq!(commands.recv(), None, "the link is gone");
    }

    #[test]
    fn a_split_receiver_reports_a_closed_link() {
        let (link, endpoint) = channel(noop());
        let (commands, _events) = endpoint.split();
        assert!(link.send(Command::LoadDecisions));
        drop(link);
        assert_eq!(
            commands.recv(),
            Some(Command::LoadDecisions),
            "what was queued is still delivered"
        );
        assert_eq!(commands.recv(), None);
        assert_eq!(commands.try_recv(), None);
    }

    #[test]
    fn split_event_senders_share_one_ui_and_wake_it_every_time() {
        let (repaint, repaints) = counting_repaint();
        let (link, endpoint) = channel(repaint);
        let (_commands, events) = endpoint.split();
        let other = events.clone();
        let from_thread = events.clone();
        assert!(events.emit(Event::ProjectStateReady));
        assert!(other.emit(Event::Decisions(vec![])));
        let sent = std::thread::spawn(move || from_thread.emit(Event::Tasks(vec![])));
        assert!(sent.join().unwrap());
        assert_eq!(
            link.drain(),
            vec![
                Event::ProjectStateReady,
                Event::Decisions(vec![]),
                Event::Tasks(vec![]),
            ]
        );
        assert_eq!(repaints.load(Ordering::SeqCst), 3);
    }

    #[test]
    fn a_split_event_sender_reports_a_closed_ui_and_still_repaints() {
        let (repaint, repaints) = counting_repaint();
        let (link, endpoint) = channel(repaint);
        let (_commands, events) = endpoint.split();
        drop(link);
        assert!(!events.emit(Event::ProjectStateReady));
        assert!(!events.clone().emit(Event::ProjectStateReady));
        assert_eq!(repaints.load(Ordering::SeqCst), 2);
    }

    #[test]
    fn a_refusal_names_what_it_is_about() {
        let subjects = [
            Subject::Task(TaskId("task_1".to_string())),
            Subject::Question(QuestionId("q_1".to_string())),
            Subject::Decision(DecisionId("dec_1".to_string())),
            Subject::View("open-todos".to_string()),
            Subject::Activity(ActivityId(7)),
            Subject::Settings,
            Subject::Conversation(ConversationId("conv_1".to_string())),
            Subject::Capability(CapabilityRequestId("cap_1".to_string())),
            Subject::Specialist(SpecialistProposalId("prop_1".to_string())),
            Subject::File("src/App.tsx".to_string()),
        ];
        let distinct: std::collections::HashSet<Subject> = subjects.iter().cloned().collect();
        assert_eq!(distinct.len(), subjects.len());

        let (link, endpoint) = channel(noop());
        let (_commands, events) = endpoint.split();
        for subject in &subjects {
            events.emit(Event::Refused {
                subject: subject.clone(),
                message: "not now".to_string(),
            });
        }
        let refused: Vec<Event> = subjects
            .iter()
            .map(|subject| Event::Refused {
                subject: subject.clone(),
                message: "not now".to_string(),
            })
            .collect();
        assert_eq!(link.drain(), refused);
        assert_eq!(
            format!("{:?}", refused[5]),
            r#"Refused { subject: Settings, message: "not now" }"#
        );
    }

    #[test]
    fn creation_progress_reaches_the_ui_step_by_step() {
        let steps = [
            CreationStep::SaveConfig,
            CreationStep::Scaffold,
            CreationStep::Panels,
        ];
        let states = [
            StepState::Pending,
            StepState::Running,
            StepState::Done,
            StepState::Failed("Couldn't save".to_string()),
            StepState::Skipped,
        ];
        let progress: Vec<CreationProgress> = steps
            .iter()
            .zip(&states)
            .map(|(step, state)| CreationProgress {
                step: *step,
                state: state.clone(),
                detail: Some(format!("{step:?}")),
            })
            .collect();
        let distinct: std::collections::HashSet<CreationProgress> =
            progress.iter().cloned().collect();
        assert_eq!(distinct.len(), steps.len());
        let json = serde_json::to_string(&progress).unwrap();
        assert!(
            json.contains(r#""step":"save_config","state":"pending""#),
            "{json}"
        );
        assert_eq!(
            serde_json::from_str::<Vec<CreationProgress>>(&json).unwrap(),
            progress
        );
        let failed = serde_json::to_string(&StepState::Failed("no".to_string())).unwrap();
        assert_eq!(failed, r#"{"failed":"no"}"#);
        assert!(CreationStep::SaveConfig < CreationStep::Scaffold);
        assert!(CreationStep::Scaffold < CreationStep::Panels);
        assert_eq!(
            states
                .iter()
                .cloned()
                .collect::<std::collections::HashSet<StepState>>()
                .len(),
            states.len()
        );

        let (link, endpoint) = channel(noop());
        let conversation = ConversationId("conv_1".to_string());
        for update in &progress {
            endpoint.emit(Event::CreationProgress(update.clone()));
        }
        endpoint.emit(Event::CreationFinished {
            conversation: conversation.clone(),
        });
        let mut expected: Vec<Event> = progress
            .iter()
            .cloned()
            .map(Event::CreationProgress)
            .collect();
        expected.push(Event::CreationFinished { conversation });
        assert_eq!(link.drain(), expected);

        let doing = Doing {
            stage: Some("build".to_string()),
            tool: Some("write_file".to_string()),
        };
        let news = [
            Event::ActivityDoing {
                id: ActivityId(4),
                task: Some(TaskId("task_1".to_string())),
                doing: doing.clone(),
            },
            Event::CreationDoing {
                step: CreationStep::Scaffold,
                doing,
            },
            Event::CreationResumed {
                mode: CreatorMode::NewProject,
                steps: progress.clone(),
            },
        ];
        for event in &news {
            endpoint.emit(event.clone());
        }
        assert_eq!(link.drain(), news);
        assert_eq!(
            format!("{:?}", expected[2]),
            r#"CreationProgress(CreationProgress { step: Panels, state: Done, detail: Some("Panels") })"#
        );
    }

    #[test]
    fn panel_files_and_their_pending_versions_reach_the_ui() {
        let (link, endpoint) = channel(noop());
        let files = BTreeMap::from([("docs/a.md".to_string(), "# A".to_string())]);
        let events = [
            Event::PanelFiles {
                view: "arch".to_string(),
                files: files.clone(),
                too_large: BTreeMap::from([("docs/big.md".to_string(), 2_300_000)]),
            },
            Event::PanelPending {
                view: "arch".to_string(),
                task: TaskId("task_1".to_string()),
                title: "Add auth".to_string(),
                files,
            },
            Event::PanelsBuilding {
                task: TaskId("task_2".to_string()),
                planned: 4,
                built: 1,
                landed: vec![("roadmap".to_string(), "Roadmap".to_string())],
                failed: 1,
                asked: true,
            },
        ];
        for event in &events {
            endpoint.emit(event.clone());
        }
        assert_eq!(link.drain(), events);
        let command = Command::MovePanel {
            view: "arch".to_string(),
            storage: PanelStorage::Local,
            files: vec!["docs/a.md".to_string()],
        };
        assert!(link.send(command.clone()));
        assert!(link.send(Command::SetPanelStorage(PanelStorage::Local)));
        assert_eq!(endpoint.try_recv(), Some(command));
        assert_eq!(
            endpoint.try_recv(),
            Some(Command::SetPanelStorage(PanelStorage::Local))
        );
    }

    #[test]
    fn a_notice_keeps_its_details_behind_its_plain_sentence() {
        let text = with_details("The changes couldn't land.", "  disk full\n");
        assert_eq!(text, "The changes couldn't land.\n\nDetails:\ndisk full");
        assert_eq!(
            split_details(&text),
            ("The changes couldn't land.", Some("disk full"))
        );
        assert_eq!(with_details("Done.", " \n"), "Done.");
        assert_eq!(split_details("Done."), ("Done.", None));
    }

    #[test]
    fn landing_commands_and_history_reach_their_ends() {
        let (link, endpoint) = channel(noop());
        let task = TaskId("task_1".to_string());
        let commands = [
            Command::StopTask(task.clone()),
            Command::LandTask(task.clone()),
            Command::UndoTask(task.clone()),
            Command::ResolveConflict {
                task: task.clone(),
                path: "app.js".to_string(),
                choice: ConflictChoice::UseTheirs,
            },
            Command::LoadHistory,
            Command::SetCommitLanded(true),
            Command::SetDeeperModel(true),
        ];
        for command in &commands {
            assert!(link.send(command.clone()));
        }
        for command in commands {
            assert_eq!(endpoint.try_recv(), Some(command));
        }
        endpoint.emit(Event::History(Vec::new()));
        assert_eq!(link.drain(), vec![Event::History(Vec::new())]);
    }

    #[test]
    fn the_creator_starts_in_either_mode() {
        let (link, endpoint) = channel(noop());
        for mode in [CreatorMode::NewProject, CreatorMode::ExistingProject] {
            assert!(link.send(Command::StartCreator(mode)));
            assert_eq!(endpoint.try_recv(), Some(Command::StartCreator(mode)));
        }
    }

    #[test]
    fn drain_returns_nothing_when_idle() {
        let (link, _endpoint) = channel(noop());
        assert!(link.drain().is_empty());
    }

    #[test]
    fn a_cancel_for_the_running_scan_stops_it() {
        let temp = TempProject::named("big").with_file("a", "");
        let project = Project::open(temp.path()).unwrap();
        let (link, endpoint) = channel(noop());
        let WorkerLink { commands, events } = link;

        commands.send(Command::LoadSummary).unwrap();
        commands.send(Command::Cancel(ActivityId(1))).unwrap();
        drop(commands);
        run_worker(&project, &endpoint);

        let got: Vec<Event> = events.try_iter().collect();
        assert_eq!(
            got[1..],
            [
                Event::SummaryLoaded(Err(SCAN_CANCELLED.to_string())),
                Event::ActivityFinished {
                    id: ActivityId(1),
                    outcome: ActivityOutcome::Cancelled,
                },
            ]
        );
    }

    #[test]
    fn commands_that_arrive_mid_scan_run_afterwards_in_order() {
        let temp = TempProject::named("queued").with_file("a", "");
        let project = Project::open(temp.path()).unwrap();
        let (link, endpoint) = channel(noop());
        let WorkerLink { commands, events } = link;

        commands.send(Command::LoadSummary).unwrap();
        commands.send(Command::LoadSummary).unwrap();
        drop(commands);
        run_worker(&project, &endpoint);

        let got: Vec<Event> = events.try_iter().collect();
        assert_eq!(got.len(), 6, "{got:?}");
        assert_eq!(
            got[5],
            Event::ActivityFinished {
                id: ActivityId(2),
                outcome: ActivityOutcome::Succeeded,
            }
        );
    }

    #[test]
    fn a_spawned_worker_answers_on_its_own_thread() {
        let temp = TempProject::named("spawned");
        let project = Project::open(temp.path()).unwrap();
        let link = spawn_worker(project, noop());
        assert!(link.send(Command::LoadSummary));
        let mut got = Vec::new();
        wait_until("the worker's three events", &mut || {
            got.extend(link.drain());
            got.len() == 3
        });
        assert_eq!(
            got[2],
            Event::ActivityFinished {
                id: ActivityId(1),
                outcome: ActivityOutcome::Succeeded,
            }
        );
    }
}
