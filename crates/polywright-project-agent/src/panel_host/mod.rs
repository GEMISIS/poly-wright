//! The panel host: the worker side of the project's model-view-controller
//! panels (see [`polywright_core::worker::PanelCommand`] for the protocol).
//!
//! - **Specs.** Every panel of the workspace is read from its YAML file,
//!   parsed and validated against the catalog and the model
//!   ([`load`]), and listed to the UI with its problems
//!   ([`PanelEvent::Listed`]): on project open, whenever the workspace or a
//!   panel file changes (a [`watch::Hub`] sees edits by hand, landed tasks,
//!   a `git pull`), and whenever the model's kinds change.
//! - **Slices.** The UI asks for each binding's slice; the host resolves it
//!   through the [`Store`], remembers what it depends on ([`slices`]), and
//!   when the store's change bus says something it depends on changed,
//!   resolves it again and pushes it.
//! - **Mutations.** A panel's submissions are applied through
//!   [`Store::apply`] as the user, from the panel; refusals go back to the
//!   panel as agent-legible errors. A project file's text saved after the
//!   file changed on disk is kept as a card to settle ([`texts`]).
//! - **Agents.** Which agents can run is worked out here, never while a
//!   slice resolves, and sent with the model ([`availability`]).
//! - **Gestures.** An agent button starts a task ([`dispatch`]); a run
//!   button runs a `command` item behind the project's approvals
//!   ([`runs`]), into a live preview for `view.preview_frame`
//!   ([`previews`]). Both only ever come from a press, and a double press
//!   starts one: each claims its key (the command; the agent with its
//!   items and slot) before it starts, so different contexts go on their
//!   own. A button with a fixed `item` feeds its run that item alone, and
//!   that item is all it may change.
//! - **Button states.** Where each button's work stands (waiting for
//!   approval, running, done, failed with why, stopped) is told to its
//!   panel whenever it changes and when the panel opens ([`actions`]);
//!   what agent buttons started is kept on this machine, so the states
//!   come back after a restart. Stop beside a running button stops its run
//!   or its task.
//! - **Media.** Pictures, working copies' image layers and sounds' and
//!   videos' timelines and still frames are read and decoded here, never
//!   on the UI thread ([`pictures`], [`track`], [`frames`]), a few at a
//!   time and each once however many ask ([`media`]); other changed files
//!   are told to the window, whose web views reload.
//! - **Order.** The bus's changes are handled one at a time, in order, and
//!   every slice sent says the model's generation it was read at, so the
//!   UI keeps the newest whatever order they arrive in.
//! - **View state** is debounced into `.polywright/local/session/`
//!   ([`session`]).

mod actions;
mod approvals;
mod availability;
mod bindings;
mod chat_runs;
mod dispatch;
mod drafts;
pub(crate) mod frames;
mod fresh;
mod heavy;
mod jobs;
mod load;
mod media;
mod pictures;
mod previews;
mod runner;
mod runs;
mod session;
mod slices;
mod start_map;
mod texts;
pub(crate) mod track;
mod watch;

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::RecvTimeoutError;
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError, Weak};
use std::time::{Duration, Instant};

use leviath_core::mime::MimeRegistry;
use panel_spec::slice::{Actor, Origin};
use panel_spec::{ErrorCode, PanelError, Where};
use polywright_context::bus::Changed;
use polywright_context::files::Report as FilesReport;
use polywright_context::store::OnDuplicate;
use polywright_context::{Envelope, ItemStore, Mutation, Store};
use polywright_core::item::projected::WithCore;
use polywright_core::worker::{
    Event, HostedPanel, InvokeAsk, NoticeLevel, PanelCommand, PanelEvent, RecordBadge, Subject,
};
use polywright_core::workspace::WorkspaceManifest;

use crate::resolve::model::ModelConflict;
use crate::service::{BusyGuard, Service};
pub(crate) use dispatch::{Dispatched, Going, SELECTION};
use frames::Frames;
pub(crate) use jobs::Jobs;
use jobs::Lane;
pub use load::snapshot;
use media::{Ask, Media};
use previews::Previews;
use runs::Runs;
use session::Sessions;
use slices::Tracked;
pub(crate) use slices::resolve;
use watch::{Hub, Seen};

/// How long the change listener waits before it looks whether to stop.
const LISTEN_EVERY: Duration = Duration::from_millis(200);

/// How often at most a panel's Resolve looks at the project's files: a
/// selection that moves asks again each time, and the watch hears of
/// edits meanwhile.
pub(crate) const CHECK_FILES_EVERY: Duration = Duration::from_secs(2);

pub(crate) fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The project's panel host and everything its parts share.
pub(crate) struct PanelHost {
    /// Where its blocking work runs.
    pub(crate) jobs: Jobs,
    /// The project's model store, once made.
    pub(crate) store: OnceLock<Store>,
    /// The panels' view state.
    sessions: Sessions,
    /// The panels as last listed, by id.
    pub(crate) hosted: Mutex<BTreeMap<String, HostedPanel>>,
    /// The panels the UI was last sent.
    sent: Mutex<Option<Vec<HostedPanel>>>,
    /// The workspace the UI was last shown, and the one last checked.
    shown: Mutex<(Option<WorkspaceManifest>, Option<WorkspaceManifest>)>,
    /// The slices the UI asked for, by panel.
    pub(crate) tracked: Mutex<BTreeMap<String, Tracked>>,
    /// Command runs: waiting for approval, and going.
    pub(crate) runs: Runs,
    /// What agent buttons started, for the busy guard.
    pub(crate) going: Going,
    /// Where each button's work stands.
    pub(crate) actions: actions::Actions,
    /// The duplicate decision cards placement asked, waiting on the user.
    pub(crate) duplicates: crate::place::Duplicates,
    /// The parts being repaired for breaking their contract, and those
    /// that could not be ([`crate::mend`]).
    pub(crate) repairs: crate::mend::Repairs,
    /// The panel proposals being discussed ([`crate::proposals`]).
    pub(crate) proposals: crate::proposals::Proposals,
    /// The dispatches waiting on a plan of their item's values
    /// ([`crate::spec_first`]).
    pub(crate) spec_plans: crate::spec_first::Plans,
    /// The plans of dispatches in order ([`crate::chains`]).
    pub(crate) chains: crate::chains::Chains,
    /// The transforms bindings are resolved with, once made.
    transforms: OnceLock<polywright_context::transforms::Transforms>,
    /// Live previews, open while their runs go.
    pub(crate) previews: Previews,
    /// Project files' text saved after the file changed under it.
    pub(crate) texts: texts::Texts,
    /// Which agents can't run now, and why.
    pub(crate) availability: availability::Availability,
    /// Videos' still frames, decoded and kept.
    pub(crate) frames: Frames,
    /// Media asks being decoded.
    pub(crate) media: Media,
    /// The model's generation: how many changes the bus has told of. Each
    /// slice sent says the one it was read at.
    pub(crate) generation: AtomicU64,
    /// Where the bus's changes are handled, one at a time, in order.
    changes: Arc<Lane>,
    /// Held while a Refresh starts its steps.
    pub(crate) refreshing: Mutex<()>,
    /// Heavy steps waiting for their tasks.
    pub(crate) heavy: heavy::Waiting,
    /// Held while History's timeline is read and sent, so they go in order.
    pub(crate) timeline: Mutex<()>,
    /// When a Resolve last looked at the project's files.
    files_looked: Mutex<Option<Instant>>,
    /// What runs before each media decode (tests: a slow decoder, or one
    /// with a bug).
    #[cfg(test)]
    pub(crate) decoding: Mutex<Option<Arc<dyn Fn() + Send + Sync>>>,
    /// What runs between a Resolve's read and its look at the generation
    /// (tests: a change landing meanwhile).
    #[cfg(test)]
    pub(crate) resolving: Mutex<Option<Box<dyn Fn() + Send>>>,
    /// The project's watch, once started.
    hub: Mutex<Option<Arc<Hub>>>,
    /// The service, once the host started.
    service: OnceLock<Weak<Service>>,
    /// Whether it has stopped for good.
    stopped: Arc<AtomicBool>,
    /// How often the watch polls, when it polls rather than hearing from
    /// the OS (tests poll).
    pub(crate) poll: Mutex<Option<Duration>>,
}

impl PanelHost {
    /// The panel host for the project at `root`, its jobs run by `jobs`.
    pub(crate) fn new(root: &std::path::Path, jobs: Jobs) -> Self {
        Self {
            sessions: Sessions::new(root, jobs.clone()),
            runs: Runs::new(root),
            jobs,
            store: OnceLock::new(),
            hosted: Mutex::default(),
            sent: Mutex::new(None),
            shown: Mutex::default(),
            tracked: Mutex::default(),
            going: Going::default(),
            actions: actions::Actions::new(root),
            duplicates: crate::place::Duplicates::new(root),
            repairs: crate::mend::Repairs::new(root),
            spec_plans: crate::spec_first::Plans::new(root),
            chains: crate::chains::Chains::new(root),
            proposals: crate::proposals::Proposals::new(root),
            transforms: OnceLock::new(),
            previews: Previews::default(),
            texts: texts::Texts::new(root),
            availability: availability::Availability::default(),
            frames: Frames::default(),
            media: Media::default(),
            generation: AtomicU64::new(0),
            changes: Lane::new("reflecting a model change", 1),
            refreshing: Mutex::default(),
            heavy: heavy::Waiting::default(),
            timeline: Mutex::default(),
            files_looked: Mutex::new(None),
            #[cfg(test)]
            decoding: Mutex::new(None),
            #[cfg(test)]
            resolving: Mutex::new(None),
            hub: Mutex::new(None),
            service: OnceLock::new(),
            stopped: Arc::new(AtomicBool::new(false)),
            poll: Mutex::new(None),
        }
    }

    /// Whether it has stopped for good.
    pub(crate) fn stopped(&self) -> bool {
        self.stopped.load(Ordering::SeqCst)
    }

    /// Whether it was started ([`Service::start_panels`]): only the window
    /// opening the project's panels starts it.
    #[cfg(test)]
    pub(crate) fn started(&self) -> bool {
        self.service.get().is_some()
    }

    /// Whether a Resolve should look at the project's files now: not
    /// within [`CHECK_FILES_EVERY`] of the last look.
    pub(crate) fn files_due(&self) -> bool {
        let mut looked = lock(&self.files_looked);
        let due = looked.is_none_or(|at| at.elapsed() >= CHECK_FILES_EVERY);
        if due {
            *looked = Some(Instant::now());
        }
        due
    }
}

/// `result`'s value, or `None` with its error logged, for a write whose
/// failure only costs history (a log line, a disposable record).
pub(crate) fn logged<T, E: std::fmt::Display>(doing: &str, result: Result<T, E>) -> Option<T> {
    // The error is said apart from the value, so what is told is one copy
    // whatever the result's types.
    say_failed(doing, result.as_ref().err().map(ToString::to_string));
    result.ok()
}

/// Log that `doing` failed, when it says why.
fn say_failed(doing: &str, error: Option<String>) {
    if let Some(error) = error {
        tracing::warn!(%error, doing, "a write failed");
    }
}

/// Run `f` with the service `weak` names, while it is alive.
fn with_service(weak: &Weak<Service>, f: impl FnOnce(Arc<Service>)) {
    if let Some(service) = weak.upgrade() {
        f(service);
    }
}

impl Service {
    /// The project's model store: the one writer of its kinds and items,
    /// with what PolyWright keeps itself (tasks, agents, panels, decisions,
    /// conversations) read in as items of the core kinds.
    pub(crate) fn model(&self) -> &Store {
        self.panels.store.get_or_init(|| {
            let backend: Arc<dyn ItemStore> = Arc::new(WithCore::new(
                Arc::clone(&self.store),
                MimeRegistry::builtin(),
            ));
            Store::new(backend)
        })
    }

    /// Start the project's panel host, once: its watch, its change
    /// listener, and the panels' first listing.
    pub(crate) fn start_panels(self: &Arc<Self>) {
        let host = &self.panels;
        let weak = Arc::downgrade(self);
        if host.stopped() || host.service.set(weak.clone()).is_err() {
            return;
        }
        self.wire_landing_undo();
        let seen = weak.clone();
        let on_seen = Arc::new(move |what: Seen| {
            with_service(&seen, |service| service.panel_files_seen(what));
        });
        let poll = *lock(&host.poll);
        *lock(&host.hub) = Some(Hub::start(&self.project.root, on_seen, poll));
        let changes = self.model().subscribe();
        let stopped = Arc::clone(&host.stopped);
        let listening = weak;
        std::thread::Builder::new()
            .name("panels-listen".to_owned())
            .spawn(move || {
                while !stopped.load(Ordering::SeqCst) {
                    match changes.recv_timeout(LISTEN_EVERY) {
                        Ok(changed) => with_service(&listening, |service| {
                            service.model_change(changed);
                        }),
                        Err(RecvTimeoutError::Timeout) => {}
                        Err(RecvTimeoutError::Disconnected) => return,
                    }
                }
            })
            .expect("the OS refused to start the panels' change listener");
        self.spawn(Box::new(|service| {
            service.load_calls();
            // Plans whose task was never kept, or is gone, are let go.
            service.sweep_plans();
            service.sync_panels();
            // On open: records edited while PolyWright was closed are
            // badged, and files changed outside are taken as they are.
            service.model().validate_records();
            service.files_checked(service.model().check_files());
            service.emit_model();
            // Which agents can run: the badges and buttons say so.
            service.check_agents(None);
        }));
    }

    /// What a check of the project's files found: stale working copies are
    /// moved by code where it is safe and badged otherwise (the resolver
    /// is not asked: nobody started anything), and what views show of the
    /// model is sent again when a record's badge changed.
    pub(crate) fn files_checked(self: &Arc<Self>, report: FilesReport) {
        let stale: Vec<ModelConflict> = report
            .stale
            .iter()
            .filter_map(|stale| self.model().stale_conflict(&stale.item, &stale.slot))
            .map(ModelConflict::StaleWorkingCopy)
            .collect();
        // Settled together: one look at what is open, one write.
        if !stale.is_empty() {
            self.settle_conflicts(stale, false);
        }
        if !report.problems.is_empty() || report.bindings {
            self.emit_model();
        }
    }

    /// Stop the host: its watch, its listener and its runs, and write the
    /// view state still waiting. Once stopped, it doesn't start again.
    pub(crate) fn stop_panels(&self) {
        let host = &self.panels;
        host.stopped.store(true, Ordering::SeqCst);
        if let Some(hub) = lock(&host.hub).take() {
            hub.stop();
        }
        host.runs.stop_all();
        host.previews.close_all();
        self.heavy_closed();
        host.sessions.writes.flush();
    }

    /// Note what the UI is told that the host must know: a changed
    /// workspace may add, change or remove panels.
    pub(crate) fn panels_observe(&self, event: &Event) {
        self.actions_observe(event);
        // The agents or the models changed: which agents can run is
        // checked again (nothing is started).
        if let (true, Some(weak)) = (
            availability::changes_availability(event),
            self.panels.service.get().cloned(),
        ) {
            self.panels
                .jobs
                .run("checking which agents can run", move || {
                    with_service(&weak, |service| service.check_agents(None));
                });
        }
        let Event::Workspace(workspace) = event else {
            return;
        };
        let changed = {
            let mut shown = lock(&self.panels.shown);
            shown.0 = Some(workspace.clone());
            shown.1.as_ref() != Some(workspace)
        };
        if let (true, Some(weak)) = (changed, self.panels.service.get().cloned()) {
            self.panels.jobs.run("checking the panels", move || {
                with_service(&weak, |service| service.sync_panels());
            });
        }
    }

    /// What the watch saw: records changed behind the store's back are
    /// read again (and announced on its bus); a changed panel file or
    /// workspace is shown again; other files are told to the window, whose
    /// web views reload.
    fn panel_files_seen(self: &Arc<Self>, seen: Seen) {
        if !seen.files.is_empty() {
            let files = seen.files.clone();
            self.emit(Event::Panel(PanelEvent::FilesChanged(files)));
            // The files are items too: their views read them again.
            self.refresh_slices(&Changed {
                keys: seen
                    .files
                    .iter()
                    .map(|file| format!("file/{file}"))
                    .collect(),
                kinds: vec![polywright_core::kind::FILE.to_owned()],
                seq: None,
            });
        }
        if !seen.records.is_empty() {
            let problems = self.model().record_problems();
            let report = self.model().records_seen(&seen.records);
            if self.model().record_problems() != problems {
                self.emit_model();
            }
            self.files_checked(report);
        }
        if !seen.files.is_empty() {
            self.files_checked(self.model().files_seen(&seen.files));
        }
        if !seen.core.is_empty() {
            let mut kinds: Vec<String> = seen
                .core
                .iter()
                .filter_map(|key| key.split_once('/').map(|(kind, _)| kind.to_owned()))
                .collect();
            kinds.sort();
            kinds.dedup();
            self.refresh_slices(&Changed {
                keys: seen.core.clone(),
                kinds,
                seq: None,
            });
        }
        if seen.polled {
            self.files_checked(self.model().check_files());
        }
        if seen.workspace || !seen.panels.is_empty() {
            match self.store.load_workspace() {
                Ok(workspace) => {
                    let shown = lock(&self.panels.shown).0.clone();
                    if shown.as_ref() != Some(&workspace) {
                        self.emit(Event::Workspace(workspace));
                    }
                }
                Err(error) => {
                    tracing::debug!(%error, "the panels' watch could not read the workspace")
                }
            }
        }
    }

    /// List every panel of the workspace, checked, and tell the UI when the
    /// list changed.
    pub(crate) fn sync_panels(&self) {
        let workspace = match self.store.load_workspace() {
            Ok(workspace) => workspace,
            Err(error) => {
                tracing::debug!(%error, "the panel host could not read the workspace");
                return;
            }
        };
        lock(&self.panels.shown).1 = Some(workspace.clone());
        let listed = load::list(
            &self.project.root,
            &workspace,
            &crate::known_agents::KnownAgents::new(self.model(), self.button_agents()),
            self.model(),
            &self.panels.sessions,
        );
        let mut gone = Vec::new();
        let unlisted: Vec<String>;
        {
            let mut hosted = lock(&self.panels.hosted);
            unlisted = hosted
                .keys()
                .filter(|id| listed.iter().all(|panel| &panel.id != *id))
                .cloned()
                .collect();
            let mut tracked = lock(&self.panels.tracked);
            tracked.retain(|id, kept| {
                let now = listed.iter().find(|panel| &panel.id == id);
                let before = hosted.get(id);
                let keep =
                    now.is_some_and(|now| before.is_none_or(|before| before.spec == now.spec));
                if !keep {
                    gone.push((id.clone(), kept.keys()));
                }
                keep
            });
            *hosted = listed
                .iter()
                .map(|panel| (panel.id.clone(), panel.clone()))
                .collect();
        }
        // A changed spec's slices are resolved again when it asks.
        for (panel, keys) in gone {
            self.untracked(&panel, keys);
        }
        self.let_go_of_panels(&unlisted);
        let mut sent = lock(&self.panels.sent);
        if sent.as_ref() != Some(&listed) {
            *sent = Some(listed.clone());
            self.emit(Event::Panel(PanelEvent::Listed(listed)));
        }
    }

    /// Tell the UI what views need of the model besides slices.
    pub(crate) fn emit_model(&self) {
        let mut snapshot = load::snapshot(self.model());
        snapshot.conflicts = self.conflict_cards();
        snapshot.conflicts.extend(self.text_cards());
        snapshot.conflicts.extend(self.binding_cards());
        snapshot.unavailable = self.panels.availability.blocked();
        snapshot.problems = self
            .model()
            .record_problems()
            .into_iter()
            .map(|problem| RecordBadge {
                path: problem.path,
                item: problem.item,
                message: problem.message,
            })
            .collect();
        self.emit(Event::Panel(PanelEvent::Model(Arc::new(snapshot))));
        // An item recorded or removed may change whose part an open file is.
        self.tell_owners();
    }

    /// The bus told of a change: a new generation, and the change handled
    /// after those before it.
    fn model_change(self: &Arc<Self>, changed: Changed) {
        self.panels.generation.fetch_add(1, Ordering::SeqCst);
        self.busy.fetch_add(1, Ordering::SeqCst);
        let guard = BusyGuard(Arc::clone(&self.busy));
        let service = Arc::clone(self);
        self.panels.changes.run(&self.panels.jobs, move || {
            let _guard = guard;
            service.model_changed(&changed);
        });
    }

    /// The model changed: push the slices that depend on what changed,
    /// what views need of it, the panels' check when kinds changed, and
    /// History's timeline.
    pub(crate) fn model_changed(&self, changed: &Changed) {
        self.refresh_slices(changed);
        // A command item changed: whether its program is there is looked
        // at again (nothing runs).
        let commands: Vec<String> = changed
            .keys
            .iter()
            .filter(|key| {
                key.split_once('/')
                    .is_some_and(|(kind, _)| kind == polywright_core::kind::COMMAND)
            })
            .cloned()
            .collect();
        if !commands.is_empty() {
            self.check_agents(Some(&commands));
        }
        self.emit_model();
        if !changed.kinds.is_empty() {
            self.sync_panels();
        }
        if changed.seq.is_some() {
            self.emit_timeline();
        }
    }

    /// Handle a [`PanelCommand`] from a panel on screen, or from
    /// `polywright chat`. Every command but an answer to a run's approval
    /// or a stop starts the panel host first. Those two touch that run
    /// alone and start nothing, so `polywright chat` answers a job's
    /// approval with no host started.
    pub(crate) fn panel(self: &Arc<Self>, command: PanelCommand) {
        let run_only = matches!(
            command,
            PanelCommand::Approve { .. } | PanelCommand::Cancel { .. }
        );
        if !run_only {
            self.start_panels();
        }
        // A proposal's draft is only looked at ([`drafts`]).
        if drafts::refused_for_draft(&command) {
            return tracing::warn!("a request to act for a proposal's draft was dropped");
        }
        match command {
            PanelCommand::Resolve { panel, requests } => {
                self.spawn(Box::new(move |service| {
                    // A panel coming into view looks at its files first,
                    // unless they were looked at a moment ago.
                    if service.panels.files_due() {
                        service.files_checked(service.model().check_files());
                    }
                    service.resolve_slices(&panel, requests);
                    // An opening panel hears where its buttons stand.
                    service.emit_actions(&panel);
                }));
            }
            PanelCommand::Refresh { panel, requests } => {
                self.spawn(Box::new(move |service| {
                    service.refresh_heavy(&panel, requests);
                }));
            }
            PanelCommand::Settle { conflict, choice } => {
                self.spawn(Box::new(move |service| {
                    if conflict.starts_with(texts::PREFIX) {
                        service.settle_text(&conflict, &choice);
                    } else if conflict.starts_with(polywright_core::worker::bindings::PREFIX) {
                        service.settle_binding(&conflict, &choice);
                    } else {
                        service.settle_by_user(&conflict, &choice);
                    }
                }));
            }
            PanelCommand::Submit {
                panel,
                component,
                pack,
                mutations,
            } => self.spawn(Box::new(move |service| {
                service.submit(&panel, &component, &pack, mutations);
            })),
            PanelCommand::Invoke { panel, ask } => {
                self.spawn(Box::new(move |service| service.invoke(&panel, &ask)));
            }
            PanelCommand::Run { panel, command } => {
                self.spawn(Box::new(move |service| {
                    service.run_command(&panel, &command)
                }));
            }
            PanelCommand::Approve {
                panel,
                run,
                verdict,
            } => self.spawn(Box::new(move |service| {
                service.approve_run(&panel, run, verdict);
            })),
            PanelCommand::Cancel { panel, run } => self.cancel_run(&panel, run),
            PanelCommand::Stop { panel, action } => self.stop_action(&panel, &action),
            PanelCommand::AskFix { panel, errors } => self.ask_fix(&panel, &errors),
            PanelCommand::Build { request, panel } => {
                self.spawn(Box::new(move |service| {
                    service.build_asked(&request, panel)
                }));
            }
            PanelCommand::EditPrompt {
                panel,
                instance,
                pack,
                template,
            } => self.spawn(Box::new(move |service| {
                service.edit_prompt(&panel, &instance, pack, &template);
            })),
            PanelCommand::Recompile { panel } => {
                self.spawn(Box::new(move |service| service.update_panel(&panel)));
            }
            PanelCommand::CheckAgents { agents, .. } => {
                self.spawn(Box::new(move |service| service.check_agents(Some(&agents))));
            }
            PanelCommand::SaveViewState { panel, state } => {
                self.panels.sessions.save(&panel, &state);
            }
            PanelCommand::Preview {
                panel,
                command,
                source,
            } => self.spawn(Box::new(move |service| {
                service.preview_command(&panel, &command, &source);
            })),
            PanelCommand::LoadPicture {
                panel,
                item,
                slot,
                sha256,
            } => self.load_media(panel, Ask::Picture { item, slot, sha256 }),
            PanelCommand::LoadFrame {
                panel,
                item,
                slot,
                at_ms,
                sha256,
            } => {
                let ask = Ask::Frame {
                    item,
                    slot,
                    at_ms,
                    sha256,
                };
                self.load_media(panel, ask);
            }
            PanelCommand::LoadLayer {
                panel,
                item,
                slot,
                layer,
            } => self.load_media(panel, Ask::Layer { item, slot, layer }),
            PanelCommand::LoadTrack {
                panel,
                item,
                slot,
                sha256,
            } => self.load_media(panel, Ask::Track { item, slot, sha256 }),
        }
    }

    /// Apply one interaction's `mutations`, from the pack `pack` of the
    /// component `component` of the panel `panel`, as the user. Each is
    /// checked and applied on its own; a refusal does not stop the rest.
    fn submit(
        self: &Arc<Self>,
        panel: &str,
        component: &str,
        pack: &str,
        mutations: Vec<Mutation>,
    ) {
        let origin = Origin::Panel {
            id: panel.to_owned(),
        };
        let at = Where::new().panel(panel).component(component).pack(pack);
        let mut errors = Vec::new();
        let mut notes = Vec::new();
        for mutation in mutations {
            // A create and a copy into a new item make one the panel may
            // select; a variant kept from an edit makes one it does not.
            let makes = matches!(
                &mutation,
                Mutation::CreateItem { .. } | Mutation::CopyItem { onto: None, .. }
            );
            let saving = match &mutation {
                Mutation::CommitAsset { item, slot } => Some((item.clone(), slot.clone())),
                _ => None,
            };
            let text = match &mutation {
                Mutation::SetFileText { item, text, .. } => Some((item.clone(), text.clone())),
                _ => None,
            };
            let mutation = self.fresh_create(pack, mutation);
            // The user asked for a new one: duplicates are theirs to judge.
            let envelope = Envelope::new(mutation, Actor::User, origin.clone())
                .on_duplicate(OnDuplicate::CreateAnyway);
            match self.model().apply(envelope) {
                Ok(applied) => {
                    // What a copy left out is said, never dropped quietly.
                    notes.extend(applied.copied.iter().flat_map(|copied| {
                        copied.skipped_lines().into_iter().map(|line| {
                            let said = format!("{} was copied without {line}", copied.from);
                            PanelError::new(ErrorCode::SchemaViolation, said)
                                .note()
                                .at(at.clone())
                        })
                    }));
                    if let (true, Some(key)) = (makes, applied.created) {
                        if pack == fresh::CREATE {
                            self.start_like_siblings(&key, &origin);
                        }
                        let kind = key.split_once('/').map_or(key.as_str(), |(kind, _)| kind);
                        self.emit(Event::Panel(PanelEvent::Created {
                            panel: panel.to_owned(),
                            kind: kind.to_owned(),
                            key: key.clone(),
                        }));
                    }
                }
                Err(refusal) => {
                    // The user's Save found the file changed under the
                    // edits: settled by code when safe, else the resolver
                    // prepares the choices, as part of their Save.
                    if let Some((item, slot)) = saving
                        && refusal.code() == ErrorCode::StaleWorkingCopy
                    {
                        self.resolve_stale(&item, &slot, true);
                    }
                    // A file's text the file changed under: kept, for the
                    // user to settle on its card.
                    if let Some((item, text)) = &text
                        && refusal.code() == ErrorCode::StaleWorkingCopy
                    {
                        self.text_refused(item, text);
                    }
                    errors.push(refusal.panel_error().at(at.clone()));
                }
            }
        }
        self.refused(panel, errors);
        if !notes.is_empty() {
            self.emit(Event::Panel(PanelEvent::Noted {
                panel: panel.to_owned(),
                notes,
            }));
        }
    }

    /// Tell the panel `panel` of `errors`, when there are any.
    pub(crate) fn refused(&self, panel: &str, errors: Vec<PanelError>) {
        if !errors.is_empty() {
            self.emit(Event::Panel(PanelEvent::Refused {
                panel: panel.to_owned(),
                errors,
            }));
        }
    }

    /// The user pressed an agent button on the panel `panel`.
    fn invoke(self: &Arc<Self>, panel: &str, ask: &InvokeAsk) {
        // A press is a moment to look again whether the agent can run.
        self.check_agents(Some(std::slice::from_ref(&ask.agent)));
        let title = self.panel_title(panel);
        match self.invoke_once(panel, &title, ask) {
            Ok(Dispatched::Started(..)) => {}
            Ok(Dispatched::Planned(text)) => self.emit(Event::Notice {
                level: NoticeLevel::Info,
                text,
            }),
            Ok(Dispatched::Asked) => self.emit(Event::Notice {
                level: NoticeLevel::Info,
                text: crate::chains::press::ASKED.to_owned(),
            }),
            Ok(Dispatched::Going(title)) => self.emit(Event::Notice {
                level: NoticeLevel::Info,
                text: format!("“{title}” is already working on this."),
            }),
            Err(refused) => {
                let error = self.press_refusal(panel, ask, &refused);
                self.refused(panel, vec![error]);
            }
        }
    }

    /// The title of the panel `panel`: as the host lists it, else as its
    /// file says (no host is started in `polywright chat`), else its id.
    pub(crate) fn panel_title(&self, panel: &str) -> String {
        let hosted = lock(&self.panels.hosted)
            .get(panel)
            .map(|known| known.title.clone());
        hosted.unwrap_or_else(|| {
            crate::gaps::project_panels(&self.project.root)
                .into_iter()
                .find(|(spec, _)| spec.panel_id == panel)
                .map_or_else(|| panel.to_owned(), |(spec, _)| spec.title)
        })
    }

    /// The user asked the Project Agent to fix the panel `panel`'s
    /// `errors`, from the open conversation; refused when none is open.
    fn ask_fix(self: &Arc<Self>, panel: &str, errors: &[PanelError]) {
        let title = self.panel_title(panel);
        let problems: Vec<String> = errors
            .iter()
            .map(|error| serde_json::to_string(&error.to_json()).unwrap_or_default())
            .collect();
        let text = format!(
            "The \"{title}\" panel ({panel}) has problems. Please fix its spec, \
             .polywright/panels/{panel}.yaml.\n\n{}",
            problems.join("\n")
        );
        let current = self.state().current.clone();
        match current {
            Some(id) => self.send_for_user(&id, text, Some(panel.to_owned())),
            None => self.refuse_with(
                NoticeLevel::Warning,
                Subject::View(panel.to_owned()),
                "Open a conversation before asking the Project Agent to fix a panel.".to_owned(),
            ),
        }
    }

    /// The root-relative paths under `.polywright/` the host watches, for
    /// tests: where a panel's view state goes.
    #[cfg(test)]
    pub(crate) fn session_file(&self, panel: &str) -> Option<std::path::PathBuf> {
        self.panels.sessions.file(panel)
    }
}

#[cfg(test)]
pub(crate) mod tests;
