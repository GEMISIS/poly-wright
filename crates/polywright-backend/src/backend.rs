//! Specialist backends: where bounded tasks run (Leviath, at first).

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;

use leviath_core::mime::registry::MimeRow;
use polywright_core::agents::{AgentDetail, AgentTree};
use polywright_core::capability::{
    ConnectHow, ConnectOutcome, ModelInfo, ProviderInfo, ProviderState,
};
use polywright_core::setup::{BackendStatus, PreferenceChange};
use polywright_core::task::{TaskResult, TaskStatus};
use polywright_core::{AnswerChoice, MessageDelivery, Secret, TaskId, ToolCall};

use crate::BoxFuture;
use crate::inputs::TaskInput;

/// One bounded task for one specialist.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TaskRequest {
    /// PolyWright's id for the task, also sent to the backend as metadata so a
    /// lost response can be reconciled.
    pub task: TaskId,
    /// The specialist's id, such as `coder`.
    pub specialist: String,
    /// A short title.
    pub title: String,
    /// What to do: the bounded request.
    pub instructions: String,
    /// What it must not do.
    pub constraints: Vec<String>,
    /// How to tell it is done.
    pub acceptance: Vec<String>,
    /// Where it works: the task's workspace, an absolute path.
    pub workdir: PathBuf,
    /// The specialist's inline run graph.
    pub graph: serde_json::Value,
    /// Named context PolyWright assembled for it, such as `("project", "...")`.
    pub context: Vec<(String, String)>,
    /// Files handed to it with the request, such as the pictures of the
    /// items it works from, for its agents to see.
    pub attachments: Vec<TaskAttachment>,
    /// Tags for the backend's run, such as `polywright.project`.
    pub metadata: BTreeMap<String, String>,
    /// Whether it may create and edit files inside `workdir` without asking.
    /// Commands (shell) and anything outside `workdir` always come back as a
    /// [`TaskEvent::NeedsInput`] for the user: a command can reach beyond the
    /// task's branch, so it is a one-way door.
    pub unattended: bool,
    /// Whether the user lets agents run commands without asking: when set,
    /// nothing comes back for approval, commands included, whatever
    /// `unattended` says. The user's own setting, read when the task starts;
    /// the task's changes still wait for the user to apply them.
    pub run_without_asking: bool,
    /// Tools it may call without asking, by name, beyond what `unattended`
    /// allows: only for a call the user already confirmed exactly, such as
    /// the bug filer's issue on GitHub.
    pub allow: Vec<String>,
    /// The installed blueprint to start it by name, pinned to one
    /// revision, when that blueprint's graph is exactly `graph`; `None`
    /// sends `graph` inline. `graph` is the graph either way, which the
    /// request's inputs are checked against.
    pub blueprint: Option<BlueprintRef>,
    /// Typed values for inputs its graph declares, each by the input's
    /// name, beside the text ones above: how an installed blueprint is
    /// started with a choice, a record, a list, a file or a path. A file
    /// value names one of `attachments`. One named `task` is the task's
    /// input in place of the title and instructions; any other name must
    /// not also be a `context` block. Empty for a task that sends text
    /// alone.
    pub inputs: Vec<TaskInput>,
}

/// An installed blueprint, by the name it is installed under and the
/// revision meant.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BlueprintRef {
    /// The name, such as `polywright-coder`.
    pub name: String,
    /// The revision's digest, the SHA-256 of its manifest.
    pub digest: String,
}

/// A blueprint installed in the backend.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstalledBlueprint {
    /// The name it is installed under.
    pub name: String,
    /// Its revision's digest: the lowercase hex SHA-256 of its manifest.
    pub digest: String,
    /// Its `[blueprint] version`.
    pub version: String,
}

/// A blueprint installed in the backend, read whole enough to list it as
/// an agent, show how it works and start it by name.
#[derive(Debug, Clone, PartialEq)]
pub struct BlueprintAgent {
    /// The name it is installed under, which starts it.
    pub name: String,
    /// Its revision's digest, which a start, a replacement or a removal is
    /// pinned to.
    pub digest: String,
    /// Its `[blueprint] version`.
    pub version: String,
    /// Its `[blueprint] description`.
    pub description: String,
    /// Its graph, in the form PolyWright writes graphs (`title`, `entry`,
    /// `stages` with their `model`, `tools` and `mode`, `edges`, and the
    /// `inputs` it declares), for showing it and checking what a start
    /// names. Never sent: it starts by name, as installed.
    pub graph: serde_json::Value,
}

/// One file handed to a task, for its agents to see.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TaskAttachment {
    /// The name its agents know it by, such as `mira-sheet.png`.
    pub name: String,
    /// Where its bytes come from.
    pub content: AttachmentContent,
    /// Its mime type, such as `image/png`.
    pub mime: String,
    /// Its SHA-256 in lowercase hex, when PolyWright knows it.
    pub sha256: Option<String>,
    /// The context region of the task's graph it goes in; `None` leaves
    /// that to the backend.
    pub region: Option<String>,
    /// Text placed beside it, such as which item it belongs to.
    pub caption: Option<String>,
}

/// Where an attachment's bytes come from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AttachmentContent {
    /// A file in the task's workspace, by its path relative to it. A
    /// project file is at the same path there.
    Path(String),
    /// The bytes themselves, for a file the workspace does not have.
    Bytes(Vec<u8>),
}

/// Which of a run's files to fetch.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RunFile {
    /// A file it handed back, by the name it gave it.
    Artifact(String),
    /// A part its context holds, by its SHA-256.
    Blob(String),
}

/// One stored part a run holds, as its listing shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunPart {
    /// The part's SHA-256, the key it is fetched by ([`RunFile::Blob`]).
    pub sha256: String,
    /// The name its context gave it, when it did.
    pub name: Option<String>,
    /// The type it was stored as.
    pub mime_type: String,
}

/// Something that happened to a running task.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TaskEvent {
    /// The backend accepted it under its own run id.
    Accepted {
        /// The task.
        task: TaskId,
        /// The backend's run id.
        run_id: String,
    },
    /// Its status changed.
    Status {
        /// The task.
        task: TaskId,
        /// The new status.
        status: TaskStatus,
    },
    /// It is doing something worth showing, in a sentence, such as a tool
    /// call that failed.
    Activity {
        /// The task.
        task: TaskId,
        /// What, in a few words.
        detail: String,
    },
    /// It called a tool. The name is the tool's own, such as `write_file`;
    /// the UI words it (see [`polywright_core::progress`]).
    Tool {
        /// The task.
        task: TaskId,
        /// The tool's name.
        tool: String,
    },
    /// A `submit_output` call of its own run was refused. Only the names of
    /// the arguments it sent: their values can be large.
    SubmissionRefused {
        /// The task.
        task: TaskId,
        /// The names of the arguments the refused call sent, sorted.
        keys: Vec<String>,
    },
    /// How many of its sub-agents are running now: the runs below its own,
    /// at any depth. Sent when that number changes.
    SubAgents {
        /// The task.
        task: TaskId,
        /// How many are running.
        running: u32,
    },
    /// Its agents as they stand: its run, the sub-agents below it and
    /// theirs, whole. Sent while they change, at most four times a second,
    /// and once more as the run ends.
    Agents {
        /// The task.
        task: TaskId,
        /// The run's tree, its root the task's run.
        tree: AgentTree,
    },
    /// It did `count` things since its last report: tool calls, stage
    /// changes and sub-agent spawns, its sub-agents' included.
    Actions {
        /// The task.
        task: TaskId,
        /// How many; never 0.
        count: u32,
    },
    /// It needs the user.
    NeedsInput {
        /// The task.
        task: TaskId,
        /// What it needs.
        interaction: Interaction,
    },
    /// A request it sent as [`TaskEvent::NeedsInput`] is no longer open:
    /// answered (here or elsewhere), timed out or cancelled. Its prompt
    /// should go.
    InputSettled {
        /// The task.
        task: TaskId,
        /// The request's id, as [`Interaction::id`] gave it.
        interaction: String,
    },
    /// Whether it takes messages ([`Backend::send_message`]) where it
    /// stands now, as its current step decides; `None` when the backend
    /// cannot say. Sent when that changes.
    Messages {
        /// The task.
        task: TaskId,
        /// Whether it takes them.
        accepts: Option<bool>,
    },
    /// It ended. Always the last event for a task.
    Finished {
        /// The task.
        task: TaskId,
        /// How it ended; always terminal.
        status: TaskStatus,
        /// What it produced, when it got that far.
        result: Option<TaskResult>,
    },
}

/// Where a backend sends a task's events, from any thread.
pub type TaskSink = Arc<dyn Fn(TaskEvent) + Send + Sync>;

/// What a specialist is asking the user.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Interaction {
    /// The backend's id for the request.
    pub id: String,
    /// What kind of request it is.
    pub kind: InteractionKind,
    /// The question, in the specialist's words.
    pub prompt: String,
    /// The options offered, if any.
    pub options: Vec<String>,
    /// For a tool approval: the tool and what it would do, such as
    /// `shell: npm install left-pad`.
    pub tool: Option<String>,
    /// For a tool approval: the whole call, its name and its arguments as
    /// they are, when the backend has it. `tool` is its one-line summary.
    pub call: Option<ToolCall>,
    /// Every answer it offers, by word, in the backend's order, such as
    /// `allow`, `allow-stage`, `allow-run`, `deny` and `deny-feedback` for a
    /// tool approval; empty when the backend does not list them.
    pub answer_options: Vec<AnswerChoice>,
}

impl Interaction {
    /// Whether it offers the answer with word `id`.
    pub fn offers(&self, id: &str) -> bool {
        self.answer_options.iter().any(|option| option.id == id)
    }
}

/// What kind of request an [`Interaction`] is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum InteractionKind {
    /// May the specialist run this tool?
    ToolApproval,
    /// Yes or no.
    Confirm,
    /// One of several options.
    Choice,
    /// An answer in words.
    FreeText,
}

/// The user's answer to an [`Interaction`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InteractionAnswer {
    /// Yes, or allow this once.
    Approve,
    /// No, optionally saying why.
    Deny {
        /// Why, passed to the specialist.
        feedback: Option<String>,
    },
    /// The option with this label.
    Choice(String),
    /// One of the answers the request offers, by its word, such as
    /// `allow-run`; `feedback` goes with a refusal only.
    Option {
        /// The answer's word.
        id: String,
        /// Why, for a refusal.
        feedback: Option<String>,
    },
    /// An answer in words.
    Text(String),
}

/// Why a backend operation failed.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum BackendError {
    /// The backend is not installed, not running, or not ready.
    #[error("the backend is unavailable: {0}")]
    Unavailable(String),
    /// The backend refused the request, such as an invalid graph.
    #[error("the backend refused the request: {0}")]
    Rejected(String),
    /// No such task or interaction.
    #[error("not found: {0}")]
    NotFound(String),
    /// The connection failed; the request may or may not have taken effect.
    #[error("could not reach the backend: {0}")]
    Transport(String),
    /// The backend is too old for the request: it lacks what `needs` names,
    /// such as "sign out of a provider". Nothing changed; updating it is
    /// the remedy.
    #[error("Leviath (lev) is too old to {needs}")]
    Outdated {
        /// What it could not do, as "too old to …" ends.
        needs: String,
    },
    /// The installed blueprint a start named could not be used: it is not
    /// installed, it is at another revision than the one pinned, or it does
    /// not load. The same graph sent inline would not meet this.
    #[error("the installed agent could not be used: {0}")]
    Blueprint(String),
    /// The backend refused a start in a way that does not prove nothing
    /// started: an error code PolyWright does not know, or a refusal of
    /// the start's idempotency key, which a run may hold. Worded as the
    /// refusal it is, but never taken as proof that no run was launched
    /// ([`Self::refused_start`]).
    #[error("the backend refused the request: {0}")]
    Unclear(String),
}

impl BackendError {
    /// Whether, as a start's error, it says for certain that no run was
    /// launched: the backend answered the start with a refusal (an invalid
    /// graph, a blueprint it could not use), or the start was refused
    /// before it was sent. Leviath's start makes these only from such an
    /// answer, never from a lost one: a deadline, a dropped connection or
    /// a spawn whose outcome Leviath does not know is [`Self::Transport`],
    /// an answer it could not read or a server error is
    /// [`Self::Unavailable`], and a refusal that proves nothing is
    /// [`Self::Unclear`]; a run may have started behind each.
    pub fn refused_start(&self) -> bool {
        matches!(self, Self::Rejected(_) | Self::Blueprint(_))
    }
}

impl From<BackendError> for polywright_core::provider_commands::LeviathError {
    fn from(error: BackendError) -> Self {
        match error {
            BackendError::Outdated { needs } => Self::Outdated { needs },
            other => Self::Failed(other.to_string()),
        }
    }
}

/// One MCP server the backend has configured, as its settings name it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct McpServer {
    /// Its name, which every one of its tools is named after:
    /// `<name>__<tool>`.
    pub name: String,
    /// The program a stdio server runs, such as `npx` or `docker`.
    pub command: Option<String>,
    /// The program's arguments, in order.
    pub args: Vec<String>,
    /// Where an HTTP server is.
    pub url: Option<String>,
}

impl McpServer {
    /// Whether it is a GitHub server: its name, its command line or its URL
    /// mentions GitHub, in any letter case.
    pub fn is_github(&self) -> bool {
        let mut words = vec![self.name.as_str()];
        words.extend(self.command.as_deref());
        words.extend(self.args.iter().map(String::as_str));
        words.extend(self.url.as_deref());
        words
            .iter()
            .any(|word| word.to_ascii_lowercase().contains("github"))
    }

    /// The name the backend gives its tool `tool`: `<name>__<tool>`.
    pub fn tool(&self, tool: &str) -> String {
        format!("{}__{tool}", self.name)
    }
}

/// The first GitHub server among `servers` ([`McpServer::is_github`]).
pub fn github_server(servers: &[McpServer]) -> Option<&McpServer> {
    servers.iter().find(|server| server.is_github())
}

/// What one run directly below a task's run handed back as its final output:
/// a fan-out worker's answer, for one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorkerOutput {
    /// The backend's id for the run.
    pub run_id: String,
    /// The stage that submitted the answer, such as `build_panel`.
    pub stage: String,
    /// The answer itself.
    pub content: String,
    /// Whether the run is still going. A worker's answer is recorded when it
    /// submits, so it can be read while the worker keeps working, or keeps
    /// submitting again.
    pub running: bool,
}

/// One file a run handed back beside its answer: an artifact its output
/// stage declared, or any other file its submission named.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunArtifact {
    /// The name the run handed it back under, which is the name a
    /// blueprint declares it by and the key its bytes are fetched by
    /// ([`RunFile::Artifact`]).
    pub name: String,
    /// The mime type the run declared for it.
    pub mime_type: String,
    /// Where the run wrote it, relative to its working directory. What the
    /// run recorded: workers that share a folder can replace each other's
    /// files, so read the bytes by `name` from the run, never by this.
    pub path: String,
    /// Its SHA-256 in lowercase hex, when the backend computed it.
    pub sha256: Option<String>,
    /// Its size in bytes, when the backend knows it.
    pub size: Option<u64>,
}

/// The answer a run handed back.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunAnswer {
    /// The answer itself.
    pub content: String,
    /// The stage that submitted it.
    pub stage: String,
    /// The format the submission said it is in, such as `json`.
    pub format: Option<String>,
    /// Whether the backend cut the stored answer to fit.
    pub truncated: bool,
}

/// Where a run stands, as far as reading its outputs goes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RunStanding {
    /// Still going: what it handed back so far may be replaced.
    Running,
    /// Finished.
    Done,
    /// Failed, with what went wrong when the backend says.
    Failed(Option<String>),
    /// Stopped from outside.
    Cancelled,
}

/// What one run handed back: its answer and its files.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RunOutputs {
    /// The backend's id for the run.
    pub run_id: String,
    /// Where the run stands.
    pub standing: RunStanding,
    /// Its answer; `None` when it handed back none.
    pub answer: Option<RunAnswer>,
    /// Every file it handed back, by name.
    pub artifacts: Vec<RunArtifact>,
    /// The number of the segment the run is in, from 1: a run continued
    /// after it finished starts a new one.
    pub segment: u32,
    /// The names of the files that segment handed back: after a
    /// continuation, which of `artifacts` are new.
    pub segment_artifacts: Vec<String>,
}

impl RunOutputs {
    /// The file it handed back under `name`.
    pub fn artifact(&self, name: &str) -> Option<&RunArtifact> {
        self.artifacts.iter().find(|file| file.name == name)
    }
}

/// What one run below another handed back, with where it sits: the run
/// that started it, and the work item it ran when it is a fan-out worker.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChildOutputs {
    /// The run that started it.
    pub parent_id: String,
    /// The id of the work item it ran, as the fan-out's split named it;
    /// `None` for a run that is not a fan-out worker.
    pub work_item: Option<String>,
    /// The blueprint it runs, by name.
    pub blueprint: String,
    /// What it handed back.
    pub outputs: RunOutputs,
}

/// The runs among `children` that `parent` started as fan-out workers,
/// each by the work item it ran. A work item run more than once (a failed
/// try, then another) is answered by its last run in the order of
/// `children`, which [`Backend::child_outputs`] gives oldest first.
pub fn by_work_item<'a>(
    children: &'a [ChildOutputs],
    parent: &str,
) -> BTreeMap<&'a str, &'a ChildOutputs> {
    children
        .iter()
        .filter(|child| child.parent_id == parent)
        .filter_map(|child| Some((child.work_item.as_deref()?, child)))
        .collect()
}

/// How long one stage of a run took, for the logs.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct StageTime {
    /// The stage, such as `plan`.
    pub stage: String,
    /// From when the run first entered it to when it last left it, in
    /// milliseconds; `None` while it is still in it.
    pub wall_ms: Option<u64>,
    /// How long its model calls took, in milliseconds, retries included.
    pub model_ms: u64,
    /// How many model calls it made.
    pub calls: u32,
}

/// What [`Backend::model_parameters`] answers: the request parameters of
/// each model, by its bare name.
pub type Parameters = BTreeMap<String, Vec<String>>;

/// What [`Backend::providers`] answers: every provider the backend knows,
/// and the user's provider order, best first.
pub type Providers = (Vec<ProviderInfo>, Vec<String>);

/// What [`Backend::mime_rows`] answers: the backend's mime registry, each
/// row keyed by its type or pattern (`image/png`, `image/*`).
pub type MimeRows = BTreeMap<String, MimeRow>;

/// Runs specialist tasks.
pub trait Backend: Send + Sync {
    /// Check whether the backend is installed and ready, starting whatever it
    /// needs (such as a sidecar process).
    fn probe(&self) -> BoxFuture<'_, BackendStatus>;
    /// Start `request`. Resolves once the backend has accepted it; its events
    /// then arrive on `sink` until [`TaskEvent::Finished`].
    fn start(
        &self,
        request: TaskRequest,
        sink: TaskSink,
    ) -> BoxFuture<'_, Result<(), BackendError>>;
    /// Follow a task that was already started under `run_id` (for example
    /// before PolyWright last closed), sending its events to `sink` as
    /// [`Backend::start`] would. A run that already ended sends its
    /// [`TaskEvent::Finished`] at once.
    fn follow(
        &self,
        task: TaskId,
        run_id: String,
        sink: TaskSink,
    ) -> BoxFuture<'_, Result<(), BackendError>>;
    /// Continue the finished run `run_id` of `task` with `text`, and follow
    /// it again as [`Backend::follow`] would: the run goes back to work
    /// with what it kept, as a new segment with an answer and files of its
    /// own ([`RunOutputs::segment`]), and its events arrive on `sink` until
    /// its next [`TaskEvent::Finished`]. `told` is the text and the context
    /// region it is delivered to; no region delivers it as a message. A
    /// run that has not finished, or that is a run below another, is
    /// refused ([`BackendError::Rejected`]) and nothing is followed.
    fn continue_run(
        &self,
        task: TaskId,
        run_id: String,
        told: (String, Option<String>),
        sink: TaskSink,
    ) -> BoxFuture<'_, Result<(), BackendError>>;
    /// Cancel a running task.
    fn cancel(&self, task: TaskId) -> BoxFuture<'_, Result<(), BackendError>>;
    /// Answer a task's request for input.
    fn answer(
        &self,
        task: TaskId,
        interaction: String,
        answer: InteractionAnswer,
    ) -> BoxFuture<'_, Result<(), BackendError>>;
    /// Tell a running task `text`, with `attachments` beside it, for its
    /// agents to read on their next turn. Answers whether it got there: a
    /// step that does not take messages, or a task that has finished, is an
    /// answer, not an error.
    fn send_message(
        &self,
        task: TaskId,
        text: String,
        attachments: Vec<TaskAttachment>,
    ) -> BoxFuture<'_, Result<MessageDelivery, BackendError>>;
    /// What a running task's current step wrote lately, the end of its
    /// output, for saying how it is going; empty when it has written
    /// nothing.
    fn progress(&self, task: TaskId) -> BoxFuture<'_, Result<String, BackendError>>;
    /// Release everything the backend started, such as its sidecar. Running
    /// tasks keep running in the backend itself.
    fn shutdown(&self) -> BoxFuture<'_, ()>;
    /// Every model the backend can route to, with what each takes and
    /// produces, and whether its provider is set up.
    fn models(&self) -> BoxFuture<'_, Result<Vec<ModelInfo>, BackendError>>;
    /// The request parameters each model takes, by its bare name
    /// (`temperature`, `duration`), where the backend's catalog lists
    /// them. A model absent from the answer is one whose parameters are
    /// not known, and a backend that lists none answers nothing: Leviath's
    /// catalog reads a provider's list into flags, so none is listed yet.
    fn model_parameters(&self) -> BoxFuture<'_, Result<Parameters, BackendError>> {
        Box::pin(async { Ok(Parameters::new()) })
    }
    /// Every provider the backend knows, set up or not, and the user's
    /// provider order (best first) for a bare model name.
    fn providers(&self) -> BoxFuture<'_, Result<Providers, BackendError>>;
    /// Connect a provider as `how` says, with `key` when it takes one, then
    /// refresh the model catalog. The key is passed straight through: it is
    /// never logged, stored by PolyWright, or repeated in an error.
    ///
    /// A browser sign-in answers [`ConnectOutcome::OpenInBrowser`] at once;
    /// the provider is connected (and the catalog refreshed) once the user
    /// finishes there.
    fn connect(
        &self,
        how: ConnectHow,
        key: Option<Secret>,
    ) -> BoxFuture<'_, Result<ConnectOutcome, BackendError>>;
    /// Give the backend PolyWright's own key for `provider`, so specialists
    /// can use it, the way [`Backend::connect`] passes a key through. In the
    /// same settings session it then adds the provider to the end of the
    /// provider order, as [`Backend::append_provider`] does. Answers where
    /// `provider` stands afterwards, and what was added to the preference.
    fn share_key(
        &self,
        provider: String,
        key: Secret,
    ) -> BoxFuture<'_, Result<PreferenceChange, BackendError>>;
    /// Add `provider` to the end of the user's provider order, so
    /// specialists can use it after every provider the user already has. A
    /// provider already anywhere in the order, or not set up, is left as it
    /// is; into an empty order it goes alone. No other entry moves. Answers
    /// where `provider` stands afterwards, and what was added.
    fn append_provider(
        &self,
        provider: String,
    ) -> BoxFuture<'_, Result<PreferenceChange, BackendError>>;
    /// Take `provider`, whose key or sign-in was just taken away, out of
    /// the user's provider order when the backend can no longer use it.
    /// Only for a provider PolyWright added to the order, which the caller
    /// checks; nothing else moves. Answers whether it is gone from the
    /// backend.
    fn withdraw_provider(&self, provider: String) -> BoxFuture<'_, Result<bool, BackendError>>;
    /// Take the key the backend holds for `provider` out of its settings.
    fn forget_key(&self, provider: String) -> BoxFuture<'_, Result<(), BackendError>>;
    /// Forget the sign-in the backend holds for `provider`, leaving its
    /// config alone.
    fn sign_out(&self, provider: String) -> BoxFuture<'_, Result<(), BackendError>>;
    /// Where each browser sign-in provider stands: signed in or not, and
    /// for which account.
    fn provider_states(&self) -> BoxFuture<'_, Result<Vec<ProviderState>, BackendError>>;
    /// [`Backend::providers`] and [`Backend::provider_states`] together,
    /// as the setup report reads them. A backend that can read them while
    /// it cannot yet run anything (Leviath short of a provider) answers
    /// them that way; the default asks the two in turn.
    fn read_providers(
        &self,
    ) -> BoxFuture<'_, Result<(Providers, Vec<ProviderState>), BackendError>> {
        Box::pin(async move { Ok((self.providers().await?, self.provider_states().await?)) })
    }
    /// Make web search and fetch tools available to every agent (a one-way
    /// door the user consented to). A backend that cannot pass a Brave
    /// Search key on refuses one rather than dropping it.
    fn install_web_tools(
        &self,
        brave_key: Option<Secret>,
    ) -> BoxFuture<'_, Result<(), BackendError>>;
    /// Whether the web search and fetch tools are installed for every
    /// agent: what the user's consent to web research left behind, and
    /// what a graph naming them needs to start.
    fn web_tools_ready(&self) -> BoxFuture<'_, Result<bool, BackendError>>;
    /// Check a specialist's run graph without starting anything: the
    /// problems a spawn of it would be refused for, in plain words; empty
    /// when it is valid.
    fn validate_graph(
        &self,
        graph: serde_json::Value,
    ) -> BoxFuture<'_, Result<Vec<String>, BackendError>>;
    /// The MCP servers the backend has configured, whose tools a
    /// specialist's stage can be granted by name. A server whose settings
    /// do not resolve is left out.
    fn mcp_servers(&self) -> BoxFuture<'_, Result<Vec<McpServer>, BackendError>>;
    /// The backend's own mime registry: its built-in rows and the ones the
    /// user or an agent added there, each as it resolves now, with what it
    /// inherits from broader rows filled in.
    fn mime_rows(&self) -> BoxFuture<'_, Result<MimeRows, BackendError>>;
    /// Add the backend's row for `mime_type`, a type or pattern, or update
    /// it with what `row` sets; a field `row` leaves out stays as it was.
    /// Answers the row as it resolves afterwards.
    fn upsert_mime_row(
        &self,
        mime_type: String,
        row: MimeRow,
    ) -> BoxFuture<'_, Result<MimeRow, BackendError>>;
    /// The final outputs of the runs directly below the run `run_id`, such
    /// as a fan-out's workers, in the backend's order. A run below it that
    /// handed back nothing is left out.
    fn worker_outputs(
        &self,
        run_id: String,
    ) -> BoxFuture<'_, Result<Vec<WorkerOutput>, BackendError>>;
    /// What the run `run_id` handed back: its answer and the files beside
    /// it, such as the artifacts its blueprint declares. For any run by
    /// its id, a task's own or one below it, finished or not. Fetch a
    /// file's bytes with [`Backend::run_file`] and [`RunFile::Artifact`].
    fn run_outputs(&self, run_id: String) -> BoxFuture<'_, Result<RunOutputs, BackendError>>;
    /// What every run below the run `run_id` handed back, at any depth,
    /// oldest first, each with the run that started it and the work item
    /// it ran: how a set job reads each worker's file by the item it was
    /// handed ([`by_work_item`]). A run that handed back nothing is
    /// listed too, so an item that failed or never answered can be told
    /// from one that was never run.
    fn child_outputs(
        &self,
        run_id: String,
    ) -> BoxFuture<'_, Result<Vec<ChildOutputs>, BackendError>>;
    /// Cancel the run `run_id` itself, such as a fan-out worker whose answer
    /// is already in, rather than a task. Its task goes on.
    fn cancel_run(&self, run_id: String) -> BoxFuture<'_, Result<(), BackendError>>;
    /// The text the run `run_id`'s context region `region` holds now, such
    /// as the scaffolder's `plan`; `None` when it has no such region, or it
    /// is empty.
    fn run_region(
        &self,
        run_id: String,
        region: String,
    ) -> BoxFuture<'_, Result<Option<String>, BackendError>>;
    /// What the run `run_id`, one of a task's agents, handed in and the end
    /// of its current stage's log, for its open row in the task's Agents
    /// tree.
    fn agent_detail(&self, run_id: String) -> BoxFuture<'_, Result<AgentDetail, BackendError>>;
    /// How long each stage of the run `run_id` took, and how much of that
    /// was its model calls, in the order the run entered them.
    fn stage_times(&self, run_id: String) -> BoxFuture<'_, Result<Vec<StageTime>, BackendError>>;
    /// Every model that answered a call of the stage `stage` of the run
    /// `run_id`, each once, as the run's own record names them (a name may
    /// carry its provider, as `provider/model`): one when the stage ran on
    /// one model throughout, more when a call was moved to the next model
    /// between its answers. Empty when the record holds no answered call of
    /// that stage, as for a run that made none, one whose every try failed,
    /// or a backend that keeps no such record; `None` when the record is
    /// longer than the backend reads, so it can't say.
    fn answered_models(
        &self,
        run_id: String,
        stage: String,
    ) -> BoxFuture<'_, Result<Option<Vec<String>>, BackendError>>;
    /// The model of the newest try at a call of the stage `stage` of the
    /// run `run_id`, when that try failed: the one whose failure ended the
    /// stage, as the run's own record names it. `None` when the stage made
    /// no try, or its newest one was answered.
    fn failed_on(
        &self,
        run_id: String,
        stage: String,
    ) -> BoxFuture<'_, Result<Option<String>, BackendError>>;
    /// The bytes of `file`, one of the run `run_id`'s: a file it handed
    /// back, or a part its context holds.
    fn run_file(
        &self,
        run_id: String,
        file: RunFile,
    ) -> BoxFuture<'_, Result<Vec<u8>, BackendError>>;
    /// The parts the run `run_id` holds in store, mid-run too, in the order
    /// they first appeared. A part whose bytes were not kept is left out.
    fn run_parts(&self, run_id: String) -> BoxFuture<'_, Result<Vec<RunPart>, BackendError>>;
    /// Whether the backend keeps installed blueprints, which a task can be
    /// started by name ([`TaskRequest::blueprint`]). One that does not runs
    /// every graph inline, and the blueprint methods are never called.
    fn keeps_blueprints(&self) -> bool;
    /// The blueprints installed in the backend under any of `names`, each
    /// once; a name nothing is installed under is left out.
    fn blueprints(
        &self,
        names: Vec<String>,
    ) -> BoxFuture<'_, Result<Vec<InstalledBlueprint>, BackendError>>;
    /// Install `manifest` as the blueprint `name`. A name already installed
    /// is refused ([`BackendError::Rejected`]): this never replaces
    /// anything. Answers the blueprint as installed.
    fn install_blueprint(
        &self,
        name: String,
        manifest: String,
    ) -> BoxFuture<'_, Result<InstalledBlueprint, BackendError>>;
    /// Replace the installed blueprint `name`, whose revision must still be
    /// `digest`, with `manifest` (a one-way door the user confirmed). A
    /// revision changed since is refused, so nothing the user has not seen
    /// is overwritten. Answers the blueprint as it now stands.
    fn update_blueprint(
        &self,
        name: String,
        digest: String,
        manifest: String,
    ) -> BoxFuture<'_, Result<InstalledBlueprint, BackendError>>;
    /// Every blueprint installed in the backend, read as agents.
    fn installed_agents(&self) -> BoxFuture<'_, Result<Vec<BlueprintAgent>, BackendError>>;
    /// Remove the installed blueprint `name`, whose revision must still be
    /// `digest` (the user confirmed it). Runs that used it keep their own
    /// copy.
    fn remove_blueprint(
        &self,
        name: String,
        digest: String,
    ) -> BoxFuture<'_, Result<(), BackendError>>;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn server(name: &str) -> McpServer {
        McpServer {
            name: name.to_string(),
            ..McpServer::default()
        }
    }

    #[test]
    fn a_github_server_is_found_by_its_name_command_line_or_url() {
        let by_args = McpServer {
            command: Some("npx".to_string()),
            args: vec![
                "-y".to_string(),
                "@modelcontextprotocol/server-GitHub".to_string(),
            ],
            ..server("issues")
        };
        let by_command = McpServer {
            command: Some("/opt/github-mcp-server".to_string()),
            ..server("tracker")
        };
        let by_url = McpServer {
            url: Some("https://api.githubcopilot.com/mcp/".to_string()),
            ..server("remote")
        };
        for found in [server("GitHub"), by_args, by_command, by_url] {
            assert!(found.is_github(), "{found:?}");
        }
        let other = McpServer {
            command: Some("npx".to_string()),
            args: vec!["@modelcontextprotocol/server-filesystem".to_string()],
            url: Some("https://mcp.example.com".to_string()),
            ..server("files")
        };
        assert!(!other.is_github());
        let servers = [other, server("gh-work"), server("github")];
        assert_eq!(github_server(&servers), Some(&servers[2]));
        assert_eq!(github_server(&servers[..2]), None);
        assert_eq!(servers[2].tool("create_issue"), "github__create_issue");
    }

    #[test]
    fn workers_are_found_by_the_item_each_ran_under_one_parent() {
        let child = |run: &str, parent: &str, item: Option<&str>, files: &[&str]| ChildOutputs {
            parent_id: parent.to_string(),
            work_item: item.map(str::to_string),
            blueprint: "polywright-make-sprite".to_string(),
            outputs: RunOutputs {
                run_id: run.to_string(),
                standing: RunStanding::Done,
                answer: None,
                artifacts: files
                    .iter()
                    .map(|name| RunArtifact {
                        name: (*name).to_string(),
                        mime_type: "image/png".to_string(),
                        path: format!("{name}.png"),
                        sha256: None,
                        size: None,
                    })
                    .collect(),
                segment: 1,
                segment_artifacts: Vec::new(),
            },
        };
        let children = [
            child("a", "root", Some("walk_1"), &["image"]),
            child("b", "root", Some("walk_2"), &[]),
            // Not a worker, and a worker of another fan-out.
            child("c", "root", None, &["image"]),
            child("d", "a", Some("walk_1"), &["image"]),
            // The second item, tried again.
            child("e", "root", Some("walk_2"), &["image", "mask"]),
        ];
        let found: Vec<(&str, &str)> = by_work_item(&children, "root")
            .into_iter()
            .map(|(item, child)| (item, child.outputs.run_id.as_str()))
            .collect();
        assert_eq!(found, [("walk_1", "a"), ("walk_2", "e")]);
        assert!(by_work_item(&children, "nobody").is_empty());
        let outputs = &children[4].outputs;
        assert_eq!(
            outputs.artifact("mask").map(|file| file.path.as_str()),
            Some("mask.png")
        );
        assert_eq!(outputs.artifact("video"), None);
    }

    #[test]
    fn only_a_refusal_says_no_run_was_launched() {
        let refused = [
            BackendError::Rejected("invalid graph".into()),
            BackendError::Blueprint("not installed".into()),
        ];
        assert!(refused.iter().all(BackendError::refused_start));
        let unsure = [
            BackendError::Unclear("m (SOMETHING_NEW)".into()),
            BackendError::Transport("deadline".into()),
            BackendError::Unavailable("HTTP 500".into()),
            BackendError::NotFound("run".into()),
            BackendError::Outdated {
                needs: "spawn".into(),
            },
        ];
        assert!(!unsure.iter().any(BackendError::refused_start));
    }

    #[test]
    fn a_request_says_which_answers_it_offers() {
        let request = Interaction {
            call: None,
            id: "i1".to_string(),
            kind: InteractionKind::ToolApproval,
            prompt: "Allow tool call: `shell`?".to_string(),
            options: Vec::new(),
            tool: Some("shell: npm test".to_string()),
            answer_options: vec![
                AnswerChoice::new("allow", "Allow once"),
                AnswerChoice::new("allow-run", "Allow for the rest of the run"),
            ],
        };
        assert!(request.offers("allow-run"));
        assert!(!request.offers("allow-stage"));
    }

    #[test]
    fn errors_say_what_went_wrong() {
        let cases = [
            (
                BackendError::Unavailable("lev not found".to_string()),
                "the backend is unavailable: lev not found",
            ),
            (
                BackendError::Rejected("bad graph".to_string()),
                "the backend refused the request: bad graph",
            ),
            (
                BackendError::NotFound("run_1".to_string()),
                "not found: run_1",
            ),
            (
                BackendError::Transport("reset".to_string()),
                "could not reach the backend: reset",
            ),
            (
                BackendError::Blueprint("no such revision".to_string()),
                "the installed agent could not be used: no such revision",
            ),
            (
                BackendError::Outdated {
                    needs: "sign out of a provider".to_string(),
                },
                "Leviath (lev) is too old to sign out of a provider",
            ),
        ];
        for (error, text) in cases {
            assert_eq!(error.to_string(), text);
        }
        use polywright_core::provider_commands::LeviathError;
        assert_eq!(
            LeviathError::from(BackendError::Outdated {
                needs: "x".to_string()
            }),
            LeviathError::Outdated {
                needs: "x".to_string()
            }
        );
        assert_eq!(
            LeviathError::from(BackendError::NotFound("run".to_string())),
            LeviathError::Failed("not found: run".to_string())
        );
    }
}
