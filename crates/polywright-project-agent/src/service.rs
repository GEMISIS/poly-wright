//! The service's shared state and its command handlers, apart from setup and
//! settings ([`crate::setup`]), the conversation loop ([`crate::turn`]),
//! specialist tasks ([`crate::tasks`], [`crate::restart`]), the Project
//! Creator ([`crate::creator`]) and bug reports ([`crate::bugs`]).
//!
//! Everything here runs on tokio's blocking pool or on the thread that waits
//! for the UI's commands: the command dispatcher is one long-lived blocking
//! task that handles commands in arrival order, and anything slow (a turn
//! loop, a task, a setup probe, a keychain write) is a [`Job`] on its own
//! blocking task, so it never stalls the next command. Async trait methods are
//! driven from those threads with [`Handle::block_on`]. Events go straight to
//! the UI through the service's [`EventSender`], from whichever thread has
//! them.
//!
//! A panic in one command or one job is a bug in PolyWright, and is
//! contained ([`contain`]): it fails just that command or job, the user is
//! told in a notice, and the thread goes on to the next.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering};
use std::sync::mpsc::Receiver;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Instant;

use polywright_backend::{AgentCatalog, AgentDefinition, Backend, CredentialProvider, Reasoner};
use polywright_core::agents::AgentTree;
use polywright_core::contain;
use polywright_core::conversation::{ConversationKind, CreatorMode};
use polywright_core::creation::CreationRecord;
use polywright_core::decision::DecisionRecord;
use polywright_core::evidence::Surroundings;
use polywright_core::landing::Lander;
use polywright_core::manifest::ProjectManifest;
use polywright_core::panel_versions::ChangedBy;
use polywright_core::settings::{SettingsStore, UserSettings};
use polywright_core::setup::BackendStatus;
use polywright_core::store::{StateStore, StoreError, TranscriptRecord};
use polywright_core::suggestion::Reading;
use polywright_core::task::TaskRecord;
use polywright_core::vcs::Vcs;
use polywright_core::worker::{
    CreationProgress, CreationStep, Event, EventSender, NoticeLevel, SCAN_CANCELLED, StepState,
    Subject,
};
use polywright_core::workspace::{ViewSpec, WorkspaceManifest};
use polywright_core::{
    ActivityId, ActivityIds, ActivityKind, ActivityOutcome, CapabilityRequestId, Command,
    ConversationId, MARKER_DIR, Project, SpecialistProposalId, TaskId,
};
use tokio::runtime::Handle;

use crate::ServiceParts;
use crate::actions::{Actions, REPORT_EVERY};
use crate::browse::Browser;
use crate::budget::INLINE_MS;
use crate::capabilities::{Request, SIGN_IN_EVERY_MS, SIGN_IN_TRIES};
use crate::conversation::Conversation;
use crate::designer::{LOOKS_EVERY_MS, PanelTask};
use crate::editor::Editor;
use crate::panel_host::{Jobs, PanelHost};
use crate::policy::{self, EffectivePreferences};
use crate::specialists::Proposed;
use crate::tasks::LiveTask;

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
    /// A panel's command run: the panel and the run.
    PanelRun(String, u64),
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
    /// Tasks left running last time whose runs Leviath could not be reached
    /// to follow yet.
    pub(crate) unfollowed: BTreeMap<TaskId, TaskRecord>,
    /// Decisions made before `.polywright/` existed, saved once it does.
    pub(crate) unsaved: Vec<DecisionRecord>,
    /// Project specialists the agent creator designed, waiting for the user.
    pub(crate) proposals: BTreeMap<SpecialistProposalId, Proposed>,
    /// Open capability requests.
    pub(crate) capabilities: BTreeMap<CapabilityRequestId, Request>,
    /// The requests the user said no to this session ([`crate::declined`]).
    pub(crate) declined: Vec<crate::declined::Declined>,
    /// What a new project's panel designer is to be asked, from the proposal
    /// the user accepted, until the Project Agent's conversation opens.
    pub(crate) starting_panels: Option<String>,
    /// The setup waiting on the model designer ([`crate::model_design`]).
    pub(crate) pending_model: Option<crate::model_design::PendingModel>,
    /// A new project's panel designer task, while it makes the starting
    /// panels.
    pub(crate) starting_task: Option<TaskId>,
    /// The agents the accepted proposal sets up, by id, while they are
    /// designed or wait for the user ([`crate::starting`]).
    pub(crate) starting_agents: BTreeMap<String, polywright_backend::tools::ProposedAgent>,
    /// The agents the accepted proposal set up whose design failed this
    /// session, by id: their name and why, which panels' `agent_status`
    /// sources show.
    pub(crate) failed_agents: BTreeMap<String, (String, String)>,
    /// The agents the user accepted with a structure, by id: each is saved
    /// when its design is done, with no second question
    /// ([`crate::first_step`]).
    pub(crate) accepted_agents: std::collections::BTreeSet<String>,
    /// How many times each design went back to the agent creator with its
    /// problems, by its call and agent ([`crate::designing`]).
    pub(crate) design_rounds: BTreeMap<String, u32>,
    /// The agents the agent maker is hooking up to a block, by its call and
    /// agent, until its task ends ([`crate::agent_design`]).
    pub(crate) agent_makes: BTreeMap<String, crate::agent_design::Making>,
    /// The designs whose run was stopped for its refusals, by their key:
    /// what its task fails with ([`crate::design_check`]).
    pub(crate) refused_designs: BTreeMap<String, String>,
    /// The problems each design's latest refusal listed, by its key, until
    /// its task ends: a run that ends without a design says them
    /// ([`crate::design_check`]).
    pub(crate) last_refusals: BTreeMap<String, Vec<String>>,
    /// The creator interviews whose proposal was already sent back once
    /// about a kind kept as free text where a structured format fits
    /// ([`crate::starting::Service::format_advice`]): the second proposal
    /// is the creator's last word.
    pub(crate) format_advised: std::collections::BTreeSet<ConversationId>,
    /// Each running panel designer task, by task ([`crate::designer`]).
    pub(crate) panel_tasks: BTreeMap<TaskId, PanelTask>,
    /// The readers of each live task's desks ([`crate::readers`]).
    pub(crate) readers: crate::readers::Readers,
    /// Each task's agents, by task, as last sent: its runs and every run
    /// below them ([`crate::agents`]).
    pub(crate) agents: BTreeMap<TaskId, AgentTree>,
    /// The project's map, once the explorer made it this session
    /// ([`crate::explore`]).
    pub(crate) project_map: Option<polywright_core::project_map::ProjectMap>,
    /// The project's last scan, and when it was made, reused while it is
    /// fresh ([`crate::explore::SCAN_FRESH`]).
    pub(crate) scanned: Option<(std::time::Instant, polywright_core::project_map::ProjectMap)>,
    /// How long the explorer may run; [`crate::explore::EXPLORE_WAIT`]
    /// unless a test says otherwise.
    pub(crate) explore_wait: Option<std::time::Duration>,
    /// The models each setup interview runs on, best first, chosen at its
    /// first turn ([`crate::deeper`]).
    pub(crate) interview_models: BTreeMap<ConversationId, Vec<String>>,
    /// How many answers to yes-or-no questions were kept this session: the
    /// number of the latest ([`crate::model_registry::Confirmed`]).
    pub(crate) answers_kept: u64,
    /// What the user was last told of the commands seeding refused
    /// ([`crate::seed_commands::refused_text`]), so the same notice is
    /// not said again on each designer launch.
    pub(crate) refused_told: Option<String>,
    /// The interview the project is being planned in, while it has not
    /// ended ([`crate::planning`]).
    pub(crate) planning: Option<crate::planning::Planning>,
    /// The panels the Project Agent suggested this session, oldest first
    /// ([`Service::suggest_panel`]).
    pub(crate) suggested: Vec<polywright_core::suggestion::Suggestion>,
}

/// Counts work in flight; dropping it marks the work done.
pub(crate) struct BusyGuard(pub(crate) Arc<AtomicUsize>);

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
    pub(crate) lander: Arc<dyn Lander>,
    pub(crate) settings: Arc<dyn SettingsStore>,
    pub(crate) credentials: Arc<dyn CredentialProvider>,
    pub(crate) backend: Arc<dyn Backend>,
    pub(crate) reasoner: Arc<dyn Reasoner>,
    /// Draws written panels off screen, for their visual check.
    pub(crate) camera: Option<Arc<dyn crate::PanelCamera>>,
    pub(crate) catalog: AgentCatalog,
    pub(crate) runtime: Handle,
    pub(crate) events: EventSender,
    /// The kinds with pieces nobody chose a component for, as the UI was
    /// last told ([`Service::say_undecided`]).
    pub(crate) undecided: Mutex<Vec<polywright_core::worker::UndecidedKind>>,
    /// Jobs in flight.
    pub(crate) busy: Arc<AtomicUsize>,
    /// What agents did, for the pace the UI shows.
    pub(crate) actions: Actions,
    /// Raised once the UI has gone: tasks still running are left to the
    /// backend, and their records as they are.
    pub(crate) closing: AtomicBool,
    /// Whether the tasks left running last time have been picked up again.
    pub(crate) resumed: AtomicBool,
    /// Held across each read, change and write of the open model
    /// conflicts, so two settling at once never lose each other's.
    pub(crate) pending_lock: Mutex<()>,
    /// The backend's status at its last probe.
    pub(crate) backend_status: Mutex<BackendStatus>,
    /// What Leviath said about providers when it was last read: every
    /// provider it knows, its preference, and each sign-in's state.
    pub(crate) leviath: Mutex<polywright_core::provider_view::LeviathView>,
    /// How often a browser sign-in is checked for, in milliseconds.
    pub(crate) sign_in_every_ms: AtomicU64,
    /// How many times a browser sign-in is checked for.
    pub(crate) sign_in_tries: AtomicU32,
    /// What the panels' watcher knows.
    pub(crate) panels: PanelHost,
    /// Where to look for evidence of how the user works.
    pub(crate) surroundings: Surroundings,
    /// Setting the project up, while it runs: kept apart from [`State`] so
    /// a step can be recorded with the state's lock held.
    pub(crate) record: Mutex<Option<CreationRecord>>,
    /// The records of tasks that run before `.polywright/` exists, saved
    /// once it does: kept apart from [`State`] for the same reason.
    pub(crate) unsaved_tasks: Mutex<BTreeMap<TaskId, TaskRecord>>,
    /// What the project's own model calls have cost ([`crate::own_calls`]):
    /// kept apart from [`State`] for the same reason, and read as the
    /// service starts, never under the state's lock.
    pub(crate) calls: crate::own_calls::Calls,
    /// What waits on the user (proposed agents, dispatches held for a
    /// model, news for the Project Agent), kept until it is settled
    /// ([`crate::waiting`]).
    pub(crate) kept: crate::waiting::Kept,
    /// What finished runs' records said of the models that answered a
    /// stage ([`crate::answered`]).
    pub(crate) answers: crate::answered::Answers,
    /// The files open in the editor.
    pub(crate) editor: Editor,
    /// The file browser's open folders.
    pub(crate) browser: Browser,
    /// How often a running panel designer's look desk is read, in
    /// milliseconds ([`crate::designer`]).
    pub(crate) looks_poll_ms: AtomicU64,
    /// How long one look at a panel may take, drawing and asking the vision model, in
    /// milliseconds ([`crate::look_desk::LOOK_BUDGET`]).
    pub(crate) look_budget_ms: AtomicU64,
    /// How long a look past its budget waits for the call it stopped, in
    /// milliseconds ([`crate::look_desk::LOOK_GRACE_MS`]).
    pub(crate) look_grace_ms: AtomicU64,
    /// How often an agent creator run's model desk is read for
    /// registrations, in milliseconds ([`crate::model_registry`]).
    pub(crate) model_desk_poll_ms: AtomicU64,
    /// How often a running task's made desk is read for the files its
    /// check stage asks to measure, in milliseconds
    /// ([`crate::made_desk`]).
    pub(crate) made_poll_ms: AtomicU64,
    /// Held while a panel changes, from its state before to its state after
    /// ([`Service::panel_change`]).
    pub(crate) versioning: Mutex<()>,
    /// When each step of setting the project up started, for the logs.
    pub(crate) step_clock: Mutex<HashMap<CreationStep, Instant>>,
    /// The paths given to the files of a slot that holds many, so two
    /// tasks landing in one slot at once never take one name
    /// ([`crate::outputs`]).
    pub(crate) given_paths: Mutex<BTreeSet<String>>,
    /// Held while setting up decides and starts its next part
    /// ([`crate::setup_flow`]), so two parts ending at once never start
    /// the same one twice.
    pub(crate) advancing: Mutex<()>,
    /// Whether setting up, read back after a restart, withholds the
    /// steps that had not started until the user continues it
    /// ([`crate::setup_pause`]).
    pub(crate) pause: Mutex<crate::setup_pause::Pause>,
    /// The question offering to update the panels for kinds and agents
    /// added since they were planned, while it waits ([`crate::gaps`]).
    pub(crate) panel_offer: Mutex<crate::gaps::Offer>,
    /// How long a Project Agent turn may work inline before it is told to
    /// hand the rest to a task, in milliseconds.
    pub(crate) inline_ms: AtomicU64,
    /// What Leviath reported the last time it was read: its models,
    /// providers and provider order ([`crate::deeper`]).
    pub(crate) known_models: Mutex<Option<Arc<crate::capabilities::Snapshot>>>,
    /// Leviath's mime registry as it was last read, which the project's own
    /// rows layer over ([`Service::base_registry`]); `None` until it is.
    pub(crate) leviath_mime: Mutex<Option<leviath_core::mime::MimeRegistry>>,
    settings_warned: AtomicBool,
    /// The built-ins this build ships, as blueprints, once worked out
    /// ([`crate::agent_blueprints`]).
    pub(crate) shipped: crate::agent_blueprints::Shipped,
    /// Each built-in's installed copy being worked out, by blueprint name
    /// ([`crate::agent_blueprints::session`]).
    pub(crate) blueprint_sessions: crate::agent_blueprints::session::Sessions,
    /// What Leviath has installed, as last read
    /// ([`crate::leviath_agents::listing`]).
    pub(crate) leviath_listing: crate::leviath_agents::listing::Listing,
    /// Held across every read, change and write of the user's settings
    /// that must not lose another's ([`Service::change_settings`],
    /// [`Service::record_in_settings`]).
    pub(crate) settings_lock: Mutex<()>,
    /// The order Models & media's limit reports go out in
    /// ([`crate::limit_reports`]).
    pub(crate) limit_reports: crate::limit_reports::ReportOrder,
    state: Mutex<State>,
}

impl Service {
    /// A service over `parts`, running its async work on `runtime` and
    /// sending its events to `events`.
    pub(crate) fn new(parts: ServiceParts, runtime: Handle, events: EventSender) -> Arc<Self> {
        let busy = Arc::new(AtomicUsize::new(0));
        let panels = PanelHost::new(
            &parts.project.root,
            Jobs::new(runtime.clone(), events.clone()),
        );
        *crate::panel_host::lock(&panels.poll) = parts.watch_poll;
        let browser = Browser::new(&parts.project.root, events.clone());
        let calls = crate::own_calls::Calls::new(&parts.project.root);
        let kept = crate::waiting::Kept::new(&parts.project.root);
        let actions = Actions::new(
            events.clone(),
            runtime.clone(),
            Arc::clone(&busy),
            REPORT_EVERY,
        );
        // A key read waiting on the OS's consent prompt is said, so the
        // wait never looks like a hang: the window shows it as a note, and
        // `polywright chat` prints it.
        let notices = events.clone();
        parts.credentials.announce_slow_reads(Arc::new(move |text| {
            notices.emit(Event::Notice {
                level: NoticeLevel::Info,
                text,
            });
        }));
        Arc::new(Self {
            project: parts.project,
            store: parts.store,
            vcs: parts.vcs,
            lander: parts.lander,
            settings: parts.settings,
            credentials: parts.credentials,
            backend: parts.backend,
            reasoner: parts.reasoner,
            camera: parts.panel_camera,
            catalog: parts.catalog,
            runtime,
            events,
            undecided: Mutex::default(),
            busy,
            actions,
            closing: AtomicBool::new(false),
            resumed: AtomicBool::new(false),
            pending_lock: Mutex::new(()),
            backend_status: Mutex::new(BackendStatus::Unknown),
            leviath: Mutex::new(polywright_core::provider_view::LeviathView::default()),
            sign_in_every_ms: AtomicU64::new(SIGN_IN_EVERY_MS),
            sign_in_tries: AtomicU32::new(SIGN_IN_TRIES),
            panels,
            surroundings: parts.surroundings,
            record: Mutex::new(None),
            unsaved_tasks: Mutex::new(BTreeMap::new()),
            calls,
            kept,
            editor: Editor::default(),
            answers: crate::answered::Answers::default(),
            browser,
            looks_poll_ms: AtomicU64::new(LOOKS_EVERY_MS),
            look_budget_ms: AtomicU64::new(crate::look_desk::LOOK_BUDGET_MS),
            look_grace_ms: AtomicU64::new(crate::look_desk::LOOK_GRACE_MS),
            model_desk_poll_ms: AtomicU64::new(crate::model_registry::DESK_EVERY_MS),
            made_poll_ms: AtomicU64::new(crate::made_desk::MADE_EVERY_MS),
            versioning: Mutex::new(()),
            step_clock: Mutex::new(HashMap::new()),
            given_paths: Mutex::new(BTreeSet::new()),
            advancing: Mutex::new(()),
            pause: Mutex::default(),
            panel_offer: Mutex::new(crate::gaps::Offer::default()),
            inline_ms: AtomicU64::new(INLINE_MS),
            known_models: Mutex::new(None),
            leviath_mime: Mutex::new(None),
            settings_warned: AtomicBool::new(false),
            shipped: std::sync::OnceLock::new(),
            blueprint_sessions: Mutex::new(BTreeMap::new()),
            leviath_listing: Default::default(),
            settings_lock: Mutex::new(()),
            limit_reports: Default::default(),
            state: Mutex::new(State::default()),
        })
    }

    /// The in-memory state. Never held across a model call, a backend call or
    /// git, only across quick store writes, which keeps the transcript in the
    /// order the conversation changed.
    pub(crate) fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Run `job` on its own blocking task, counted as work in flight. A
    /// panic in it is a bug in PolyWright: it ends just this job, and the
    /// user is told.
    pub(crate) fn spawn(self: &Arc<Self>, job: Job) {
        self.busy.fetch_add(1, Ordering::SeqCst);
        let guard = BusyGuard(Arc::clone(&self.busy));
        let service = Arc::clone(self);
        self.runtime.spawn_blocking(move || {
            let _guard = guard;
            if let Err(panic) = contain::catch(|| job(&service)) {
                service.hit_bug("working in the background", &panic);
            }
        });
    }

    /// PolyWright hit a bug while `doing` something, which `panic` said, and
    /// stopped just that: log it, and tell the user. The crash recorder
    /// already wrote the report.
    pub(crate) fn hit_bug(&self, doing: &str, panic: &str) {
        tracing::error!(doing, panic, "a bug in background work was contained");
        self.emit(Event::Notice {
            level: NoticeLevel::Error,
            text: contain::bug(doing, panic),
        });
    }

    /// Send `event` to the UI.
    pub(crate) fn emit(&self, event: Event) {
        self.panels_observe(&event);
        self.editor.observe(&event);
        self.events.emit(event);
    }

    /// Tell the user something went wrong that they should know about.
    pub(crate) fn warn(&self, text: String) {
        self.emit(Event::Notice {
            level: NoticeLevel::Warning,
            text,
        });
    }

    /// Refuse a command the UI shows as pending, so its pending state clears.
    pub(crate) fn refuse(&self, subject: Subject, message: String) {
        self.emit(Event::Refused { subject, message });
    }

    /// [`Service::refuse`], and say why in a notice at `level` too.
    pub(crate) fn refuse_with(&self, level: NoticeLevel, subject: Subject, message: String) {
        self.emit(Event::Notice {
            level,
            text: message.clone(),
        });
        self.refuse(subject, message);
    }

    /// Start an activity and show it.
    pub(crate) fn announce(
        &self,
        label: String,
        kind: ActivityKind,
        cancellable: bool,
    ) -> ActivityId {
        let id = self.state().ids.allocate();
        self.emit(Event::ActivityStarted {
            id,
            label,
            kind,
            cancellable,
        });
        id
    }

    /// Handle commands in arrival order until the receiving thread stops.
    pub(crate) fn serve(self: &Arc<Self>, inbox: &Receiver<Command>) {
        for command in inbox {
            self.handle(command);
        }
    }

    /// Handle one command. A panic while handling it is a bug in PolyWright:
    /// it fails just this command, the user is told, and the next command
    /// is handled as usual.
    pub(crate) fn handle(self: &Arc<Self>, command: Command) {
        let named = contain::named(&command);
        if let Err(panic) = contain::catch(|| self.handle_uncaught(command)) {
            self.hit_bug(&format!("handling “{named}”"), &panic);
        }
    }

    /// Handle one command, uncaught.
    fn handle_uncaught(self: &Arc<Self>, command: Command) {
        match command {
            Command::LoadSummary => self.load_summary(),
            Command::Cancel(id) => self.cancel(id),
            Command::LoadSetup | Command::CheckSetup => {
                self.retry_follows();
                self.spawn(Box::new(|service| service.retire_routing()));
                self.load_setup(command == Command::CheckSetup);
            }
            Command::InitProjectState => self.init_project_state(),
            Command::InitGit => self.init_git(),
            Command::StoreProviderKey { provider, key } => self.store_provider_key(provider, key),
            Command::ForgetKey(provider) => self.forget_provider(provider),
            Command::SignIn(provider) => self.sign_in(provider),
            Command::SignOut(provider) => self.sign_out(provider),
            Command::SetDefaultProvider(provider) => self.set_default_provider(provider),
            Command::LetSpecialistsUse(provider) => self.let_specialists_use(provider),
            Command::CheckAgentBlueprints => self.check_agent_blueprints(),
            Command::InstallAgentBlueprint { name, installed } => {
                self.install_agent_blueprint(name, installed);
            }
            Command::SetAutonomy(level) => {
                self.change_settings(&mut |settings| settings.autonomy = level);
            }
            Command::SetRunWithoutAsking(on) => {
                let saved = self.change_settings(&mut |settings| settings.run_without_asking = on);
                if saved && on {
                    self.allow_waiting();
                }
            }
            Command::SetProjectAutonomy(level) => self.set_project_autonomy(level),
            Command::SetModel {
                model,
                allow_data_sharing,
            } => self.set_model(&model, allow_data_sharing),
            Command::OpenConversation => {
                self.open_conversation();
            }
            Command::NewConversation => {
                self.new_conversation(ConversationKind::ProjectAgent);
                // News kept for a Project Agent conversation reaches this one.
                self.show_waiting();
                self.deliver_news();
            }
            Command::SendMessage {
                conversation,
                text,
                panel,
                attachments,
            } => self.send_attached(&conversation, text, panel, None, attachments),
            Command::StageAttachment { id, source } => self.stage_attachment(id, source),
            Command::LoadAttachmentPicture { sha256, path } => {
                self.load_attachment_picture(sha256, path);
            }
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
            Command::StopTurn(conversation) => {
                self.stop_turn(&conversation, Subject::Conversation(conversation.clone()));
            }
            Command::AnswerTask {
                task,
                interaction,
                answer,
            } => self.answer_task(task, interaction, answer),
            Command::CancelTask(task) | Command::StopTask(task) => {
                self.stop_task(&task, Subject::Task(task.clone()));
            }
            Command::MessageTask { task, text } => self.message_task(task, text),
            Command::LoadAgentDetail { task, run } => self.load_agent_detail(task, run),
            Command::StopAgent { task, run } => self.stop_agent(task, run),
            Command::LoadTasks => self.load_tasks(),
            Command::LoadDiff(task) => self.load_diff(task),
            Command::LandTask(task) => self.land_command(task),
            Command::UndoTask(task) => self.undo_task(task),
            Command::ResolveConflict { task, path, choice } => {
                self.choose_command(task, path, choice);
            }
            Command::LoadHistory => self.spawn(Box::new(|service| service.emit_history())),
            Command::SetCommitLanded(on) => {
                self.change_settings(&mut |settings| settings.commit_landed = on);
            }
            Command::LoadDecisions => {
                let ledger = self.ledger();
                self.emit(Event::Decisions(ledger));
            }
            Command::LoadWorkspace => {
                self.load_workspace();
                self.start_panels();
            }
            Command::ReadWorkspace => self.load_workspace(),
            Command::DecideKind(kind) => {
                self.spawn(Box::new(move |service| service.decide_command(&kind)));
            }
            Command::AcceptView(id) => self.edit_view(&id, true),
            Command::RemoveView(id) => self.edit_view(&id, false),
            Command::RenameView { view, title } => self.rename_view(&view, &title),
            Command::MoveView { view, index } => self.move_view(&view, index),
            Command::MovePanel { view, storage } => self.move_panel(&view, storage),
            Command::LoadPanelVersions(panel) => self.load_panel_versions(panel),
            Command::LoadPanelVersion { panel, seq } => self.load_panel_version(panel, seq),
            Command::RestorePanelVersion { panel, seq } => self.restore_command(&panel, seq),
            Command::SetPanelStorage(storage) => {
                self.change_settings(&mut |settings| settings.panel_storage = storage);
            }
            Command::LoadProjectConfig => self.load_project_config(),
            Command::SaveProjectConfig(manifest) => self.save_project_config(manifest),
            Command::StartCreator(mode) => self.start_creator(mode),
            Command::LoadAgents => self.load_agents(),
            Command::RemoveSpecialist(id) => self.remove_specialist(id),
            Command::FindModel(need) => {
                self.spawn(Box::new(move |service| service.find_model(need)))
            }
            Command::LoadMediaLimits => {
                self.spawn(Box::new(|service| service.report_media_limits()));
            }
            Command::CorrectMediaLimit { model, seconds } => {
                self.spawn(Box::new(move |service| {
                    service.correct_media_limit(&model, seconds);
                }));
            }
            Command::ForgetSeenLimit { model } => {
                self.spawn(Box::new(move |service| service.forget_seen_limit(&model)));
            }
            Command::AcceptSpecialist(proposal) => {
                self.spawn(Box::new(move |service| {
                    service.accept_specialist(&proposal);
                }));
            }
            Command::DeclineSpecialist(proposal) => self.decline_specialist(&proposal),
            Command::RetrySetupAgent(agent) => {
                self.spawn(Box::new(move |service| service.retry_setup_agent(&agent)));
            }
            Command::ContinueSetup => {
                self.spawn(Box::new(|service| service.continue_setup()));
            }
            Command::AcceptPlan {
                conversation,
                question,
                leave_out,
            } => self.accept_plan(&conversation, &question, &leave_out),
            Command::ShowConversation(side) => self.show_conversation(side),
            Command::LoadSuggestions => self.say_found(Reading::NotAsked),
            Command::LookDeeper => self.look_deeper(),
            Command::ConnectProvider { request, how, key } => {
                self.connect_provider(request, how, key);
            }
            Command::AllowWebResearch {
                request,
                allow,
                brave_key,
            } => self.allow_web_research(request, allow, brave_key),
            Command::ApproveScript { request, approve } => self.approve_script(request, approve),
            Command::DismissCapability(request) => self.dismiss_capability(&request),
            Command::FileBugReport { draft, bundle } => self.file_bug_report(draft, bundle),
            Command::OpenFile(path) => self.open_file(path),
            Command::CloseFile(path) => self.close_file(&path),
            Command::SaveFile { path, text, base } => self.save_file(path, text, &base),
            Command::CompareFile { path, mine, theirs } => self.compare_file(path, &mine, &theirs),
            Command::LoadFileMedia { path, read, ask } => self.load_file_media(path, read, ask),
            Command::AskAboutFile {
                conversation,
                text,
                file,
                attachments,
            } => {
                let file = self.owned_now(file);
                self.send_attached(&conversation, text, None, Some(file), attachments);
            }
            Command::Panel(command) => self.panel(command),
            Command::Proposal(command) => self.proposal_command(command),
            Command::LoadTimeline => self.spawn(Box::new(|service| service.emit_timeline())),
            Command::UndoEntry { seq, force } => {
                self.spawn(Box::new(move |service| service.undo_entry(seq, force)));
            }
            Command::LoadInbox => self.spawn(Box::new(|service| service.emit_inbox())),
            Command::InboxAccept(id) => {
                self.spawn(Box::new(move |service| service.inbox_accept(&id)));
            }
            Command::InboxReject(id) => {
                self.spawn(Box::new(move |service| service.inbox_reject(&id)));
            }
            Command::InboxRetarget { id, target } => {
                self.spawn(Box::new(move |service| {
                    service.inbox_retarget(&id, &target)
                }));
            }
            Command::Browse(command) => self.browse(command),
            Command::AgentPage(command) => self.agent_page(command),
        }
    }

    /// The agent a conversation of `kind` runs.
    pub(crate) fn agent(&self, kind: ConversationKind) -> &AgentDefinition {
        match kind {
            ConversationKind::ProjectAgent => &self.catalog.project_agent,
            ConversationKind::Creator(CreatorMode::NewProject) => &self.catalog.project_creator,
            ConversationKind::Creator(CreatorMode::ExistingProject) => {
                &self.catalog.existing_project_creator
            }
            ConversationKind::PanelProposal => &self.catalog.panel_proposer,
        }
    }

    /// Report a step of setting the project up, record it, and log how
    /// long it took once it is over.
    pub(crate) fn progress(&self, step: CreationStep, state: StepState, detail: Option<String>) {
        self.report_step(CreationProgress::new(step, state, detail));
    }

    /// [`Service::progress`], with the whole news: what can be tried again
    /// besides.
    pub(crate) fn report_step(&self, progress: CreationProgress) {
        self.time_step(progress.step, &progress.state);
        self.change_record(&mut |record| record.progressed(progress.clone()));
        self.emit(Event::CreationProgress(progress));
    }

    /// Note when `step` started running, and once it is over, log how long
    /// it took.
    fn time_step(&self, step: CreationStep, state: &StepState) {
        let mut clock = self
            .step_clock
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if *state == StepState::Running {
            clock.entry(step).or_insert_with(Instant::now);
        } else if let Some(started) = clock.remove(&step) {
            let secs = started.elapsed().as_secs_f64();
            tracing::info!(
                ?step,
                ?state,
                secs,
                "a step of setting the project up ended"
            );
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

    /// Create `.polywright/` with `manifest`, then save what this session
    /// kept in memory until now: transcripts, decisions and the records of
    /// the tasks that ran without it.
    pub(crate) fn init_state(&self, manifest: &ProjectManifest) -> Result<(), StoreError> {
        let mut state = self.state();
        let mut tasks = self.unsaved_tasks();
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
            for record in std::mem::take(&mut *tasks).into_values() {
                if let Err(error) = self.store.save_task(&record) {
                    self.store_failed(&error);
                }
            }
        }
        drop((state, tasks));
        // The interview's turns, taken before there was state; saved off
        // the state's lock.
        if !existed {
            self.save_ledger();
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

    /// The records of the tasks that run before `.polywright/` exists.
    fn unsaved_tasks(&self) -> MutexGuard<'_, BTreeMap<TaskId, TaskRecord>> {
        self.unsaved_tasks
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    /// Save the record of a task as it starts. One that may run before
    /// `.polywright/` exists (`stateless`: the provider scout, which a
    /// setup interview may need) is kept in memory until it does.
    pub(crate) fn keep_task(&self, record: &TaskRecord, stateless: bool) -> Result<(), StoreError> {
        let mut tasks = self.unsaved_tasks();
        if stateless && !self.store.exists() {
            tasks.insert(record.id.clone(), record.clone());
            return Ok(());
        }
        self.store.save_task(record)
    }

    /// Save `record`, telling the user when that fails; a task kept in
    /// memory ([`Service::keep_task`]) stays there until `.polywright/`
    /// exists.
    pub(crate) fn save_task(&self, record: &TaskRecord) {
        let mut tasks = self.unsaved_tasks();
        let kept = tasks.get_mut(&record.id).filter(|_| !self.store.exists());
        if let Some(kept) = kept {
            *kept = record.clone();
        } else if let Err(error) = self.store.save_task(record) {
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

    /// LoadTasks: every task record, after picking up the ones left running
    /// last time, and trying again to follow those Leviath could not be
    /// reached for.
    fn load_tasks(self: &Arc<Self>) {
        self.resume_tasks();
        self.retry_follows();
        self.show_kept_chains();
        match self.store.load_tasks() {
            Ok(tasks) => self.emit(Event::Tasks(tasks)),
            Err(error) => self.warn(format!("Could not read the task records: {error}")),
        }
    }

    pub(crate) fn load_workspace(&self) {
        match self.store.load_workspace() {
            Ok(workspace) => self.emit(Event::Workspace(workspace)),
            Err(error) => self.warn(format!("Could not read the workspace: {error}")),
        }
        // Listed for the panels' menus; nothing is chosen on a load.
        self.say_undecided(false);
    }

    /// AcceptView (`accept`) or RemoveView.
    fn edit_view(&self, id: &str, accept: bool) {
        self.change_view(id, &mut |workspace| {
            let found = if accept {
                accept_view(workspace, id)
            } else {
                remove_view(workspace, id)
            };
            found.then_some(()).ok_or_else(|| no_such_view(id))
        });
    }

    /// RenameView: a title of one to [`MAX_TITLE_CHARS`] characters once
    /// trimmed. The panel's file changes, so it keeps a version.
    fn rename_view(&self, id: &str, title: &str) {
        let title = title.trim();
        let ids = [id.to_string()];
        let _changing = self.panel_change();
        self.before_panel_change(&ids);
        let renamed = self.change_view(id, &mut |workspace| {
            if title.is_empty() {
                return Err(TITLE_BLANK.to_string());
            }
            if title.chars().count() > MAX_TITLE_CHARS {
                return Err(TITLE_TOO_LONG.to_string());
            }
            let view = find_view(workspace, id)?;
            view.title = title.to_string();
            Ok(())
        });
        if renamed {
            let summary = format!("Renamed to “{title}”");
            self.after_panel_change(&ids, ChangedBy::You, &summary);
        }
    }

    /// MoveView: to `index`, or the end of the list when that is past it.
    fn move_view(&self, id: &str, index: usize) {
        self.change_view(id, &mut |workspace| {
            let at = workspace
                .views
                .iter()
                .position(|view| view.id == id)
                .ok_or_else(|| no_such_view(id))?;
            let view = workspace.views.remove(at);
            let to = index.min(workspace.views.len());
            workspace.views.insert(to, view);
            Ok(())
        });
    }

    /// Change the workspace with `change`, save it and show it, and say
    /// whether it was saved. A change that returns `Err` refuses the
    /// command with that message, and nothing is saved: the workspace as it
    /// was read is sent first (a copy taken before `change`, whatever it
    /// did), so the refusal is never read as a view that is gone waiting
    /// on the user again.
    pub(crate) fn change_view(
        &self,
        id: &str,
        change: &mut dyn FnMut(&mut WorkspaceManifest) -> Result<(), String>,
    ) -> bool {
        let subject = Subject::View(id.to_string());
        let mut workspace = match self.store.load_workspace() {
            Ok(workspace) => workspace,
            Err(error) => {
                let message = format!("Could not read the workspace: {error}");
                self.refuse_with(NoticeLevel::Warning, subject, message);
                return false;
            }
        };
        let read = workspace.clone();
        if let Err(message) = change(&mut workspace) {
            self.emit(Event::Workspace(read));
            self.refuse_with(NoticeLevel::Warning, subject, message);
            return false;
        }
        if let Err(error) = self.store.save_workspace(&workspace) {
            let message = format!("Could not save the workspace: {error}");
            self.refuse_with(NoticeLevel::Error, subject, message);
            return false;
        }
        self.emit(Event::Workspace(workspace));
        true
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
            Some(Target::Turn(conversation)) => {
                self.stop_turn(&conversation, Subject::Activity(id))
            }
            Some(Target::Task(task)) => self.stop_task(&task, Subject::Activity(id)),
            Some(Target::PanelRun(panel, run)) => self.cancel_run(&panel, run),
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

/// The most characters a view's title may have.
pub(crate) const MAX_TITLE_CHARS: usize = 60;

/// Why a blank title is refused.
pub(crate) const TITLE_BLANK: &str = "A panel needs a name.";

/// Why a title over [`MAX_TITLE_CHARS`] is refused.
pub(crate) const TITLE_TOO_LONG: &str = "Panel names can be at most 60 characters long.";

pub(crate) fn no_such_view(id: &str) -> String {
    format!("There is no view called \"{id}\".")
}

fn find_view<'a>(
    workspace: &'a mut WorkspaceManifest,
    id: &str,
) -> Result<&'a mut ViewSpec, String> {
    workspace
        .views
        .iter_mut()
        .find(|view| view.id == id)
        .ok_or_else(|| no_such_view(id))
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
