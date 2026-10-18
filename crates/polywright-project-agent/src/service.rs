//! The service's shared state and its command handlers, apart from the
//! conversation loop ([`crate::turn`]), specialist tasks ([`crate::tasks`])
//! and the Project Creator ([`crate::creator`]).
//!
//! Everything here runs on tokio's blocking pool: the command dispatcher is
//! one long-lived blocking task that handles commands in arrival order, and
//! anything slow (a turn loop, a task, a setup probe, a keychain write) is a
//! [`Job`] on its own blocking task, so it never stalls the next command.
//! Async trait methods are driven from those threads with
//! [`Handle::block_on`]. Events go to the pump in `lib.rs`, the only owner of
//! the UI's endpoint.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, Sender};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use polywright_backend::{AgentCatalog, AgentDefinition, Backend, CredentialProvider, Reasoner};
use polywright_core::decision::DecisionRecord;
use polywright_core::manifest::ProjectManifest;
use polywright_core::settings::{CredentialSource, SettingsStore, UserSettings};
use polywright_core::setup::SetupReport;
use polywright_core::store::{StateStore, StoreError, TranscriptRecord};
use polywright_core::vcs::Vcs;
use polywright_core::worker::{Event, NoticeLevel, SCAN_CANCELLED};
use polywright_core::workspace::WorkspaceManifest;
use polywright_core::{
    ActivityId, ActivityIds, ActivityKind, ActivityOutcome, Command, ConversationId, MARKER_DIR,
    Project, Secret, TaskId,
};
use tokio::runtime::Handle;

use crate::conversation::Conversation;
use crate::policy::{self, EffectivePreferences};
use crate::tasks::LiveTask;
use crate::{ServiceParts, ViewValidator};

/// Work for a blocking thread.
pub(crate) type Job = Box<dyn FnOnce(&Arc<Service>) + Send>;

/// What a cancellable activity stands for.
#[derive(Debug, Clone)]
pub(crate) enum Target {
    /// A project scan, stopped by raising the flag.
    Scan(Arc<AtomicBool>),
    /// A conversation's turn.
    Turn(ConversationId),
    /// A specialist task.
    Task(TaskId),
}

/// Everything the service tracks in memory.
#[derive(Default)]
pub(crate) struct State {
    /// Activity ids, unique for the service's life.
    pub(crate) ids: ActivityIds,
    /// What each running activity stands for, for [`Command::Cancel`].
    pub(crate) targets: BTreeMap<ActivityId, Target>,
    /// Every conversation opened this session.
    pub(crate) conversations: BTreeMap<ConversationId, Conversation>,
    /// The conversation the UI has open.
    pub(crate) current: Option<ConversationId>,
    /// Tasks still running.
    pub(crate) tasks: BTreeMap<TaskId, LiveTask>,
    /// Decisions made before `.polywright/` existed, saved once it does.
    pub(crate) unsaved: Vec<DecisionRecord>,
}

/// Counts work in flight; dropping it marks the work done.
pub(crate) struct BusyGuard(Arc<AtomicUsize>);

impl Drop for BusyGuard {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

/// The Project Agent service.
pub(crate) struct Service {
    pub(crate) project: Project,
    pub(crate) store: Arc<dyn StateStore>,
    pub(crate) vcs: Arc<dyn Vcs>,
    pub(crate) settings: Arc<dyn SettingsStore>,
    pub(crate) credentials: Arc<dyn CredentialProvider>,
    pub(crate) backend: Arc<dyn Backend>,
    pub(crate) reasoner: Arc<dyn Reasoner>,
    pub(crate) catalog: AgentCatalog,
    pub(crate) validate_view: ViewValidator,
    pub(crate) runtime: Handle,
    pub(crate) events: Sender<Event>,
    busy: Arc<AtomicUsize>,
    settings_warned: AtomicBool,
    state: Mutex<State>,
}

impl Service {
    /// A service over `parts`, running its async work on `runtime` and
    /// sending its events to `events`.
    pub(crate) fn new(parts: ServiceParts, runtime: Handle, events: Sender<Event>) -> Arc<Self> {
        Arc::new(Self {
            project: parts.project,
            store: parts.store,
            vcs: parts.vcs,
            settings: parts.settings,
            credentials: parts.credentials,
            backend: parts.backend,
            reasoner: parts.reasoner,
            catalog: parts.catalog,
            validate_view: parts.validate_view,
            runtime,
            events,
            busy: Arc::new(AtomicUsize::new(0)),
            settings_warned: AtomicBool::new(false),
            state: Mutex::new(State::default()),
        })
    }

    /// The in-memory state. Never held across a model call, a backend call or
    /// git, only across quick store writes, which keeps the transcript in the
    /// order the conversation changed.
    pub(crate) fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Mark work in flight until the guard drops.
    pub(crate) fn busy_guard(&self) -> BusyGuard {
        self.busy.fetch_add(1, Ordering::SeqCst);
        BusyGuard(Arc::clone(&self.busy))
    }

    /// Whether any work is in flight.
    pub(crate) fn is_busy(&self) -> bool {
        self.busy.load(Ordering::SeqCst) > 0
    }

    /// Run `job` on its own blocking task, counted as work in flight.
    pub(crate) fn spawn(self: &Arc<Self>, job: Job) {
        let guard = self.busy_guard();
        let service = Arc::clone(self);
        self.runtime.spawn_blocking(move || {
            let _guard = guard;
            job(&service);
        });
    }

    /// Send `event` to the UI.
    pub(crate) fn emit(&self, event: Event) {
        let _ = self.events.send(event);
    }

    /// Tell the user something went wrong that they should know about.
    pub(crate) fn warn(&self, text: String) {
        self.emit(Event::Notice {
            level: NoticeLevel::Warning,
            text,
        });
    }

    /// Tell the user something failed.
    pub(crate) fn failure(&self, text: String) {
        self.emit(Event::Notice {
            level: NoticeLevel::Error,
            text,
        });
    }

    /// Handle commands in arrival order until the pump stops.
    pub(crate) fn serve(self: &Arc<Self>, inbox: &Receiver<(Command, BusyGuard)>) {
        for (command, _guard) in inbox {
            self.handle(command);
        }
    }

    /// Handle one command.
    pub(crate) fn handle(self: &Arc<Self>, command: Command) {
        match command {
            Command::LoadSummary => self.load_summary(),
            Command::Cancel(id) => self.cancel(id),
            Command::LoadSetup => self.refresh_setup(),
            Command::InitProjectState => self.init_project_state(),
            Command::InitGit => self.init_git(),
            Command::SetCredentialSource(source) => {
                self.change_settings(&mut |settings| settings.credentials = source);
            }
            Command::StoreApiKey {
                key,
                share_with_leviath,
            } => self.store_key(key, share_with_leviath),
            Command::SetAutonomy(level) => {
                self.change_settings(&mut |settings| settings.autonomy = level);
            }
            Command::SetProjectAutonomy(level) => {
                // Placeholder until the fix pass stores it in the manifest.
                let _ = level;
            }
            Command::SetModel { model, .. } => {
                self.change_settings(&mut |settings| settings.model.clone_from(&model));
            }
            Command::OpenConversation => self.open_conversation(),
            Command::NewConversation => self.new_conversation(false),
            Command::SendMessage { conversation, text } => self.send_message(&conversation, text),
            Command::AnswerQuestion {
                conversation,
                question,
                answer,
            } => self.answer_question(&conversation, &question, &answer),
            Command::ChangeAssumption {
                conversation,
                decision,
                correction,
            } => self.change_assumption(&conversation, &decision, &correction),
            Command::StopTurn(conversation) => self.stop_turn(&conversation),
            Command::AnswerTask {
                task,
                interaction,
                approve,
                note,
            } => self.answer_task(task, interaction, approve, note),
            Command::CancelTask(task) => self.cancel_task(&task),
            Command::LoadTasks => self.load_tasks(),
            Command::LoadDiff(task) => self.load_diff(task),
            Command::ApplyTask(task) => self.settle_task(&task, true),
            Command::DiscardTask(task) => self.settle_task(&task, false),
            Command::LoadDecisions => {
                let ledger = self.ledger();
                self.emit(Event::Decisions(ledger));
            }
            Command::LoadWorkspace => self.load_workspace(),
            Command::AcceptView(id) => self.edit_view(&id, true),
            Command::RemoveView(id) => self.edit_view(&id, false),
            Command::ViewAction {
                view,
                action,
                context,
            } => self.view_action(&view, &action, &context),
            Command::StartCreator => self.new_conversation(true),
        }
    }

    /// The agent a conversation runs.
    pub(crate) fn agent(&self, creator: bool) -> &AgentDefinition {
        if creator {
            &self.catalog.project_creator
        } else {
            &self.catalog.project_agent
        }
    }

    /// The user's settings, or the defaults (with one warning) when they
    /// cannot be read.
    pub(crate) fn user_settings(&self) -> UserSettings {
        match self.settings.load() {
            Ok(settings) => settings,
            Err(error) => {
                if !self.settings_warned.swap(true, Ordering::SeqCst) {
                    self.warn(format!(
                        "Your settings could not be read ({error}); PolyWright is using the \
                         defaults until they are saved again."
                    ));
                }
                UserSettings::default()
            }
        }
    }

    /// The project manifest, if there is one.
    pub(crate) fn manifest(&self) -> Option<ProjectManifest> {
        self.store.load_manifest().ok().flatten()
    }

    /// The decision preferences in effect.
    pub(crate) fn preferences(&self) -> EffectivePreferences {
        let manifest = self.manifest();
        policy::effective_preferences(
            manifest.as_ref().map(|manifest| &manifest.preferences),
            &self.user_settings(),
        )
    }

    // ── Setup and settings ──────────────────────────────────────────────

    /// Check what PolyWright needs, on its own task, and send the report.
    pub(crate) fn refresh_setup(self: &Arc<Self>) {
        self.spawn(Box::new(|service| service.report_setup()));
    }

    fn report_setup(&self) {
        let settings = self.user_settings();
        let project_level = self
            .store
            .load_manifest()
            .ok()
            .flatten()
            .and_then(|manifest| manifest.preferences.autonomy);
        let git_note = self
            .vcs
            .enclosing_repo()
            .map(|top| format!("inside the repository at {}", top.display()));
        let report = SetupReport {
            credentials: self.credentials.status(settings.credentials),
            backend: self.runtime.block_on(self.backend.probe()),
            model: settings.model,
            project_state: self.store.exists(),
            git_repo: self.vcs.is_repo(),
            git_note,
            autonomy: project_level.unwrap_or(settings.autonomy),
            autonomy_from_project: project_level.is_some(),
        };
        self.emit(Event::Setup(report));
    }

    fn save_settings(&self, settings: &UserSettings) {
        if let Err(error) = self.settings.save(settings) {
            self.failure(format!("Could not save your settings: {error}"));
        }
    }

    fn change_settings(self: &Arc<Self>, change: &mut dyn FnMut(&mut UserSettings)) {
        let mut settings = self.user_settings();
        change(&mut settings);
        self.save_settings(&settings);
        self.refresh_setup();
    }

    fn store_key(self: &Arc<Self>, key: Secret, share: bool) {
        self.spawn(Box::new(move |service| {
            match service.credentials.store(&key, share) {
                Err(error) => service.failure(format!("Could not store the API key: {error}")),
                Ok(()) if !share => service.use_own_key(),
                Ok(()) => {}
            }
            service.report_setup();
        }));
    }

    /// A key stored for PolyWright only is never read from Leviath's item, so
    /// switch to PolyWright's own item, where the key just went.
    fn use_own_key(&self) {
        let mut settings = self.user_settings();
        if settings.credentials == CredentialSource::Leviath {
            settings.credentials = CredentialSource::PolyWright;
            self.save_settings(&settings);
        }
    }

    fn init_git(self: &Arc<Self>) {
        self.spawn(Box::new(|service| {
            if let Err(error) = service.vcs.init() {
                service.failure(format!(
                    "Could not make this folder a git repository: {error}"
                ));
            }
            service.report_setup();
        }));
    }

    fn init_project_state(self: &Arc<Self>) {
        let manifest = ProjectManifest::named(&self.project.name);
        if let Err(error) = self.init_state(&manifest) {
            self.failure(format!("Could not create {MARKER_DIR}/: {error}"));
        }
        self.refresh_setup();
    }

    /// Create `.polywright/` with `manifest`, then save what this session
    /// kept in memory until now: transcripts and decisions.
    pub(crate) fn init_state(&self, manifest: &ProjectManifest) -> Result<(), StoreError> {
        let mut state = self.state();
        let existed = self.store.exists();
        self.store.init(manifest)?;
        if !existed {
            for (id, conversation) in &state.conversations {
                for record in &conversation.records {
                    self.save_record(id, record);
                }
            }
            for record in std::mem::take(&mut state.unsaved) {
                self.save_decision(&record);
            }
        }
        self.emit(Event::ProjectStateReady);
        Ok(())
    }

    // ── Project state ───────────────────────────────────────────────────

    /// Tell the user project state could not be saved.
    pub(crate) fn store_failed(&self, error: &StoreError) {
        tracing::warn!(%error, "could not save project state");
        self.warn(format!("Could not save to {MARKER_DIR}/: {error}"));
    }

    /// Append one transcript record to the store.
    pub(crate) fn save_record(&self, id: &ConversationId, record: &TranscriptRecord) {
        if let Err(error) = self.store.append_transcript(id, record) {
            self.store_failed(&error);
        }
    }

    fn save_decision(&self, record: &DecisionRecord) {
        if let Err(error) = self.store.append_decision(record) {
            self.store_failed(&error);
        }
    }

    /// Record a decision in the ledger (in memory until `.polywright/`
    /// exists) and show it.
    pub(crate) fn record_decision(&self, state: &mut State, record: DecisionRecord) {
        if self.store.exists() {
            self.save_decision(&record);
        } else {
            state.unsaved.push(record.clone());
        }
        self.emit(Event::DecisionRecorded(record));
    }

    /// The ledger folded to each decision's current state.
    pub(crate) fn ledger(&self) -> Vec<DecisionRecord> {
        let mut records = match self.store.load_decisions() {
            Ok(records) => records,
            Err(error) => {
                self.warn(format!("Could not read the decision ledger: {error}"));
                Vec::new()
            }
        };
        records.extend(self.state().unsaved.iter().cloned());
        fold(records)
    }

    fn load_tasks(&self) {
        match self.store.load_tasks() {
            Ok(tasks) => self.emit(Event::Tasks(tasks)),
            Err(error) => self.warn(format!("Could not read the task records: {error}")),
        }
    }

    fn load_workspace(&self) {
        match self.store.load_workspace() {
            Ok(workspace) => self.emit(Event::Workspace(workspace)),
            Err(error) => self.warn(format!("Could not read the workspace: {error}")),
        }
    }

    /// AcceptView (`accept`) or RemoveView.
    fn edit_view(&self, id: &str, accept: bool) {
        let mut workspace = match self.store.load_workspace() {
            Ok(workspace) => workspace,
            Err(error) => return self.warn(format!("Could not read the workspace: {error}")),
        };
        let found = if accept {
            accept_view(&mut workspace, id)
        } else {
            remove_view(&mut workspace, id)
        };
        if !found {
            return self.warn(format!("There is no view called \"{id}\"."));
        }
        if let Err(error) = self.store.save_workspace(&workspace) {
            return self.failure(format!("Could not save the workspace: {error}"));
        }
        self.emit(Event::Workspace(workspace));
    }

    // ── Activities ──────────────────────────────────────────────────────

    fn load_summary(self: &Arc<Self>) {
        let flag = Arc::new(AtomicBool::new(false));
        let id = {
            let mut state = self.state();
            let id = state.ids.allocate();
            state.targets.insert(id, Target::Scan(Arc::clone(&flag)));
            id
        };
        self.emit(Event::ActivityStarted {
            id,
            label: format!("Scanning {}", self.project.name),
            kind: ActivityKind::Background,
            cancellable: true,
        });
        self.spawn(Box::new(move |service| service.scan(id, &flag)));
    }

    /// Scan the project for its summary, stopping when `cancelled` is raised.
    pub(crate) fn scan(&self, id: ActivityId, cancelled: &AtomicBool) {
        let scanned = self
            .project
            .summary_unless(&mut || cancelled.load(Ordering::SeqCst));
        let (result, outcome) = match scanned {
            Ok(Some(summary)) => (Ok(summary), ActivityOutcome::Succeeded),
            Ok(None) => (Err(SCAN_CANCELLED.to_string()), ActivityOutcome::Cancelled),
            Err(error) => {
                let message = error.to_string();
                (Err(message.clone()), ActivityOutcome::Failed { message })
            }
        };
        self.state().targets.remove(&id);
        self.emit(Event::SummaryLoaded(result));
        self.emit(Event::ActivityFinished { id, outcome });
    }

    /// Cancel whatever activity `id` stands for.
    pub(crate) fn cancel(self: &Arc<Self>, id: ActivityId) {
        let target = self.state().targets.get(&id).cloned();
        match target {
            Some(Target::Scan(flag)) => flag.store(true, Ordering::SeqCst),
            Some(Target::Turn(conversation)) => self.stop_turn(&conversation),
            Some(Target::Task(task)) => self.cancel_task(&task),
            // Unknown and finished ids are ignored quietly: headless clients
            // send Cancel(ActivityId(0)) as a liveness probe.
            None => {
                let id = id.0;
                tracing::trace!(id, "cancel ignored: nothing cancellable has that id");
            }
        }
    }
}

/// Fold ledger records to each decision's latest record, in the order the
/// decisions were first made.
pub(crate) fn fold(records: Vec<DecisionRecord>) -> Vec<DecisionRecord> {
    let mut folded: Vec<DecisionRecord> = Vec::new();
    for record in records {
        match folded.iter_mut().find(|known| known.id == record.id) {
            Some(known) => *known = record,
            None => folded.push(record),
        }
    }
    folded
}

fn accept_view(workspace: &mut WorkspaceManifest, id: &str) -> bool {
    match workspace.views.iter_mut().find(|view| view.id == id) {
        Some(view) => {
            view.accepted = true;
            true
        }
        None => false,
    }
}

fn remove_view(workspace: &mut WorkspaceManifest, id: &str) -> bool {
    let before = workspace.views.len();
    workspace.views.retain(|view| view.id != id);
    workspace.views.len() < before
}
