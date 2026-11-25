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
mod agent_blueprints;
mod agent_convert;
mod agent_design;
mod agent_page;
mod agents;
mod animate;
mod answered;
mod apply_buttons;
mod approvals;
mod arrangements;
mod attachments;
mod backend_problem;
mod bare_names;
pub mod blocks;
mod brief;
mod browse;
mod budget;
mod bugs;
mod calls;
mod capabilities;
mod chains;
mod code_reads;
mod code_rules;
mod command_runs;
mod context;
pub mod context_mcp;
mod context_regions;
mod conversation;
mod copied;
mod copies;
mod creator;
mod data_parts;
mod decide;
mod declared;
mod declined;
mod deeper;
mod design_check;
mod designer;
mod designer_route;
mod designing;
mod edit_panel;
mod editor;
mod evidence;
mod explore;
mod fallbacks;
mod feed;
mod fence;
mod first_step;
mod focus;
mod generate;
pub mod hookup;
mod inputs;
mod installed;
mod item_tools;
mod item_writer;
mod items;
mod job_graph;
mod json_error;
mod key_color;
mod kind_tools;
mod known_agents;
mod laid_out;
mod land;
mod launch_allow;
mod ledger;
mod leviath_agents;
mod limit_reports;
mod limit_scout;
mod limits;
mod live_gpu;
mod live_view;
mod look_desk;
mod made;
mod made_desk;
mod media;
mod media_edit;
mod media_refusal;
mod mend;
mod migrate;
mod model_design;
mod model_hint;
mod model_registry;
mod model_routing;
pub mod model_tools;
mod no_media;
mod outputs;
mod own_blueprint;
mod own_calls;
mod own_model;
mod panel_build;
mod panel_files;
mod panel_host;
mod panel_look;
mod panel_made;
mod panel_moves;
mod panels;
mod pass_over;
mod pictures;
mod pieces;
mod place;
mod planning;
pub mod policy;
mod prereqs;
mod provider_setup;
mod readers;
mod record;
mod references;
mod refusals;
mod regions;
mod repair;
mod reports;
mod resolve;
mod restart;
mod resume;
mod retired;
mod retired_panels;
mod reviews;
mod roles_first;
mod roots;
mod routing;
mod run;
mod run_docs;
mod scaffold_wait;
mod scene_media;
mod seed_commands;
mod segments;
mod selector;
mod self_check;
mod service;
mod setup;
mod setup_agents;
mod setup_flow;
mod setup_pause;
mod setup_spend;
mod setup_summary;
mod sheet_look;
mod shell_command;
mod slice_dispatch;
mod spec_first;
mod spec_fixes;
mod specialists;
mod start_buttons;
mod starting;
mod task_bug;
mod task_messages;
mod task_news;
mod task_report;
mod task_tools;
mod tasks;
mod timeline;
mod tools;
mod tuning;
mod turn;
mod unmade;
mod version_tools;
mod versions;
mod video_frames;
mod waiting;

pub use arrangements::{arrange_model, arranged_panel};
pub use bugs::{MAX_ENTRY, read_bundle};
pub use live_gpu::{LiveGpu, Textures};
pub use look_desk::LOOK_WAIT;
pub use panel_host::snapshot as model_snapshot;
pub use panel_look::{
    Measured, PanelCamera, SHOT_MOST_HEIGHT, SHOT_SIZE, Scene, Shot, Slices, page_height,
    screens_of,
};
pub use scene_media::{NoMedia, SceneMedia, StoreMedia};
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
    /// Where the Project Creator looks for evidence of how the user works:
    /// their home, their projects folder and their `PATH`.
    pub surroundings: Surroundings,
    /// Draws written panels off screen for their visual check and preview;
    /// `None` skips both.
    pub panel_camera: Option<Arc<dyn PanelCamera>>,
    /// How often the panels' watch looks at the panels' files itself, instead
    /// of hearing from the OS; `None` (the app) hears from the OS, polling
    /// only where it can't. Tests poll: the OS's notifications are best
    /// effort, and a busy machine's (macOS's `fseventsd` behind a full test
    /// suite) can arrive tens of seconds late.
    pub watch_poll: Option<std::time::Duration>,
}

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
/// a cancel, which only flags running work, or a panel's request,
/// which only hands work to the panel host (a click must answer at once).
fn urgent(command: &Command) -> bool {
    matches!(
        command,
        Command::StopTurn(_)
            | Command::Cancel(_)
            | Command::CancelTask(_)
            | Command::StopTask(_)
            | Command::Panel(_)
    )
}

#[cfg(test)]
mod tests;
