//! Scripted implementations of every trait, for tests, and a scripted
//! [`polywright_core::landing::Lander`] ([`FakeLander`]).

use std::collections::{BTreeMap, VecDeque};
use std::sync::{Mutex, PoisonError};

use leviath_core::mime::registry::MimeRow;
use polywright_core::Secret;
use polywright_core::agents::AgentDetail;
use polywright_core::capability::{ConnectHow, ConnectOutcome, ModelInfo, ProviderState};
use polywright_core::setup::{BackendStatus, KeyOrigin, PreferenceChange, ProviderPreference};
use polywright_core::{MessageDelivery, TaskId};

use crate::{
    Backend, BackendError, BlueprintAgent, BoxFuture, ChildOutputs, CredentialError,
    CredentialProvider, InstalledBlueprint, InteractionAnswer, McpServer, MimeRows, Providers,
    Reasoner, ReasonerError, RunFile, RunOutputs, RunPart, RunStanding, StageTime, TaskAttachment,
    TaskEvent, TaskRequest, TaskSink, TurnEvent, TurnFailure, TurnOutcome, TurnRequest, TurnSink,
    WorkerOutput,
};

/// What a [`FakeBackend`] does when a task starts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FakeTaskScript {
    /// Accept the task and emit these events, in order, before `start`
    /// resolves. Later events can be sent with [`FakeBackend::emit`].
    Events(Vec<TaskEvent>),
    /// Refuse to start.
    Refuse(BackendError),
}

/// A call a [`FakeBackend`] received.
#[derive(Debug, Clone, PartialEq)]
pub enum FakeBackendCall {
    /// `probe`.
    Probe,
    /// `start`, with its request.
    Start(Box<TaskRequest>),
    /// `follow`.
    Follow {
        /// The task.
        task: TaskId,
        /// The run it follows.
        run_id: String,
    },
    /// `continue_run`.
    Continue {
        /// The task.
        task: TaskId,
        /// The finished run it continues.
        run_id: String,
        /// What the run was told.
        text: String,
        /// The region it was delivered to.
        region: Option<String>,
    },
    /// `cancel`.
    Cancel(TaskId),
    /// `answer`.
    Answer {
        /// The task.
        task: TaskId,
        /// The interaction.
        interaction: String,
        /// The answer.
        answer: InteractionAnswer,
    },
    /// `send_message`.
    Message {
        /// The task.
        task: TaskId,
        /// What it was told.
        text: String,
        /// What was sent with it.
        attachments: Vec<TaskAttachment>,
    },
    /// `progress`, for the task.
    Progress(TaskId),
    /// `shutdown`.
    Shutdown,
    /// `models`.
    Models,
    /// `providers`.
    Providers,
    /// `connect`, with what it was given.
    Connect {
        /// How to connect.
        how: ConnectHow,
        /// The key.
        key: Option<Secret>,
    },
    /// `share_key`, with what it was given.
    ShareKey {
        /// The provider.
        provider: String,
        /// The key.
        key: Secret,
    },
    /// `append_provider`, with the provider.
    AppendProvider(String),
    /// `withdraw_provider`, with the provider.
    WithdrawProvider(String),
    /// `forget_key`, with the provider.
    ForgetKey(String),
    /// `sign_out`, with the provider.
    SignOut(String),
    /// `provider_states`.
    ProviderStates,
    /// `install_web_tools`, with the Brave key it was given.
    InstallWebTools {
        /// The key.
        brave_key: Option<Secret>,
    },
    /// `web_tools_ready`.
    WebToolsReady,
    /// `validate_graph`, with the graph.
    ValidateGraph(serde_json::Value),
    /// `mcp_servers`.
    McpServers,
    /// `mime_rows`.
    MimeRows,
    /// `upsert_mime_row`, with the key and the row.
    UpsertMimeRow {
        /// The type or pattern.
        mime_type: String,
        /// What the row sets.
        row: MimeRow,
    },
    /// `worker_outputs`, with the run it read below.
    WorkerOutputs(String),
    /// `cancel_run`, with the run.
    CancelRun(String),
    /// `run_region`, with the run and the region.
    RunRegion {
        /// The run.
        run_id: String,
        /// The region.
        region: String,
    },
    /// `stage_times`, with the run.
    StageTimes(String),
    /// `answered_models`, with the run and the stage.
    AnsweredModels {
        /// The run.
        run_id: String,
        /// The stage.
        stage: String,
    },
    /// `failed_on`, with the run and the stage.
    FailedOn {
        /// The run.
        run_id: String,
        /// The stage.
        stage: String,
    },
    /// `run_file`, with the run and the file.
    RunFile {
        /// The run.
        run_id: String,
        /// The file.
        file: RunFile,
    },
    /// `run_parts`, with the run.
    RunParts(String),
    /// `run_outputs`, with the run.
    RunOutputs(String),
    /// `child_outputs`, with the run it read below.
    ChildOutputs(String),
    /// `agent_detail`, with the run.
    AgentDetail(String),
    /// `blueprints`, with the names asked about.
    Blueprints(Vec<String>),
    /// `install_blueprint`, with the name and the manifest.
    InstallBlueprint {
        /// The name.
        name: String,
        /// The manifest.
        manifest: String,
    },
    /// `update_blueprint`, with the name, the pinned revision and the
    /// manifest.
    UpdateBlueprint {
        /// The name.
        name: String,
        /// The revision it was pinned to.
        digest: String,
        /// The manifest.
        manifest: String,
    },
    /// `installed_agents`.
    InstalledAgents,
    /// `remove_blueprint`, with the name and the pinned revision.
    RemoveBlueprint {
        /// The name.
        name: String,
        /// The revision it was pinned to.
        digest: String,
    },
}

/// What `models` answers.
pub type ModelsReply = Result<Vec<ModelInfo>, BackendError>;
/// What `providers` answers: the providers and the provider order.
pub type ProvidersReply = Result<Providers, BackendError>;
/// What `connect` answers.
pub type ConnectReply = Result<ConnectOutcome, BackendError>;
/// What `share_key` and `append_provider` answer.
pub type PreferenceReply = Result<PreferenceChange, BackendError>;
/// What `provider_states` answers.
pub type StatesReply = Result<Vec<ProviderState>, BackendError>;
/// What `install_web_tools` answers.
pub type DoneReply = Result<(), BackendError>;
/// What `validate_graph` answers: the issues found.
pub type IssuesReply = Result<Vec<String>, BackendError>;
/// What `mcp_servers` answers.
pub type McpServersReply = Result<Vec<McpServer>, BackendError>;
/// What `mime_rows` answers.
pub type MimeRowsReply = Result<MimeRows, BackendError>;
/// What `upsert_mime_row` answers.
pub type MimeRowReply = Result<MimeRow, BackendError>;
/// What `worker_outputs` answers.
pub type WorkerOutputsReply = Result<Vec<WorkerOutput>, BackendError>;
/// What `run_region` answers.
pub type RegionReply = Result<Option<String>, BackendError>;
/// What `stage_times` answers.
pub type StageTimesReply = Result<Vec<StageTime>, BackendError>;
/// What `answered_models` answers.
pub type AnsweredReply = Result<Option<Vec<String>>, BackendError>;
/// What `failed_on` answers.
pub type FailedOnReply = Result<Option<String>, BackendError>;
/// What `agent_detail` answers.
pub type AgentDetailReply = Result<AgentDetail, BackendError>;
/// What `send_message` answers.
pub type MessageReply = Result<MessageDelivery, BackendError>;
/// What `progress` answers.
pub type ProgressReply = Result<String, BackendError>;
/// What `withdraw_provider` answers: whether the provider is gone.
pub type WithdrawalReply = Result<bool, BackendError>;
/// What `run_file` answers.
pub type RunFileReply = Result<Vec<u8>, BackendError>;
/// What `run_parts` answers.
pub type RunPartsReply = Result<Vec<RunPart>, BackendError>;
/// What `run_outputs` answers.
pub type RunOutputsReply = Result<RunOutputs, BackendError>;
/// What `child_outputs` answers.
pub type ChildOutputsReply = Result<Vec<ChildOutputs>, BackendError>;
/// What `blueprints` answers.
pub type BlueprintsReply = Result<Vec<InstalledBlueprint>, BackendError>;
/// What `installed_agents` answers.
pub type AgentsReply = Result<Vec<BlueprintAgent>, BackendError>;

/// What `share_key` and `append_provider` answer when
/// nothing was queued: the provider is preferred, and nothing was added.
fn preferred() -> PreferenceChange {
    PreferenceChange::unchanged(ProviderPreference::Preferred)
}

/// The scripted answers to the capability methods, each in order with the
/// last one repeating.
#[derive(Default)]
struct Replies {
    models: VecDeque<ModelsReply>,
    providers: VecDeque<ProvidersReply>,
    connect: VecDeque<ConnectReply>,
    share: VecDeque<PreferenceReply>,
    append: VecDeque<PreferenceReply>,
    forget: VecDeque<DoneReply>,
    withdraw: VecDeque<WithdrawalReply>,
    sign_out: VecDeque<DoneReply>,
    states: VecDeque<StatesReply>,
    install: VecDeque<DoneReply>,
    web_ready: VecDeque<Result<bool, BackendError>>,
    validate: VecDeque<IssuesReply>,
    mcp: VecDeque<McpServersReply>,
    mime_rows: VecDeque<MimeRowsReply>,
    upsert_mime: VecDeque<MimeRowReply>,
    workers: VecDeque<WorkerOutputsReply>,
    cancel_run: VecDeque<DoneReply>,
    regions: VecDeque<RegionReply>,
    stage_times: VecDeque<StageTimesReply>,
    answered: VecDeque<AnsweredReply>,
    failed_on: VecDeque<FailedOnReply>,
    details: VecDeque<AgentDetailReply>,
    messages: VecDeque<MessageReply>,
    progress: VecDeque<ProgressReply>,
    files: VecDeque<RunFileReply>,
    parts: VecDeque<RunPartsReply>,
    outputs: VecDeque<RunOutputsReply>,
    children: VecDeque<ChildOutputsReply>,
    continued: VecDeque<DoneReply>,
    blueprints: VecDeque<BlueprintsReply>,
    install_blueprint: VecDeque<DoneReply>,
    update_blueprint: VecDeque<DoneReply>,
    installed_agents: VecDeque<AgentsReply>,
    remove_blueprint: VecDeque<DoneReply>,
}

/// The next of `queue`, keeping the last one to repeat; `default` when none
/// was ever queued.
fn next<T: Clone>(queue: &mut VecDeque<T>, default: T) -> T {
    match queue.len() {
        0 => default,
        1 => queue[0].clone(),
        _ => queue.pop_front().unwrap_or(default),
    }
}

/// A [`Backend`] that plays scripted events and records every call.
pub struct FakeBackend {
    status: Mutex<BackendStatus>,
    scripts: Mutex<VecDeque<FakeTaskScript>>,
    calls: Mutex<Vec<FakeBackendCall>>,
    sinks: Mutex<BTreeMap<TaskId, TaskSink>>,
    replies: Mutex<Replies>,
    store: Mutex<blueprints::Store>,
}

impl FakeBackend {
    /// A backend reporting `status` whose tasks follow `scripts`, one per
    /// start. A start with no script left is accepted and emits nothing.
    ///
    /// The capability methods answer what the `on_*` methods queued, in
    /// order, with the last repeating. With nothing queued, `models`,
    /// `providers`, `validate_graph`, `mcp_servers`, `mime_rows`,
    /// `worker_outputs`, `run_region` and `stage_times` find nothing,
    /// `answered_models` finds no answered call, `failed_on` no failed try,
    /// `run_file` finds no such file, `upsert_mime_row` answers the row it
    /// was given, `cancel_run` succeeds,
    /// `send_message` delivers, `progress` has nothing to say, `connect`
    /// answers
    /// [`ConnectOutcome::Done`], `share_key` and `append_provider` answer
    /// that the provider is preferred with nothing added,
    /// `withdraw_provider` that it is not gone, `forget_key` and `sign_out` succeed, `provider_states` finds
    /// none, and `install_web_tools` succeeds.
    pub fn new(status: BackendStatus, scripts: Vec<FakeTaskScript>) -> Self {
        Self {
            status: Mutex::new(status),
            scripts: Mutex::new(scripts.into()),
            calls: Mutex::new(Vec::new()),
            sinks: Mutex::new(BTreeMap::new()),
            replies: Mutex::new(Replies::default()),
            store: Mutex::new(blueprints::Store::default()),
        }
    }

    fn replies(&self) -> std::sync::MutexGuard<'_, Replies> {
        self.replies.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Report `status` from the next probe on, as a backend does once the
    /// user set it up.
    pub fn set_status(&self, status: BackendStatus) -> &Self {
        *self.status.lock().unwrap_or_else(PoisonError::into_inner) = status;
        self
    }

    /// Queue an answer to `models`.
    pub fn on_models(&self, reply: ModelsReply) -> &Self {
        self.replies().models.push_back(reply);
        self
    }

    /// Queue an answer to `providers`.
    pub fn on_providers(&self, reply: ProvidersReply) -> &Self {
        self.replies().providers.push_back(reply);
        self
    }

    /// Queue an answer to `connect`.
    pub fn on_connect(&self, reply: ConnectReply) -> &Self {
        self.replies().connect.push_back(reply);
        self
    }

    /// Queue an answer to `share_key`.
    pub fn on_share_key(&self, reply: PreferenceReply) -> &Self {
        self.replies().share.push_back(reply);
        self
    }

    /// Queue an answer to `append_provider`.
    pub fn on_append_provider(&self, reply: PreferenceReply) -> &Self {
        self.replies().append.push_back(reply);
        self
    }

    /// Queue an answer to `withdraw_provider`.
    pub fn on_withdraw_provider(&self, reply: WithdrawalReply) -> &Self {
        self.replies().withdraw.push_back(reply);
        self
    }

    /// Queue an answer to `forget_key`.
    pub fn on_forget_key(&self, reply: DoneReply) -> &Self {
        self.replies().forget.push_back(reply);
        self
    }

    /// Queue an answer to `sign_out`.
    pub fn on_sign_out(&self, reply: DoneReply) -> &Self {
        self.replies().sign_out.push_back(reply);
        self
    }

    /// Queue an answer to `provider_states`.
    pub fn on_provider_states(&self, reply: StatesReply) -> &Self {
        self.replies().states.push_back(reply);
        self
    }

    /// Queue an answer to `install_web_tools`.
    pub fn on_install_web_tools(&self, reply: DoneReply) -> &Self {
        self.replies().install.push_back(reply);
        self
    }

    /// Queue an answer to `web_tools_ready`, which answers `false` until
    /// one is queued.
    pub fn on_web_tools_ready(&self, reply: Result<bool, BackendError>) -> &Self {
        self.replies().web_ready.push_back(reply);
        self
    }

    /// Queue an answer to `validate_graph`.
    pub fn on_validate_graph(&self, reply: IssuesReply) -> &Self {
        self.replies().validate.push_back(reply);
        self
    }

    /// Queue an answer to `mcp_servers`.
    pub fn on_mcp_servers(&self, reply: McpServersReply) -> &Self {
        self.replies().mcp.push_back(reply);
        self
    }

    /// Queue an answer to `mime_rows`.
    pub fn on_mime_rows(&self, reply: MimeRowsReply) -> &Self {
        self.replies().mime_rows.push_back(reply);
        self
    }

    /// Queue an answer to `upsert_mime_row`.
    pub fn on_upsert_mime_row(&self, reply: MimeRowReply) -> &Self {
        self.replies().upsert_mime.push_back(reply);
        self
    }

    /// Queue an answer to `worker_outputs`.
    pub fn on_worker_outputs(&self, reply: WorkerOutputsReply) -> &Self {
        self.replies().workers.push_back(reply);
        self
    }

    /// Answer `worker_outputs` with `reply` from now on, dropping whatever
    /// was queued before.
    pub fn set_worker_outputs(&self, reply: WorkerOutputsReply) -> &Self {
        let mut replies = self.replies();
        replies.workers.clear();
        replies.workers.push_back(reply);
        drop(replies);
        self
    }

    /// Queue an answer to `cancel_run`.
    pub fn on_cancel_run(&self, reply: DoneReply) -> &Self {
        self.replies().cancel_run.push_back(reply);
        self
    }

    /// Queue an answer to `run_region`.
    pub fn on_run_region(&self, reply: RegionReply) -> &Self {
        self.replies().regions.push_back(reply);
        self
    }

    /// Queue an answer to `stage_times`.
    pub fn on_stage_times(&self, reply: StageTimesReply) -> &Self {
        self.replies().stage_times.push_back(reply);
        self
    }

    /// Queue an answer to `answered_models`.
    pub fn on_answered_models(&self, reply: AnsweredReply) -> &Self {
        self.replies().answered.push_back(reply);
        self
    }

    /// Queue an answer to `failed_on`.
    pub fn on_failed_on(&self, reply: FailedOnReply) -> &Self {
        self.replies().failed_on.push_back(reply);
        self
    }

    /// Queue an answer to `agent_detail`.
    pub fn on_agent_detail(&self, reply: AgentDetailReply) -> &Self {
        self.replies().details.push_back(reply);
        self
    }

    /// Queue an answer to `send_message`.
    pub fn on_send_message(&self, reply: MessageReply) -> &Self {
        self.replies().messages.push_back(reply);
        self
    }

    /// Queue an answer to `progress`.
    pub fn on_progress(&self, reply: ProgressReply) -> &Self {
        self.replies().progress.push_back(reply);
        self
    }

    /// Queue an answer for `run_file`.
    pub fn on_run_file(&self, reply: RunFileReply) -> &Self {
        self.replies().files.push_back(reply);
        self
    }

    /// Queue an answer for `run_parts`; none queued, a run holds no parts.
    pub fn on_run_parts(&self, reply: RunPartsReply) -> &Self {
        self.replies().parts.push_back(reply);
        self
    }

    /// Queue an answer for `run_outputs`; none queued, a run is finished
    /// and handed back nothing.
    pub fn on_run_outputs(&self, reply: RunOutputsReply) -> &Self {
        self.replies().outputs.push_back(reply);
        self
    }

    /// Queue an answer for `continue_run`; none queued, a run is continued
    /// and followed. A refusal follows nothing.
    pub fn on_continue_run(&self, reply: DoneReply) -> &Self {
        self.replies().continued.push_back(reply);
        self
    }

    /// Queue an answer for `child_outputs`; none queued, a run has no runs
    /// below it.
    pub fn on_child_outputs(&self, reply: ChildOutputsReply) -> &Self {
        self.replies().children.push_back(reply);
        self
    }

    fn store(&self) -> std::sync::MutexGuard<'_, blueprints::Store> {
        self.store.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Keep blueprints from now on: until this is called the backend
    /// keeps none, and every task runs inline.
    pub fn keep_blueprints(&self) -> &Self {
        self.store().keeps = true;
        self
    }

    /// Install `manifest` as the blueprint `name`, whatever was there, as
    /// the user or another tool would: the calls record nothing.
    pub fn seed_blueprint(&self, name: &str, manifest: &str) -> InstalledBlueprint {
        self.store().put(name.to_string(), manifest)
    }

    /// The blueprints installed now, by name.
    pub fn installed_blueprints(&self) -> Vec<InstalledBlueprint> {
        self.store().installed.values().cloned().collect()
    }

    /// Queue an answer to `blueprints`, in place of what is installed
    /// under the names asked about.
    pub fn on_blueprints(&self, reply: BlueprintsReply) -> &Self {
        self.replies().blueprints.push_back(reply);
        self
    }

    /// Queue whether `install_blueprint` goes ahead: an error refuses it
    /// with that error, and `Ok` installs as usual.
    pub fn on_install_blueprint(&self, reply: DoneReply) -> &Self {
        self.replies().install_blueprint.push_back(reply);
        self
    }

    /// Queue whether `update_blueprint` goes ahead, as
    /// [`FakeBackend::on_install_blueprint`] does for installing.
    pub fn on_update_blueprint(&self, reply: DoneReply) -> &Self {
        self.replies().update_blueprint.push_back(reply);
        self
    }

    /// Queue an answer to `installed_agents`, in place of what is
    /// installed.
    pub fn on_installed_agents(&self, reply: AgentsReply) -> &Self {
        self.replies().installed_agents.push_back(reply);
        self
    }

    /// Queue whether `remove_blueprint` goes ahead, as
    /// [`FakeBackend::on_install_blueprint`] does for installing.
    pub fn on_remove_blueprint(&self, reply: DoneReply) -> &Self {
        self.replies().remove_blueprint.push_back(reply);
        self
    }

    /// Every call so far.
    pub fn calls(&self) -> Vec<FakeBackendCall> {
        self.calls.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    /// Send `event` to the sink of a started `task`, as the real backend would
    /// later. Returns `false` if that task never started.
    pub fn emit(&self, task: &TaskId, event: TaskEvent) -> bool {
        let sink = self
            .sinks
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .get(task)
            .cloned();
        match sink {
            Some(sink) => {
                sink(event);
                true
            }
            None => false,
        }
    }

    fn record(&self, call: FakeBackendCall) {
        self.calls
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push(call);
    }
}

impl Backend for FakeBackend {
    fn probe(&self) -> BoxFuture<'_, BackendStatus> {
        self.record(FakeBackendCall::Probe);
        let status = self
            .status
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        Box::pin(async move { status })
    }

    fn start(
        &self,
        request: TaskRequest,
        sink: TaskSink,
    ) -> BoxFuture<'_, Result<(), BackendError>> {
        self.record(FakeBackendCall::Start(Box::new(request.clone())));
        let script = self
            .scripts
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .pop_front();
        Box::pin(async move {
            match script {
                Some(FakeTaskScript::Refuse(error)) => Err(error),
                Some(FakeTaskScript::Events(events)) => {
                    self.keep_sink(&request.task, &sink);
                    for event in events {
                        sink(event);
                    }
                    Ok(())
                }
                None => {
                    self.keep_sink(&request.task, &sink);
                    Ok(())
                }
            }
        })
    }

    fn follow(
        &self,
        task: TaskId,
        run_id: String,
        sink: TaskSink,
    ) -> BoxFuture<'_, Result<(), BackendError>> {
        self.keep_sink(&task, &sink);
        self.record(FakeBackendCall::Follow { task, run_id });
        Box::pin(async { Ok(()) })
    }

    fn continue_run(
        &self,
        task: TaskId,
        run_id: String,
        (text, region): (String, Option<String>),
        sink: TaskSink,
    ) -> BoxFuture<'_, Result<(), BackendError>> {
        let reply = next(&mut self.replies().continued, Ok(()));
        if reply.is_ok() {
            self.keep_sink(&task, &sink);
        }
        self.record(FakeBackendCall::Continue {
            task,
            run_id,
            text,
            region,
        });
        Box::pin(async move { reply })
    }

    fn cancel(&self, task: TaskId) -> BoxFuture<'_, Result<(), BackendError>> {
        self.record(FakeBackendCall::Cancel(task));
        Box::pin(async { Ok(()) })
    }

    fn answer(
        &self,
        task: TaskId,
        interaction: String,
        answer: InteractionAnswer,
    ) -> BoxFuture<'_, Result<(), BackendError>> {
        self.record(FakeBackendCall::Answer {
            task,
            interaction,
            answer,
        });
        Box::pin(async { Ok(()) })
    }

    fn send_message(
        &self,
        task: TaskId,
        text: String,
        attachments: Vec<TaskAttachment>,
    ) -> BoxFuture<'_, MessageReply> {
        self.record(FakeBackendCall::Message {
            task,
            text,
            attachments,
        });
        let reply = next(&mut self.replies().messages, Ok(MessageDelivery::Delivered));
        Box::pin(async move { reply })
    }

    fn progress(&self, task: TaskId) -> BoxFuture<'_, ProgressReply> {
        self.record(FakeBackendCall::Progress(task));
        let reply = next(&mut self.replies().progress, Ok(String::new()));
        Box::pin(async move { reply })
    }

    fn shutdown(&self) -> BoxFuture<'_, ()> {
        self.record(FakeBackendCall::Shutdown);
        Box::pin(async {})
    }

    fn models(&self) -> BoxFuture<'_, ModelsReply> {
        self.record(FakeBackendCall::Models);
        let reply = next(&mut self.replies().models, Ok(Vec::new()));
        Box::pin(async move { reply })
    }

    fn providers(&self) -> BoxFuture<'_, ProvidersReply> {
        self.record(FakeBackendCall::Providers);
        let reply = next(&mut self.replies().providers, Ok((Vec::new(), Vec::new())));
        Box::pin(async move { reply })
    }

    fn connect(&self, how: ConnectHow, key: Option<Secret>) -> BoxFuture<'_, ConnectReply> {
        self.record(FakeBackendCall::Connect { how, key });
        let reply = next(&mut self.replies().connect, Ok(ConnectOutcome::Done));
        Box::pin(async move { reply })
    }

    fn share_key(&self, provider: String, key: Secret) -> BoxFuture<'_, PreferenceReply> {
        self.record(FakeBackendCall::ShareKey { provider, key });
        let reply = next(&mut self.replies().share, Ok(preferred()));
        Box::pin(async move { reply })
    }

    fn append_provider(&self, provider: String) -> BoxFuture<'_, PreferenceReply> {
        self.record(FakeBackendCall::AppendProvider(provider));
        let reply = next(&mut self.replies().append, Ok(preferred()));
        Box::pin(async move { reply })
    }

    fn withdraw_provider(&self, provider: String) -> BoxFuture<'_, WithdrawalReply> {
        self.record(FakeBackendCall::WithdrawProvider(provider));
        let reply = next(&mut self.replies().withdraw, Ok(false));
        Box::pin(async move { reply })
    }

    fn forget_key(&self, provider: String) -> BoxFuture<'_, DoneReply> {
        self.record(FakeBackendCall::ForgetKey(provider));
        let reply = next(&mut self.replies().forget, Ok(()));
        Box::pin(async move { reply })
    }

    fn sign_out(&self, provider: String) -> BoxFuture<'_, DoneReply> {
        self.record(FakeBackendCall::SignOut(provider));
        let reply = next(&mut self.replies().sign_out, Ok(()));
        Box::pin(async move { reply })
    }

    fn provider_states(&self) -> BoxFuture<'_, StatesReply> {
        self.record(FakeBackendCall::ProviderStates);
        let reply = next(&mut self.replies().states, Ok(Vec::new()));
        Box::pin(async move { reply })
    }

    fn install_web_tools(&self, brave_key: Option<Secret>) -> BoxFuture<'_, DoneReply> {
        self.record(FakeBackendCall::InstallWebTools { brave_key });
        let reply = next(&mut self.replies().install, Ok(()));
        Box::pin(async move { reply })
    }

    fn web_tools_ready(&self) -> BoxFuture<'_, Result<bool, BackendError>> {
        self.record(FakeBackendCall::WebToolsReady);
        let reply = next(&mut self.replies().web_ready, Ok(false));
        Box::pin(async move { reply })
    }

    fn validate_graph(&self, graph: serde_json::Value) -> BoxFuture<'_, IssuesReply> {
        self.record(FakeBackendCall::ValidateGraph(graph));
        let reply = next(&mut self.replies().validate, Ok(Vec::new()));
        Box::pin(async move { reply })
    }

    fn mcp_servers(&self) -> BoxFuture<'_, McpServersReply> {
        self.record(FakeBackendCall::McpServers);
        let reply = next(&mut self.replies().mcp, Ok(Vec::new()));
        Box::pin(async move { reply })
    }

    fn mime_rows(&self) -> BoxFuture<'_, MimeRowsReply> {
        self.record(FakeBackendCall::MimeRows);
        let reply = next(&mut self.replies().mime_rows, Ok(MimeRows::new()));
        Box::pin(async move { reply })
    }

    fn upsert_mime_row(&self, mime_type: String, row: MimeRow) -> BoxFuture<'_, MimeRowReply> {
        let echo = Ok(row.clone());
        self.record(FakeBackendCall::UpsertMimeRow { mime_type, row });
        let reply = next(&mut self.replies().upsert_mime, echo);
        Box::pin(async move { reply })
    }

    fn worker_outputs(&self, run_id: String) -> BoxFuture<'_, WorkerOutputsReply> {
        self.record(FakeBackendCall::WorkerOutputs(run_id));
        let reply = next(&mut self.replies().workers, Ok(Vec::new()));
        Box::pin(async move { reply })
    }

    fn cancel_run(&self, run_id: String) -> BoxFuture<'_, DoneReply> {
        self.record(FakeBackendCall::CancelRun(run_id));
        let reply = next(&mut self.replies().cancel_run, Ok(()));
        Box::pin(async move { reply })
    }

    fn run_region(&self, run_id: String, region: String) -> BoxFuture<'_, RegionReply> {
        self.record(FakeBackendCall::RunRegion { run_id, region });
        let reply = next(&mut self.replies().regions, Ok(None));
        Box::pin(async move { reply })
    }

    fn stage_times(&self, run_id: String) -> BoxFuture<'_, StageTimesReply> {
        self.record(FakeBackendCall::StageTimes(run_id));
        let reply = next(&mut self.replies().stage_times, Ok(Vec::new()));
        Box::pin(async move { reply })
    }

    fn answered_models(&self, run_id: String, stage: String) -> BoxFuture<'_, AnsweredReply> {
        self.record(FakeBackendCall::AnsweredModels { run_id, stage });
        let reply = next(&mut self.replies().answered, Ok(Some(Vec::new())));
        Box::pin(async move { reply })
    }

    fn failed_on(&self, run_id: String, stage: String) -> BoxFuture<'_, FailedOnReply> {
        self.record(FakeBackendCall::FailedOn { run_id, stage });
        let reply = next(&mut self.replies().failed_on, Ok(None));
        Box::pin(async move { reply })
    }

    fn run_file(&self, run_id: String, file: RunFile) -> BoxFuture<'_, RunFileReply> {
        let missing = Err(BackendError::NotFound(format!("{run_id} has no {file:?}")));
        self.record(FakeBackendCall::RunFile { run_id, file });
        let reply = next(&mut self.replies().files, missing);
        Box::pin(async move { reply })
    }

    fn run_parts(&self, run_id: String) -> BoxFuture<'_, RunPartsReply> {
        self.record(FakeBackendCall::RunParts(run_id));
        let reply = next(&mut self.replies().parts, Ok(Vec::new()));
        Box::pin(async move { reply })
    }

    fn run_outputs(&self, run_id: String) -> BoxFuture<'_, RunOutputsReply> {
        let nothing = Ok(RunOutputs {
            run_id: run_id.clone(),
            standing: RunStanding::Done,
            answer: None,
            artifacts: Vec::new(),
            segment: 1,
            segment_artifacts: Vec::new(),
        });
        self.record(FakeBackendCall::RunOutputs(run_id));
        let reply = next(&mut self.replies().outputs, nothing);
        Box::pin(async move { reply })
    }

    fn child_outputs(&self, run_id: String) -> BoxFuture<'_, ChildOutputsReply> {
        self.record(FakeBackendCall::ChildOutputs(run_id));
        let reply = next(&mut self.replies().children, Ok(Vec::new()));
        Box::pin(async move { reply })
    }

    fn agent_detail(&self, run_id: String) -> BoxFuture<'_, AgentDetailReply> {
        self.record(FakeBackendCall::AgentDetail(run_id));
        let reply = next(&mut self.replies().details, Ok(AgentDetail::default()));
        Box::pin(async move { reply })
    }

    fn keeps_blueprints(&self) -> bool {
        self.store().keeps
    }

    fn blueprints(&self, names: Vec<String>) -> BoxFuture<'_, BlueprintsReply> {
        let mut installed = self.installed_blueprints();
        installed.retain(|blueprint| names.contains(&blueprint.name));
        self.record(FakeBackendCall::Blueprints(names));
        let installed = Ok(installed);
        let reply = next(&mut self.replies().blueprints, installed);
        Box::pin(async move { reply })
    }

    fn install_blueprint(
        &self,
        name: String,
        manifest: String,
    ) -> BoxFuture<'_, Result<InstalledBlueprint, BackendError>> {
        self.record(FakeBackendCall::InstallBlueprint {
            name: name.clone(),
            manifest: manifest.clone(),
        });
        let allowed = next(&mut self.replies().install_blueprint, Ok(()));
        let reply = allowed.and_then(|()| self.store().install(name, &manifest));
        Box::pin(async move { reply })
    }

    fn update_blueprint(
        &self,
        name: String,
        digest: String,
        manifest: String,
    ) -> BoxFuture<'_, Result<InstalledBlueprint, BackendError>> {
        self.record(FakeBackendCall::UpdateBlueprint {
            name: name.clone(),
            digest: digest.clone(),
            manifest: manifest.clone(),
        });
        let allowed = next(&mut self.replies().update_blueprint, Ok(()));
        let reply = allowed.and_then(|()| self.store().update(name, &digest, &manifest));
        Box::pin(async move { reply })
    }

    fn installed_agents(&self) -> BoxFuture<'_, AgentsReply> {
        self.record(FakeBackendCall::InstalledAgents);
        let agents = Ok(self.store().agents());
        let reply = next(&mut self.replies().installed_agents, agents);
        Box::pin(async move { reply })
    }

    fn remove_blueprint(&self, name: String, digest: String) -> BoxFuture<'_, DoneReply> {
        self.record(FakeBackendCall::RemoveBlueprint {
            name: name.clone(),
            digest: digest.clone(),
        });
        let allowed = next(&mut self.replies().remove_blueprint, Ok(()));
        let reply = allowed.and_then(|()| self.store().remove(&name, &digest));
        Box::pin(async move { reply })
    }
}

impl FakeBackend {
    fn keep_sink(&self, task: &TaskId, sink: &TaskSink) {
        self.sinks
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(task.clone(), sink.clone());
    }
}

/// One scripted turn of a [`ScriptedReasoner`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ScriptedTurn {
    /// Events to stream, in order.
    pub events: Vec<TurnEvent>,
    /// How the turn ends.
    pub outcome: Result<TurnOutcome, ReasonerError>,
}

/// A [`Reasoner`] that plays scripted turns and records every request.
pub struct ScriptedReasoner {
    turns: Mutex<VecDeque<ScriptedTurn>>,
    requests: Mutex<Vec<TurnRequest>>,
    forgotten: Mutex<usize>,
}

/// What a [`ScriptedReasoner`] answers when it runs out of turns.
pub const OUT_OF_TURNS: &str = "the scripted reasoner has no turns left";

impl ScriptedReasoner {
    /// A reasoner that answers with `turns`, one per call. A call with no turn
    /// left fails with [`ReasonerError::Protocol`] and [`OUT_OF_TURNS`].
    pub fn new(turns: Vec<ScriptedTurn>) -> Self {
        Self {
            turns: Mutex::new(turns.into()),
            requests: Mutex::new(Vec::new()),
            forgotten: Mutex::new(0),
        }
    }

    /// How many times [`Reasoner::forget_credentials`] was called.
    pub fn forgotten(&self) -> usize {
        *self.forgotten.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Every request so far.
    pub fn requests(&self) -> Vec<TurnRequest> {
        self.requests
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }
}

impl Reasoner for ScriptedReasoner {
    fn turn(
        &self,
        request: TurnRequest,
        sink: TurnSink,
    ) -> BoxFuture<'_, Result<TurnOutcome, TurnFailure>> {
        self.requests
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push(request);
        let turn = self
            .turns
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .pop_front();
        Box::pin(async move {
            let Some(turn) = turn else {
                return Err(ReasonerError::Protocol(OUT_OF_TURNS.to_string()).into());
            };
            for event in turn.events {
                sink(event);
            }
            turn.outcome.map_err(TurnFailure::from)
        })
    }

    fn forget_credentials(&self) {
        *self.forgotten.lock().unwrap_or_else(|e| e.into_inner()) += 1;
    }
}

/// A [`CredentialProvider`] holding keys in memory, by provider.
pub struct FakeCredentials {
    announce: Mutex<Option<crate::SlowRead>>,
    by_provider: Mutex<std::collections::BTreeMap<String, Secret>>,
}

impl FakeCredentials {
    /// Credentials that hold `key` for the default provider, or nothing.
    pub fn new(key: Option<Secret>) -> Self {
        let by_provider = key
            .map(|key| {
                (
                    polywright_core::providers::DEFAULT_PROVIDER.to_string(),
                    key,
                )
            })
            .into_iter()
            .collect();
        Self {
            announce: Mutex::new(None),
            by_provider: Mutex::new(by_provider),
        }
    }

    fn per_provider(
        &self,
    ) -> std::sync::MutexGuard<'_, std::collections::BTreeMap<String, Secret>> {
        self.by_provider.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Play a slow read from the OS credential store: tell whoever asked
    /// to hear of one ([`CredentialProvider::announce_slow_reads`]) `text`.
    /// Answers whether anyone had asked.
    pub fn read_slowly(&self, text: &str) -> bool {
        let announce = self
            .announce
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        announce
            .map(|announce| announce(text.to_string()))
            .is_some()
    }
}

impl CredentialProvider for FakeCredentials {
    fn provider_status(&self, provider: &str) -> polywright_core::setup::ProviderCredential {
        use polywright_core::setup::ProviderCredential;
        match self.per_provider().contains_key(provider) {
            true => ProviderCredential::Key {
                origin: KeyOrigin::PolyWrightKeychain,
            },
            false => ProviderCredential::Missing {
                detail: format!("no fake key for {provider}"),
            },
        }
    }

    fn provider_key(&self, provider: &str) -> Result<Secret, CredentialError> {
        self.per_provider()
            .get(provider)
            .cloned()
            .ok_or_else(|| CredentialError::Missing(format!("no fake key for {provider}")))
    }

    fn store_for(&self, provider: &str, key: &Secret) -> Result<KeyOrigin, CredentialError> {
        self.per_provider()
            .insert(provider.to_string(), key.clone());
        Ok(KeyOrigin::PolyWrightKeychain)
    }

    fn forget(&self, provider: &str) -> Result<bool, CredentialError> {
        Ok(self.per_provider().remove(provider).is_some())
    }

    fn all_keys(&self) -> Vec<Secret> {
        self.per_provider().values().cloned().collect()
    }

    fn announce_slow_reads(&self, announce: crate::SlowRead) {
        *self.announce.lock().unwrap_or_else(|e| e.into_inner()) = Some(announce);
    }
}

mod blueprints;
mod lander;

pub use lander::FakeLander;

#[cfg(test)]
mod tests;
