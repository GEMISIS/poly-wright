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

use std::sync::Arc;

use polywright_backend::{AgentCatalog, Backend, CredentialProvider, Reasoner};
use polywright_core::settings::SettingsStore;
use polywright_core::store::StateStore;
use polywright_core::vcs::Vcs;
use polywright_core::{Project, Repaint, WorkerEndpoint, WorkerLink};

pub mod policy;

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

/// Serve `endpoint` with `parts` on the current thread until the UI drops its
/// link. Builds its own async runtime.
pub fn run_service(parts: ServiceParts, endpoint: WorkerEndpoint) {
    let _ = (parts, endpoint);
    unimplemented!("work package E implements the service")
}

/// Start the service on its own named thread and return the UI's link.
pub fn spawn_service(parts: ServiceParts, repaint: Repaint) -> WorkerLink {
    let _ = (parts, repaint);
    unimplemented!("work package E implements the service")
}
