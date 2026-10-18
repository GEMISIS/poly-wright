//! PolyWright's Leviath backend.
//!
//! Leviath runs specialist tasks. PolyWright starts its own `lev serve`
//! sidecar for each window (loopback only, a random bearer token passed in the
//! environment, never on argv), talks GraphQL to it, and follows each run over
//! a graphql-transport-ws subscription. It never replaces or stops the user's
//! Leviath daemon: a daemon of a different build is reported for the user to
//! resolve.
//!
//! The process and machine seams ([`spawn::Spawner`], [`host::Host`]) and the
//! [`Timings`] are public so a composition root or a test can supply its own
//! through [`LeviathBackend::with_parts`]; [`LeviathBackend::new`] uses the
//! real ones.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use polywright_backend::{
    Backend, BackendError, BackendStatus, BoxFuture, InteractionAnswer, TaskEvent, TaskRequest,
    TaskSink,
};
use polywright_core::TaskId;
use serde_json::json;
use tokio::task::JoinHandle;

pub mod host;
pub mod spawn;

mod events;
mod gql;
mod inputs;
mod ops;
mod preflight;
mod resolve;
mod sidecar;
mod watch;
mod ws;

use crate::gql::{Client, backend_error, decode};
use crate::inputs::{answer_write, spawn_request, task_filter};
use crate::ops::{ANSWER, AnswerData, CANCEL, FIND, FindData, SPAWN, SpawnData, SpawnOutcome};
use crate::sidecar::{Ctx, Live, Phase, Sidecar};
use crate::watch::{Watcher, open, read_run};

/// How to reach Leviath for one project window.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LeviathConfig {
    /// The project root; the sidecar's `--workdir-root`.
    pub project_root: PathBuf,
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
    /// Each preflight command (`lev --version`, `daemon status`, `doctor`).
    pub command: Duration,
    /// `lev serve` printing its ready line, and `lev daemon start`.
    pub ready: Duration,
    /// Reading the last stderr of a sidecar that exited early.
    pub grace: Duration,
    /// One GraphQL query or mutation, other than a spawn.
    pub request: Duration,
    /// A spawn: past the sidecar's own 330 s request deadline.
    pub spawn: Duration,
    /// Opening a subscription.
    pub ws: Duration,
    /// Between pings on a subscription.
    pub ping: Duration,
    /// Between safety re-reads of a run being followed.
    pub reread: Duration,
    /// Between reads of a run, without subscriptions.
    pub poll: Duration,
    /// Before reconnecting a lost subscription.
    pub reconnect: Duration,
    /// Before the first restart of a sidecar that exited; doubled per failure.
    pub restart_base: Duration,
    /// The longest wait between restarts.
    pub restart_max: Duration,
    /// How long a sidecar must have run for its restarts to start over from
    /// [`Timings::restart_base`].
    pub stable_after: Duration,
}

impl Default for Timings {
    fn default() -> Self {
        Self {
            shell: Duration::from_secs(10),
            command: Duration::from_secs(60),
            ready: Duration::from_secs(120),
            grace: Duration::from_secs(2),
            request: Duration::from_secs(30),
            spawn: Duration::from_secs(340),
            ws: Duration::from_secs(10),
            ping: Duration::from_secs(20),
            reread: Duration::from_secs(30),
            poll: Duration::from_secs(1),
            reconnect: Duration::from_secs(1),
            restart_base: Duration::from_secs(1),
            restart_max: Duration::from_secs(30),
            stable_after: Duration::from_secs(60),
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

/// A task that was handed to Leviath.
struct Running {
    run_id: String,
    watcher: JoinHandle<()>,
}

/// The [`Backend`] that runs specialists on Leviath.
pub struct LeviathBackend {
    sidecar: Arc<Sidecar>,
    window: String,
    tasks: Mutex<HashMap<TaskId, Running>>,
}

impl LeviathBackend {
    /// A backend for `config`. Nothing starts until the first probe or task.
    pub fn new(config: LeviathConfig) -> Self {
        Self::with_parts(config, LeviathParts::system())
    }

    /// A backend for `config` running on `parts`.
    pub fn with_parts(config: LeviathConfig, parts: LeviathParts) -> Self {
        let window = config.window.clone();
        let sidecar = Sidecar::new(Ctx {
            project_root: config.project_root,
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
        }
    }

    /// The sidecar, started if it is not up.
    async fn live(&self) -> Result<Arc<Live>, BackendError> {
        self.sidecar.ensure().await.map_err(unavailable)
    }

    /// The run a started task runs as.
    fn run_id(&self, task: &TaskId) -> Result<String, BackendError> {
        self.tasks
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(task)
            .map(|running| running.run_id.clone())
            .ok_or_else(|| BackendError::NotFound(format!("no Leviath run for task {}", task.0)))
    }

    /// Start `request` and return its run id, reconciling a spawn whose
    /// answer was lost.
    async fn spawn(&self, live: &Live, request: &TaskRequest) -> Result<Spawned, BackendError> {
        let timings = self.sidecar.timings();
        let variables = json!({ "request": spawn_request(request, &self.window) });
        let error = match live.client.request(SPAWN, variables, timings.spawn).await {
            Ok(data) => return accepted(data),
            Err(error) if error.is_uncertain() => error,
            Err(error) => return Err(backend_error(error)),
        };
        // A 408 or a dropped connection may still have started the run
        // (Leviath gap G8): look for it before saying it failed.
        match find(&live.client, &request.task, timings.request).await {
            Some(run_id) => Ok(Spawned {
                run_id,
                warnings: Vec::new(),
            }),
            None => Err(BackendError::Transport(format!(
                "Leviath did not confirm the run ({error}), and none was found for this task"
            ))),
        }
    }

    /// Stop the sidecar and every watcher. Runs keep going in Leviath.
    fn stop(&self) {
        self.sidecar.stop();
        let tasks: Vec<Running> = self
            .tasks
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .drain()
            .map(|(_, running)| running)
            .collect();
        for running in tasks {
            running.watcher.abort();
        }
    }
}

impl Drop for LeviathBackend {
    fn drop(&mut self) {
        self.stop();
    }
}

/// The error for a sidecar that is not up.
fn unavailable(status: BackendStatus) -> BackendError {
    BackendError::Unavailable(preflight::describe(&status))
}

/// A spawned run: its id, and what Leviath warned about it.
struct Spawned {
    run_id: String,
    warnings: Vec<String>,
}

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
        SpawnOutcome::SpawnRejectedOutput { issues } => Err(BackendError::Rejected(
            issues
                .iter()
                .map(ops::Issue::describe)
                .collect::<Vec<_>>()
                .join("; "),
        )),
    }
}

/// The newest run Leviath has for `task`, found by its metadata.
async fn find(client: &Client, task: &TaskId, timeout: Duration) -> Option<String> {
    let data = client
        .request(FIND, json!({ "filter": task_filter(task) }), timeout)
        .await
        .ok()?;
    let found: FindData = decode(data).ok()?;
    found.runs.results.into_iter().next().map(|run| run.id)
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
    run.and_then(|run| run.open_interaction)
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
            let live = self.live().await?;
            let endpoint = live.client.endpoint();
            // Subscribed before the spawn, so no frame of the new run is missed.
            let socket = match endpoint.subscriptions {
                true => open(endpoint, &request.task, self.sidecar.timings().ws)
                    .await
                    .inspect_err(|error| {
                        tracing::warn!(%error, "following the run by re-reading it instead");
                    })
                    .ok(),
                false => None,
            };
            let Spawned { run_id, warnings } = self.spawn(&live, &request).await?;
            sink(TaskEvent::Accepted {
                task: request.task.clone(),
                run_id: run_id.clone(),
            });
            for warning in warnings {
                sink(TaskEvent::Activity {
                    task: request.task.clone(),
                    detail: format!("Leviath warns: {warning}"),
                });
            }
            let watcher = Watcher::new(
                Arc::clone(&self.sidecar),
                Arc::clone(&sink),
                request.task.clone(),
                run_id.clone(),
            );
            let watcher = tokio::spawn(watcher.run(socket));
            let replaced = self
                .tasks
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .insert(request.task, Running { run_id, watcher });
            if let Some(replaced) = replaced {
                replaced.watcher.abort();
            }
            Ok(())
        })
    }

    fn follow(
        &self,
        task: TaskId,
        run_id: String,
        sink: TaskSink,
    ) -> BoxFuture<'_, Result<(), BackendError>> {
        let _ = (task, run_id, sink);
        Box::pin(async {
            Err(BackendError::Unavailable(
                "following an existing run lands in the fix pass".to_string(),
            ))
        })
    }

    fn cancel(&self, task: TaskId) -> BoxFuture<'_, Result<(), BackendError>> {
        Box::pin(async move {
            let run_id = self.run_id(&task)?;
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
            let run_id = self.run_id(&task)?;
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

    fn shutdown(&self) -> BoxFuture<'_, ()> {
        Box::pin(async move { self.stop() })
    }
}

#[cfg(test)]
mod mock_tests;

#[cfg(test)]
#[path = "lib_tests.rs"]
mod tests;
