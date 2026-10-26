//! The service's parts, assembled from constructors the composition root
//! passes in.
//!
//! `main.rs` hands [`build`] the real implementations (the `.polywright/`
//! file store, git, the lander, the settings file, the OS credential store,
//! Leviath and Meta's API); tests hand it fakes. What is decided here is the
//! wiring itself: every part works on the same project root, the project's
//! workspaces live in its own landing folder and Leviath's sidecar allows
//! exactly their folder, the reasoner shares the credentials and settings
//! the service uses, settings fall back to memory when the OS has no config
//! directory, Meta's base URL can be overridden from the environment, and
//! each project gets a stable Leviath window tag.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use polywright_backend::{AgentCatalog, Backend, CredentialProvider, Reasoner};
use polywright_core::Project;
use polywright_core::evidence::Surroundings;
use polywright_core::landing::Lander;
use polywright_core::settings::{MemorySettingsStore, SettingsStore};
use polywright_core::store::StateStore;
use polywright_core::vcs::Vcs;
use polywright_leviath::LeviathConfig;
use polywright_llm::{BASE_URL_ENV, DEFAULT_BASE_URL};
use polywright_project_agent::{PanelValidator, ServiceParts};

use crate::Env;

/// Makes the Project Agent's reasoner from the service's credentials, its
/// settings and the API's base URL.
pub type MakeReasoner<'a> =
    dyn Fn(Arc<dyn CredentialProvider>, Arc<dyn SettingsStore>, String) -> Arc<dyn Reasoner> + 'a;

/// How the composition root makes each part.
pub struct Makers<'a> {
    /// The project state store for a project root.
    pub store: &'a dyn Fn(&Path) -> Arc<dyn StateStore>,
    /// Version control for a project root.
    pub vcs: &'a dyn Fn(&Path) -> Arc<dyn Vcs>,
    /// Where every project's workspaces and landing history go (the
    /// profile's [`landing_dir`](polywright_core::profile::Profile::landing_dir)),
    /// or `None` when the system has no folder for this machine's data:
    /// then a folder in the system's temporary folder.
    pub landing_dir: Option<PathBuf>,
    /// The lander for a project root, keeping everything in the project's
    /// landing folder, the second path.
    pub lander: &'a dyn Fn(&Path, &Path) -> Arc<dyn Lander>,
    /// Where the settings file lives, or `None` when the OS has no config
    /// directory.
    pub settings_path: Option<PathBuf>,
    /// The settings store for a settings file.
    pub file_settings: &'a dyn Fn(PathBuf) -> Arc<dyn SettingsStore>,
    /// The credential provider.
    pub credentials: &'a dyn Fn() -> Arc<dyn CredentialProvider>,
    /// The specialist backend for a Leviath configuration.
    pub backend: &'a dyn Fn(LeviathConfig) -> Arc<dyn Backend>,
    /// The Project Agent's reasoner.
    pub reasoner: &'a MakeReasoner<'a>,
    /// The built-in agents.
    pub catalog: &'a dyn Fn() -> AgentCatalog,
    /// Checks a pipeui panel with its assets.
    pub validate_panel: PanelValidator,
    /// Runs pipeui panels' JS and wasm transforms.
    pub transforms: Arc<dyn pipeui_core::host::TransformRunner>,
    /// Where the Project Creator looks for evidence of how the user works.
    pub surroundings: Surroundings,
}

/// The landing folder's name in the system's temporary folder, when the
/// system has no folder for this machine's data.
pub const TEMPORARY_LANDING: &str = "polywright-landing";

/// What the log says when settings cannot be saved.
pub const NO_CONFIG_DIR: &str =
    "this system has no config directory, so settings last only until PolyWright exits";

/// The parts for a service on `project`, made with `makers`. Reads
/// [`BASE_URL_ENV`] from `env`.
pub fn build(project: Project, env: &dyn Env, makers: Makers<'_>) -> ServiceParts {
    let store = (makers.store)(&project.root);
    let vcs = (makers.vcs)(&project.root);
    let landing = makers
        .landing_dir
        .unwrap_or_else(|| std::env::temp_dir().join(TEMPORARY_LANDING));
    let landing = polywright_landing::project_dir(&landing, &project.root);
    let lander = (makers.lander)(&project.root, &landing);
    let settings = match makers.settings_path {
        Some(path) => (makers.file_settings)(path),
        None => {
            tracing::warn!("{NO_CONFIG_DIR}");
            Arc::new(MemorySettingsStore::default())
        }
    };
    let credentials = (makers.credentials)();
    let backend = (makers.backend)(LeviathConfig {
        workdir_root: polywright_landing::work_root(&landing),
        lev: None,
        window: window_tag(&project.root),
    });
    let reasoner = (makers.reasoner)(
        Arc::clone(&credentials),
        Arc::clone(&settings),
        base_url(env),
    );
    ServiceParts {
        project,
        store,
        vcs,
        lander,
        settings,
        credentials,
        backend,
        reasoner,
        catalog: (makers.catalog)(),
        validate_panel: makers.validate_panel,
        transforms: makers.transforms,
        surroundings: makers.surroundings,
        live_gpu: None,
        panel_camera: None,
        watch_poll: None,
    }
}

/// Meta's API base URL: [`BASE_URL_ENV`] when it is set and not blank,
/// otherwise [`DEFAULT_BASE_URL`].
pub fn base_url(env: &dyn Env) -> String {
    match env.var(BASE_URL_ENV) {
        Some(url) if !url.trim().is_empty() => url.trim().to_string(),
        _ => DEFAULT_BASE_URL.to_string(),
    }
}

/// A short tag for the project at `root`: eight hex digits of a 64-bit
/// FNV-1a hash of its path. The same project always gets the same tag, on
/// every run and every build.
pub fn window_tag(root: &Path) -> String {
    let path = root.to_string_lossy();
    let hash = path.bytes().fold(FNV_OFFSET, |hash, byte| {
        (hash ^ u64::from(byte)).wrapping_mul(FNV_PRIME)
    });
    format!("{:08x}", hash >> 32)
}

const FNV_OFFSET: u64 = 0xcbf2_9ce4_8422_2325;
const FNV_PRIME: u64 = 0x0100_0000_01b3;

#[cfg(test)]
#[path = "parts_tests.rs"]
mod tests;
