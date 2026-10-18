//! The Project Agent: PolyWright's judgment layer.
//!
//! The service owns the worker end of the UI's channel. It runs the Project
//! Agent's turns on a [`Reasoner`], executes its local tools inside the project
//! root, applies the decision policy (one-way doors always go to the user;
//! two-way doors follow the user's autonomy preference), dispatches bounded
//! tasks to specialists on a [`Backend`] in their own git worktrees, records
//! every decision in the ledger, and streams everything back as
//! [`polywright_core::worker::Event`]s. It also runs the Project Creator
//! interview for new projects.
//!
//! # Threads
//!
//! [`run_service`] owns a multi-threaded tokio runtime. Its own thread is the
//! pump, the only owner of the [`WorkerEndpoint`]: the endpoint cannot be
//! shared between threads, so the pump both forwards the service's events to
//! the UI and reads the UI's commands. While nothing is running it blocks on
//! the next command; while work is in flight it waits for events and checks
//! for commands between them, so streamed text reaches the UI as it arrives.
//! Commands go to a dispatcher on tokio's blocking pool, which handles them
//! in order; each turn loop, task and setup probe then runs as its own
//! blocking task, so a long task never stalls another command.

use std::sync::Arc;
use std::sync::mpsc::{Receiver, Sender};
use std::time::Duration;

use polywright_backend::{AgentCatalog, Backend, CredentialProvider, Reasoner};
use polywright_core::settings::SettingsStore;
use polywright_core::store::StateStore;
use polywright_core::vcs::Vcs;
use polywright_core::{Command, Event, Project, Repaint, WorkerEndpoint, WorkerLink};

use crate::service::{BusyGuard, Service};

mod calls;
mod context;
mod conversation;
mod creator;
pub mod policy;
mod service;
mod tasks;
mod tools;
mod turn;

pub use turn::MAX_TOOL_ROUNDS;

/// Everything the service runs on.
pub struct ServiceParts {
    /// The project the window is open on.
    pub project: Project,
    /// The project's `.polywright/` state.
    pub store: Arc<dyn StateStore>,
    /// The project's git repository.
    pub vcs: Arc<dyn Vcs>,
    /// The user's settings.
    pub settings: Arc<dyn SettingsStore>,
    /// The model API key.
    pub credentials: Arc<dyn CredentialProvider>,
    /// Where specialist tasks run.
    pub backend: Arc<dyn Backend>,
    /// Where the Project Agent's turns run.
    pub reasoner: Arc<dyn Reasoner>,
    /// The built-in agents.
    pub catalog: AgentCatalog,
    /// Checks a proposed view's A2UI document, returning what is wrong with it.
    /// The composition root passes polywright-a2ui's parser.
    pub validate_view: ViewValidator,
}

/// Checks an A2UI view document: `Ok` when it can be drawn, otherwise a
/// message the Project Agent can act on.
pub type ViewValidator = Arc<dyn Fn(&serde_json::Value) -> Result<(), String> + Send + Sync>;

/// How long the pump waits for an event, while work is in flight, before it
/// checks for a new command.
const POLL: Duration = Duration::from_millis(10);

/// Serve `endpoint` with `parts` on the current thread until the UI drops its
/// link. Builds its own async runtime. When the link is gone it calls the
/// backend's `shutdown` (tasks keep running in the backend itself) and
/// returns.
pub fn run_service(parts: ServiceParts, endpoint: WorkerEndpoint) {
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .thread_name("polywright-agent-io")
        .build()
        .expect("the OS refused to start the Project Agent's async runtime");
    let (events, outbox) = std::sync::mpsc::channel();
    let service = Service::new(parts, runtime.handle().clone(), events);
    let (commands, inbox) = std::sync::mpsc::channel();
    let dispatcher = Arc::clone(&service);
    runtime.spawn_blocking(move || dispatcher.serve(&inbox));
    pump(&service, &endpoint, &outbox, &commands);
    tracing::debug!("the UI closed its link; the Project Agent is shutting down");
    drop(commands);
    runtime.block_on(service.backend.shutdown());
    runtime.shutdown_background();
}

/// Start the service on its own named thread and return the UI's link.
pub fn spawn_service(parts: ServiceParts, repaint: Repaint) -> WorkerLink {
    let (link, endpoint) = polywright_core::channel(repaint);
    std::thread::Builder::new()
        .name("polywright-agent".to_string())
        .spawn(move || run_service(parts, endpoint))
        .expect("the OS refused to start the Project Agent's thread");
    link
}

/// Forward events to the UI and commands to the dispatcher until the UI's
/// link is gone.
fn pump(
    service: &Service,
    endpoint: &WorkerEndpoint,
    outbox: &Receiver<Event>,
    commands: &Sender<(Command, BusyGuard)>,
) {
    loop {
        // Read before draining: work that finishes after this read sends its
        // last event first, so nothing is left behind when the pump blocks.
        let busy = service.is_busy();
        let waited = if busy {
            outbox.recv_timeout(POLL).ok()
        } else {
            None
        };
        for event in waited.into_iter().chain(outbox.try_iter()) {
            if !endpoint.emit(event) {
                return;
            }
        }
        let command = if busy {
            match endpoint.try_recv() {
                Some(command) => command,
                None => continue,
            }
        } else {
            match endpoint.recv() {
                Some(command) => command,
                None => return,
            }
        };
        let guard = service.busy_guard();
        let _ = commands.send((command, guard));
    }
}

#[cfg(test)]
mod tests;
