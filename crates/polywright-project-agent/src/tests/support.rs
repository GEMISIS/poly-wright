//! Fakes for every seam, a hand-built catalog, and harnesses that drive the
//! service: [`Harness`] end to end through the UI channel, [`Unit`] by calling
//! the service directly.

use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;

use panel_spec::path::ProjectPath;
use polywright_backend::fake::{
    FakeBackend, FakeBackendCall, FakeCredentials, FakeLander, FakeTaskScript, OUT_OF_TURNS,
};
use polywright_backend::{
    AgentCatalog, AgentDefinition, Backend, BackendError, BoxFuture, CredentialError,
    CredentialProvider, InteractionAnswer, McpServer, MimeRows, Parameters, Providers, Reasoner,
    ReasonerError, SpecialistDefinition, StageTime, StopReason, TaskRequest, TaskSink, ToolSpec,
    TurnEvent, TurnFailure, TurnItem, TurnOutcome, TurnRequest, TurnSink, Usage, WorkerOutput,
};
use polywright_context::bound::reads::CodeReads;
use polywright_core::capability::{ConnectHow, ConnectOutcome, ModelInfo};
use polywright_core::conversation::{Message, MessageContent, Question};
use polywright_core::creation::CreationRecord;
use polywright_core::decision::DecisionRecord;
use polywright_core::evidence::Surroundings;
use polywright_core::item::{ItemKey, ItemRecord};
use polywright_core::kind::{KindDef, KindId};
use polywright_core::landing::FileChange as Landed;
use polywright_core::manifest::ProjectManifest;
use polywright_core::settings::{MemorySettingsStore, SettingsError, SettingsStore, UserSettings};
use polywright_core::setup::{BackendStatus, KeyOrigin, PreferenceChange, SetupReport};
use polywright_core::specialist::ProjectSpecialist;
use polywright_core::store::{
    ItemStore, MemoryStateStore, StateStore, StoreError, TranscriptRecord,
};
use polywright_core::task::{ChangedFile, FileChange, TaskRecord};
use polywright_core::vcs::{Vcs, VcsError};
use polywright_core::workspace::WorkspaceManifest;
use polywright_core::{
    Command, ConversationId, Event, Project, Secret, Subject, TaskId, WorkerLink, channel,
};
use polywright_testkit::{TempProject, tracing_guard, wait_until};
use serde_json::{Value, json};

use super::lander::FsLander;
use crate::service::Service;
use crate::{ServiceParts, run_service};

// ── Fakes ───────────────────────────────────────────────────────────────

/// A set of operation names that should fail.
#[derive(Default)]
pub(crate) struct Failures(Mutex<BTreeSet<&'static str>>);

impl Failures {
    pub(crate) fn set(&self, op: &'static str) {
        self.0.lock().unwrap().insert(op);
    }
    pub(crate) fn clear(&self, op: &'static str) {
        self.0.lock().unwrap().remove(op);
    }
    pub(crate) fn has(&self, op: &str) -> bool {
        self.0.lock().unwrap().contains(op)
    }
}

/// A [`MemoryStateStore`] whose operations can be made to fail.
pub(crate) struct TestStore {
    pub(crate) inner: MemoryStateStore,
    pub(crate) fail: Failures,
    /// With "gate_decisions" in `fail`, reading the ledger waits here.
    pub(crate) gate: Latch,
    /// The project's folder, once a test asks for the store to read and
    /// write the project's files there ([`TestStore::on_disk`]).
    pub(crate) files: Mutex<Option<std::path::PathBuf>>,
}

fn store_error(op: &str) -> StoreError {
    StoreError::Invalid {
        path: format!("{op}.test").into(),
        message: "a test failure".to_string(),
    }
}

impl TestStore {
    fn check(&self, op: &'static str) -> Result<(), StoreError> {
        // A bug in PolyWright, where a test asks for one.
        assert!(!self.fail.has(&format!("panic:{op}")), "a bug in {op}");
        if self.fail.has(op) {
            Err(store_error(op))
        } else {
            Ok(())
        }
    }

    /// Have the store read and write the project's files in `root`, as a
    /// store on disk does: a part's file is there for a change to copy.
    pub(crate) fn on_disk(&self, root: &Path) {
        *self.files.lock().unwrap() = Some(root.to_path_buf());
    }

    /// Every transcript record of `conversation`.
    pub(crate) fn transcript(&self, conversation: &ConversationId) -> Vec<TranscriptRecord> {
        self.inner.load_transcript(conversation).unwrap()
    }
}

impl ItemStore for TestStore {
    fn load_kinds(&self) -> Result<Vec<KindDef>, StoreError> {
        self.check("load_kinds")?;
        self.inner.load_kinds()
    }
    fn write_kind(
        &self,
        kind: &KindDef,
        token: polywright_context::WriteToken,
    ) -> Result<(), StoreError> {
        self.check("save_kind")?;
        self.inner.write_kind(kind, token)
    }
    fn delete_kind(
        &self,
        id: &KindId,
        token: polywright_context::WriteToken,
    ) -> Result<(), StoreError> {
        self.inner.delete_kind(id, token)
    }
    fn load_item(&self, key: &ItemKey) -> Result<Option<ItemRecord>, StoreError> {
        self.check("load_item")?;
        self.inner.load_item(key)
    }
    fn load_items(&self, kind: &KindId) -> Result<Vec<ItemRecord>, StoreError> {
        self.check("load_items")?;
        self.inner.load_items(kind)
    }
    fn load_all_items(&self) -> Result<Vec<ItemRecord>, StoreError> {
        self.check("load_all_items")?;
        self.inner.load_all_items()
    }
    fn write_item(
        &self,
        item: &ItemRecord,
        token: polywright_context::WriteToken,
    ) -> Result<(), StoreError> {
        self.check("save_item")?;
        self.inner.write_item(item, token)
    }
    fn delete_item(
        &self,
        key: &ItemKey,
        token: polywright_context::WriteToken,
    ) -> Result<(), StoreError> {
        self.inner.delete_item(key, token)
    }
    fn put_blob(&self, sha256: &str, bytes: &[u8]) -> Result<ProjectPath, StoreError> {
        self.check("put_blob")?;
        self.inner.put_blob(sha256, bytes)
    }
    fn load_blob(&self, sha256: &str) -> Result<Option<Vec<u8>>, StoreError> {
        self.check("load_blob")?;
        self.inner.load_blob(sha256)
    }
    fn load_mime_rows(&self) -> Result<toml::Table, StoreError> {
        self.check("load_mime_rows")?;
        self.inner.load_mime_rows()
    }
    fn save_mime_rows(&self, rows: &toml::Table) -> Result<(), StoreError> {
        self.inner.save_mime_rows(rows)
    }
    fn project_root(&self) -> Option<std::path::PathBuf> {
        self.files.lock().unwrap().clone()
    }
}

impl StateStore for TestStore {
    fn exists(&self) -> bool {
        self.inner.exists()
    }
    fn init(&self, manifest: &ProjectManifest) -> Result<(), StoreError> {
        self.check("init")?;
        self.inner.init(manifest)
    }
    fn load_manifest(&self) -> Result<Option<ProjectManifest>, StoreError> {
        self.check("load_manifest")?;
        self.inner.load_manifest()
    }
    fn save_manifest(&self, manifest: &ProjectManifest) -> Result<(), StoreError> {
        self.check("save_manifest")?;
        self.inner.save_manifest(manifest)
    }
    fn append_decision(&self, record: &DecisionRecord) -> Result<(), StoreError> {
        self.check("append_decision")?;
        self.inner.append_decision(record)
    }
    fn load_decisions(&self) -> Result<Vec<DecisionRecord>, StoreError> {
        if self.fail.has("gate_decisions") {
            self.gate.wait();
        }
        self.check("load_decisions")?;
        self.inner.load_decisions()
    }
    fn append_transcript(
        &self,
        conversation: &ConversationId,
        record: &TranscriptRecord,
    ) -> Result<(), StoreError> {
        self.check("append_transcript")?;
        self.inner.append_transcript(conversation, record)
    }
    fn load_transcript(
        &self,
        conversation: &ConversationId,
    ) -> Result<Vec<TranscriptRecord>, StoreError> {
        self.check("load_transcript")?;
        self.inner.load_transcript(conversation)
    }
    fn latest_conversation(&self) -> Result<Option<ConversationId>, StoreError> {
        self.inner.latest_conversation()
    }
    fn list_conversations(&self) -> Result<Vec<ConversationId>, StoreError> {
        self.inner.list_conversations()
    }
    fn save_task(&self, record: &TaskRecord) -> Result<(), StoreError> {
        self.check("save_task")?;
        self.inner.save_task(record)
    }
    fn load_tasks(&self) -> Result<Vec<TaskRecord>, StoreError> {
        self.check("load_tasks")?;
        self.inner.load_tasks()
    }
    fn load_workspace(&self) -> Result<WorkspaceManifest, StoreError> {
        self.check("load_workspace")?;
        self.inner.load_workspace()
    }
    fn save_workspace(&self, workspace: &WorkspaceManifest) -> Result<(), StoreError> {
        self.check("save_workspace")?;
        self.inner.save_workspace(workspace)
    }
    fn load_specialists(&self) -> Result<Vec<ProjectSpecialist>, StoreError> {
        self.check("load_specialists")?;
        self.inner.load_specialists()
    }
    fn save_specialist(&self, specialist: &ProjectSpecialist) -> Result<(), StoreError> {
        self.check("save_specialist")?;
        self.inner.save_specialist(specialist)
    }
    fn remove_specialist(&self, id: &str) -> Result<(), StoreError> {
        self.check("remove_specialist")?;
        self.inner.remove_specialist(id)
    }
    fn load_hookups(&self) -> Result<Vec<polywright_core::hookup::Hookup>, StoreError> {
        self.check("load_hookups")?;
        self.inner.load_hookups()
    }
    fn save_hookup(&self, hookup: &polywright_core::hookup::Hookup) -> Result<(), StoreError> {
        self.check("save_hookup")?;
        self.inner.save_hookup(hookup)
    }
    fn load_agent_manifest(&self, id: &str) -> Result<Option<String>, StoreError> {
        self.check("load_agent_manifest")?;
        self.inner.load_agent_manifest(id)
    }
    fn save_agent_manifest(&self, id: &str, manifest: &str) -> Result<(), StoreError> {
        self.check("save_agent_manifest")?;
        self.inner.save_agent_manifest(id, manifest)
    }
    fn load_creation(&self) -> Result<Option<CreationRecord>, StoreError> {
        self.check("load_creation")?;
        self.inner.load_creation()
    }
    fn save_creation(&self, record: &CreationRecord) -> Result<(), StoreError> {
        self.check("save_creation")?;
        self.inner.save_creation(record)
    }
    fn load_jobs(&self) -> Result<Option<polywright_core::jobs::Jobs>, StoreError> {
        self.check("load_jobs")?;
        self.inner.load_jobs()
    }
    fn save_jobs(&self, jobs: &polywright_core::jobs::Jobs) -> Result<(), StoreError> {
        self.check("save_jobs")?;
        self.inner.save_jobs(jobs)
    }
    fn load_reads(&self) -> Result<CodeReads, StoreError> {
        self.check("load_reads")?;
        self.inner.load_reads()
    }
    fn save_reads(&self, reads: &CodeReads) -> Result<(), StoreError> {
        self.check("save_reads")?;
        self.inner.save_reads(reads)
    }
}

/// The commit every fake round 4 task branch starts from.
pub(crate) const BASE: &str = "abc123";

/// How often a rig's panel watch looks at the panels' files: rigs poll
/// rather than wait on the OS, whose notifications can lag tens of seconds
/// behind a busy machine's writes.
pub(crate) const WATCH_POLL: Duration = Duration::from_millis(20);

/// What every task's workspace changed, unless a test says otherwise, as
/// its result lists it.
pub(crate) fn default_changes() -> Vec<ChangedFile> {
    vec![
        ChangedFile {
            path: "dark.css".to_string(),
            change: FileChange::Added,
        },
        ChangedFile {
            path: "index.html".to_string(),
            change: FileChange::Modified,
        },
    ]
}

/// A gate a fake operation waits at until it is opened.
#[derive(Default)]
pub(crate) struct Latch {
    open: Mutex<bool>,
    opened: Condvar,
    waiting: AtomicBool,
}

impl Latch {
    /// Wait until [`Latch::open`].
    fn wait(&self) {
        self.waiting.store(true, Ordering::SeqCst);
        let mut open = self.open.lock().unwrap();
        while !*open {
            open = self.opened.wait(open).unwrap();
        }
    }

    /// Let every waiter through, now and later.
    pub(crate) fn open(&self) {
        *self.open.lock().unwrap() = true;
        self.opened.notify_all();
    }

    /// Wait until something waits at the latch.
    pub(crate) fn wait_for_waiter(&self) {
        wait_until("an operation to wait at the latch", &mut || {
            self.waiting.load(Ordering::SeqCst)
        });
    }
}

/// A git stand-in that records its calls.
pub(crate) struct FakeVcs {
    pub(crate) repo: AtomicBool,
    pub(crate) calls: Mutex<Vec<String>>,
    pub(crate) fail: Failures,
    /// What a round 4 task's branch changed.
    pub(crate) changed: Mutex<Vec<ChangedFile>>,
    pub(crate) enclosing: Mutex<Option<PathBuf>>,
    /// Each file's bytes at a commit or branch, by the two.
    pub(crate) files: Mutex<BTreeMap<(String, String), Vec<u8>>>,
}

impl FakeVcs {
    fn new(repo: bool) -> Self {
        Self {
            repo: AtomicBool::new(repo),
            calls: Mutex::new(Vec::new()),
            fail: Failures::default(),
            enclosing: Mutex::new(None),
            files: Mutex::new(BTreeMap::new()),
            changed: Mutex::new(vec![
                ChangedFile {
                    path: "index.html".to_string(),
                    change: FileChange::Modified,
                },
                ChangedFile {
                    path: "dark.css".to_string(),
                    change: FileChange::Added,
                },
            ]),
        }
    }

    /// `path` holds `text` at `rev`.
    pub(crate) fn file_at(&self, rev: &str, path: &str, text: &str) {
        self.files.lock().unwrap().insert(
            (rev.to_string(), path.to_string()),
            text.as_bytes().to_vec(),
        );
    }

    fn run(&self, call: String, op: &str) -> Result<(), VcsError> {
        self.calls.lock().unwrap().push(call);
        if self.fail.has(op) {
            Err(VcsError::Failed {
                command: op.to_string(),
                stderr: "a test failure".to_string(),
            })
        } else {
            Ok(())
        }
    }

    pub(crate) fn calls(&self) -> Vec<String> {
        self.calls.lock().unwrap().clone()
    }
}

impl Vcs for FakeVcs {
    fn is_repo(&self) -> bool {
        self.repo.load(Ordering::SeqCst)
    }
    fn enclosing_repo(&self) -> Option<PathBuf> {
        self.enclosing.lock().unwrap().clone()
    }
    fn init(&self) -> Result<(), VcsError> {
        self.run("init".to_string(), "init")?;
        self.repo.store(true, Ordering::SeqCst);
        Ok(())
    }
    fn commit_paths(&self, paths: &[String], message: &str) -> Result<bool, VcsError> {
        self.run(format!("commit {message}: {}", paths.join(" ")), "commit")?;
        Ok(true)
    }
    fn changed_files(
        &self,
        base: Option<&str>,
        branch: &str,
    ) -> Result<Vec<ChangedFile>, VcsError> {
        let base = base.unwrap_or("-");
        self.run(format!("changed {base} {branch}"), "changed")?;
        Ok(self.changed.lock().unwrap().clone())
    }
    fn show(&self, rev: &str, path: &str) -> Result<Option<Vec<u8>>, VcsError> {
        self.run(format!("show {rev}:{path}"), "show")?;
        let key = (rev.to_string(), path.to_string());
        Ok(self.files.lock().unwrap().get(&key).cloned())
    }
    fn remove_worktree(&self, worktree: &Path) -> Result<(), VcsError> {
        self.run(format!("remove {}", worktree.display()), "remove")
    }
}

/// Settings in memory whose load or save can fail.
pub(crate) struct TestSettings {
    pub(crate) inner: MemorySettingsStore,
    pub(crate) fail: Failures,
}

impl SettingsStore for TestSettings {
    fn load(&self) -> Result<UserSettings, SettingsError> {
        if self.fail.has("load") {
            return Err(SettingsError::Invalid {
                path: "settings.toml".into(),
                message: "a test failure".to_string(),
            });
        }
        self.inner.load()
    }
    fn save(&self, settings: &UserSettings) -> Result<(), SettingsError> {
        if self.fail.has("save") {
            return Err(SettingsError::Invalid {
                path: "settings.toml".into(),
                message: "a test failure".to_string(),
            });
        }
        self.inner.save(settings)
    }
}

/// [`FakeCredentials`] whose `store` can fail.
pub(crate) struct TestCredentials {
    pub(crate) inner: FakeCredentials,
    pub(crate) fail: Failures,
}

impl CredentialProvider for TestCredentials {
    fn provider_status(&self, provider: &str) -> polywright_core::setup::ProviderCredential {
        self.inner.provider_status(provider)
    }
    fn provider_key(&self, provider: &str) -> Result<Secret, CredentialError> {
        self.inner.provider_key(provider)
    }
    fn store_for(&self, provider: &str, key: &Secret) -> Result<KeyOrigin, CredentialError> {
        if self.fail.has("store") {
            return Err(CredentialError::StoreUnavailable("locked".to_string()));
        }
        self.inner.store_for(provider, key)
    }
    fn forget(&self, provider: &str) -> Result<bool, CredentialError> {
        assert!(!self.fail.has("panic:forget"), "a bug in forgetting a key");
        if self.fail.has("forget") {
            return Err(CredentialError::StoreUnavailable("locked".to_string()));
        }
        self.inner.forget(provider)
    }
    fn announce_slow_reads(&self, announce: polywright_backend::SlowRead) {
        self.inner.announce_slow_reads(announce);
    }
}

/// [`FakeBackend`] whose cancel, answer and follow can fail, and which can
/// lose a task (accept it and drop its sink). It holds the only strong
/// reference to each task's sink and lets go of them all at shutdown, as a
/// real backend does when its sidecar stops. It refuses what Leviath would
/// refuse at spawn ([`checked_launch`]), unless a test turns that off.
pub(crate) struct TestBackend {
    pub(crate) inner: FakeBackend,
    pub(crate) fail: Failures,
    /// With "gate_probe" in `fail`, each probe waits for a permit.
    pub(crate) probes: tokio::sync::Semaphore,
    /// Whether each launch is resolved the way Leviath resolves a spawn
    /// before the fake takes it. On for every test: a test that meant to
    /// launch a broken graph would store `false` here first, and none does.
    pub(crate) check_launches: AtomicBool,
    /// The project's root: where a file attached by its path is read from
    /// when the task's workspace lacks it, since the fake lander's
    /// workspaces are empty folders where the real one's are copies.
    project: PathBuf,
    held: Mutex<BTreeMap<TaskId, TaskSink>>,
    /// What `model_parameters` answers, the way a catalog that listed each
    /// model's parameters would.
    pub(crate) parameters: Mutex<Parameters>,
}

/// The graph `id` ships with, when it is a built-in agent's.
fn shipped_graph(id: &str) -> Option<Value> {
    let catalog = polywright_agents::catalog();
    let own = [
        catalog.agent_creator,
        catalog.provider_scout,
        catalog.limit_scout,
        catalog.bug_filer,
        catalog.conflict_resolver,
        catalog.project_explorer,
        catalog.job_deriver,
        catalog.model_designer,
        catalog.panel_builder,
        catalog.agent_maker,
    ];
    catalog
        .specialists
        .into_iter()
        .chain(own)
        .find(|specialist| specialist.id == id)
        .map(|specialist| specialist.graph)
}

/// `shipped`, a built-in agent's graph, with what the dispatch added to
/// the stub the rig gave the agent instead (`sent`): the context tools
/// under the access the stub's grants spell, and the model tools, each
/// declared the way the dispatch declares them.
fn with_dispatch_additions(mut shipped: Value, sent: &Value) -> Value {
    use crate::context_mcp::{Access, ContextSite, tool_name, tool_names, with_context_tools};
    // The tools its stages were given, the store's among them.
    let stages = sent["stages"].as_array().into_iter().flatten();
    let granted: BTreeSet<String> = stages
        .flat_map(|stage| stage["tools"].as_array().into_iter().flatten())
        .filter_map(Value::as_str)
        .map(str::to_string)
        .collect();
    let program = Path::new("polywright");
    let items: BTreeSet<String> = granted
        .iter()
        .filter(|name| name.starts_with(&tool_name("")))
        .cloned()
        .collect();
    // A stub whose stages call no tools shows only the server: the store's
    // reading access, the model designer's.
    let served = sent["mcp_servers"]
        .as_array()
        .into_iter()
        .flatten()
        .any(|server| server["name"] == crate::context_mcp::SERVER);
    if served {
        let spells = |access: Access| -> BTreeSet<String> {
            tool_names(access).into_iter().map(tool_name).collect()
        };
        let access = [Access::Read, Access::Propose, Access::Slice, Access::Design]
            .into_iter()
            .find(|access| items.is_empty() || spells(*access) == items)
            .expect("a dispatch grants the context tools of one access");
        let site = ContextSite {
            project: PathBuf::new(),
            run: String::new(),
        };
        with_context_tools(&mut shipped, program, &site, access);
    }
    // The model tools, wherever the dispatch declared their server: on a
    // stub whose stages are names, it gives them to no stage.
    let model_tools = polywright_agents::model_tools::model_tool_name("");
    let model_server = sent["mcp_servers"]
        .as_array()
        .into_iter()
        .flatten()
        .any(|server| server["name"] == polywright_agents::model_tools::MODEL_SERVER);
    if model_server || granted.iter().any(|name| name.starts_with(&model_tools)) {
        polywright_agents::model_tools::with_model_tools(&mut shipped, program, &[]);
    }
    crate::context_mcp::unmark(&mut shipped);
    shipped
}

/// What Leviath would refuse `request` for at spawn, resolved offline on
/// a machine with PolyWright's own servers and the web tools: a built-in
/// agent's launch with its shipped graph in place of the rig's stub (the
/// dispatch's additions kept), and a designed agent's launch with its own
/// graph. A stub graph without an `entry` is a test's stand-in, and is
/// not checked. A file attached by its path is read from `project` when
/// the workspace, an empty folder here, lacks it. The blueprints a graph's
/// fan-out stages hand work to resolve as `installed` has them: what the
/// backend had installed when the launch came.
pub(crate) async fn checked_launch(
    request: &TaskRequest,
    project: &Path,
    installed: &[polywright_backend::BlueprintAgent],
) -> Result<(), String> {
    use polywright_leviath::offline::{OfflineEnv, check_launch};
    let graph = match shipped_graph(&request.specialist) {
        _ if request.graph.get("entry").is_some() => request.graph.clone(),
        Some(shipped) => with_dispatch_additions(shipped, &request.graph),
        None => return Ok(()),
    };
    let mut request = request.clone();
    for attachment in &mut request.attachments {
        if let polywright_backend::AttachmentContent::Path(path) = &attachment.content
            && !request.workdir.join(path).is_file()
            && let Ok(bytes) = std::fs::read(project.join(path))
        {
            attachment.content = polywright_backend::AttachmentContent::Bytes(bytes);
        }
    }
    let env = OfflineEnv::new(&request.workdir)
        .with_installed_tools(&polywright_leviath::WEB_TOOL_NAMES)
        .and_then(|env| {
            env.with_mcp_server(
                crate::context_mcp::SERVER,
                &crate::context_mcp::every_tool_spec(),
            )
        })
        .and_then(|env| {
            env.with_mcp_server(
                polywright_agents::model_tools::MODEL_SERVER,
                &polywright_agents::model_tools::tool_specs(),
            )
        })
        .expect("PolyWright's own servers and the web tools have names Leviath takes");
    let mut env = env;
    let workers = crate::own_blueprint::worker_names(&graph);
    for agent in installed
        .iter()
        .filter(|agent| workers.contains(&agent.name))
    {
        let shipped = polywright_backend::ShippedBlueprint {
            specialist: agent.name.clone(),
            agent: agent.name.clone(),
            name: agent.name.clone(),
            manifest: String::new(),
            digest: agent.digest.clone(),
            graph_digest: String::new(),
            stages: Vec::new(),
            graph: agent.graph.clone(),
        };
        env = env.with_blueprint(&shipped)?;
    }
    check_launch(&request, &graph, &env).await?;
    // The resolver linked here leaves out Leviath's permission rule, which
    // refuses a validator at ask and fails a seed at ask. It is held to the
    // graph and the allow the service sent, as sent: a stub stands in for
    // a built-in's graph above, and its allow was read from the stub, so
    // the rig's stubs reach PolyWright's own tools as the shipped graphs do
    // (the creator's, the panel designer's, the model designer's).
    let launch = polywright_leviath::spawn_launch(&request);
    let left = super::launch_allows::unasked(&request.graph, launch.as_ref());
    match left.is_empty() {
        true => Ok(()),
        false => Err(format!(
            "Leviath would ask about {left:?}, with nobody to answer"
        )),
    }
}

impl TestBackend {
    /// The models take these request parameters from now on, by bare name.
    pub(crate) fn take_parameters(&self, listed: &[(&str, &[&str])]) {
        let listed = listed.iter().map(|(model, names)| {
            (
                model.to_string(),
                names.iter().map(|name| name.to_string()).collect(),
            )
        });
        *self.parameters.lock().unwrap() = listed.collect();
    }

    pub(crate) fn calls(&self) -> Vec<FakeBackendCall> {
        self.inner.calls()
    }

    /// Keep `sink` for `task`, and give the fake one that reaches it while
    /// it is held.
    fn hold(&self, task: &TaskId, sink: TaskSink) -> TaskSink {
        let weak = Arc::downgrade(&sink);
        self.held.lock().unwrap().insert(task.clone(), sink);
        Arc::new(move |event| {
            if let Some(sink) = weak.upgrade() {
                sink(event);
            }
        })
    }

    /// The runs followed so far.
    pub(crate) fn followed(&self) -> Vec<(TaskId, String)> {
        self.calls()
            .into_iter()
            .filter_map(|call| match call {
                FakeBackendCall::Follow { task, run_id } => Some((task, run_id)),
                _ => None,
            })
            .collect()
    }

    /// Send `event` to a task, as the real backend would later, once its
    /// watcher has started it.
    pub(crate) fn emit(&self, task: &TaskId, event: polywright_backend::TaskEvent) {
        wait_until("the task to start on the backend", &mut || {
            self.inner.emit(task, event.clone())
        });
    }

    /// The requests of the first `count` started tasks, once they started.
    pub(crate) fn wait_started(&self, count: usize) -> Vec<TaskRequest> {
        wait_until("tasks to start on the backend", &mut || {
            self.started().len() >= count
        });
        self.started()
    }

    /// The request `task` started with, once the backend has it: its card is
    /// posted before its watcher starts it, so waiting on the card alone
    /// races the start.
    pub(crate) fn started_task(&self, task: &TaskId) -> TaskRequest {
        let find = || self.started().into_iter().find(|r| r.task == *task);
        wait_until("the task to start on the backend", &mut || find().is_some());
        find().expect("it started")
    }

    /// The requests of every started task.
    pub(crate) fn started(&self) -> Vec<TaskRequest> {
        self.calls()
            .into_iter()
            .filter_map(|call| match call {
                FakeBackendCall::Start(request) => Some(*request),
                _ => None,
            })
            .collect()
    }
}

impl Backend for TestBackend {
    fn probe(&self) -> BoxFuture<'_, BackendStatus> {
        let gated = self.fail.has("gate_probe");
        let down = self.fail.has("probe_down");
        let probe = self.inner.probe();
        Box::pin(async move {
            if gated {
                self.probes.acquire().await.unwrap().forget();
            }
            match down {
                true => BackendStatus::NotInstalled {
                    hint: "brew install leviath".to_string(),
                },
                false => probe.await,
            }
        })
    }
    fn start(
        &self,
        request: TaskRequest,
        sink: TaskSink,
    ) -> BoxFuture<'_, Result<(), BackendError>> {
        assert!(!self.fail.has("panic:start"), "a bug in starting the task");
        if self.fail.has("lose") {
            drop(sink);
            return Box::pin(async { Ok(()) });
        }
        let checked = self.check_launches.load(Ordering::SeqCst);
        let sink = self.hold(&request.task, sink);
        Box::pin(async move {
            // What a graph's workers resolve to is what is installed now.
            let workers = crate::own_blueprint::worker_names(&request.graph);
            let installed = match workers.is_empty() {
                true => Vec::new(),
                false => self.inner.installed_agents().await.unwrap_or_default(),
            };
            if checked
                && let Err(problem) = checked_launch(&request, &self.project, &installed).await
            {
                // The task fails with the refusal, as it would on Leviath;
                // the test's output says so too, since most tests wait for
                // a start.
                eprintln!(
                    "the fake backend refused the launch of \"{}\" as Leviath would: {problem}",
                    request.specialist
                );
                return Err(BackendError::Rejected(problem));
            }
            self.inner.start(request, sink).await
        })
    }
    fn follow(
        &self,
        task: TaskId,
        run_id: String,
        sink: TaskSink,
    ) -> BoxFuture<'_, Result<(), BackendError>> {
        let down = self.fail.has("follow");
        let sink = self.hold(&task, sink);
        let call = self.inner.follow(task, run_id, sink);
        Box::pin(async move {
            call.await?;
            if down {
                Err(BackendError::Unavailable("lev is not running".to_string()))
            } else {
                Ok(())
            }
        })
    }
    fn continue_run(
        &self,
        task: TaskId,
        run_id: String,
        told: (String, Option<String>),
        sink: TaskSink,
    ) -> BoxFuture<'_, Result<(), BackendError>> {
        let sink = self.hold(&task, sink);
        self.inner.continue_run(task, run_id, told, sink)
    }
    fn cancel(&self, task: TaskId) -> BoxFuture<'_, Result<(), BackendError>> {
        let refused = self.fail.has("cancel");
        let call = self.inner.cancel(task);
        Box::pin(async move {
            call.await?;
            if refused {
                Err(BackendError::Transport("offline".to_string()))
            } else {
                Ok(())
            }
        })
    }
    fn answer(
        &self,
        task: TaskId,
        interaction: String,
        answer: InteractionAnswer,
    ) -> BoxFuture<'_, Result<(), BackendError>> {
        let refused = self.fail.has("answer");
        let call = self.inner.answer(task, interaction, answer);
        Box::pin(async move {
            call.await?;
            if refused {
                Err(BackendError::NotFound("interaction".to_string()))
            } else {
                Ok(())
            }
        })
    }
    fn send_message(
        &self,
        task: TaskId,
        text: String,
        attachments: Vec<polywright_backend::TaskAttachment>,
    ) -> BoxFuture<'_, Result<polywright_core::MessageDelivery, BackendError>> {
        self.inner.send_message(task, text, attachments)
    }
    fn progress(&self, task: TaskId) -> BoxFuture<'_, Result<String, BackendError>> {
        self.inner.progress(task)
    }
    fn shutdown(&self) -> BoxFuture<'_, ()> {
        self.held.lock().unwrap().clear();
        self.inner.shutdown()
    }
    fn models(&self) -> BoxFuture<'_, Result<Vec<ModelInfo>, BackendError>> {
        self.inner.models()
    }
    fn model_parameters(&self) -> BoxFuture<'_, Result<Parameters, BackendError>> {
        let listed = self.parameters.lock().unwrap().clone();
        let down = self.fail.has("model_parameters");
        Box::pin(async move {
            match down {
                true => Err(BackendError::Transport("a test failure".to_string())),
                false => Ok(listed),
            }
        })
    }
    fn providers(&self) -> BoxFuture<'_, Result<Providers, BackendError>> {
        self.inner.providers()
    }
    fn connect(
        &self,
        how: ConnectHow,
        key: Option<Secret>,
    ) -> BoxFuture<'_, Result<ConnectOutcome, BackendError>> {
        self.inner.connect(how, key)
    }
    fn share_key(
        &self,
        provider: String,
        key: Secret,
    ) -> BoxFuture<'_, Result<PreferenceChange, BackendError>> {
        self.inner.share_key(provider, key)
    }
    fn append_provider(
        &self,
        provider: String,
    ) -> BoxFuture<'_, Result<PreferenceChange, BackendError>> {
        self.inner.append_provider(provider)
    }
    fn withdraw_provider(&self, provider: String) -> BoxFuture<'_, Result<bool, BackendError>> {
        self.inner.withdraw_provider(provider)
    }
    fn forget_key(&self, provider: String) -> BoxFuture<'_, Result<(), BackendError>> {
        self.inner.forget_key(provider)
    }
    fn sign_out(&self, provider: String) -> BoxFuture<'_, Result<(), BackendError>> {
        self.inner.sign_out(provider)
    }
    fn provider_states(
        &self,
    ) -> BoxFuture<'_, Result<Vec<polywright_core::capability::ProviderState>, BackendError>> {
        assert!(
            !self.fail.has("states_panic"),
            "a test failure while reading sign-ins"
        );
        self.inner.provider_states()
    }
    fn install_web_tools(
        &self,
        brave_key: Option<Secret>,
    ) -> BoxFuture<'_, Result<(), BackendError>> {
        self.inner.install_web_tools(brave_key)
    }
    fn web_tools_ready(&self) -> BoxFuture<'_, Result<bool, BackendError>> {
        self.inner.web_tools_ready()
    }
    fn validate_graph(&self, graph: Value) -> BoxFuture<'_, Result<Vec<String>, BackendError>> {
        self.inner.validate_graph(graph)
    }
    fn mcp_servers(&self) -> BoxFuture<'_, Result<Vec<McpServer>, BackendError>> {
        self.inner.mcp_servers()
    }
    fn mime_rows(&self) -> BoxFuture<'_, Result<MimeRows, BackendError>> {
        self.inner.mime_rows()
    }
    fn upsert_mime_row(
        &self,
        mime_type: String,
        row: leviath_core::mime::registry::MimeRow,
    ) -> BoxFuture<'_, Result<leviath_core::mime::registry::MimeRow, BackendError>> {
        self.inner.upsert_mime_row(mime_type, row)
    }
    fn worker_outputs(
        &self,
        run_id: String,
    ) -> BoxFuture<'_, Result<Vec<WorkerOutput>, BackendError>> {
        self.inner.worker_outputs(run_id)
    }
    fn run_outputs(
        &self,
        run_id: String,
    ) -> BoxFuture<'_, Result<polywright_backend::RunOutputs, BackendError>> {
        self.inner.run_outputs(run_id)
    }
    fn child_outputs(
        &self,
        run_id: String,
    ) -> BoxFuture<'_, Result<Vec<polywright_backend::ChildOutputs>, BackendError>> {
        self.inner.child_outputs(run_id)
    }
    fn cancel_run(&self, run_id: String) -> BoxFuture<'_, Result<(), BackendError>> {
        self.inner.cancel_run(run_id)
    }
    fn run_region(
        &self,
        run_id: String,
        region: String,
    ) -> BoxFuture<'_, Result<Option<String>, BackendError>> {
        self.inner.run_region(run_id, region)
    }
    fn stage_times(&self, run_id: String) -> BoxFuture<'_, Result<Vec<StageTime>, BackendError>> {
        self.inner.stage_times(run_id)
    }
    fn answered_models(
        &self,
        run_id: String,
        stage: String,
    ) -> BoxFuture<'_, Result<Option<Vec<String>>, BackendError>> {
        self.inner.answered_models(run_id, stage)
    }
    fn failed_on(
        &self,
        run_id: String,
        stage: String,
    ) -> BoxFuture<'_, Result<Option<String>, BackendError>> {
        self.inner.failed_on(run_id, stage)
    }
    fn run_file(
        &self,
        run_id: String,
        file: polywright_backend::RunFile,
    ) -> BoxFuture<'_, Result<Vec<u8>, BackendError>> {
        self.inner.run_file(run_id, file)
    }

    fn run_parts(
        &self,
        run_id: String,
    ) -> BoxFuture<'_, Result<Vec<polywright_backend::RunPart>, BackendError>> {
        self.inner.run_parts(run_id)
    }

    fn agent_detail(
        &self,
        run_id: String,
    ) -> BoxFuture<'_, Result<polywright_core::agents::AgentDetail, BackendError>> {
        self.inner.agent_detail(run_id)
    }
    fn keeps_blueprints(&self) -> bool {
        self.inner.keeps_blueprints()
    }
    /// With "gate_blueprints" in `fail`, each read waits for a permit of
    /// `probes`, the call already recorded.
    fn blueprints(
        &self,
        names: Vec<String>,
    ) -> BoxFuture<'_, Result<Vec<polywright_backend::InstalledBlueprint>, BackendError>> {
        let gated = self.fail.has("gate_blueprints");
        let listed = self.inner.blueprints(names);
        Box::pin(async move {
            if gated {
                self.probes.acquire().await.unwrap().forget();
            }
            listed.await
        })
    }
    fn install_blueprint(
        &self,
        name: String,
        manifest: String,
    ) -> BoxFuture<'_, Result<polywright_backend::InstalledBlueprint, BackendError>> {
        // With "gate_install" in `fail`, it waits for a permit of `probes`,
        // the call already recorded.
        let gated = self.fail.has("gate_install");
        let installed = self.inner.install_blueprint(name, manifest);
        Box::pin(async move {
            if gated {
                self.probes.acquire().await.unwrap().forget();
            }
            installed.await
        })
    }
    fn update_blueprint(
        &self,
        name: String,
        digest: String,
        manifest: String,
    ) -> BoxFuture<'_, Result<polywright_backend::InstalledBlueprint, BackendError>> {
        self.inner.update_blueprint(name, digest, manifest)
    }
    /// With "gate_installed" in `fail`, each read waits for a permit of
    /// `probes`, the call already recorded.
    fn installed_agents(
        &self,
    ) -> BoxFuture<'_, Result<Vec<polywright_backend::BlueprintAgent>, BackendError>> {
        let gated = self.fail.has("gate_installed");
        let listed = self.inner.installed_agents();
        Box::pin(async move {
            if gated {
                self.probes.acquire().await.unwrap().forget();
            }
            listed.await
        })
    }
    fn remove_blueprint(
        &self,
        name: String,
        digest: String,
    ) -> BoxFuture<'_, Result<(), BackendError>> {
        self.inner.remove_blueprint(name, digest)
    }
}

/// How a scripted turn waits before it answers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Gate {
    /// Answer at once.
    Open,
    /// Wait for [`TestReasoner::release`].
    Permit,
    /// Wait until the turn is cancelled.
    Cancel,
    /// Panic: a bug in PolyWright while the model is called.
    Panic,
}

/// One scripted turn.
pub(crate) struct Step {
    pub(crate) gate: Gate,
    pub(crate) events: Vec<TurnEvent>,
    pub(crate) outcome: Result<TurnOutcome, TurnFailure>,
}

/// A reasoner playing [`Step`]s and recording every request.
///
/// A question about how a piece is shown (a request under
/// [`panel_spec::arrange::decision::INSTRUCTIONS`]) is no turn of a
/// conversation: it is answered from a script of its own
/// ([`TestReasoner::decides`]) and recorded apart
/// ([`TestReasoner::decision_requests`]), so a test's turns are never
/// taken by one. With nothing scripted for it, it fails as a model that
/// can't be asked does, and nothing is chosen.
pub(crate) struct TestReasoner {
    steps: Mutex<VecDeque<Step>>,
    requests: Mutex<Vec<TurnRequest>>,
    decisions: Mutex<VecDeque<Step>>,
    decision_requests: Mutex<Vec<TurnRequest>>,
    permits: tokio::sync::Semaphore,
    forgotten: Mutex<usize>,
}

/// What a [`TestReasoner`] answers a question about a piece with when no
/// answer was scripted.
pub(crate) const NO_DECISION: &str = "no decision was scripted";

impl TestReasoner {
    pub(crate) fn new(steps: Vec<Step>) -> Self {
        Self {
            steps: Mutex::new(steps.into()),
            requests: Mutex::new(Vec::new()),
            decisions: Mutex::new(VecDeque::new()),
            decision_requests: Mutex::new(Vec::new()),
            permits: tokio::sync::Semaphore::new(0),
            forgotten: Mutex::new(0),
        }
    }

    /// How many times the service asked it to forget a kept key.
    pub(crate) fn forgotten(&self) -> usize {
        *self.forgotten.lock().unwrap()
    }

    pub(crate) fn push(&self, step: Step) {
        self.steps.lock().unwrap().push_back(step);
    }

    pub(crate) fn release(&self) {
        self.permits.add_permits(1);
    }

    /// Answer the next question about how a piece is shown with `step`.
    pub(crate) fn decides(&self, step: Step) {
        self.decisions.lock().unwrap().push_back(step);
    }

    /// Every question about how a piece is shown so far.
    pub(crate) fn decision_requests(&self) -> Vec<TurnRequest> {
        self.decision_requests.lock().unwrap().clone()
    }

    pub(crate) fn requests(&self) -> Vec<TurnRequest> {
        self.requests.lock().unwrap().clone()
    }

    pub(crate) fn request_count(&self) -> usize {
        self.requests.lock().unwrap().len()
    }
}

impl Reasoner for TestReasoner {
    fn turn(
        &self,
        request: TurnRequest,
        sink: TurnSink,
    ) -> BoxFuture<'_, Result<TurnOutcome, TurnFailure>> {
        let cancel = request.cancel.clone();
        let decision = request.instructions == panel_spec::arrange::decision::INSTRUCTIONS;
        let (step, none) = match decision {
            true => {
                self.decision_requests.lock().unwrap().push(request);
                (self.decisions.lock().unwrap().pop_front(), NO_DECISION)
            }
            false => {
                self.requests.lock().unwrap().push(request);
                (self.steps.lock().unwrap().pop_front(), OUT_OF_TURNS)
            }
        };
        Box::pin(async move {
            let Some(step) = step else {
                return Err(ReasonerError::Protocol(none.to_string()).into());
            };
            match step.gate {
                Gate::Open => {}
                Gate::Permit => self.permits.acquire().await.unwrap().forget(),
                Gate::Cancel => {
                    while !cancel.is_cancelled() {
                        tokio::time::sleep(Duration::from_millis(1)).await;
                    }
                }
                Gate::Panic => panic!("a bug while the model was called"),
            }
            for event in step.events {
                sink(event);
            }
            step.outcome
        })
    }

    fn forget_credentials(&self) {
        *self.forgotten.lock().unwrap() += 1;
    }
}

// ── Scripts ─────────────────────────────────────────────────────────────

pub(crate) fn outcome(items: Vec<TurnItem>, stop: StopReason) -> Result<TurnOutcome, TurnFailure> {
    Ok(TurnOutcome {
        items,
        stop,
        usage: Usage::default(),
    })
}

/// A turn that streams and then says `text`.
pub(crate) fn reply(text: &str) -> Step {
    Step {
        gate: Gate::Open,
        events: vec![
            TurnEvent::ThinkingDelta("Thinking it over".to_string()),
            TurnEvent::TextDelta(text.to_string()),
        ],
        outcome: outcome(
            vec![TurnItem::Agent {
                text: text.to_string(),
            }],
            StopReason::EndTurn,
        ),
    }
}

/// Every answer Leviath lists for a tool approval, in its order.
pub(crate) fn scopes() -> Vec<polywright_core::AnswerChoice> {
    [
        ("allow", "Allow once"),
        ("allow-stage", "Allow for the rest of this stage"),
        ("allow-run", "Allow for the rest of the run"),
        ("deny", "Deny"),
        ("deny-feedback", "Deny, and say why"),
    ]
    .iter()
    .map(|(id, label)| polywright_core::AnswerChoice::new(id, label))
    .collect()
}

/// A tool call item.
pub(crate) fn call(id: &str, name: &str, arguments: Value) -> TurnItem {
    TurnItem::ToolCall {
        id: id.to_string(),
        name: name.to_string(),
        arguments,
        thought_signature: None,
    }
}

/// A turn that makes these tool calls.
pub(crate) fn calls(items: Vec<TurnItem>) -> Step {
    let events = items
        .iter()
        .filter_map(|item| match item {
            TurnItem::ToolCall { id, name, .. } => Some(TurnEvent::ToolCallStarted {
                id: id.clone(),
                name: name.clone(),
            }),
            _ => None,
        })
        .collect();
    Step {
        gate: Gate::Open,
        events,
        outcome: outcome(items, StopReason::ToolUse),
    }
}

/// A turn that fails with `error`.
pub(crate) fn fails(error: ReasonerError) -> Step {
    Step {
        gate: Gate::Open,
        events: Vec::new(),
        outcome: Err(error.into()),
    }
}

/// A turn that hits a bug in PolyWright: it panics.
pub(crate) fn panics() -> Step {
    Step {
        gate: Gate::Panic,
        events: Vec::new(),
        outcome: Err(ReasonerError::Protocol("never reached".to_string()).into()),
    }
}

/// `step`, its calls having used `usage`, whether it answers or fails.
pub(crate) fn billed(mut step: Step, usage: Usage) -> Step {
    match step.outcome.as_mut() {
        Ok(outcome) => outcome.usage = usage,
        Err(failure) => failure.usage = usage,
    }
    step
}

/// One call to a provider that cost `micros`, or that nothing priced.
pub(crate) fn one_call(micros: Option<u64>) -> Usage {
    Usage {
        spent: polywright_core::spend::CallSpend {
            priced_micros: micros.unwrap_or(0),
            unpriced: micros.is_none(),
            calls: 1,
        },
        ..Usage::default()
    }
}

/// Wait for a permit before `step` answers.
pub(crate) fn gated(mut step: Step) -> Step {
    step.gate = Gate::Permit;
    step
}

pub(crate) fn ask_args(question: &str) -> Value {
    json!({
        "question": question,
        "options": [
            {"label": "Blue", "description": "Calm"},
            {"label": "Red"}
        ],
        "recommended": 0,
        "door": "two_way",
        "category": "design",
        "impact": "high"
    })
}

pub(crate) fn dispatch_args(specialist: &str) -> Value {
    json!({
        "specialist": specialist,
        "title": "Make it blue",
        "task": "Change the accent colour to blue",
        "constraints": ["no new dependencies"],
        "acceptance": ["the tests pass"]
    })
}

// ── Designed graphs ─────────────────────────────────────────────────────

/// A pinned region named `name` with a budget, as a design writes one:
/// what Leviath's reader needs of every region.
pub(crate) fn pinned(name: &str) -> Value {
    json!({"name": name, "kind": "pinned", "budget": "2%", "volatility": "stable"})
}

/// [`pinned`], taking files of `accepts`.
pub(crate) fn taking(name: &str, accepts: &str) -> Value {
    let mut region = pinned(name);
    region["accepts"] = json!([accepts]);
    region
}

/// A layout of `regions`, as a design writes one.
pub(crate) fn layout(regions: Vec<Value>) -> Value {
    json!({"total_budget_tokens": 0, "regions": regions})
}

/// A one-pixel PNG: a picture with the bytes a picture has, for a fixture
/// file a launch attaches, which Leviath sniffs.
pub(crate) fn png() -> Vec<u8> {
    let mut bytes = Vec::new();
    let pixel = image::RgbaImage::from_pixel(1, 1, image::Rgba([1, 2, 3, 255]));
    pixel
        .write_to(
            &mut std::io::Cursor::new(&mut bytes),
            image::ImageFormat::Png,
        )
        .unwrap();
    bytes
}

/// The `task` input every design declares, bound to its `task` region.
pub(crate) fn task_input() -> Value {
    json!({
        "name": "task",
        "type": {"kind": "text", "multiline": true},
        "required": true,
        "binds": [{"region": "task"}],
    })
}

// ── Catalog ─────────────────────────────────────────────────────────────

fn tool(name: &str) -> ToolSpec {
    ToolSpec {
        name: name.to_string(),
        description: format!("The {name} tool"),
        parameters: json!({"type": "object"}),
    }
}

/// A tool the agent is given that the service does not know.
pub(crate) const MYSTERY_TOOL: &str = "mystery_tool";

pub(crate) fn catalog() -> AgentCatalog {
    use polywright_backend::tools::*;
    let specialist = |id: &str, read_only: bool| SpecialistDefinition {
        roles: Vec::new(),
        id: id.to_string(),
        name: id.to_string(),
        description: format!("does {id} work"),
        read_only,
        graph: json!({"stages": [id]}),
    };
    AgentCatalog {
        project_agent: AgentDefinition {
            id: "project-agent".to_string(),
            name: "Project Agent".to_string(),
            instructions: "You are the Project Agent.".to_string(),
            tools: [
                READ_FILE,
                LIST_DIR,
                SEARCH_FILES,
                CHECK_ENVIRONMENT,
                ASK_USER,
                RECORD_ASSUMPTION,
                DISPATCH_SPECIALIST,
                FOLLOW_UP_TASK,
                TASK_STATUS,
                STOP_TASK,
                MESSAGE_TASK,
                RUN_JOB,
                CREATE_SPECIALIST,
                CHECK_CAPABILITY,
                KEEP_ATTACHMENT,
                SAVE_ITEM,
                polywright_backend::tools::COPY_ITEM,
                polywright_backend::tools::SET_KIND,
                polywright_backend::tools::SET_PANEL,
                FIND_ITEMS,
                MERGE_ITEMS,
                PLACE_OUTPUT,
                READ_PANEL,
                EDIT_PANEL,
                PANEL_VERSIONS,
                RESTORE_PANEL,
                REPORT_BUG,
                polywright_backend::tools::PROPOSE_STRUCTURE,
                polywright_backend::tools::PROPOSE_PANEL,
                polywright_backend::tools::SUGGEST_PANEL,
                MYSTERY_TOOL,
            ]
            .into_iter()
            .map(tool)
            .collect(),
        },
        project_creator: AgentDefinition {
            id: "project-creator".to_string(),
            name: "Project Creator".to_string(),
            instructions: "You are the Project Creator.".to_string(),
            tools: [
                ASK_USER,
                PROPOSE_PROJECT,
                READ_FILE,
                LIST_DIR,
                CHECK_ENVIRONMENT,
                CHECK_CAPABILITY,
                PROPOSE_VERSION_CONTROL,
            ]
            .into_iter()
            .map(tool)
            .collect(),
        },
        existing_project_creator: AgentDefinition {
            id: "project-creator".to_string(),
            name: "Project Creator".to_string(),
            instructions: "You are the Project Creator, for an existing project.".to_string(),
            tools: [
                READ_FILE,
                LIST_DIR,
                SEARCH_FILES,
                ASK_USER,
                PROPOSE_PROJECT,
                CHECK_ENVIRONMENT,
                CHECK_CAPABILITY,
                PROPOSE_VERSION_CONTROL,
            ]
            .into_iter()
            .map(tool)
            .collect(),
        },
        panel_proposer: AgentDefinition {
            id: "panel-proposer".to_string(),
            name: "Panel Proposer".to_string(),
            instructions: "You are the Panel Proposer.".to_string(),
            tools: [
                READ_FILE,
                LIST_DIR,
                SEARCH_FILES,
                FIND_ITEMS,
                READ_PANEL,
                CHECK_ENVIRONMENT,
                polywright_backend::tools::DESCRIBE_CATALOG,
                polywright_backend::tools::SET_PROPOSAL,
                polywright_backend::tools::DRAFT_PANEL,
                polywright_backend::tools::DROP_PANEL,
            ]
            .into_iter()
            .map(tool)
            .collect(),
        },
        specialists: vec![
            specialist("coder", false),
            specialist("investigator", true),
            specialist("scaffolder", false),
        ],
        // Stages and a region the model tools reach, as the shipped
        // creator's do: a planning stage, the design stage they check, and
        // a region they seed.
        agent_creator: SpecialistDefinition {
            graph: json!({
                "stages": [
                    {"name": "plan", "tools": ["read_file"]},
                    {"name": "design", "tools": ["submit_output"]},
                ],
                "layout": {"regions": [{"name": "refused_design"}]},
            }),
            ..specialist("agent-creator", true)
        },
        provider_scout: specialist("provider-scout", true),
        limit_scout: specialist("limit-scout", true),
        bug_filer: SpecialistDefinition {
            graph: json!({"stages": [
                {"name": BUG_FILER_STAGE, "tools": ["context_append"]},
                {"name": "report", "tools": ["submit_output"]},
            ]}),
            ..specialist("bug-filer", true)
        },
        conflict_resolver: SpecialistDefinition {
            graph: json!({"inputs": [
                {"name": "task"}, {"name": "conflicts"}, {"name": "original"}, {"name": "project"},
            ]}),
            ..specialist("conflict_resolver", false)
        },
        // No graph: setting up maps a project from PolyWright's scan alone,
        // unless a test gives the explorer one.
        project_explorer: SpecialistDefinition {
            graph: Value::Null,
            ..specialist("project-explorer", true)
        },
        // No graphs: projects are set up with panels straight from the
        // design, unless a test sets them up through their jobs
        // ([`jobs_catalog`]).
        job_deriver: SpecialistDefinition {
            graph: Value::Null,
            ..specialist("job-deriver", true)
        },
        model_designer: SpecialistDefinition {
            graph: Value::Null,
            ..specialist("model-designer", true)
        },
        // A stand-in: a launch is checked against the graph it ships with.
        panel_builder: specialist(polywright_agents::PANEL_BUILDER_ID, true),
        // No graph: the agent creator designs every agent, unless a test
        // has the agent maker hook up those one block serves
        // ([`maker_catalog`]).
        agent_maker: SpecialistDefinition {
            graph: Value::Null,
            ..specialist(polywright_agents::AGENT_MAKER_ID, true)
        },
        // The retired panel path keeps its tests until it is deleted;
        // what PolyWright ships is tested with it off ([`shipped`]).
        legacy_panels: true,
    }
}

/// [`catalog`] as PolyWright ships one: the retired panel path off.
pub(crate) fn shipped() -> AgentCatalog {
    AgentCatalog {
        legacy_panels: false,
        ..catalog()
    }
}

/// [`catalog`], setting projects up through their jobs: its job deriver
/// has a graph.
pub(crate) fn jobs_catalog() -> AgentCatalog {
    let mut catalog = catalog();
    catalog.job_deriver.graph = json!({"stages": ["study", "jobs"]});
    catalog
}

/// [`catalog`], with the agent maker: an agent one block serves is hooked
/// up to it, as in the app. Its graph is a stand-in: a launch is checked
/// against the graph it ships with.
pub(crate) fn maker_catalog() -> AgentCatalog {
    let mut catalog = catalog();
    catalog.agent_maker.graph = json!({"stages": ["wire"]});
    catalog
}

// ── Rigs ────────────────────────────────────────────────────────────────

/// Every fake, ready to become [`ServiceParts`].
pub(crate) struct Rig {
    pub(crate) _temp: TempProject,
    pub(crate) project: Project,
    pub(crate) store: Arc<TestStore>,
    pub(crate) vcs: Arc<FakeVcs>,
    pub(crate) lander: Arc<FakeLander>,
    /// A real lander to use instead of [`Rig::lander`].
    pub(crate) real_lander: Option<Arc<dyn polywright_core::landing::Lander>>,
    pub(crate) settings: Arc<TestSettings>,
    pub(crate) credentials: Arc<TestCredentials>,
    pub(crate) backend: Arc<TestBackend>,
    pub(crate) reasoner: Arc<TestReasoner>,
    pub(crate) catalog: AgentCatalog,
    /// A file-system landing engine that lands in the project, when the
    /// rig has one ([`Rig::with_lander`]); it replaces [`Rig::lander`].
    pub(crate) fs_lander: Option<Arc<FsLander>>,
    /// A made-up home, with a projects folder and a `bin` folder on `PATH`,
    /// for the Project Creator's evidence.
    pub(crate) world: tempfile::TempDir,
    /// Draws written panels for their visual check.
    pub(crate) camera: Option<Arc<dyn crate::PanelCamera>>,
}

impl Rig {
    /// Where the Project Creator looks for evidence.
    pub(crate) fn surroundings(&self) -> Surroundings {
        let home = self.world.path().join("home");
        Surroundings {
            projects: home.join("Projects"),
            path: vec![home.join("bin")],
            apps: vec![home.join("Applications")],
            home: Some(home),
        }
    }

    /// A project with state, a git repository, a ready backend, a key and
    /// default settings; the reasoner plays `steps`.
    pub(crate) fn new(steps: Vec<Step>) -> Self {
        Self::with(
            steps,
            Vec::new(),
            BackendStatus::Ready {
                version: "lev 1.0".to_string(),
            },
        )
    }

    /// [`Rig::new`] with task scripts and a backend status.
    pub(crate) fn with(
        steps: Vec<Step>,
        scripts: Vec<FakeTaskScript>,
        status: BackendStatus,
    ) -> Self {
        let temp = TempProject::named("demo")
            .with_file("index.html", "<h1>Todo</h1>\n<p>accent: red</p>\n")
            .with_file("src/app.js", "const accent = 'red';\n");
        let project = Project::open(temp.path()).unwrap();
        let root = project.root.clone();
        let store = Arc::new(TestStore {
            inner: MemoryStateStore::default(),
            fail: Failures::default(),
            gate: Latch::default(),
            files: Mutex::default(),
        });
        store.inner.init(&ProjectManifest::named("demo")).unwrap();
        // Every task's workspace changes the same two files unless a test
        // says otherwise; workspaces live beside the project, never in it.
        let landing = temp.path().parent().unwrap().join("landing");
        let lander = FakeLander::new(&landing).with_changes(vec![
            Landed::Modified("index.html".to_string()),
            Landed::Added("dark.css".to_string()),
        ]);
        Self {
            _temp: temp,
            project,
            store,
            vcs: Arc::new(FakeVcs::new(true)),
            lander: Arc::new(lander),
            real_lander: None,
            settings: Arc::new(TestSettings {
                inner: MemorySettingsStore::default(),
                fail: Failures::default(),
            }),
            credentials: Arc::new(TestCredentials {
                inner: FakeCredentials::new(None),
                fail: Failures::default(),
            }),
            backend: Arc::new(TestBackend {
                inner: FakeBackend::new(status, scripts),
                fail: Failures::default(),
                probes: tokio::sync::Semaphore::new(0),
                check_launches: AtomicBool::new(true),
                project: root,
                held: Mutex::new(BTreeMap::new()),
                parameters: Mutex::new(Parameters::new()),
            }),
            reasoner: Arc::new(TestReasoner::new(steps)),
            catalog: catalog(),
            fs_lander: None,
            world: tempfile::tempdir().unwrap(),
            camera: None,
        }
    }

    /// With a landing engine that copies files between real folders.
    pub(crate) fn with_lander(mut self) -> Self {
        let lander = Arc::new(FsLander::new(&self.project.root));
        self.real_lander = Some(lander.clone());
        self.fs_lander = Some(lander);
        self
    }

    /// Without `.polywright/`.
    pub(crate) fn without_state(mut self) -> Self {
        self.store = Arc::new(TestStore {
            inner: MemoryStateStore::default(),
            fail: Failures::default(),
            gate: Latch::default(),
            files: Mutex::default(),
        });
        self
    }

    /// Set the user's settings.
    pub(crate) fn settings(self, settings: UserSettings) -> Self {
        self.settings.inner.save(&settings).unwrap();
        self
    }

    /// Set the project manifest.
    pub(crate) fn manifest(self, manifest: ProjectManifest) -> Self {
        self.store.inner.save_manifest(&manifest).unwrap();
        self
    }

    pub(crate) fn parts(&self) -> ServiceParts {
        ServiceParts {
            project: self.project.clone(),
            store: self.store.clone(),
            vcs: self.vcs.clone(),
            lander: match &self.real_lander {
                Some(lander) => Arc::clone(lander),
                None => self.lander.clone(),
            },
            settings: self.settings.clone(),
            credentials: self.credentials.clone(),
            backend: self.backend.clone(),
            reasoner: self.reasoner.clone(),
            catalog: self.catalog.clone(),
            surroundings: self.surroundings(),
            panel_camera: self.camera.clone(),
            watch_poll: Some(WATCH_POLL),
        }
    }

    /// Run the service end to end on its own thread.
    pub(crate) fn start(self) -> Harness {
        let trace = tracing_guard();
        let (link, endpoint) = channel(Arc::new(|| {}));
        let parts = self.parts();
        let thread = std::thread::spawn(move || run_service(parts, endpoint));
        Harness {
            rig: self,
            link: Some(link),
            seen: Vec::new(),
            cursor: 0,
            thread: Some(thread),
            _trace: trace,
        }
    }

    /// The service itself, for calling it directly.
    pub(crate) fn unit(self) -> Unit {
        let trace = tracing_guard();
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()
            .unwrap();
        let (link, endpoint) = channel(Arc::new(|| {}));
        let (_commands, events) = endpoint.split();
        let service = Service::new(self.parts(), runtime.handle().clone(), events);
        Unit {
            rig: self,
            service,
            link,
            _runtime: runtime,
            _trace: trace,
        }
    }
}

/// The service called directly, with its events.
pub(crate) struct Unit {
    pub(crate) rig: Rig,
    pub(crate) service: Arc<Service>,
    pub(crate) link: WorkerLink,
    _runtime: tokio::runtime::Runtime,
    _trace: tracing::subscriber::DefaultGuard,
}

impl Unit {
    /// Every event since the last call, once no work is in flight but the
    /// watchers of the tasks still running, which wait on the backend.
    pub(crate) fn events(&self) -> Vec<Event> {
        let busy = Arc::clone(&self.service.busy);
        wait_until("the service to go idle", &mut || {
            let following = {
                let state = self.service.state();
                let held = self.rig.backend.held.lock().unwrap();
                state
                    .tasks
                    .keys()
                    .filter(|task| held.contains_key(*task))
                    .count()
            };
            busy.load(Ordering::SeqCst) <= following
        });
        self.link.drain()
    }

    /// Close this service, as PolyWright closes, and open the same project
    /// again in a new one: what it kept on disk and in the store is read
    /// back.
    pub(crate) fn reopened(mut self) -> Unit {
        self.close_down();
        std::mem::replace(&mut self.rig, Rig::new(Vec::new())).unit()
    }

    /// Let go of every task the test left running, as PolyWright does when
    /// it closes, so their watchers end and the runtime can shut down. A
    /// watcher may still be starting its task, so this lets go until they
    /// have all ended.
    fn close_down(&mut self) {
        self.service.closing.store(true, Ordering::SeqCst);
        let busy = Arc::clone(&self.service.busy);
        wait_until("the task watchers to end", &mut || {
            self.rig.backend.held.lock().unwrap().clear();
            busy.load(Ordering::SeqCst) == 0
        });
    }
}

impl Drop for Unit {
    fn drop(&mut self) {
        self.close_down();
    }
}

/// The service running end to end, driven through the UI's link.
pub(crate) struct Harness {
    pub(crate) rig: Rig,
    link: Option<WorkerLink>,
    pub(crate) seen: Vec<Event>,
    cursor: usize,
    thread: Option<JoinHandle<()>>,
    _trace: tracing::subscriber::DefaultGuard,
}

impl Harness {
    pub(crate) fn send(&self, command: Command) {
        assert!(self.link.as_ref().unwrap().send(command));
    }

    /// The first event after the last one waited for that matches `want`.
    pub(crate) fn next(&mut self, what: &str, want: &dyn Fn(&Event) -> bool) -> Event {
        let link = self.link.as_ref().unwrap();
        let seen = &mut self.seen;
        let cursor = self.cursor;
        let mut found = None;
        wait_until(what, &mut || {
            seen.extend(link.drain());
            found = seen.iter().skip(cursor).position(want);
            found.is_some()
        });
        let index = cursor + found.unwrap();
        self.cursor = index + 1;
        self.seen[index].clone()
    }

    /// The first event after the last one waited for that matches `want`,
    /// leaving the cursor where it is: events from another thread that
    /// came before it are still found by the next wait.
    pub(crate) fn peek(&mut self, what: &str, want: &dyn Fn(&Event) -> bool) -> Event {
        let cursor = self.cursor;
        let found = self.next(what, want);
        self.cursor = cursor;
        found
    }

    /// Wait until `ready` holds for every event seen so far.
    pub(crate) fn until(&mut self, what: &str, ready: &dyn Fn(&[Event]) -> bool) {
        let link = self.link.as_ref().unwrap();
        let seen = &mut self.seen;
        wait_until(what, &mut || {
            seen.extend(link.drain());
            ready(seen)
        });
    }

    /// Every event since the harness started.
    pub(crate) fn all(&mut self) -> Vec<Event> {
        let link = self.link.as_ref().unwrap();
        self.seen.extend(link.drain());
        self.seen.clone()
    }

    /// Open a conversation and return its id.
    pub(crate) fn open(&mut self) -> ConversationId {
        self.send(Command::OpenConversation);
        match self.next("the conversation", &|e| {
            matches!(e, Event::ConversationOpened { .. })
        }) {
            Event::ConversationOpened { conversation, .. } => conversation,
            other => unreachable!("{other:?}"),
        }
    }

    pub(crate) fn say(&self, conversation: &ConversationId, text: &str) {
        self.send(Command::SendMessage {
            conversation: conversation.clone(),
            text: text.to_string(),
            panel: None,
            attachments: Vec::new(),
        });
    }

    /// Say `text` from the panel `panel`.
    pub(crate) fn say_from(&self, conversation: &ConversationId, text: &str, panel: &str) {
        self.send(Command::SendMessage {
            conversation: conversation.clone(),
            text: text.to_string(),
            panel: Some(panel.to_string()),
            attachments: Vec::new(),
        });
    }

    /// Wait for the next turn to finish.
    pub(crate) fn turn_finished(&mut self) {
        self.next("a turn to finish", &|e| {
            matches!(e, Event::TurnFinished { .. })
        });
    }

    /// Wait for the next question and return it.
    pub(crate) fn question(&mut self) -> Question {
        let event = self.next("a question", &|e| question_of(e).is_some());
        question_of(&event).unwrap()
    }

    /// Wait for the next message whose content matches `want`.
    pub(crate) fn message(
        &mut self,
        what: &str,
        want: &dyn Fn(&MessageContent) -> bool,
    ) -> Message {
        let event = self.next(
            what,
            &|e| matches!(e, Event::MessageAdded { message, .. } if want(&message.content)),
        );
        match event {
            Event::MessageAdded { message, .. } => message,
            other => unreachable!("{other:?}"),
        }
    }

    /// Wait for the next notice message and return its text.
    pub(crate) fn notice_message(&mut self) -> String {
        match self
            .message("a notice", &|c| matches!(c, MessageContent::Notice { .. }))
            .content
        {
            MessageContent::Notice { text, .. } => text,
            other => unreachable!("{other:?}"),
        }
    }

    /// Wait for the next out-of-conversation notice and return its text.
    pub(crate) fn notice(&mut self) -> String {
        match self.next("a notice", &|e| matches!(e, Event::Notice { .. })) {
            Event::Notice { text, .. } => text,
            other => unreachable!("{other:?}"),
        }
    }

    /// Wait for the next refusal about `subject` and return its message.
    pub(crate) fn refused(&mut self, subject: &Subject) -> String {
        let event = self.next(
            "a refusal",
            &|e| matches!(e, Event::Refused { subject: about, .. } if about == subject),
        );
        match event {
            Event::Refused { message, .. } => message,
            other => unreachable!("{other:?}"),
        }
    }

    /// Wait for the next setup report.
    pub(crate) fn setup(&mut self) -> SetupReport {
        match self.next("the setup report", &|e| matches!(e, Event::Setup(_))) {
            Event::Setup(report) => report,
            other => unreachable!("{other:?}"),
        }
    }

    /// How many events so far match `want`.
    pub(crate) fn count(&mut self, want: &dyn Fn(&Event) -> bool) -> usize {
        self.all().iter().filter(|e| want(e)).count()
    }

    /// Wait until every command sent so far has been through the dispatcher.
    pub(crate) fn sync(&mut self) {
        self.send(Command::LoadWorkspace);
        self.next("the dispatcher to catch up", &|e| {
            matches!(e, Event::Workspace(_))
        });
    }

    /// Wait for the next started task and return its id.
    pub(crate) fn task_started(&mut self) -> TaskId {
        match self
            .message("a task to start", &|c| {
                matches!(c, MessageContent::TaskStarted { .. })
            })
            .content
        {
            MessageContent::TaskStarted { task, .. } => task,
            other => unreachable!("{other:?}"),
        }
    }

    /// Wait until the reasoner has had `count` requests.
    pub(crate) fn requests(&mut self, count: usize) -> Vec<TurnRequest> {
        let reasoner = self.rig.reasoner.clone();
        wait_until("the reasoner's requests", &mut || {
            reasoner.request_count() >= count
        });
        reasoner.requests()
    }

    /// Drop the link and wait for the service to stop.
    pub(crate) fn stop(mut self) -> Rig {
        drop(self.link.take());
        self.thread.take().unwrap().join().unwrap();
        self.rig
    }

    /// Drop the link without waiting.
    pub(crate) fn drop_link(&mut self) {
        drop(self.link.take());
    }

    /// Wait for the service thread to stop.
    pub(crate) fn join(mut self) -> Rig {
        self.thread.take().unwrap().join().unwrap();
        self.rig
    }
}

/// The texts of the notices posted among `events`.
pub(crate) fn notices(events: &[Event]) -> Vec<String> {
    events
        .iter()
        .filter_map(|event| match event {
            Event::MessageAdded { message, .. } => match &message.content {
                MessageContent::Notice { text, .. } => Some(text.clone()),
                _ => None,
            },
            _ => None,
        })
        .collect()
}

/// The question an event carries, if it is one.
pub(crate) fn question_of(event: &Event) -> Option<Question> {
    match event {
        Event::MessageAdded { message, .. } => match &message.content {
            MessageContent::Question(question) => Some(question.clone()),
            _ => None,
        },
        _ => None,
    }
}

/// The last item of the request's history.
pub(crate) fn last_item(request: &TurnRequest) -> TurnItem {
    request.history.last().unwrap().clone()
}

/// The tool result in a request's history for `call`, as it is sent: its
/// text, or for a result routed into a region, a pointer to it.
pub(crate) fn pointer_of(request: &TurnRequest, call: &str) -> (String, bool) {
    request
        .history
        .iter()
        .find_map(|item| match item {
            TurnItem::ToolResult {
                id,
                output,
                is_error,
            } if id == call => Some((output.clone(), *is_error)),
            _ => None,
        })
        .unwrap_or_else(|| panic!("no result for {call} in {:#?}", request.history))
}

/// What the model is shown of `call`'s result in a request, and whether it
/// failed: the result itself, or, when it was routed into a region
/// ([`crate::routing`]), the region's entry it points at (with any
/// hand-off nudge after it), or the save it followed.
pub(crate) fn result_of(request: &TurnRequest, call: &str) -> (String, bool) {
    let (output, is_error) = pointer_of(request, call);
    let route = request.history.iter().find_map(|item| match item {
        TurnItem::ToolCall {
            id,
            name,
            arguments,
            ..
        } if id == call => crate::routing::route(name, arguments),
        _ => None,
    });
    let entry = route.as_ref().and_then(|route| {
        let region = request.context.iter().find(|r| r.name == route.region)?;
        Some(region.get_by_key(&route.key)?.content.to_string())
    });
    let pointed = output.contains("in your context under ");
    match (route, entry) {
        (Some(route), Some(_)) if pointed && route.region == crate::selector::FOCUS => {
            let said = output.split("\n[It is in your context").next().unwrap();
            (said.to_string(), is_error)
        }
        (Some(_), Some(entry)) if pointed => {
            let nudge = match output.ends_with(crate::budget::HAND_OFF_NOW) {
                true => crate::budget::HAND_OFF_NOW,
                false => "",
            };
            (format!("{entry}{nudge}"), is_error)
        }
        _ => (output, is_error),
    }
}

/// The `panel` block's version line for `view`, with no assets on disk.
pub(crate) fn version_line_of(view: &polywright_core::workspace::ViewSpec) -> String {
    let state = polywright_core::panel_versions::PanelState {
        storage: view.storage,
        panel: polywright_core::panel::to_text(&view.panel_file()),
        assets: BTreeMap::new(),
    };
    crate::context::version_line(Some(state.hash()))
}

/// The text of a context block.
pub(crate) fn block(request: &TurnRequest, label: &str) -> String {
    request
        .context
        .iter()
        .find(|region| region.name == label)
        .map(polywright_backend::region_text)
        .unwrap()
}

/// What the task whose workspace is `dir` made so far: its workspace's
/// records, with the records it staged over them, in the rig's project
/// beside the workspaces.
pub(crate) fn made(dir: &Path) -> polywright_context::backend::MemoryItems {
    use polywright_context::testing::Seed;
    let root = dir.parent().unwrap().parent().unwrap().join("demo");
    let task = dir.file_name().unwrap().to_string_lossy().into_owned();
    let staged = polywright_context::stage::StagedRun::new(&root, &task);
    let workspace = polywright_core::store::FsStateStore::new(dir);
    let items = crate::place::overlaid(&workspace, &workspace, &staged).unwrap();
    let made = polywright_context::backend::MemoryItems::default();
    for item in items {
        made.save_item(&item).unwrap();
    }
    made
}

/// Make the staged outputs of `task` impossible to write: its folder,
/// empty, read-only.
pub(crate) fn block_staged(unit: &Unit, task: &str) {
    use std::os::unix::fs::PermissionsExt;
    let staged = polywright_context::stage::staged_dir(&unit.service.project.root).join(task);
    let _ = std::fs::remove_dir_all(&staged);
    std::fs::create_dir_all(&staged).unwrap();
    // Read, it holds nothing; written, it refuses.
    std::fs::set_permissions(&staged, std::fs::Permissions::from_mode(0o555)).unwrap();
}

/// A project agent's report whose own check passed, `report` its words, as
/// its report stage's schema has it answer.
pub(crate) fn passed_report(report: &str) -> String {
    serde_json::json!({"verdict": "pass", "findings": [], "report": report, "beyond_focus": []})
        .to_string()
}

/// Answer the made request for `made` in the staged folder `dir` as the
/// service would, once it is asked: `bytes` as the file, or `error` as why
/// there is none. An answer left before the ask is cleared by it, so a
/// test plays the service from another thread.
pub(crate) fn serve_when_asked(
    dir: PathBuf,
    made: &str,
    bytes: Option<Vec<u8>>,
    error: Option<String>,
) {
    use crate::made_desk::{MadeAnswer, request_id, requests, write_answer};
    let made = made.to_owned();
    std::thread::spawn(move || {
        let id = request_id(&made);
        for _ in 0..10_000 {
            if requests(&dir).iter().any(|(asked, _)| *asked == id) {
                let answer = MadeAnswer {
                    made: made.clone(),
                    error,
                };
                write_answer(&dir, &id, &answer, bytes.as_deref());
                return;
            }
            std::thread::sleep(Duration::from_millis(1));
        }
    });
}
