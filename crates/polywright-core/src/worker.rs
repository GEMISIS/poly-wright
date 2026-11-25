//! The background worker: the only place PolyWright does I/O for the shell.
//!
//! The UI holds a [`WorkerLink`] and never blocks on it: it queues
//! [`Command`]s and, once per frame, drains whatever [`Event`]s have arrived.
//! The worker holds the matching [`WorkerEndpoint`], does the slow work, and
//! wakes the UI through a [`Repaint`] callback after every event so results
//! appear on the next frame instead of waiting for the next input.

use std::collections::VecDeque;
use std::sync::Arc;

use crate::activity::{ActivityIds, ActivityKind, ActivityOutcome};
use crate::agent_page::{AgentPageCommand, AgentPageEvent};
use crate::agents::{AgentDetail, AgentTree};
use crate::attachment::{AttachmentSource, StagedAttachment};
use crate::blueprints::AgentBlueprint;
use crate::capability::{CapabilityStatus, ConnectHow, ContentNeed, ModelRoute, ScoutFinding};
use crate::conversation::{Answer, ConversationKind, CreatorMode, FileContext, FilePart, Message};
use crate::decision::{AutonomyLevel, DecisionRecord, Door};
use crate::diagnostics::{BugDraft, BundleResult};
use crate::landing::LandRecord;
use crate::manifest::ProjectManifest;
use crate::panel::PanelStorage;
use crate::panel_versions::PanelVersion;
use crate::progress::Doing;
use crate::project_file::{FileContent, PictureLoad};
use crate::secret::Secret;
use crate::setup::SetupReport;
use crate::specialist::{AgentSummary, ProjectSpecialist};
use crate::task::{
    AnswerChoice, ConflictChoice, MessageDelivery, TaskAnswer, TaskRecord, ToolCall,
};
use crate::workspace::WorkspaceManifest;
use crate::{
    ActivityId, CapabilityRequestId, ConversationId, DecisionId, Project, ProjectSummary,
    QuestionId, SpecialistProposalId, TaskId, TurnId,
};

pub mod bindings;
mod browse;
mod details;
mod link;
mod media;
mod panels;
mod shown;
mod subject;

pub use browse::{BrowseCommand, BrowseEvent};
pub use link::{CommandReceiver, EventSender, WorkerEndpoint, WorkerLink, channel};
pub use media::{DecodedImage, FileAsk, FileMedia, PreviewSurfaces, TrackInfo, VIDEO_NOT_HERE};
pub use panels::{
    ConflictCard, HostedPanel, InvokeAsk, KindView, ModelSnapshot, PanelCommand, PanelEvent, Picks,
    RecordBadge, RunAsk, RunVerdict, SettleOption, SliceRequest, selections_for, slice_key,
};
pub use shown::UndecidedKind;

/// Wakes the UI so it repaints and drains new events.
///
/// In the app this wraps `egui::Context::request_repaint`; tests pass a no-op
/// or a counter.
pub type Repaint = Arc<dyn Fn() + Send + Sync>;

/// A request from the UI to the worker.
#[derive(Debug, Clone, PartialEq)]
pub enum Command {
    /// Read the project's summary.
    LoadSummary,
    /// Cancel an activity, if it is still running and can be cancelled.
    Cancel(ActivityId),
    /// Check what PolyWright needs (API key, Leviath, git, project state) and
    /// answer with [`Event::Setup`].
    LoadSetup,
    /// The user asked to check again (Check again, `polywright setup`,
    /// `polywright key`): [`Command::LoadSetup`], and, once Leviath can
    /// serve, give it every key only PolyWright's own item keeps. Never sent
    /// on a passive load.
    CheckSetup,
    /// The user agreed to let PolyWright keep state in `.polywright/`.
    InitProjectState,
    /// The user agreed to make the project a git repository (a one-way door).
    InitGit,
    /// Store `key` for `provider` where Leviath reads it, then answer with
    /// [`Event::Setup`]. Like every provider command, it ends with [`Event::ProviderDone`] after its report, or a refusal
    /// about [`Subject::Provider`] when nothing changed.
    StoreProviderKey {
        /// The provider's id.
        provider: String,
        /// The key, which is never logged.
        key: Secret,
    },
    /// Forget the key or sign-in stored for the provider, then answer with
    /// [`Event::Setup`].
    ForgetKey(String),
    /// Sign in to the provider in the browser, then answer with
    /// [`Event::Setup`].
    SignIn(String),
    /// Sign out of the provider, then answer with [`Event::Setup`].
    SignOut(String),
    /// Make the provider the one the Project Agent runs on, then answer
    /// with [`Event::Setup`].
    SetDefaultProvider(String),
    /// The user asked to let specialists use the provider: add it to the
    /// end of Leviath's provider order, after every provider they already
    /// have, then answer with [`Event::Setup`].
    LetSpecialistsUse(String),
    /// Read where each of PolyWright's built-in agents stands in Leviath,
    /// where it is installed as a blueprint, and answer with
    /// [`Event::AgentBlueprints`]. Reading installs and changes nothing.
    CheckAgentBlueprints,
    /// The user asked to install, update or replace the built-in agent
    /// installed in Leviath as the blueprint `name` with this build's (a
    /// one-way door they confirmed when it replaces a copy), then answer
    /// with [`Event::AgentBlueprints`].
    InstallAgentBlueprint {
        /// The blueprint's name, such as `polywright-coder`.
        name: String,
        /// The digest of the copy the user saw installed, which the update
        /// is pinned to; `None` when none was. A copy changed since is
        /// never replaced.
        installed: Option<String>,
    },
    /// Change the default autonomy level.
    SetAutonomy(AutonomyLevel),
    /// Let specialists run commands without asking, or stop them: a user
    /// setting that applies to runs started afterwards. Turning it on also
    /// allows, for the rest of their task, the tool approvals running tasks
    /// are waiting on, and those they ask for later, without showing them;
    /// questions and the Project Agent's own decisions still go to the
    /// user. Answers with [`Event::Setup`].
    SetRunWithoutAsking(bool),
    /// Change the Project Agent's model. A `-contributor` model lets its
    /// provider train on what is sent (a one-way door), so the service refuses one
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
    /// Answers with the task, the file no longer open, or refuses with
    /// [`Subject::Conflict`].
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
    /// Read the decision ledger; answers with [`Event::Decisions`].
    LoadDecisions,
    /// Read the generated workspace; answers with [`Event::Workspace`].
    LoadWorkspace,
    /// Read which panels the workspace holds and which are proposed,
    /// starting nothing: no panel host, file watch or check of the panels.
    /// `polywright chat` reads it as it opens, where `LoadWorkspace` is the
    /// window opening its panels. Answers with [`Event::Workspace`].
    ReadWorkspace,
    /// Choose how the pieces of this kind (by id) that nobody chose a
    /// component for are shown: a small model is asked about each, and
    /// what it chooses is kept on the kind. "Choose how N pieces are
    /// shown" in a panel's menu and `/decide` in the chat, only ever from
    /// the user's own gesture. Answers with a notice of what was chosen
    /// and [`Event::Undecided`].
    DecideKind(String),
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
    /// only, moving it there. Answers with [`Event::Workspace`], or refuses
    /// with [`Subject::View`].
    MovePanel {
        /// The panel.
        view: String,
        /// Where its file goes.
        storage: PanelStorage,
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
    /// answers with [`Event::SpecialistAccepted`] and then [`Event::Agents`],
    /// or refuses with [`Subject::Specialist`].
    AcceptSpecialist(SpecialistProposalId),
    /// Drop a proposed project specialist.
    DeclineSpecialist(SpecialistProposalId),
    /// Have the agent creator design again, from the proposal's same
    /// brief, an agent setting the project up could not make, by its id:
    /// the setup card's Try again, only ever from the user's own gesture.
    /// Answers with [`Event::CreationProgress`] for
    /// [`CreationStep::Agents`] in which the agent is being designed again
    /// (no longer listed to try again), or refuses with
    /// [`Subject::SetupAgent`].
    RetrySetupAgent(String),
    /// Carry on setting the project up, which paused
    /// ([`Event::CreationPaused`]): at a step that had not started when
    /// the project opened, or before its commands because its starting
    /// setup didn't make it into the project. The setup card's Continue
    /// setting up, only ever from the user's own gesture. The step that
    /// was withheld starts (the commands then from the project as it is),
    /// and the ones after it as they would have; their news follows as
    /// [`Event::CreationProgress`]. Nothing when setting up is not paused.
    ContinueSetup,
    /// The user accepted the plan the Project Creator asked as `question`,
    /// leaving out the parts they unticked: the plan is set up without
    /// them, exactly as answering the question with its first option
    /// would set it up whole.
    AcceptPlan {
        /// The interview the plan was asked in.
        conversation: ConversationId,
        /// The plan's question.
        question: QuestionId,
        /// What the user unticked.
        leave_out: crate::plan::LeftOut,
    },
    /// Show the other of the project's two conversations while it is
    /// planned ([`Event::Planning`]): the Project Agent's, or the
    /// interview. Starts no turn.
    ShowConversation(crate::plan::Side),
    /// Say what a look through the project found, and the panels worth
    /// adding, without a model: answered with [`Event::Found`].
    LoadSuggestions,
    /// The user asked for the project to be read with a model: the
    /// explorer maps it, and what it found is said again
    /// ([`Event::Found`]). Only ever sent from the user's own click.
    LookDeeper,
    /// Remove a project specialist, by its id; answers with [`Event::Agents`].
    RemoveSpecialist(String),
    /// The user's own click: convert these project agents, by id, from the
    /// whole-graph format to hookups of blocks
    /// ([`crate::specialist::AgentUpdate::Convert`]), keeping each old file
    /// so it can be undone. Answers with [`Event::Agents`], and a refusal
    /// with [`Subject::Settings`] for any that can't be converted.
    UpdateAgents(Vec<String>),
    /// The user's own click: put back the whole-graph file of the converted
    /// agent with this id ([`crate::specialist::AgentUpdate::Undo`]).
    /// Answers as [`Command::UpdateAgents`] does.
    UndoAgentUpdate(String),
    /// Find a model for some content, from Settings: opens a capability
    /// request ([`Event::CapabilityNeeded`]) for it, which offers a provider
    /// Leviath knows, or the provider scout.
    FindModel(ContentNeed),
    /// Read how long each media model's sound or clip can run, for Models
    /// & media; answers with [`Event::MediaLimits`].
    LoadMediaLimits,
    /// The user's correction of how long a media model's sound or clip
    /// can run, from Models & media: kept on this machine over whatever
    /// was found or seen; answers with [`Event::MediaLimits`].
    CorrectMediaLimit {
        /// The model's bare name.
        model: String,
        /// The most it makes, in seconds.
        seconds: f64,
    },
    /// Forget what takes taught of how long a media model's sound or clip
    /// runs (made less, or more, than asked), from Models & media; what
    /// its documentation or the user said stays, and the next take
    /// teaches it again. Answers with [`Event::MediaLimits`].
    ForgetSeenLimit {
        /// The model's bare name.
        model: String,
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
    /// Read the picture, sound or video at `path` for the file page, off
    /// the UI thread, as a panel's media is; answers with
    /// [`Event::FileMedia`].
    LoadFileMedia {
        /// The file, relative to the project root.
        path: String,
        /// Which read of it the file page shows, echoed in the answer so
        /// an answer to an earlier read is told apart.
        read: u64,
        /// What is wanted of it.
        ask: FileAsk,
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
    /// A request to the project's panel host, from a panel on screen.
    Panel(PanelCommand),
    /// Read History's timeline; answers with [`Event::Timeline`].
    LoadTimeline,
    /// Undo the timeline entry `seq`: a change to the model, or a task's
    /// landing. A change whose items changed again since is held unless
    /// `force`. Answers with [`Event::Timeline`], or refuses.
    UndoEntry {
        /// The entry.
        seq: u64,
        /// Undo it even though what it changed changed again since.
        force: bool,
    },
    /// Read the outputs inbox; answers with [`Event::Inbox`].
    LoadInbox,
    /// Accept an inbox entry: apply its proposal through the store.
    /// Answers with [`Event::Inbox`], or refuses with
    /// [`Subject::InboxEntry`].
    InboxAccept(String),
    /// Reject an inbox entry: drop it. Answers with [`Event::Inbox`], or
    /// refuses with [`Subject::InboxEntry`].
    InboxReject(String),
    /// Point an inbox entry at another item. Answers with [`Event::Inbox`],
    /// or refuses with [`Subject::InboxEntry`].
    InboxRetarget {
        /// The entry.
        id: String,
        /// The item it goes to now (`kind/id`).
        target: String,
    },
    /// A request from the file browser.
    Browse(BrowseCommand),
    /// A request from an agent's page.
    AgentPage(AgentPageCommand),
}

pub use crate::creation::{
    CreationProgress, CreationStep, SetupPause, SetupSpend, StepRetry, StepSpend, StepState,
};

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

pub use details::{DETAILS, split_details, with_details};
pub use subject::Subject;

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
    /// Where each of PolyWright's built-in agents stands in Leviath, or
    /// why that could not be read.
    AgentBlueprints {
        /// Each agent, or why they could not be read.
        rows: Result<Vec<AgentBlueprint>, String>,
        /// The blueprint whose [`Command::InstallAgentBlueprint`] this
        /// answers; `None` for [`Command::CheckAgentBlueprints`].
        installed: Option<String>,
    },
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
    /// Setting the project up was under way when PolyWright last closed:
    /// these are its steps so far. The runs it already had are followed
    /// again, and the ends of those that finished meanwhile are taken.
    /// Opening a project starts no step that had not started: where one
    /// would start, setting up pauses ([`Event::CreationPaused`]). The
    /// window shows its progress until
    /// [`Event::CreationFinished`]. A setup that is over but left agents
    /// it could not make comes back `finished`, so its card shows them
    /// with Try again.
    CreationResumed {
        /// Which Project Creator set it up.
        mode: CreatorMode,
        /// Each step's latest news, in the order they run.
        steps: Vec<CreationProgress>,
        /// Whether setting up is already over.
        finished: bool,
        /// What its tasks have cost so far.
        spend: SetupSpend,
    },
    /// Setting the project up paused, for the reason it carries, until
    /// the user continues it ([`Command::ContinueSetup`]); it cannot end
    /// before, and the runs it already had carry on.
    ///
    /// - [`SetupPause::ReadBack`]: read back as the project opened
    ///   ([`Event::CreationResumed`]), it came to a step that had not
    ///   started. Opening a project is no gesture, so the step is not
    ///   started. Said once, when the first step is withheld: as the
    ///   project opens, or when a run that was still going ends.
    /// - [`SetupPause::StartingSetup`]: in the session it began in, its
    ///   starting setup didn't make it into the project, so it stopped
    ///   before working out the project's commands: from the files alone
    ///   or after landing a kept copy, only the user can say.
    CreationPaused(SetupPause),
    /// The parts of the plan the Project Creator just asked about, which
    /// the user can leave out ([`Command::AcceptPlan`]): sent right after
    /// the plan's question, and again when its conversation is opened
    /// while the question still waits.
    Plan(crate::plan::PlanParts),
    /// Whether the project is being planned in an interview that has not
    /// ended, beside the Project Agent's conversation: while it is, the
    /// chat can show either ([`Command::ShowConversation`]).
    Planning(bool),
    /// What a look through the project found, and the panels worth
    /// adding: after [`Command::LoadSuggestions`], and as reading it with
    /// a model starts and ends ([`Command::LookDeeper`]).
    Found(crate::suggestion::Found),
    /// What setting the project up has cost so far changed: one of its
    /// tasks started or ended, or a turn of its conversation was taken.
    SetupSpent(SetupSpend),
    /// What the project's own model calls have cost so far, whole: sent
    /// when a conversation opens.
    CallsSpent(crate::spend::CallLedger),
    /// What the calls made for one thing have cost now, after another of
    /// them: only that line of [`Event::CallsSpent`]'s ledger changed.
    CallSpent {
        /// What they were made for.
        what: crate::spend::CallFor,
        /// What they have cost in all.
        spent: crate::spend::CallSpend,
    },
    /// Setting the project up is over: the Project Agent's conversation is
    /// open and the workspace is ready, even if a step failed.
    CreationFinished {
        /// The Project Agent's conversation.
        conversation: ConversationId,
        /// What setting up made, a line each: its agents, its panels, the
        /// media that landed or is held, and the requests still open.
        made: Vec<String>,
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
    /// The plans of tasks in order that are under way, whole, whenever one
    /// changes: their waiting steps have no task record to show yet.
    Chains(Vec<crate::chain::ChainView>),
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
        /// For a tool approval, the whole call it would make, when the
        /// backend gave it; `prompt` holds only a cut-down line of it.
        call: Option<ToolCall>,
    },
    /// A request a task sent as [`Event::TaskNeedsInput`] is no longer
    /// open: answered elsewhere, timed out or cancelled, or allowed without
    /// asking. Its prompt goes; the task's next waiting request, if any,
    /// comes as its own [`Event::TaskNeedsInput`].
    TaskInputSettled {
        /// The task.
        task: TaskId,
        /// The backend's id for the request.
        interaction: String,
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
    /// The kinds with pieces nobody chose a component for, whole: after
    /// the workspace is read, and whenever a kind or a panel changes.
    /// Nothing is chosen until the user asks ([`Command::DecideKind`]).
    Undecided(Vec<UndecidedKind>),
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
    /// The user's accept of a proposal saved its specialist: the answer to
    /// [`Command::AcceptSpecialist`], sent right after the save (a refusal
    /// names the proposal as [`Subject::Specialist`] instead). The agent
    /// list that follows is not the answer: a redesign keeps an agent's id,
    /// so the list held it before the save.
    SpecialistAccepted {
        /// The proposal.
        proposal: SpecialistProposalId,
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
        /// The step of setting the project up whose work it holds, while
        /// that step can't go on without the user's answer; `None` when it
        /// holds none. A step held so still reads as running, so a terminal
        /// chat whose input has ended reads this to know that the step
        /// won't move by itself.
        holds: Option<CreationStep>,
    },
    /// How long each media model's sound or clip can run, as Models &
    /// media shows it ([`crate::capability::limits::documented`]).
    MediaLimits {
        /// A row per model.
        limits: Vec<crate::capability::limits::MediaLimit>,
        /// Whether the user agreed to web research, which looking a limit
        /// up needs.
        web_research: bool,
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
        /// What the scout said when it found no way to connect a model:
        /// what it found, and why it couldn't connect it. `None` with a
        /// finding, whose summary says it, and when it said nothing.
        unconnected: Option<String>,
    },
    /// Signing in to a provider, as the user asked from Settings, goes on
    /// in their browser: open `url` there. Sent only in answer to
    /// [`Command::SignIn`], a user gesture.
    OpenInBrowser {
        /// Where the user signs in.
        url: String,
    },
    /// A provider command finished, after the setup report that shows what
    /// it did. Every provider command ends with this or with a refusal about
    /// [`Subject::Provider`].
    ProviderDone {
        /// The provider's id.
        provider: String,
        /// What the user should know although the change took, such as a
        /// key kept for PolyWright that Leviath refused, in plain words.
        note: Option<String>,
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
    /// The item part a picture, sound or video the editor opened is, sent
    /// after [`Event::FileOpened`]: `None` when no item's part is the
    /// file.
    FileOwner {
        /// The file, relative to the project root.
        path: String,
        /// The item and part it is.
        part: Option<FilePart>,
    },
    /// The answer to a [`Command::LoadFileMedia`]: what was asked, and the
    /// pixels or timeline, or why there are none, in words for the user.
    FileMedia {
        /// The file, relative to the project root.
        path: String,
        /// Which read of it the ask was made for.
        read: u64,
        /// What was asked of it.
        ask: FileAsk,
        /// What reading it gave.
        media: Result<FileMedia, String>,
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
    /// News for an agent's page.
    AgentPage(AgentPageEvent),
    /// News from the project's panel host.
    Panel(PanelEvent),
    /// History's timeline, newest first: every change to the model and
    /// every landing.
    Timeline(Vec<crate::timeline::TimelineEntry>),
    /// The outputs inbox, oldest first.
    Inbox(Vec<crate::inbox::InboxEntry>),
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
    fn a_link_finds_the_worker_stopped_once_it_has_read_all_it_sent() {
        let (link, endpoint) = channel(noop());
        endpoint.emit(Event::ProjectStateReady);
        assert!(!link.stopped());
        drop(endpoint);
        assert_eq!(link.drain(), vec![Event::ProjectStateReady]);
        assert!(link.stopped());
        assert!(!link.send(Command::LoadSummary));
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
        let WorkerLink {
            commands, events, ..
        } = link;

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
                retries: Vec::new(),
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
            made: vec!["Agents: Artist".to_string()],
        });
        let mut expected: Vec<Event> = progress
            .iter()
            .cloned()
            .map(Event::CreationProgress)
            .collect();
        expected.push(Event::CreationFinished {
            conversation,
            made: vec!["Agents: Artist".to_string()],
        });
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
                finished: false,
                spend: SetupSpend::default(),
            },
            Event::CreationPaused(SetupPause::ReadBack),
            Event::CreationPaused(SetupPause::StartingSetup),
            Event::SetupSpent(SetupSpend::default()),
            Event::CallsSpent(crate::spend::CallLedger::default()),
            Event::Undecided(vec![UndecidedKind {
                kind: "beat".to_string(),
                name: "Beat".to_string(),
                pieces: vec!["screenplay".to_string()],
                panels: vec!["beat".to_string()],
            }]),
            Event::CallSpent {
                what: crate::spend::CallFor::Task(TaskId("task_1".to_string())),
                spent: crate::spend::CallSpend::default(),
            },
        ];
        for event in &news {
            endpoint.emit(event.clone());
        }
        assert_eq!(link.drain(), news);
        assert_eq!(
            format!("{:?}", expected[2]),
            r#"CreationProgress(CreationProgress { step: Panels, state: Done, detail: Some("Panels"), retries: [] })"#
        );
    }

    #[test]
    fn panel_moves_reach_the_worker() {
        let (link, endpoint) = channel(noop());
        let command = Command::MovePanel {
            view: "arch".to_string(),
            storage: PanelStorage::Local,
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
        let WorkerLink {
            commands, events, ..
        } = link;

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
        let WorkerLink {
            commands, events, ..
        } = link;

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
