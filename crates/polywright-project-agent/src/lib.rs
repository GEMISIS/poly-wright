//! The Project Agent: PolyWright's judgment layer.
//!
//! The service owns the worker end of the UI's channel. It runs the Project
//! Agent's turns on a [`Reasoner`], executes its local tools inside the project
//! root, applies the decision policy (one-way doors always go to the user;
//! two-way doors follow the user's autonomy preference), dispatches bounded
//! tasks to specialists on a [`Backend`], each in a private workspace whose
//! changes land in the project on their own when it finishes (a conflict
//! resolver settles what does not merge), records every decision in the
//! ledger, and streams everything back as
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
use polywright_core::{Command, Project, WorkerEndpoint};

use crate::service::Service;

mod actions;
mod agent_page;
mod agents;
mod animate;
mod approvals;
mod attachments;
mod brief;
mod browse;
mod budget;
mod bugs;
mod builder_briefs;
mod calls;
mod capabilities;
mod context;
mod context_regions;
mod conversation;
mod creator;
mod declared;
mod declined;
mod deeper;
mod design_check;
mod designing;
mod editor;
mod evidence;
mod explore;
mod fallbacks;
mod fence;
mod focus;
mod gaps;
mod generate;
mod item_tools;
mod items;
mod json_error;
mod kept;
mod laid_out;
mod land;
mod live_view;
mod look_desk;
mod made;
mod media;
mod media_refusal;
mod migrate;
mod model_hint;
mod model_registry;
mod model_routing;
pub mod model_tools;
mod outputs;
mod panel_assets;
mod panel_bindings;
mod panel_blocks;
pub mod panel_check;
mod panel_doc;
mod panel_edit;
mod panel_item_editor;
mod panel_look;
mod panel_mend;
mod panel_parts;
mod panel_recipe;
mod panel_sections;
mod panel_smoke;
pub mod panel_tools;
mod panel_watch;
mod panels;
mod pictures;
mod pipeline;
mod pipeui;
pub mod policy;
mod record;
mod recover;
mod redraw;
mod refusals;
mod regions;
mod repair;
mod resolve;
mod restart;
mod resume;
mod retired;
mod routing;
mod scaffold_items;
mod selector;
mod self_check;
mod service;
mod setup;
mod setup_summary;
mod shell_command;
mod slice;
mod slice_build;
mod slice_wait;
mod specialists;
mod starting;
mod task_bug;
mod task_messages;
mod task_report;
mod task_tools;
mod tasks;
mod tools;
mod turn;
mod verdict;
mod version_tools;
mod versions;

pub use bugs::{MAX_ENTRY, read_bundle};
pub use look_desk::LOOK_WAIT;
pub use panel_look::{MAX_SHOT_HEIGHT, PanelCamera, ProjectFiles, SHOT_SIZE};
pub use panel_smoke::{PanelStates, panel_states, project_panel_states};
pub use pipeui::{LiveGpu, Textures};
pub use turn::MAX_TOOL_ROUNDS;

/// Everything the service runs on.
pub struct ServiceParts {
    /// The project the window is open on.
    pub project: Project,
    /// The project's `.polywright/` state.
    pub store: Arc<dyn StateStore>,
    /// The project's git repository, used only as the user asks.
    pub vcs: Arc<dyn Vcs>,
    /// Where tasks work and how their changes land.
    pub lander: Arc<dyn Lander>,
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
    /// Checks a pipeui panel document with its assets, returning everything
    /// wrong with it. The composition root passes `pipeui_core::check` over
    /// PolyWright's catalog with the wasm transform runner, so a check also
    /// runs the panel's inline transform tests in the sandbox.
    pub validate_panel: PanelValidator,
    /// Where the Project Creator looks for evidence of how the user works:
    /// their home, their projects folder and their `PATH`.
    pub surroundings: Surroundings,
    /// Runs pipeui panels' JS and wasm transforms. The composition root
    /// passes pipeui-wasm's runner; tests pass pipeui-core's fakes.
    pub transforms: Arc<dyn pipeui_core::host::TransformRunner>,
    /// The window's GPU, for live app views' GPU profiles; `None` (a
    /// window that renders without wgpu, or none) leaves them the `file`
    /// profile.
    pub live_gpu: Option<LiveGpu>,
    /// Draws built panels off screen for their visual check and preview;
    /// `None` skips both.
    pub panel_camera: Option<Arc<dyn PanelCamera>>,
    /// How often pipeui's watch looks at the panels' files itself, instead
    /// of hearing from the OS; `None` (the app) hears from the OS, polling
    /// only where it can't. Tests poll: the OS's notifications are best
    /// effort, and a busy machine's (macOS's `fseventsd` behind a full test
    /// suite) can arrive tens of seconds late.
    pub watch_poll: Option<std::time::Duration>,
}

/// Checks a pipeui panel document, reading its assets (transform sources,
/// web pages, schema files) through the reader: a report with no errors
/// when it can run, otherwise diagnostics the Project Agent can act on.
pub type PanelValidator = Arc<
    dyn Fn(&serde_json::Value, &dyn pipeui_core::host::AssetReader) -> pipeui_core::Report
        + Send
        + Sync,
>;

/// What the Project Agent's async runtime calls its threads, the workers and
/// the blocking pool's alike. Tokio runs each task and blocking job behind a
/// catch of its own, so a panic on one of these threads fails just that
/// one: the crash recorder reports it as contained.
pub const IO_THREAD: &str = "polywright-agent-io";

/// Serve `endpoint` with `parts` on the current thread until the UI drops its
/// link. Builds its own async runtime. When the link is gone it finishes the
/// commands already sent, notes the tasks still running (they keep running
/// in the backend itself, and are followed again next time), calls the
/// backend's `shutdown`, and returns.
pub fn run_service(parts: ServiceParts, endpoint: WorkerEndpoint) {
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .thread_name(IO_THREAD)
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
            // Never fails: the dispatcher contains a panic in any one
            // command (`Service::handle`), so it ends only once `forward`
            // is dropped below.
            let _ = forward.send(command);
        }
    }
    tracing::debug!("the UI closed its link; the Project Agent is shutting down");
    drop(forward);
    // The dispatcher's own panics are contained, so it ends by itself; the
    // only error left is the runtime cancelling it, which ends it as well.
    let _ = runtime.block_on(serving);
    service.close();
    runtime.block_on(service.backend.shutdown());
    runtime.shutdown_background();
}

/// Whether `command` must not wait behind the commands before it: a stop or
/// a cancel, which only flags running work, or a pipeui panel's command,
/// which only hands the driver a message (a click must answer at once).
fn urgent(command: &Command) -> bool {
    matches!(
        command,
        Command::StopTurn(_)
            | Command::Cancel(_)
            | Command::CancelTask(_)
            | Command::StopTask(_)
            | Command::Pipe(_)
    )
}

#[cfg(test)]
mod tests;
