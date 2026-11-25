//! PolyWright's Leviath backend.
//!
//! Leviath runs specialist tasks. PolyWright starts its own `lev serve`
//! sidecar for each window (loopback only, a random bearer token passed in the
//! environment, never on argv), talks GraphQL to it, and follows each run over
//! a graphql-transport-ws subscription, reading the run instead while the
//! subscription cannot be had. It never replaces or stops the user's Leviath
//! daemon: a daemon of a different build is reported for the user to resolve.
//!
//! The process and machine seams ([`spawn::Spawner`], [`host::Host`]) and the
//! [`Timings`] are public so a composition root or a test can supply its own
//! through [`LeviathBackend::with_parts`]; [`LeviathBackend::new`] uses the
//! real ones.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use leviath_core::mime::registry::MimeRow;
use polywright_backend::{
    Backend, BackendError, BackendStatus, BlueprintAgent, BoxFuture, ChildOutputs,
    InstalledBlueprint, InteractionAnswer, McpServer, MimeRows, Providers, RunFile, RunOutputs,
    StageTime, TaskAttachment, TaskEvent, TaskRequest, TaskSink, WorkerOutput,
};
use polywright_core::agents::AgentDetail;
use polywright_core::capability::{ConnectHow, ConnectOutcome, ModelInfo, ProviderState};
use polywright_core::setup::PreferenceChange;
use polywright_core::task::TaskStatus;
use polywright_core::{MessageDelivery, Secret, TaskId};
use serde_json::json;
use tokio::task::JoinHandle;

pub mod admin;
pub mod host;
pub mod isolate;
pub mod rage;
pub mod spawn;

mod agent_reads;
mod agents;
mod askers;
mod blueprint_agents;
mod blueprints;
mod capability;
mod catalog;
mod catalog_ops;
mod check;
mod events;
mod gql;
mod inputs;
mod inspect;
mod messages;
#[cfg(feature = "offline-check")]
pub mod offline;
mod ops;
mod outputs;
mod preference;
mod preflight;
mod resolve;
mod sidecar;
mod sign_ins;
mod user;
mod watch;
mod workers;
mod ws;

use crate::askers::Askers;
use crate::gql::{Client, GqlError, backend_error, decode};
use crate::inputs::{answer_write, spawn_request};
use crate::ops::{ANSWER, AnswerData, CANCEL, SPAWN, SpawnData, SpawnOutcome};
use crate::sidecar::{Ctx, Live, Phase, Sidecar};
use crate::watch::{Stream, Watcher, open, read_run};

pub use catalog::WEB_TOOL_NAMES;
pub use check::{check, check_now};
pub use inputs::{input_value, launch as spawn_launch, spawn_inputs};
pub use isolate::Isolation;
pub use rage::{Rage, rage, rage_now};
pub use user::{
    append_now, append_provider, connect, connect_now, forget_key, forget_key_now, provider_states,
    provider_states_now, read_preference, read_preference_now, read_providers, read_providers_now,
    share_key, share_key_now, sign_out, sign_out_now, stop_daemon, stop_daemon_now, withdraw_now,
    withdraw_provider,
};

/// How to reach Leviath for one project window.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LeviathConfig {
    /// The folder every task's workspace sits in, outside the project
    /// (`polywright_landing::work_root`): the sidecar's `--workdir-root`,
    /// and the workdir a graph is validated in.
    pub workdir_root: PathBuf,
    /// The `lev` binary to use. `None` resolves it from the login shell's PATH,
    /// preferring the running daemon's own executable.
    pub lev: Option<PathBuf>,
    /// A short, stable tag for this window, used in the sidecar's `--name` and
    /// in run metadata.
    pub window: String,
}

/// How long the adapter waits for things.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Timings {
    /// Asking the login shell where `lev` is.
    pub shell: Duration,
    /// Each preflight command (`lev --version`, `serve --help`, `daemon
    /// status`, `doctor`).
    pub command: Duration,
    /// `lev serve` printing its ready line, and `lev daemon start`.
    pub ready: Duration,
    /// Reading the last stderr of a sidecar that exited early, and a sidecar
    /// that failed to start exiting once killed.
    pub grace: Duration,
    /// One GraphQL query or mutation, other than a spawn.
    pub request: Duration,
    /// How long a probe is asked again, while `lev serve` has not yet heard
    /// who its daemon is, before what it lacks is believed.
    pub identify: Duration,
    /// A spawn: past Leviath's own 330 s spawn deadline.
    pub spawn: Duration,
    /// Opening a subscription.
    pub ws: Duration,
    /// Between pings on a subscription.
    pub ping: Duration,
    /// Between safety re-reads of a run being followed.
    pub reread: Duration,
    /// Between reads of a run, without subscriptions or while one is lost.
    pub poll: Duration,
    /// Between reads of a followed task's whole tree of agents.
    pub agents: Duration,
    /// The least time between two trees of agents sent for one task.
    pub agents_flush: Duration,
    /// Before reconnecting to a sidecar that went away.
    pub reconnect: Duration,
    /// Before the first restart of a sidecar that exited, and before the first
    /// try at a lost subscription; doubled per failure.
    pub restart_base: Duration,
    /// The longest wait between restarts, or between tries at a subscription.
    pub restart_max: Duration,
    /// How long a sidecar must have run for its restarts to start over from
    /// [`Timings::restart_base`].
    pub stable_after: Duration,
    /// The longest [`Backend::shutdown`] waits for the sidecar to exit.
    pub shutdown: Duration,
    /// How long a browser sign-in may take the user, before its settings
    /// server is closed.
    pub sign_in: Duration,
    /// Between checks of whether a browser sign-in has finished.
    pub sign_in_poll: Duration,
}

impl Default for Timings {
    fn default() -> Self {
        Self {
            shell: Duration::from_secs(10),
            command: Duration::from_secs(60),
            ready: Duration::from_secs(120),
            grace: Duration::from_secs(2),
            request: Duration::from_secs(30),
            identify: Duration::from_secs(5),
            spawn: Duration::from_secs(340),
            ws: Duration::from_secs(10),
            ping: Duration::from_secs(20),
            reread: Duration::from_secs(30),
            poll: Duration::from_secs(1),
            agents: Duration::from_secs(2),
            agents_flush: Duration::from_millis(250),
            reconnect: Duration::from_secs(1),
            restart_base: Duration::from_secs(1),
            restart_max: Duration::from_secs(30),
            stable_after: Duration::from_secs(60),
            shutdown: Duration::from_secs(3),
            sign_in: Duration::from_secs(600),
            sign_in_poll: Duration::from_secs(2),
        }
    }
}

/// What the backend runs on: the machine, the process starter and the
/// timings.
pub struct LeviathParts {
    /// The machine.
    pub host: Arc<dyn host::Host>,
    /// Starts every child process.
    pub spawner: Arc<dyn spawn::Spawner>,
    /// How long things may take.
    pub timings: Timings,
}

impl LeviathParts {
    /// The real machine and processes, with the default timings.
    pub fn system() -> Self {
        Self {
            host: Arc::new(host::SystemHost),
            spawner: Arc::new(spawn::ProcessSpawner::default()),
            timings: Timings::default(),
        }
    }
}

/// A task handed to Leviath, entered before anything is sent for it.
struct Running {
    /// Which start or follow entered it; a later one replaces it.
    serial: u64,
    /// Its run, once Leviath has named it.
    run_id: Option<String>,
    /// Set by a cancel, which waits for the run id when it came first.
    cancel: bool,
    /// Follows its run.
    watcher: Option<JoinHandle<()>>,
    /// Which sub-agent run asked each question its watcher reported.
    askers: Askers,
}

/// The [`Backend`] that runs specialists on Leviath.
pub struct LeviathBackend {
    sidecar: Arc<Sidecar>,
    window: String,
    tasks: Mutex<HashMap<TaskId, Running>>,
    serials: AtomicU64,
    /// The `lev` the user configured, for a settings server.
    lev: Option<PathBuf>,
    /// What a settings server runs on.
    parts: LeviathParts,
    /// The workspaces' folder, as the workdir a graph is validated in.
    workdir: String,
    /// The settings servers kept up while a browser sign-in finishes.
    sign_ins: Mutex<Vec<JoinHandle<()>>>,
}

impl LeviathBackend {
    /// A backend for `config`. Nothing starts until the first probe or task.
    pub fn new(config: LeviathConfig) -> Self {
        Self::with_parts(config, LeviathParts::system())
    }

    /// A backend for `config` running on `parts`.
    pub fn with_parts(config: LeviathConfig, parts: LeviathParts) -> Self {
        let window = config.window.clone();
        let workdir = config.workdir_root.to_string_lossy().into_owned();
        let lev = config.lev.clone();
        let admin = LeviathParts {
            host: Arc::clone(&parts.host),
            spawner: Arc::clone(&parts.spawner),
            timings: parts.timings.clone(),
        };
        let sidecar = Sidecar::new(Ctx {
            workdir_root: config.workdir_root,
            lev: config.lev,
            window: config.window,
            host: parts.host,
            spawner: parts.spawner,
            timings: parts.timings,
        });
        Self {
            sidecar,
            window,
            tasks: Mutex::new(HashMap::new()),
            serials: AtomicU64::new(0),
            lev,
            parts: admin,
            workdir,
            sign_ins: Mutex::new(Vec::new()),
        }
    }

    /// The sidecar, started if it is not up.
    async fn live(&self) -> Result<Arc<Live>, BackendError> {
        self.sidecar.ensure().await.map_err(unavailable)
    }

    /// The task map.
    fn tasks(&self) -> MutexGuard<'_, HashMap<TaskId, Running>> {
        self.tasks.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Enter `task`, replacing (and stopping) an earlier entry for it, and
    /// return the entry's serial.
    fn enroll(&self, task: &TaskId, run_id: Option<String>) -> u64 {
        let serial = self.serials.fetch_add(1, Ordering::Relaxed);
        let running = Running {
            serial,
            run_id,
            cancel: false,
            watcher: None,
            askers: Askers::default(),
        };
        let replaced = self.tasks().insert(task.clone(), running);
        if let Some(watcher) = replaced.and_then(|replaced| replaced.watcher) {
            watcher.abort();
        }
        serial
    }

    /// Take `task` out, while its entry is still the one `serial` made.
    fn withdraw(&self, task: &TaskId, serial: u64) {
        let mut tasks = self.tasks();
        if tasks
            .get(task)
            .is_some_and(|running| running.serial == serial)
        {
            tasks.remove(task);
        }
    }

    /// Whether `task` was cancelled while it was being started.
    fn cancelled(&self, task: &TaskId, serial: u64) -> bool {
        self.tasks()
            .get(task)
            .filter(|running| running.serial == serial)
            .is_some_and(|running| running.cancel)
    }

    /// Record `task`'s run id; whether a cancel waits for it.
    fn named(&self, task: &TaskId, serial: u64, run_id: &str) -> bool {
        let mut tasks = self.tasks();
        match tasks
            .get_mut(task)
            .filter(|running| running.serial == serial)
        {
            Some(running) => {
                running.run_id = Some(run_id.to_string());
                running.cancel
            }
            None => false,
        }
    }

    /// Follow `run_id` for `task` with a watcher kept in its entry; one whose
    /// entry is gone or replaced meanwhile stops at once.
    fn watch(
        &self,
        task: &TaskId,
        serial: u64,
        run_id: String,
        sink: TaskSink,
        socket: Option<Stream>,
    ) {
        let watcher = Watcher::new(Arc::clone(&self.sidecar), sink, task.clone(), run_id);
        let askers = watcher.askers();
        let watcher = tokio::spawn(watcher.run(socket));
        let mut tasks = self.tasks();
        match tasks
            .get_mut(task)
            .filter(|running| running.serial == serial)
        {
            Some(running) => {
                running.watcher = Some(watcher);
                running.askers = askers;
            }
            None => watcher.abort(),
        }
    }

    /// The run waiting on question `interaction` of `task`: the sub-agent
    /// that asked it, or else the task's own run.
    fn asker(&self, task: &TaskId, interaction: &str) -> Result<String, BackendError> {
        let raised = self
            .tasks()
            .get(task)
            .and_then(|running| running.askers.get(interaction));
        match raised {
            Some(run) => Ok(run),
            None => self.run_id(task),
        }
    }

    /// The run a started task runs as.
    fn run_id(&self, task: &TaskId) -> Result<String, BackendError> {
        self.tasks()
            .get(task)
            .and_then(|running| running.run_id.clone())
            .ok_or_else(|| no_run(task))
    }

    /// Mark `task` cancelled, and return its run, or `None` while it is still
    /// being spawned.
    fn mark_cancelled(&self, task: &TaskId) -> Result<Option<String>, BackendError> {
        let mut tasks = self.tasks();
        let running = tasks.get_mut(task).ok_or_else(|| no_run(task))?;
        running.cancel = true;
        Ok(running.run_id.clone())
    }

    /// A subscription to `task`'s runs and the runs below them, opened before
    /// its spawn so no frame is missed, or before following `run`; `None`
    /// when the sidecar has none or it will not open (the watcher then tries
    /// again, reading the run meanwhile).
    async fn subscribe(&self, live: &Live, task: &TaskId, run: Option<&str>) -> Option<Stream> {
        let endpoint = live.client.endpoint();
        match endpoint.subscriptions {
            true => open(endpoint, task, run, None, self.sidecar.timings().ws)
                .await
                .inspect_err(|error| {
                    tracing::warn!(%error, "could not subscribe before the spawn");
                })
                .ok(),
            false => None,
        }
    }

    /// [`Backend::start`], once `request.task` is entered under `serial`.
    async fn begin(
        &self,
        request: &TaskRequest,
        sink: &TaskSink,
        serial: u64,
    ) -> Result<(), BackendError> {
        let task = &request.task;
        let live = self.live().await?;
        let socket = self.subscribe(&live, task, None).await;
        if self.cancelled(task, serial) {
            // Cancelled before anything was sent: nothing runs in Leviath.
            self.withdraw(task, serial);
            sink(TaskEvent::Finished {
                task: task.clone(),
                status: TaskStatus::Cancelled,
                result: None,
            });
            return Ok(());
        }
        let Spawned { run_id, warnings } = self.spawn(&live, request).await?;
        sink(TaskEvent::Accepted {
            task: task.clone(),
            run_id: run_id.clone(),
        });
        for warning in warnings {
            sink(TaskEvent::Activity {
                task: task.clone(),
                detail: format!("Leviath warns: {warning}"),
            });
        }
        if self.named(task, serial, &run_id) {
            self.cancel_spawned(&live, task, &run_id, sink).await;
        }
        self.watch(task, serial, run_id, Arc::clone(sink), socket);
        Ok(())
    }

    /// Cancel a run whose cancel came while it was being spawned. The watcher
    /// then follows it to its end.
    async fn cancel_spawned(&self, live: &Live, task: &TaskId, run_id: &str, sink: &TaskSink) {
        let timeout = self.sidecar.timings().request;
        let cancelled = live
            .client
            .request(CANCEL, json!({ "id": run_id }), timeout)
            .await;
        if let Err(error) = cancelled {
            sink(TaskEvent::Activity {
                task: task.clone(),
                detail: format!("Leviath could not cancel the run: {error}"),
            });
        }
    }

    /// Start `request` and return its run id. Each spawn gets a key of its
    /// own, minted from the task id. A spawn whose answer was lost (a
    /// deadline, a dropped connection) is sent again as it was: its
    /// `idempotencyKey` makes Leviath answer with the run the first one
    /// started, if it started one, rather than start a second.
    async fn spawn(&self, live: &Live, request: &TaskRequest) -> Result<Spawned, BackendError> {
        let timings = self.sidecar.timings();
        let key = polywright_core::ids::new_id(&request.task.0);
        let request_body =
            spawn_request(request, &self.window, &key).map_err(BackendError::Rejected)?;
        let variables = json!({ "request": request_body });
        let mut tries = 0;
        loop {
            tries += 1;
            let sent = live.client.request(SPAWN, variables.clone(), timings.spawn);
            match sent.await {
                Ok(data) => return accepted(data),
                Err(error) if error.is_uncertain() && tries < SPAWN_TRIES => {
                    tracing::warn!(%error, "Leviath did not confirm a spawn; sending it again");
                }
                Err(error) => return Err(spawn_error(error)),
            }
        }
    }

    /// Stop every watcher, and close every settings server a sign-in kept
    /// up. Runs keep going in Leviath.
    fn forget_tasks(&self) {
        let tasks: Vec<Running> = self.tasks().drain().map(|(_, running)| running).collect();
        for watcher in tasks.into_iter().filter_map(|running| running.watcher) {
            watcher.abort();
        }
        self.forget_sign_ins();
    }
}

impl Drop for LeviathBackend {
    fn drop(&mut self) {
        self.forget_tasks();
        self.sidecar.stop();
    }
}

/// Where Leviath reports a spawn's installed blueprint it could not use.
const BLUEPRINT_SOURCE: &str = "source.blueprint";

/// How many times a spawn is sent before a lost answer counts as a failure.
const SPAWN_TRIES: u32 = 3;

/// The error for a sidecar that is not up.
fn unavailable(status: BackendStatus) -> BackendError {
    BackendError::Unavailable(preflight::describe(&status))
}

/// The error for a task with no run.
fn no_run(task: &TaskId) -> BackendError {
    BackendError::NotFound(format!("no Leviath run for task {}", task.0))
}

/// A spawned run: its id, and what Leviath warned about it.
struct Spawned {
    run_id: String,
    warnings: Vec<String>,
}

/// The codes Leviath answers a `spawnRun` with that prove no run started:
/// `BAD_USER_INPUT`, the document or its input refused before a resolver
/// ran. The others a spawn can be answered with (`DAEMON_UNAVAILABLE`,
/// `DAEMON_INCOMPATIBLE`, `INTERNAL`) are server errors, and
/// [`gql::SPAWN_OUTCOME_UNKNOWN`] says outright that it is not known.
const SPAWN_REFUSALS: [&str; 1] = ["BAD_USER_INPUT"];

/// The error a spawn that failed as `error` becomes: as any request's,
/// but a refusal whose code is not one that proves no run started
/// ([`SPAWN_REFUSALS`]) is [`BackendError::Unclear`], so a code Leviath
/// adds later is never taken for a known nothing.
fn spawn_error(error: GqlError) -> BackendError {
    let proves = matches!(&error, GqlError::Graphql { code, .. }
        if SPAWN_REFUSALS.contains(&code.as_str()));
    match backend_error(error) {
        BackendError::Rejected(text) if !proves => BackendError::Unclear(text),
        other => other,
    }
}

/// Where Leviath refuses a spawn whose idempotency key is held by another
/// request's run, or start: a run may hold it.
const KEY_PATH: &str = "delivery.idempotency";

/// The run in a spawn's answer, or why it was refused.
fn accepted(data: serde_json::Value) -> Result<Spawned, BackendError> {
    let spawned: SpawnData = decode(data).map_err(backend_error)?;
    match spawned.spawn_run {
        SpawnOutcome::SpawnedOutput {
            run_id, warnings, ..
        } => Ok(Spawned {
            run_id,
            warnings: warnings.iter().map(ops::Issue::describe).collect(),
        }),
        SpawnOutcome::SpawnRejectedOutput { issues } => {
            let why = issues
                .iter()
                .map(ops::Issue::describe)
                .collect::<Vec<_>>()
                .join("; ");
            // A blueprint Leviath could not load (not installed, pinned to
            // another revision, invalid) is refused at `source.blueprint`,
            // and nothing past it is checked.
            let at = |place: &str| issues.iter().any(|issue| issue.path.starts_with(place));
            Err(match (at(BLUEPRINT_SOURCE), at(KEY_PATH)) {
                (_, true) => BackendError::Unclear(why),
                (true, false) => BackendError::Blueprint(why),
                (false, false) => BackendError::Rejected(why),
            })
        }
    }
}

/// The options of `interaction`, while it is the question `run_id` is
/// waiting on.
async fn open_options(
    client: &Client,
    run_id: &str,
    interaction: &str,
    timeout: Duration,
) -> Result<Vec<String>, BackendError> {
    let run = read_run(client, run_id, timeout)
        .await
        .map_err(backend_error)?;
    run.run
        .and_then(|run| run.open_interaction)
        .filter(|ask| ask.id == interaction)
        .map(|ask| ask.options)
        .ok_or_else(|| BackendError::NotFound("that question is no longer open".to_string()))
}

impl Backend for LeviathBackend {
    fn probe(&self) -> BoxFuture<'_, BackendStatus> {
        Box::pin(async move {
            let live = match self.sidecar.phase() {
                Phase::Up(live) => self.sidecar.recheck(&live).await.map(|()| live),
                _ => self.sidecar.ensure().await,
            };
            match live {
                Ok(live) => BackendStatus::Ready {
                    version: live.version.clone(),
                },
                Err(status) => status,
            }
        })
    }

    fn start(
        &self,
        request: TaskRequest,
        sink: TaskSink,
    ) -> BoxFuture<'_, Result<(), BackendError>> {
        Box::pin(async move {
            // Entered first, so a cancel that comes during the start is kept.
            let serial = self.enroll(&request.task, None);
            let started = self.begin(&request, &sink, serial).await;
            if started.is_err() {
                self.withdraw(&request.task, serial);
            }
            started
        })
    }

    fn follow(
        &self,
        task: TaskId,
        run_id: String,
        sink: TaskSink,
    ) -> BoxFuture<'_, Result<(), BackendError>> {
        Box::pin(async move {
            let serial = self.enroll(&task, Some(run_id.clone()));
            let live = match self.live().await {
                Ok(live) => live,
                Err(error) => {
                    self.withdraw(&task, serial);
                    return Err(error);
                }
            };
            let socket = self.subscribe(&live, &task, Some(&run_id)).await;
            self.watch(&task, serial, run_id, sink, socket);
            Ok(())
        })
    }

    fn continue_run(
        &self,
        task: TaskId,
        run_id: String,
        (text, region): (String, Option<String>),
        sink: TaskSink,
    ) -> BoxFuture<'_, Result<(), BackendError>> {
        Box::pin(async move {
            let live = self.live().await?;
            let timeout = self.sidecar.timings().request;
            // The run is going again once this answers, so following it
            // sees its new segment through to its end.
            messages::continue_run(&live.client, &run_id, &text, region.as_deref(), timeout)
                .await?;
            self.follow(task, run_id, sink).await
        })
    }

    fn cancel(&self, task: TaskId) -> BoxFuture<'_, Result<(), BackendError>> {
        Box::pin(async move {
            let Some(run_id) = self.mark_cancelled(&task)? else {
                // Still being spawned: its run is cancelled once Leviath
                // names it.
                return Ok(());
            };
            let live = self.live().await?;
            let timeout = self.sidecar.timings().request;
            live.client
                .request(CANCEL, json!({ "id": run_id }), timeout)
                .await
                .map(drop)
                .map_err(backend_error)
        })
    }

    fn answer(
        &self,
        task: TaskId,
        interaction: String,
        answer: InteractionAnswer,
    ) -> BoxFuture<'_, Result<(), BackendError>> {
        Box::pin(async move {
            let run_id = self.asker(&task, &interaction)?;
            let live = self.live().await?;
            let timeout = self.sidecar.timings().request;
            let options = match &answer {
                InteractionAnswer::Choice(_) => {
                    open_options(&live.client, &run_id, &interaction, timeout).await?
                }
                _ => Vec::new(),
            };
            let write = answer_write(&answer, &options).map_err(BackendError::Rejected)?;
            let variables = json!({
                "request": { "interactionId": interaction, "answer": write },
            });
            let data = live
                .client
                .request(ANSWER, variables, timeout)
                .await
                .map_err(backend_error)?;
            let answered: AnswerData = decode(data).map_err(backend_error)?;
            match answered.answer_interaction.outcome.as_str() {
                "ACCEPTED" => Ok(()),
                _ => Err(BackendError::NotFound(
                    "that question was already answered, or it expired".to_string(),
                )),
            }
        })
    }

    fn send_message(
        &self,
        task: TaskId,
        text: String,
        attachments: Vec<TaskAttachment>,
    ) -> BoxFuture<'_, Result<MessageDelivery, BackendError>> {
        Box::pin(async move {
            let run_id = self.run_id(&task)?;
            let live = self.live().await?;
            let timeout = self.sidecar.timings().request;
            messages::send(&live.client, &run_id, &text, &attachments, timeout).await
        })
    }

    fn progress(&self, task: TaskId) -> BoxFuture<'_, Result<String, BackendError>> {
        Box::pin(async move {
            let run_id = self.run_id(&task)?;
            let live = self.live().await?;
            messages::progress(&live.client, &run_id, self.sidecar.timings().request).await
        })
    }

    fn shutdown(&self) -> BoxFuture<'_, ()> {
        Box::pin(async move {
            self.forget_tasks();
            self.sidecar.shutdown().await;
        })
    }

    fn models(&self) -> BoxFuture<'_, Result<Vec<ModelInfo>, BackendError>> {
        Box::pin(async move {
            let live = self.live().await?;
            catalog::models(&live.client, self.sidecar.timings().request).await
        })
    }

    fn providers(&self) -> BoxFuture<'_, Result<Providers, BackendError>> {
        Box::pin(async move {
            let live = self.live().await?;
            catalog::providers(&live.client, self.sidecar.timings().request).await
        })
    }

    fn connect(
        &self,
        how: ConnectHow,
        key: Option<Secret>,
    ) -> BoxFuture<'_, Result<ConnectOutcome, BackendError>> {
        Box::pin(async move {
            let connected = self.connect_provider(&how, key.as_ref()).await;
            connected.map_err(|error| catalog::mask(error, key.as_ref()))
        })
    }

    fn share_key(
        &self,
        provider: String,
        key: Secret,
    ) -> BoxFuture<'_, Result<PreferenceChange, BackendError>> {
        Box::pin(async move {
            let shared = self.share_provider_key(&provider, &key).await;
            shared.map_err(|error| catalog::mask(error, Some(&key)))
        })
    }

    fn append_provider(
        &self,
        provider: String,
    ) -> BoxFuture<'_, Result<PreferenceChange, BackendError>> {
        Box::pin(async move { self.append(&provider).await })
    }

    fn withdraw_provider(&self, provider: String) -> BoxFuture<'_, Result<bool, BackendError>> {
        Box::pin(async move { self.unprefer(&provider).await })
    }

    fn forget_key(&self, provider: String) -> BoxFuture<'_, Result<(), BackendError>> {
        Box::pin(async move { self.forget(&provider).await })
    }

    fn sign_out(&self, provider: String) -> BoxFuture<'_, Result<(), BackendError>> {
        Box::pin(async move { self.signed_out(&provider).await })
    }

    fn provider_states(&self) -> BoxFuture<'_, Result<Vec<ProviderState>, BackendError>> {
        Box::pin(async move { self.states().await })
    }

    /// On the window's sidecar when it is up; otherwise on one settings
    /// server without admin rights, which needs only the checks a settings
    /// server needs (no doctor), so a Leviath short of a provider is read
    /// too, without starting the window's sidecar.
    fn read_providers(
        &self,
    ) -> BoxFuture<'_, Result<(Providers, Vec<ProviderState>), BackendError>> {
        Box::pin(async move {
            match self.sidecar.phase() {
                Phase::Up(_) => Ok((self.providers().await?, self.states().await?)),
                _ => user::read_providers(self.lev.as_deref(), &self.parts).await,
            }
        })
    }

    fn install_web_tools(
        &self,
        brave_key: Option<Secret>,
    ) -> BoxFuture<'_, Result<(), BackendError>> {
        Box::pin(async move {
            let installed = self.web_tools(brave_key.as_ref()).await;
            installed.map_err(|error| catalog::mask(error, brave_key.as_ref()))
        })
    }

    fn web_tools_ready(&self) -> BoxFuture<'_, Result<bool, BackendError>> {
        Box::pin(self.web_tools_in())
    }

    fn validate_graph(
        &self,
        graph: serde_json::Value,
    ) -> BoxFuture<'_, Result<Vec<String>, BackendError>> {
        Box::pin(async move {
            let live = self.live().await?;
            let timeout = self.sidecar.timings().request;
            catalog::validate(&live.client, graph, &self.workdir, timeout).await
        })
    }

    fn mcp_servers(&self) -> BoxFuture<'_, Result<Vec<McpServer>, BackendError>> {
        Box::pin(async move {
            let live = self.live().await?;
            catalog::mcp_servers(&live.client, self.sidecar.timings().request).await
        })
    }

    fn mime_rows(&self) -> BoxFuture<'_, Result<MimeRows, BackendError>> {
        Box::pin(async move {
            let live = self.live().await?;
            catalog::mime_rows(&live.client, self.sidecar.timings().request).await
        })
    }

    fn upsert_mime_row(
        &self,
        mime_type: String,
        row: MimeRow,
    ) -> BoxFuture<'_, Result<MimeRow, BackendError>> {
        Box::pin(async move { self.write_mime_row(&mime_type, &row).await })
    }

    fn worker_outputs(
        &self,
        run_id: String,
    ) -> BoxFuture<'_, Result<Vec<WorkerOutput>, BackendError>> {
        Box::pin(async move {
            let live = self.live().await?;
            let timeout = self.sidecar.timings().request;
            workers::worker_outputs(&live.client, &run_id, timeout).await
        })
    }

    fn run_outputs(&self, run_id: String) -> BoxFuture<'_, Result<RunOutputs, BackendError>> {
        Box::pin(async move {
            let live = self.live().await?;
            let timeout = self.sidecar.timings().request;
            outputs::run_outputs(&live.client, &run_id, timeout).await
        })
    }

    fn child_outputs(
        &self,
        run_id: String,
    ) -> BoxFuture<'_, Result<Vec<ChildOutputs>, BackendError>> {
        Box::pin(async move {
            let live = self.live().await?;
            let timeout = self.sidecar.timings().request;
            outputs::child_outputs(&live.client, &run_id, timeout).await
        })
    }

    fn cancel_run(&self, run_id: String) -> BoxFuture<'_, Result<(), BackendError>> {
        Box::pin(async move {
            let live = self.live().await?;
            let timeout = self.sidecar.timings().request;
            live.client
                .request(CANCEL, json!({ "id": run_id }), timeout)
                .await
                .map(drop)
                .map_err(backend_error)
        })
    }

    fn run_region(
        &self,
        run_id: String,
        region: String,
    ) -> BoxFuture<'_, Result<Option<String>, BackendError>> {
        Box::pin(async move {
            let live = self.live().await?;
            let timeout = self.sidecar.timings().request;
            inspect::region(&live.client, &run_id, &region, timeout).await
        })
    }

    fn stage_times(&self, run_id: String) -> BoxFuture<'_, Result<Vec<StageTime>, BackendError>> {
        Box::pin(async move {
            let live = self.live().await?;
            let timeout = self.sidecar.timings().request;
            inspect::stage_times(&live.client, &run_id, timeout).await
        })
    }

    fn answered_models(
        &self,
        run_id: String,
        stage: String,
    ) -> BoxFuture<'_, Result<Option<Vec<String>>, BackendError>> {
        Box::pin(async move {
            let live = self.live().await?;
            let timeout = self.sidecar.timings().request;
            inspect::answered_models(&live.client, &run_id, &stage, timeout).await
        })
    }

    fn failed_on(
        &self,
        run_id: String,
        stage: String,
    ) -> BoxFuture<'_, Result<Option<String>, BackendError>> {
        Box::pin(async move {
            let live = self.live().await?;
            let timeout = self.sidecar.timings().request;
            inspect::failed_on(&live.client, &run_id, &stage, timeout).await
        })
    }

    fn run_file(
        &self,
        run_id: String,
        file: RunFile,
    ) -> BoxFuture<'_, Result<Vec<u8>, BackendError>> {
        Box::pin(async move {
            let live = self.live().await?;
            // A file can be large: it gets a spawn's patience, not a query's.
            let timeout = self.sidecar.timings().spawn;
            inspect::run_file(&live.client, &run_id, &file, timeout).await
        })
    }

    fn run_parts(
        &self,
        run_id: String,
    ) -> BoxFuture<'_, Result<Vec<polywright_backend::RunPart>, BackendError>> {
        Box::pin(async move {
            let live = self.live().await?;
            let timeout = self.sidecar.timings().request;
            inspect::run_parts(&live.client, &run_id, timeout).await
        })
    }

    fn agent_detail(&self, run_id: String) -> BoxFuture<'_, Result<AgentDetail, BackendError>> {
        Box::pin(async move {
            let live = self.live().await?;
            let timeout = self.sidecar.timings().request;
            agents::detail(&live.client, &run_id, timeout).await
        })
    }

    /// Whether the sidecar that is up serves the blueprint API: a Leviath
    /// without it runs every task inline, and one that is not up yet keeps
    /// none until it is.
    fn keeps_blueprints(&self) -> bool {
        match self.sidecar.phase() {
            Phase::Up(live) => live.blueprints,
            _ => false,
        }
    }

    fn blueprints(
        &self,
        names: Vec<String>,
    ) -> BoxFuture<'_, Result<Vec<InstalledBlueprint>, BackendError>> {
        Box::pin(async move {
            let live = self.live().await?;
            let timeout = self.sidecar.timings().request;
            blueprints::list(&live.client, &names, timeout).await
        })
    }

    fn install_blueprint(
        &self,
        name: String,
        manifest: String,
    ) -> BoxFuture<'_, Result<InstalledBlueprint, BackendError>> {
        Box::pin(async move {
            let live = self.live().await?;
            let timeout = self.sidecar.timings().request;
            blueprints::create(&live.client, &name, &manifest, timeout).await
        })
    }

    fn update_blueprint(
        &self,
        name: String,
        digest: String,
        manifest: String,
    ) -> BoxFuture<'_, Result<InstalledBlueprint, BackendError>> {
        Box::pin(async move {
            let live = self.live().await?;
            let timeout = self.sidecar.timings().request;
            blueprints::update(&live.client, &name, &digest, &manifest, timeout).await
        })
    }

    fn installed_agents(&self) -> BoxFuture<'_, Result<Vec<BlueprintAgent>, BackendError>> {
        Box::pin(async move {
            let live = self.live().await?;
            let timeout = self.sidecar.timings().request;
            blueprint_agents::list(&live.client, timeout).await
        })
    }

    fn remove_blueprint(
        &self,
        name: String,
        digest: String,
    ) -> BoxFuture<'_, Result<(), BackendError>> {
        Box::pin(async move {
            let live = self.live().await?;
            let timeout = self.sidecar.timings().request;
            blueprint_agents::delete(&live.client, &name, &digest, timeout).await
        })
    }
}

#[cfg(test)]
mod mock_tests;

#[cfg(test)]
mod schema_pin_tests;

#[cfg(test)]
#[path = "lib_tests.rs"]
mod tests;
