//! The Project Agent: PolyWright's judgment layer.
//!
//! The service owns the worker end of the UI's channel. It runs the Project
//! Agent's turns on a [`Reasoner`], executes its local tools inside the project
//! root, applies the decision policy (one-way doors always go to the user;
//! two-way doors follow the user's autonomy preference), dispatches bounded
//! tasks to specialists on a [`Backend`] in their own git worktrees, records
//! every decision in the ledger, and streams everything back as
//! [`polywright_core::worker::Event`]s. It also runs the Project Creator
//! interview, for a new product or a codebase that already exists, and the
//! workspace generation that follows it.
//!
//! # Threads
//!
//! [`run_service`] owns a multi-threaded tokio runtime and splits the
//! [`WorkerEndpoint`]. Its own thread blocks on the UI's next command and
//! forwards it to a dispatcher on tokio's blocking pool, which handles
//! commands in order; each turn loop, task and setup probe then runs as its
//! own blocking task, so a long task never stalls another command. Stopping
//! and cancelling skip the queue: the receiving thread handles them itself,
//! so a stop reaches the turn at once even while the dispatcher is busy.
//! Every thread sends its events straight to the UI through a clone of the
//! endpoint's event sender, so streamed text arrives as it is written.
//! Nothing polls but the panels' watcher, which looks at the files panels
//! show about once a second while the project is open.

use std::sync::Arc;

use polywright_backend::{AgentCatalog, Backend, CredentialProvider, Reasoner};
use polywright_core::evidence::Surroundings;
use polywright_core::landing::Lander;
use polywright_core::settings::SettingsStore;
use polywright_core::store::StateStore;
use polywright_core::vcs::Vcs;
use polywright_core::{Command, Project, Repaint, WorkerEndpoint, WorkerLink};

use crate::service::Service;

mod actions;
mod approvals;
mod bugs;
mod calls;
mod capabilities;
mod context;
mod conversation;
mod creator;
mod editor;
mod evidence;
mod fence;
mod generate;
mod kept;
mod land;
mod panel_state;
mod panel_watch;
mod panels;
mod pictures;
mod pipeline;
pub mod policy;
mod record;
mod restart;
mod resume;
mod service;
mod setup;
mod specialists;
mod task_messages;
mod task_tools;
mod tasks;
mod tools;
mod turn;

pub use bugs::{MAX_ENTRY, read_bundle};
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
    /// The project files a view document binds. The composition root passes
    /// polywright-a2ui's `files`.
    pub bound_files: BoundFiles,
    /// Where the Project Creator looks for evidence of how the user works:
    /// their home, their projects folder and their `PATH`.
    pub surroundings: Surroundings,
    /// How a task's changes land in the project, when the composition root
    /// has a landing engine. With one, a panel designer's panels land one by
    /// one as its builders finish; without, they arrive with its task.
    pub lander: Option<Arc<dyn Lander>>,
}

/// Checks an A2UI view document: `Ok` when it can be drawn, otherwise a
/// message the Project Agent can act on.
pub type ViewValidator = Arc<dyn Fn(&serde_json::Value) -> Result<(), String> + Send + Sync>;

/// The project files an A2UI view document binds with `{"file": ...}`, by
/// path relative to the project root; none for a document that does not
/// parse.
pub type BoundFiles =
    Arc<dyn Fn(&serde_json::Value) -> std::collections::BTreeSet<String> + Send + Sync>;

/// Serve `endpoint` with `parts` on the current thread until the UI drops its
/// link. Builds its own async runtime. When the link is gone it finishes the
/// commands already sent, notes the tasks still running (they keep running
/// in the backend itself, and are followed again next time), calls the
/// backend's `shutdown`, and returns.
pub fn run_service(parts: ServiceParts, endpoint: WorkerEndpoint) {
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .thread_name("polywright-agent-io")
        .build()
        .expect("the OS refused to start the Project Agent's async runtime");
    let (commands, events) = endpoint.split();
    let service = Service::new(parts, runtime.handle().clone(), events);
    let (forward, inbox) = std::sync::mpsc::channel();
    let dispatcher = Arc::clone(&service);
    let serving = runtime.spawn_blocking(move || dispatcher.serve(&inbox));
    while let Some(command) = commands.recv() {
        if urgent(&command) {
            service.handle(command);
        } else {
            // Fails only if the dispatcher panicked, which the runtime reports.
            let _ = forward.send(command);
        }
    }
    tracing::debug!("the UI closed its link; the Project Agent is shutting down");
    drop(forward);
    let _ = runtime.block_on(serving);
    service.close();
    runtime.block_on(service.backend.shutdown());
    runtime.shutdown_background();
}

/// Whether `command` must not wait behind the commands before it: a stop or
/// a cancel, which only flags running work.
fn urgent(command: &Command) -> bool {
    matches!(
        command,
        Command::StopTurn(_) | Command::Cancel(_) | Command::CancelTask(_) | Command::StopTask(_)
    )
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

#[cfg(test)]
mod tests;
