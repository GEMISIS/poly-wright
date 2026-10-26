use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use polywright_backend::fake::{
    FakeBackend, FakeBackendCall, FakeCredentials, FakeLander, ScriptedReasoner,
};
use polywright_backend::{AgentCatalog, AgentDefinition, BackendStatus};
use polywright_core::settings::MemorySettingsStore;
use polywright_core::store::MemoryStateStore;
use polywright_core::vcs::GitVcs;
use polywright_core::{Command, Project};
use polywright_testkit::{TempProject, tracing_guard, wait_until, with_silenced_panics};

use super::*;

fn no_repaint() -> Repaint {
    Arc::new(|| {})
}

/// Long enough never to be reached by a service that does finish.
const PATIENT: Duration = Duration::from_secs(30);

#[test]
fn a_service_finishes_once_its_link_is_gone() {
    let threads = ServiceThreads::default();
    let finished = Arc::new(AtomicBool::new(false));
    let flag = Arc::clone(&finished);
    let link = threads.spawn_with(
        Box::new(move |endpoint| {
            while endpoint.recv().is_some() {}
            flag.store(true, Ordering::SeqCst);
        }),
        no_repaint(),
    );
    assert!(link.send(Command::LoadSetup));
    drop(link);
    assert_eq!(threads.join(PATIENT), 0);
    assert!(
        finished.load(Ordering::SeqCst),
        "join waited for the thread"
    );
}

#[test]
fn a_service_that_hangs_is_given_up_on_after_the_timeout() {
    let _trace = tracing_guard();
    let threads = ServiceThreads::default();
    let (release, hold) = mpsc::channel::<()>();
    let link = threads.spawn_with(
        Box::new(move |_endpoint| {
            let _ = hold.recv();
        }),
        no_repaint(),
    );
    drop(link);
    let started = Instant::now();
    assert_eq!(threads.join(Duration::from_millis(20)), 1);
    assert!(started.elapsed() >= Duration::from_millis(20));
    // The threads joined are forgotten, so a second join has none to wait on.
    assert_eq!(threads.join(PATIENT), 0);
    drop(release);
}

#[test]
fn a_service_that_panics_counts_as_finished() {
    let threads = ServiceThreads::default();
    with_silenced_panics(|| {
        let _link = threads.spawn_with(
            Box::new(|_endpoint| panic!("the service failed")),
            no_repaint(),
        );
        assert_eq!(threads.join(PATIENT), 0);
    });
}

#[test]
fn every_service_shares_one_deadline() {
    let threads = ServiceThreads::default();
    let first = threads.spawn_with(Box::new(|_endpoint| {}), no_repaint());
    let second = threads.spawn_with(Box::new(|_endpoint| {}), no_repaint());
    drop((first, second));
    assert_eq!(threads.join(PATIENT), 0);
}

fn agent(id: &str) -> AgentDefinition {
    AgentDefinition {
        id: id.to_string(),
        name: id.to_string(),
        instructions: String::new(),
        tools: Vec::new(),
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

#[test]
fn the_project_agent_shuts_its_backend_down_before_join_returns() {
    let temp = TempProject::named("demo");
    let project = Project::open(temp.path()).unwrap();
    let backend = Arc::new(FakeBackend::new(
        BackendStatus::Ready {
            version: "lev 0.6.4".to_string(),
        },
        Vec::new(),
    ));
    let parts = ServiceParts {
        store: Arc::new(MemoryStateStore::default()),
        vcs: Arc::new(GitVcs::new(&project.root)),
        lander: Arc::new(FakeLander::new(&temp.path().join("landing"))),
        settings: Arc::new(MemorySettingsStore::default()),
        credentials: Arc::new(FakeCredentials::new(None)),
        backend: Arc::clone(&backend) as Arc<dyn polywright_backend::Backend>,
        reasoner: Arc::new(ScriptedReasoner::new(Vec::new())),
        catalog: AgentCatalog {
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
        },
        validate_panel: Arc::new(|_, _| pipeui_core::Report::new()),
        transforms: Arc::new(pipeui_wasm::WasmRunner::new(Default::default())),
        surroundings: Default::default(),
        live_gpu: None,
        panel_camera: None,
        watch_poll: None,
        project,
    };
    let threads = ServiceThreads::default();
    let link = threads.spawn(parts, no_repaint());
    assert!(link.send(Command::LoadSetup));
    // LoadSetup reports at once, then probes the backend on a job of its
    // own and reports again; its last word is Integrations. Waiting for
    // only the first report let the probe's calls land after Shutdown.
    let mut finished = false;
    wait_until("LoadSetup's last report", &mut || {
        finished |= link
            .drain()
            .iter()
            .any(|event| format!("{event:?}").starts_with("Integrations"));
        finished
    });
    drop(link);
    assert_eq!(threads.join(PATIENT), 0);
    assert_eq!(backend.calls().last(), Some(&FakeBackendCall::Shutdown));
}

struct NoPicker;

impl crate::launcher::FolderPicker for NoPicker {
    fn pick_folder(&self, _title: &str, _start: &std::path::Path) -> Option<std::path::PathBuf> {
        None
    }
}

struct NoSpawner;

impl crate::launcher::Spawner for NoSpawner {
    fn spawn(
        &self,
        _program: &std::ffi::OsStr,
        _args: &[std::ffi::OsString],
    ) -> std::io::Result<()> {
        Ok(())
    }
}

#[test]
fn the_launcher_answers_on_its_own_thread_and_is_joined_with_the_rest() {
    let parts = LauncherParts {
        recents: Arc::new(polywright_core::recents::MemoryRecentsStore::default()),
        settings: Arc::new(MemorySettingsStore::default()),
        picker: Arc::new(NoPicker),
        spawner: Arc::new(NoSpawner),
        exe: std::path::PathBuf::from("polywright"),
        os: "linux",
        now: std::time::SystemTime::now,
        credentials: Arc::new(polywright_backend::fake::FakeCredentials::new(None)),
        task_runner: Arc::new(|| polywright_core::setup::BackendStatus::Unknown),
        share_key: Arc::new(|_key: &polywright_core::Secret| {
            Ok(polywright_core::setup::ProviderPreference::Unknown)
        }),
        meta_preference: Arc::new(|| polywright_core::setup::ProviderPreference::Unknown),
        prefer_meta: Arc::new(|| Ok(polywright_core::setup::ProviderPreference::Unknown)),
        profile: polywright_core::profile::Profile::real(Default::default()),
        report: crate::report::tests::idle(),
    };
    let threads = ServiceThreads::default();
    let link = threads.spawn_launcher(parts, no_repaint());
    assert!(link.send(polywright_core::LauncherCommand::LoadRecents));
    assert!(link.send(polywright_core::LauncherCommand::CheckTaskRunner));
    let mut got = Vec::new();
    wait_until(
        "the recents, the defaults and the user's setup",
        &mut || {
            got.extend(link.drain());
            got.len() == 3
        },
    );
    drop(link);
    assert_eq!(threads.join(PATIENT), 0);
}
