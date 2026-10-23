use std::cell::RefCell;
use std::collections::BTreeMap;
use std::io;
use std::path::Path;

use polywright_backend::fake::{FakeBackend, FakeCredentials, FakeLander, ScriptedReasoner};
use polywright_backend::{AgentDefinition, BackendStatus, CredentialProvider};
use polywright_core::Secret;
use polywright_core::settings::{CredentialSource, UserSettings};
use polywright_core::store::MemoryStateStore;
use polywright_core::task::ChangedFile;
use polywright_core::vcs::VcsError;
use polywright_testkit::tracing_guard;

use super::*;

/// An environment holding only the variables given.
struct Vars(BTreeMap<&'static str, &'static str>);

impl Env for Vars {
    fn current_dir(&self) -> io::Result<PathBuf> {
        Err(io::Error::other("not used"))
    }

    fn var(&self, key: &str) -> Option<String> {
        self.0.get(key).map(|value| (*value).to_string())
    }

    fn names(&self) -> Vec<String> {
        self.0.keys().map(|key| (*key).to_string()).collect()
    }
}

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
        specialists: Vec::new(),
        agent_creator: specialist("agent-creator"),
        provider_scout: specialist("provider-scout"),
        bug_filer: specialist("bug-filer"),
        conflict_resolver: specialist("conflict_resolver"),
        panel_builder: specialist("panel_builder"),
        project_explorer: specialist("project-explorer"),
        slice_planner: specialist("slice-planner"),
        job_deriver: specialist("job-deriver"),
    }
}

fn specialist(id: &str) -> polywright_backend::SpecialistDefinition {
    polywright_backend::SpecialistDefinition {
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
    base_urls: Vec<String>,
    /// Whether the reasoner got the very credentials and settings the
    /// service holds, read back through them.
    reasoner_settings: Vec<UserSettings>,
}

/// Build with recording makers, and return the parts and the calls.
fn build_with(env: &dyn Env, settings_path: Option<PathBuf>) -> (ServiceParts, Calls) {
    build_landing(env, settings_path, Some(PathBuf::from("/data/landing")))
}

/// [`build_with`], keeping landings in `landing_dir`.
fn build_landing(
    env: &dyn Env,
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
    let reasoner = |creds: Arc<dyn CredentialProvider>,
                    settings: Arc<dyn SettingsStore>,
                    url: String|
     -> Arc<dyn Reasoner> {
        let mut calls = calls.borrow_mut();
        calls.base_urls.push(url);
        calls.reasoner_settings.push(settings.load().unwrap());
        assert!(creds.key(CredentialSource::Leviath).is_ok());
        Arc::new(ScriptedReasoner::new(Vec::new()))
    };
    let validate: PanelValidator = Arc::new(|_, _| {
        let mut report = pipeui_core::Report::new();
        report.error(pipeui_core::Diagnostic::new(
            pipeui_core::Code::Json,
            "",
            "checked by the test validator",
        ));
        report
    });
    let parts = build(
        project(),
        env,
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
            validate_panel: validate,
            transforms: Arc::new(pipeui_wasm::WasmRunner::new(Default::default())),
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
    let env = Vars(BTreeMap::from([(BASE_URL_ENV, " http://127.0.0.1:9/v1 ")]));
    let path = PathBuf::from("/config/dev.polywright.app/settings.toml");
    let (parts, calls) = build_with(&env, Some(path.clone()));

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
    assert_eq!(calls.base_urls, ["http://127.0.0.1:9/v1"]);
    assert_eq!(calls.reasoner_settings[0].model, "from-the-file");
    assert_eq!(parts.catalog, catalog());
    let assets = pipeui_core::recipes::get("json-table").unwrap().reader();
    let report = (parts.validate_panel)(&serde_json::json!({}), &assets);
    assert_eq!(report.errors[0].message, "checked by the test validator");
    assert!(parts.credentials.key(CredentialSource::Leviath).is_ok());
    assert!(!parts.vcs.is_repo());
    assert!(!parts.store.exists());
}

#[test]
fn without_a_data_folder_workspaces_go_in_the_temporary_folder() {
    let (_parts, calls) = build_landing(&Vars(BTreeMap::new()), None, None);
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
    let (parts, calls) = build_with(&Vars(BTreeMap::new()), None);
    assert!(calls.settings_files.is_empty());
    assert_eq!(parts.settings.load().unwrap(), UserSettings::default());
    assert_eq!(calls.reasoner_settings, [UserSettings::default()]);
    assert_eq!(calls.base_urls, [DEFAULT_BASE_URL]);
}

#[test]
fn a_blank_base_url_is_the_default() {
    assert_eq!(base_url(&Vars(BTreeMap::new())), DEFAULT_BASE_URL);
    assert_eq!(
        base_url(&Vars(BTreeMap::from([(BASE_URL_ENV, "  ")]))),
        DEFAULT_BASE_URL
    );
    assert_eq!(
        base_url(&Vars(BTreeMap::from([(
            BASE_URL_ENV,
            "https://example.test/v1"
        )]))),
        "https://example.test/v1"
    );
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
    assert!(Vars(BTreeMap::new()).current_dir().is_err());
}

/// The item recipes' scripts pass their inline tests in the real sandbox,
/// as the panel check the composition root builds runs them.
#[test]
fn every_item_recipe_passes_its_transform_tests_in_the_sandbox() {
    let runner = pipeui_wasm::WasmRunner::new(Default::default());
    let catalog = polywright_core::pipe_catalog::catalog();
    for recipe in polywright_core::pipe_recipes::ITEM_RECIPES
        .iter()
        .chain(polywright_core::pipe_recipes::CODE_RECIPES)
    {
        let report = pipeui_core::check(
            &recipe.document(),
            &catalog,
            &recipe.reader(),
            Some(&runner),
        );
        assert!(
            report.is_ok() && report.warnings.is_empty(),
            "{}:\n{report}",
            recipe.name
        );
    }
}
