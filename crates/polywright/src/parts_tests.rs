use std::cell::RefCell;
use std::path::Path;

use polywright_backend::fake::{FakeBackend, FakeCredentials, FakeLander, ScriptedReasoner};
use polywright_backend::{AgentDefinition, BackendStatus, CredentialProvider};
use polywright_core::Secret;
use polywright_core::settings::UserSettings;
use polywright_core::store::MemoryStateStore;
use polywright_core::task::ChangedFile;
use polywright_core::vcs::VcsError;
use polywright_testkit::tracing_guard;

use super::*;

/// Version control that is never asked anything here.
struct NoVcs;

impl Vcs for NoVcs {
    fn is_repo(&self) -> bool {
        false
    }
    fn init(&self) -> Result<(), VcsError> {
        Err(VcsError::NotARepository)
    }
    fn enclosing_repo(&self) -> Option<PathBuf> {
        None
    }
    fn commit_paths(&self, _paths: &[String], _message: &str) -> Result<bool, VcsError> {
        Err(VcsError::NotARepository)
    }
    fn changed_files(
        &self,
        _base: Option<&str>,
        _branch: &str,
    ) -> Result<Vec<ChangedFile>, VcsError> {
        Err(VcsError::NotARepository)
    }
    fn show(&self, _rev: &str, _path: &str) -> Result<Option<Vec<u8>>, VcsError> {
        Err(VcsError::NotARepository)
    }
    fn remove_worktree(&self, _worktree: &Path) -> Result<(), VcsError> {
        Err(VcsError::NotARepository)
    }
}

fn agent(id: &str) -> AgentDefinition {
    AgentDefinition {
        id: id.to_string(),
        name: id.to_string(),
        instructions: String::new(),
        tools: Vec::new(),
    }
}

fn catalog() -> AgentCatalog {
    AgentCatalog {
        project_agent: agent("project-agent"),
        project_creator: agent("project-creator"),
        existing_project_creator: agent("project-creator"),
        panel_proposer: agent("panel-proposer"),
        specialists: Vec::new(),
        agent_creator: specialist("agent-creator"),
        provider_scout: specialist("provider-scout"),
        limit_scout: specialist("limit-scout"),
        bug_filer: specialist("bug-filer"),
        conflict_resolver: specialist("conflict_resolver"),
        project_explorer: specialist("project-explorer"),
        job_deriver: specialist("job-deriver"),
        model_designer: specialist("model-designer"),
        panel_builder: specialist("panel-builder"),
        agent_maker: specialist("agent-maker"),
        legacy_panels: true,
    }
}

fn specialist(id: &str) -> polywright_backend::SpecialistDefinition {
    polywright_backend::SpecialistDefinition {
        roles: Vec::new(),
        id: id.to_string(),
        name: id.to_string(),
        description: String::new(),
        read_only: true,
        graph: serde_json::Value::Null,
    }
}

fn project() -> Project {
    Project {
        root: PathBuf::from("/work/todo-web"),
        name: "todo-web".to_string(),
    }
}

/// What the makers were called with.
#[derive(Default)]
struct Calls {
    roots: Vec<PathBuf>,
    /// Each lander's project root and landing folder.
    landers: Vec<(PathBuf, PathBuf)>,
    settings_files: Vec<PathBuf>,
    backends: Vec<LeviathConfig>,
    /// How often the reasoner was made, each time from the very credentials
    /// the service holds.
    reasoners: usize,
}

/// Build with recording makers, and return the parts and the calls.
fn build_with(settings_path: Option<PathBuf>) -> (ServiceParts, Calls) {
    build_landing(settings_path, Some(PathBuf::from("/data/landing")))
}

/// [`build_with`], keeping landings in `landing_dir`.
fn build_landing(
    settings_path: Option<PathBuf>,
    landing_dir: Option<PathBuf>,
) -> (ServiceParts, Calls) {
    let calls = RefCell::new(Calls::default());
    let credentials: Arc<dyn CredentialProvider> =
        Arc::new(FakeCredentials::new(Some(Secret::new("k".to_string()))));
    let file_settings: Arc<dyn SettingsStore> = Arc::new(MemorySettingsStore::with(UserSettings {
        model: "from-the-file".to_string(),
        ..UserSettings::default()
    }));
    let store = |root: &Path| -> Arc<dyn StateStore> {
        calls.borrow_mut().roots.push(root.to_path_buf());
        Arc::new(MemoryStateStore::default())
    };
    let vcs = |root: &Path| -> Arc<dyn Vcs> {
        calls.borrow_mut().roots.push(root.to_path_buf());
        Arc::new(NoVcs)
    };
    let lander = |root: &Path, dir: &Path| -> Arc<dyn Lander> {
        calls
            .borrow_mut()
            .landers
            .push((root.to_path_buf(), dir.to_path_buf()));
        Arc::new(FakeLander::new(dir))
    };
    let from_file = |path: PathBuf| -> Arc<dyn SettingsStore> {
        calls.borrow_mut().settings_files.push(path);
        Arc::clone(&file_settings)
    };
    let make_credentials = || Arc::clone(&credentials);
    let backend = |config: LeviathConfig| -> Arc<dyn Backend> {
        calls.borrow_mut().backends.push(config);
        Arc::new(FakeBackend::new(BackendStatus::Unknown, Vec::new()))
    };
    let reasoner = |creds: Arc<dyn CredentialProvider>| -> Arc<dyn Reasoner> {
        let mut calls = calls.borrow_mut();
        calls.reasoners += 1;
        assert!(creds.provider_key("openrouter").is_ok());
        Arc::new(ScriptedReasoner::new(Vec::new()))
    };
    let parts = build(
        project(),
        Makers {
            store: &store,
            vcs: &vcs,
            landing_dir,
            lander: &lander,
            settings_path,
            file_settings: &from_file,
            credentials: &make_credentials,
            backend: &backend,
            reasoner: &reasoner,
            catalog: &catalog,
            surroundings: polywright_core::evidence::Surroundings {
                projects: PathBuf::from("/Users/sam/Projects"),
                ..Default::default()
            },
        },
    );
    (parts, calls.into_inner())
}

#[test]
fn every_part_is_made_for_the_project_root() {
    let path = PathBuf::from("/config/dev.polywright.app/settings.toml");
    let (parts, calls) = build_with(Some(path.clone()));

    assert_eq!(
        parts.surroundings.projects,
        PathBuf::from("/Users/sam/Projects")
    );
    assert_eq!(parts.project, project());
    assert_eq!(calls.roots, [project().root, project().root]);
    assert_eq!(calls.settings_files, [path]);
    assert_eq!(parts.settings.load().unwrap().model, "from-the-file");
    let landing = polywright_landing::project_dir(Path::new("/data/landing"), &project().root);
    assert!(
        landing.starts_with("/data/landing"),
        "{}",
        landing.display()
    );
    assert_eq!(calls.landers, [(project().root, landing.clone())]);
    assert_eq!(
        calls.backends,
        [LeviathConfig {
            workdir_root: landing.join("work"),
            lev: None,
            window: "68ba559e".to_string(),
        }]
    );
    assert!(
        parts
            .lander
            .find(&polywright_core::TaskId("t".to_string()))
            .is_none()
    );
    assert_eq!(calls.reasoners, 1);
    assert_eq!(parts.catalog, catalog());
    assert!(parts.credentials.provider_key("openrouter").is_ok());
    assert!(!parts.vcs.is_repo());
    assert!(!parts.store.exists());
}

#[test]
fn without_a_data_folder_workspaces_go_in_the_temporary_folder() {
    let (_parts, calls) = build_landing(None, None);
    let temporary = std::env::temp_dir().join(TEMPORARY_LANDING);
    let (root, landing) = &calls.landers[0];
    assert_eq!(root, &project().root);
    assert!(landing.starts_with(&temporary), "{}", landing.display());
    assert!(
        !landing.starts_with(&project().root),
        "never in the project"
    );
}

#[test]
fn without_a_config_dir_settings_live_in_memory() {
    let _trace = tracing_guard();
    let (parts, calls) = build_with(None);
    assert!(calls.settings_files.is_empty());
    assert_eq!(parts.settings.load().unwrap(), UserSettings::default());
    assert_eq!(calls.reasoners, 1);
}

#[test]
fn the_window_tag_is_short_stable_and_per_project() {
    assert_eq!(window_tag(Path::new("/work/todo-web")), "68ba559e");
    assert_eq!(window_tag(Path::new("/work/other")), "c85ceb53");
    let tag = window_tag(Path::new(""));
    assert_eq!(tag.len(), 8);
    assert!(tag.chars().all(|c| c.is_ascii_hexdigit()), "{tag}");
}

#[test]
fn the_test_doubles_answer_as_documented() {
    let vcs = NoVcs;
    let here = Path::new(".");
    assert!(vcs.init().is_err());
    assert!(vcs.commit_paths(&[], "m").is_err());
    assert!(vcs.enclosing_repo().is_none());
    assert!(vcs.changed_files(None, "b").is_err());
    assert!(vcs.show("base", "b").is_err());
    assert!(vcs.remove_worktree(here).is_err());
}
