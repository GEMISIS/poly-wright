//! Capability requests: content a model must handle, and getting the user a
//! model that can.
//!
//! A request opens when `check_capability` finds no model the user has set
//! up that handles some content, or when a dispatch of a project specialist
//! with content needs finds none; that dispatch is held until the request is
//! met or dismissed. The UI shows each request as [`Event::CapabilityNeeded`]
//! and answers it:
//!
//! - **Connect a provider** ([`Command::ConnectProvider`]): passed straight
//!   to the backend, the key only ever as a [`Secret`]. Then the catalog is
//!   checked again; a browser sign-in is checked again every few seconds
//!   until it lands, for a few minutes.
//! - **Web research** ([`Command::AllowWebResearch`], a one-way door that
//!   changes every agent's tools): installs the backend's web tools, then
//!   runs the provider scout. A provider or an endpoint it finds becomes an
//!   offer to connect; a provider script waits for the user to read and
//!   approve it ([`Command::ApproveScript`], a one-way door: it is code that
//!   runs on their machine). What the scout says its models are made for
//!   is learned once they connect ([`Service::learn_purposes`]), so they
//!   count as made for that purpose from then on.
//! - **Dismiss** ([`Command::DismissCapability`]): the request is dropped,
//!   and a held dispatch is told it did not run.
//!
//! A request the user declined or dismissed does not open again on its own
//! for the same need until the catalog changes ([`crate::declined`]).
//!
//! [`Command::ConnectProvider`]: polywright_core::Command::ConnectProvider
//! [`Command::AllowWebResearch`]: polywright_core::Command::AllowWebResearch
//! [`Command::ApproveScript`]: polywright_core::Command::ApproveScript
//! [`Command::DismissCapability`]: polywright_core::Command::DismissCapability

use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::Duration;

use polywright_backend::BackendError;
use polywright_backend::tools::{CheckCapabilityArgs, DispatchArgs, ScoutReport};
use polywright_core::capability::resolve::{Catalog, Scope, StageNeed, StagePick, bare_id};
use polywright_core::capability::routing::{self, UnfitMarks};
use polywright_core::capability::{
    self, CapabilityStatus, ConnectHow, ConnectOutcome, ContentNeed, Direction, ModelInfo,
    ModelRoute, ProviderAuth, ProviderInfo, ProviderOffer, ScoutFinding, purposes,
};
use polywright_core::decision::{DecisionCategory, DecisionStatus, Door, Impact};
use polywright_core::specialist::ProjectSpecialist;
use polywright_core::task::{TaskRecord, TaskResult, TaskStatus};
use polywright_core::worker::{Event, NoticeLevel, Subject};
use polywright_core::{CapabilityRequestId, ConversationId, CreationStep, Secret};
use serde_json::Value;

use crate::designing::Ready;
use crate::service::Service;
use crate::specialists::{describe_needs, user_decision};
use crate::task_tools::started as started_words;
use crate::tasks::{After, Launch, backend_problem};

/// An open capability request.
#[derive(Debug, Clone)]
pub(crate) struct Request {
    /// What it is for, such as a specialist's name.
    pub(crate) for_what: String,
    /// The content a model must handle.
    pub(crate) needs: Vec<ContentNeed>,
    /// Where it stands.
    pub(crate) status: CapabilityStatus,
    /// The conversation it came from.
    pub(crate) conversation: ConversationId,
    /// The dispatch waiting for it, if any.
    pub(crate) held: Option<Held>,
    /// A provider script the scout found, waiting for the user's review.
    pub(crate) script: Option<ConnectHow>,
    /// The provider script the user approved, which takes a key: the
    /// ConnectProvider that follows, with the key, connects it.
    pub(crate) approved: Option<ConnectHow>,
    /// Whether the user is signing in to a provider in their browser.
    pub(crate) signing_in: bool,
    /// The models the scout found, and what it says they are made for.
    pub(crate) found: Option<Learned>,
}

impl Request {
    /// The step of setting up whose work it holds: the dispatch it holds is
    /// a part of setting up, the scaffolder, or the design of an agent the
    /// project starts with. A terminal chat whose input has ended reads it
    /// to know the step won't move until the user answers.
    pub(crate) fn holds(&self) -> Option<CreationStep> {
        match &self.held.as_ref()?.after {
            After::Setup(part) => crate::record::step_of(part),
            After::Scaffold(_) => Some(CreationStep::Scaffold),
            After::Starting(_) => Some(CreationStep::Agents),
            After::Report | After::Design(_) | After::Kinds(_) => None,
        }
    }
}

/// What the scout found: its models, and the purposes they serve.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Learned {
    /// The models, as the provider names them.
    pub(crate) models: Vec<String>,
    /// What they are made for.
    pub(crate) serves: Vec<String>,
}

/// A dispatch waiting for a model that handles its specialist's content.
#[derive(Debug, Clone)]
pub(crate) struct Held {
    /// The conversation whose call waits.
    pub(crate) conversation: ConversationId,
    /// The dispatch_specialist call.
    pub(crate) call: String,
    /// What it asked for.
    pub(crate) args: DispatchArgs,
    /// What its result does.
    pub(crate) after: After,
    /// The specialist.
    pub(crate) specialist: ProjectSpecialist,
}

/// What the backend reports: its models, its providers, and the user's
/// provider order.
pub(crate) type Snapshot = (Vec<ModelInfo>, Vec<ProviderInfo>, Vec<String>);

/// How often a browser sign-in is checked for, in milliseconds.
pub(crate) const SIGN_IN_EVERY_MS: u64 = 5_000;

/// How many times a browser sign-in is checked for before PolyWright stops
/// looking: ten minutes at [`SIGN_IN_EVERY_MS`], as long as the backend
/// waits for one.
pub(crate) const SIGN_IN_TRIES: u32 = 120;

/// What `check_capability` with no needs is told.
pub(crate) const NO_NEEDS: &str = "Name at least one content type in needs, such as {\"mime\": \"model/stl\", \"direction\": \"read\"}.";

/// What a command about a request that is no longer open is told.
pub(crate) const NO_REQUEST: &str = "That request is no longer open.";

/// Why ConnectProvider refuses a provider script.
pub(crate) const REVIEW_FIRST: &str =
    "A provider script connects only after you have read and approved it.";

/// What check_capability adds when the user said no to looking for a model
/// for the same need, and so was not asked again.
pub(crate) const DECLINED_BEFORE: &str = "The user said no to looking for a model for this \
    earlier, so PolyWright did not ask again: carry on without it, and ask only if the user \
    brings it up.";

/// What ApproveScript is told when no script waits.
pub(crate) const NO_SCRIPT: &str = "There's no provider script waiting for your review.";

/// What the user is told when connecting worked but still nothing fits.
pub(crate) const STILL_UNMET: &str =
    "That's connected, but none of its models can handle this yet.";

/// What the user is told when the scout could not finish.
pub(crate) const SCOUT_FAILED: &str =
    "The web search for a model didn't finish. You can try again later.";

/// What a held dispatch is told when the user dismissed its request.
pub(crate) const DISMISSED: &str =
    "the user dismissed the request for a model that handles its content.";

/// What a held dispatch is told when the user declined web research.
pub(crate) const NO_RESEARCH: &str =
    "the user chose not to search the web for a model that handles its content.";

/// What a held dispatch is told when the user declined the scout's script.
pub(crate) const NO_SCRIPT_RUN: &str =
    "the user declined the provider script that would have handled its content.";

/// Whether the catalog meets a request's needs now.
enum Recheck {
    /// It does, and the request is resolved.
    Resolved,
    /// Not yet; this is where it stands.
    Unmet(Box<CapabilityStatus>),
}

impl Service {
    /// What the backend reports now, or why it could not be read.
    pub(crate) fn snapshot(&self) -> Result<Snapshot, String> {
        let models = self.runtime.block_on(self.backend.models());
        let providers = self.runtime.block_on(self.backend.providers());
        match (models, providers) {
            (Ok(models), Ok((providers, order))) => {
                purposes::learn(&self.user_settings().purposes);
                let snapshot = (models, providers, order);
                self.keep_snapshot(&snapshot);
                self.refresh_mime_rows();
                Ok(snapshot)
            }
            (Err(error), _) | (_, Err(error)) => Err(format!(
                "Could not read which models the task runner can use ({error})."
            )),
        }
    }

    /// Whether a model handles `needs`, one agent stage's, now.
    pub(crate) fn capability_status(
        &self,
        needs: &[ContentNeed],
    ) -> Result<CapabilityStatus, String> {
        let snapshot = self.snapshot()?;
        Ok(self.status_for(needs, &snapshot))
    }

    /// Where `needs`, one agent stage's, stand as the resolver picks
    /// ([`stage_status`]).
    pub(crate) fn status_for(
        &self,
        needs: &[ContentNeed],
        snapshot: &Snapshot,
    ) -> CapabilityStatus {
        stage_status(needs, snapshot, &self.unfit_marks())
    }

    /// check_capability: the status in words, led by whether the model the
    /// Project Agent runs on handles the needs
    /// ([`Service::own_words`]), and if not, which project specialists do. When no model the user set up
    /// handles them, the user is asked to connect one.
    pub(crate) fn check_capability(
        &self,
        id: &ConversationId,
        args: CheckCapabilityArgs,
    ) -> Result<String, String> {
        if args.needs.is_empty() {
            return Err(NO_NEEDS.to_string());
        }
        let snapshot = self.snapshot()?;
        if self.creating(id) {
            return Ok(self.setup_capability(id, args.needs, &snapshot));
        }
        // The model an agent's stage would run on: the user's order
        // decides the provider, as for every agent's stages.
        let status = self.status_for(&args.needs, &snapshot);
        let own = self.own_words(&args.needs, &snapshot);
        let makers = self.maker_line(&args.needs);
        let words = format!("{own} {}", status_words(&args.needs, &status));
        let words = match makers.is_empty() {
            true => words,
            false => format!("{words} {makers}"),
        };
        if let CapabilityStatus::Available { .. } = status {
            return Ok(words);
        }
        let for_what = "The Project Agent".to_string();
        if !self.raise(id, for_what, args.needs, status, None) {
            return Ok(format!("{words} {DECLINED_BEFORE}"));
        }
        Ok(words)
    }

    /// Hold the dispatch of `specialist` for `call` until a model handles
    /// `needs`, a stage's, and ask the user for one. The call does not wait
    /// for it ([`held`]): how it goes is told later
    /// ([`Service::tell_later`]).
    pub(crate) fn hold(
        &self,
        (id, call): (&ConversationId, &str),
        args: DispatchArgs,
        after: After,
        specialist: ProjectSpecialist,
        (needs, status): (Vec<ContentNeed>, CapabilityStatus),
    ) {
        let for_what = specialist.name.clone();
        let held = Held {
            conversation: id.clone(),
            call: call.to_string(),
            args,
            after,
            specialist,
        };
        self.raise(id, for_what, needs, status, Some(held));
    }

    /// A stage of `specialist` waits for a model (`waiting`, from
    /// [`Service::ready`]'s hold): open a request in `conversation` for what
    /// the stage handles, its purpose with it, so the user is offered a
    /// provider to connect or the provider scout.
    pub(crate) fn ask_for_stage(
        &self,
        conversation: &ConversationId,
        specialist: &ProjectSpecialist,
        (need, status): (StageNeed, CapabilityStatus),
    ) {
        let for_what = format!("{} ({} stage)", specialist.name, need.stage);
        self.raise(conversation, for_what, need.content(), status, None);
    }

    /// Open a request and show it. One that holds nothing, for content an
    /// open request already asks a model for, is that request: nothing new
    /// opens. Nor does one that holds nothing for a need the user said no
    /// to, while the catalog is as it was ([`crate::declined`]). Returns
    /// whether a request is open for it.
    pub(crate) fn raise(
        &self,
        conversation: &ConversationId,
        for_what: String,
        needs: Vec<ContentNeed>,
        status: CapabilityStatus,
        held: Option<Held>,
    ) -> bool {
        if held.is_none() && self.was_declined(&needs) {
            return false;
        }
        let asked = held.is_none()
            && self
                .state()
                .capabilities
                .values()
                .any(|open| same_needs(&open.needs, &needs));
        if asked {
            return true;
        }
        let request = CapabilityRequestId::generate();
        let known = Request {
            for_what: for_what.clone(),
            needs: needs.clone(),
            status: status.clone(),
            conversation: conversation.clone(),
            held,
            script: None,
            approved: None,
            signing_in: false,
            found: None,
        };
        // One that holds a dispatch is kept until it closes: its call was
        // told it starts once a model is connected ([`crate::waiting`]).
        self.keep_held(&request, &known);
        let holds = known.holds();
        self.state().capabilities.insert(request.clone(), known);
        self.emit(Event::CapabilityNeeded {
            request,
            for_what,
            needs,
            status,
            holds,
        });
        true
    }

    /// The open request `request`.
    fn request(&self, request: &CapabilityRequestId) -> Option<Request> {
        self.state().capabilities.get(request).cloned()
    }

    /// Change the open request `request` with `change`; nothing happens
    /// once it has closed. Returns whether it was open.
    pub(crate) fn update(
        &self,
        request: &CapabilityRequestId,
        change: &mut dyn FnMut(&mut Request),
    ) -> bool {
        self.state()
            .capabilities
            .get_mut(request)
            .map(change)
            .is_some()
    }

    /// ConnectProvider: pass the connection to the backend, on its own
    /// task. A provider script only connects through its review.
    pub(crate) fn connect_provider(
        self: &Arc<Self>,
        request: CapabilityRequestId,
        how: ConnectHow,
        key: Option<Secret>,
    ) {
        let subject = Subject::Capability(request.clone());
        let Some(known) = self.request(&request) else {
            return self.refuse(subject, NO_REQUEST.to_string());
        };
        // A script connects only as the user approved it, whatever the
        // command carries: its key is the one thing added here.
        let how = match (how, &known.approved) {
            (ConnectHow::Script { .. }, Some(approved)) => approved.clone(),
            (ConnectHow::Script { .. }, None) => {
                return self.refuse(subject, REVIEW_FIRST.to_string());
            }
            (how, _) => how,
        };
        self.spawn(Box::new(move |service| {
            service.connect(&request, &known, how, key);
        }));
    }

    /// Connect `how` for `request`, then check the catalog again, or wait
    /// for a browser sign-in.
    fn connect(
        self: &Arc<Self>,
        request: &CapabilityRequestId,
        known: &Request,
        how: ConnectHow,
        key: Option<Secret>,
    ) {
        let subject = Subject::Capability(request.clone());
        let name = connect_name(&how).to_string();
        let outcome = match self.runtime.block_on(self.backend.connect(how, key)) {
            Ok(outcome) => outcome,
            Err(error) => {
                let message = format!("Couldn't connect {name}: {}", plain(&error));
                return self.refuse(subject, message);
            }
        };
        if let Some(found) = &known.found {
            self.learn_purposes(found);
        }
        let record = user_decision(
            Some(&known.conversation),
            format!("Connect {name} for {}", known.for_what),
            format!("Connect {name}"),
            (Door::OneWay, DecisionCategory::Environment, Impact::High),
            DecisionStatus::Accepted,
            None,
        );
        self.record_decision(&mut self.state(), record);
        match outcome {
            ConnectOutcome::Done => match self.recheck(request, &known.needs) {
                Ok(Recheck::Resolved) => {}
                Ok(Recheck::Unmet(status)) => {
                    self.show_status(request, *status);
                    self.refuse(subject, STILL_UNMET.to_string());
                }
                Err(problem) => self.refuse(subject, problem),
            },
            ConnectOutcome::OpenInBrowser { url } => {
                self.update(request, &mut |open| open.signing_in = true);
                self.emit(Event::CapabilitySignIn {
                    request: request.clone(),
                    url,
                    code: None,
                });
                self.watch_sign_in(request, &known.needs);
            }
        }
    }

    /// Check the catalog for `needs` again: resolve `request` when a model
    /// handles them now.
    fn recheck(
        self: &Arc<Self>,
        request: &CapabilityRequestId,
        needs: &[ContentNeed],
    ) -> Result<Recheck, String> {
        match self.capability_status(needs)? {
            CapabilityStatus::Available { route } => {
                self.resolve(request, route);
                Ok(Recheck::Resolved)
            }
            status => Ok(Recheck::Unmet(Box::new(status))),
        }
    }

    /// Show where an open request stands now.
    fn show_status(&self, request: &CapabilityRequestId, status: CapabilityStatus) {
        let shown = self.state().capabilities.get_mut(request).map(|open| {
            open.status = status.clone();
            (open.for_what.clone(), open.needs.clone(), open.holds())
        });
        if let Some((for_what, needs, holds)) = shown {
            self.emit(Event::CapabilityNeeded {
                request: request.clone(),
                for_what,
                needs,
                status,
                holds,
            });
        }
    }

    /// The request is met: close it, and start the dispatch it held, routed
    /// to `route`.
    fn resolve(self: &Arc<Self>, request: &CapabilityRequestId, route: ModelRoute) {
        let closed = self.state().capabilities.remove(request);
        self.forget_held_dispatch(request);
        let held = closed.map(|closed| {
            let chosen = crate::limit_scout::Scouting::chosen(&route.model, &closed.needs);
            self.scout_limits(&closed.conversation, chosen);
            closed.held
        });
        let held = held.flatten();
        self.emit(Event::CapabilityResolved {
            request: request.clone(),
            route: route.clone(),
        });
        if let Some(held) = held {
            self.spawn(Box::new(move |service| {
                let Held {
                    conversation: id,
                    call,
                    args,
                    after,
                    specialist,
                } = held;
                let title = args.title.clone();
                // Only the Project Agent's dispatches are held, and each runs
                // on its own once it starts: its call hears that it started.
                // Each stage is checked again, on what is set up now.
                // Another stage that still waits is held again, for its own
                // provider.
                let started = match service.ready(&specialist) {
                    Ok(Ready::Run(definition)) => {
                        service.begin_call(&id, &call, args, after, *definition)
                    }
                    Ok(Ready::Hold(waiting)) => {
                        let (need, status) = *waiting;
                        let needs = (need.content(), status);
                        return service.hold((&id, &call), args, after, specialist, needs);
                    }
                    Err(problem) => Err(problem),
                };
                let output = match started {
                    Ok(task) => started_words(&title, &task),
                    Err(problem) => {
                        // The user hears it too, not only the Project Agent.
                        service.notice_open(&id, format!("“{title}” couldn't start: {problem}"));
                        problem
                    }
                };
                service.tell_later(held_news(&title, &output));
            }));
        }
    }

    /// Check for a browser sign-in every so often, until it lands, the
    /// request closes, or PolyWright has looked for long enough.
    fn watch_sign_in(self: &Arc<Self>, request: &CapabilityRequestId, needs: &[ContentNeed]) {
        let service = Arc::clone(self);
        let request = request.clone();
        let needs = needs.to_vec();
        self.runtime.spawn(async move {
            let tries = service.sign_in_tries.load(Ordering::SeqCst);
            for _ in 0..tries {
                let every = service.sign_in_every_ms.load(Ordering::SeqCst);
                tokio::time::sleep(Duration::from_millis(every)).await;
                let (checker, request, needs) =
                    (Arc::clone(&service), request.clone(), needs.clone());
                let checked =
                    tokio::task::spawn_blocking(move || checker.sign_in_tick(&request, &needs));
                if !checked.await.unwrap_or(false) {
                    return;
                }
            }
        });
    }

    /// One check for a browser sign-in; `true` while it is worth checking
    /// again.
    fn sign_in_tick(
        self: &Arc<Self>,
        request: &CapabilityRequestId,
        needs: &[ContentNeed],
    ) -> bool {
        let waiting = self
            .state()
            .capabilities
            .get(request)
            .is_some_and(|open| open.signing_in);
        if !waiting {
            return false;
        }
        match self.recheck(request, needs) {
            Ok(Recheck::Resolved) => false,
            Ok(Recheck::Unmet(_)) | Err(_) => true,
        }
    }

    /// AllowWebResearch: record the user's answer. Allowing it installs the
    /// web tools and runs the scout, on its own task; not allowing it closes
    /// the request.
    pub(crate) fn allow_web_research(
        self: &Arc<Self>,
        request: CapabilityRequestId,
        allow: bool,
        brave_key: Option<Secret>,
    ) {
        let Some(known) = self.request(&request) else {
            let subject = Subject::Capability(request);
            return self.refuse(subject, NO_REQUEST.to_string());
        };
        let (choice, status) = if allow {
            ("Allow it", DecisionStatus::Accepted)
        } else {
            ("Not now", DecisionStatus::Rejected)
        };
        let record = user_decision(
            Some(&known.conversation),
            "Install web search tools for every agent, and search the web for a model".to_string(),
            choice.to_string(),
            (Door::OneWay, DecisionCategory::Environment, Impact::High),
            status,
            None,
        );
        self.record_decision(&mut self.state(), record);
        if !allow {
            return self.release(&request, NO_RESEARCH);
        }
        self.spawn(Box::new(move |service| {
            service.research(&request, &known, brave_key);
        }));
    }

    /// Install the web tools, then start the scout.
    fn research(
        self: &Arc<Self>,
        request: &CapabilityRequestId,
        known: &Request,
        brave_key: Option<Secret>,
    ) {
        let subject = Subject::Capability(request.clone());
        let keyed = brave_key.is_some();
        let mut installed = self
            .runtime
            .block_on(self.backend.install_web_tools(brave_key));
        // A backend that cannot pass a Brave key on refuses it, and says
        // how to set it by hand: tell the user, and go on without it.
        if keyed && let Err(error) = &installed {
            self.warn(plain(error));
            installed = self.runtime.block_on(self.backend.install_web_tools(None));
        }
        if let Err(error) = installed {
            let message = format!("Couldn't install the web search tools: {}", plain(&error));
            return self.refuse(subject, message);
        }
        // The scout needs Leviath, not project state: in a setup interview,
        // before `.polywright/` exists, its record waits in memory.
        let started = match backend_problem(&self.probe_backend()) {
            Some(problem) => Err(problem),
            None => self.start_scout(request, known),
        };
        // Said once it runs: a scout that never started found nothing.
        match started {
            Ok(()) => self.emit(Event::ScoutStarted {
                request: request.clone(),
            }),
            Err(problem) => {
                let message = format!("The web search for a model couldn't start: {problem}");
                self.refuse(subject, message);
            }
        }
    }

    /// Start the provider scout for `request`, with the catalog as it is.
    fn start_scout(
        self: &Arc<Self>,
        request: &CapabilityRequestId,
        known: &Request,
    ) -> Result<(), String> {
        let catalog = match self.snapshot() {
            Ok(snapshot) => catalog_text(&snapshot),
            Err(problem) => problem,
        };
        let scout = self.catalog.provider_scout.clone();
        let needs = describe_needs(&known.needs);
        self.launch(Launch {
            args: DispatchArgs {
                copy: Vec::new(),
                repairing: None,
                specialist: scout.id.clone(),
                title: "Find a model for this content".to_string(),
                task: format!(
                    "Find a model this user can connect that can: {needs}.\nIt is for: {}.",
                    known.for_what
                ),
                constraints: Vec::new(),
                acceptance: Vec::new(),
                live_view: false,
                items: Vec::new(),
                target: None,
                new_panels: Vec::new(),
                focus: None,
                ambiguous: false,
                animation: None,
                slot: None,
                count: None,
                missing: false,
                file: None,
                inputs: Default::default(),
            },
            definition: scout,
            conversation: known.conversation.clone(),
            caller: None,
            scout: Some(request.clone()),
            context: vec![("catalog".to_string(), catalog)],
            allow: Vec::new(),
            filing: false,
            resolving: None,
        })
    }

    /// The scout finished: show what it found. A provider or an endpoint
    /// becomes an offer to connect; a script waits for the user's review.
    pub(crate) fn scouted(
        &self,
        request: &CapabilityRequestId,
        record: &TaskRecord,
        result: &TaskResult,
    ) {
        let report = (record.status == TaskStatus::Succeeded)
            .then(|| serde_json::from_str::<ScoutReport>(result.summary.trim()).ok())
            .flatten();
        let Some(report) = report else {
            self.emit(Event::ScoutFinished {
                request: request.clone(),
                finding: None,
                unconnected: None,
            });
            let subject = Subject::Capability(request.clone());
            return self.refuse(subject, SCOUT_FAILED.to_string());
        };
        let mut models = report.models;
        if let Some(
            ConnectHow::Endpoint { models: listed, .. } | ConnectHow::Script { models: listed, .. },
        ) = &report.how
        {
            models.extend(listed.iter().cloned());
        }
        let found = Learned {
            models,
            serves: report.serves.clone(),
        };
        self.update(request, &mut |open| open.found = Some(found.clone()));
        // With no way to connect what it found, what it found and why is
        // still the user's to read.
        let said = report.summary.trim().to_string();
        let unconnected = (report.how.is_none() && !said.is_empty()).then_some(said);
        let finding = report.how.map(|how| ScoutFinding {
            summary: report.summary,
            how,
            sources: report.sources,
            serves: report.serves,
        });
        self.emit(Event::ScoutFinished {
            request: request.clone(),
            finding: finding.clone(),
            unconnected,
        });
        match finding.map(|found| found.how) {
            Some(script @ ConnectHow::Script { .. }) => {
                self.update(request, &mut |open| open.script = Some(script.clone()));
            }
            Some(how) => {
                let providers = self
                    .runtime
                    .block_on(self.backend.providers())
                    .map(|(providers, _)| providers)
                    .unwrap_or_default();
                let needs = self
                    .request(request)
                    .map(|open| open.needs)
                    .unwrap_or_default();
                let offer = offer_for(how, &providers, &needs);
                self.show_status(request, CapabilityStatus::NeedsProvider { offer });
            }
            None => {}
        }
    }

    /// ApproveScript: record the user's answer to the scout's script.
    /// Approving a script that takes no key connects it, on its own task;
    /// one that takes a key is connected by the ConnectProvider that brings
    /// the key. Declining it closes the request.
    pub(crate) fn approve_script(self: &Arc<Self>, request: CapabilityRequestId, approve: bool) {
        let waiting = self
            .request(&request)
            .and_then(|known| known.script.clone().map(|script| (script, known)));
        let Some((script, known)) = waiting else {
            let subject = Subject::Capability(request);
            return self.refuse(subject, NO_SCRIPT.to_string());
        };
        let (choice, status) = if approve {
            ("Approve it", DecisionStatus::Accepted)
        } else {
            ("Decline it", DecisionStatus::Rejected)
        };
        let record = user_decision(
            Some(&known.conversation),
            format!(
                "Run the provider script \"{}\" on this machine",
                connect_name(&script)
            ),
            choice.to_string(),
            (Door::OneWay, DecisionCategory::Environment, Impact::High),
            status,
            None,
        );
        self.record_decision(&mut self.state(), record);
        if !approve {
            return self.release(&request, NO_SCRIPT_RUN);
        }
        let needs_key = matches!(
            script,
            ConnectHow::Script {
                needs_key: true,
                ..
            }
        );
        self.update(&request, &mut |open| {
            open.script = None;
            open.approved = needs_key.then(|| script.clone());
        });
        // A script that takes a key waits for the user's ConnectProvider,
        // which brings it; one that takes none is connected now.
        if !needs_key {
            self.spawn(Box::new(move |service| {
                service.connect(&request, &known, script, None);
            }));
        }
    }

    /// Keep what the scout found its models are made for in the user's
    /// settings, and read it alongside the bundled table from now on.
    pub(crate) fn learn_purposes(&self, found: &Learned) {
        if found.serves.is_empty() {
            return;
        }
        let learned: Vec<purposes::Learned> = found
            .models
            .iter()
            .map(|model| purposes::Learned {
                model: bare_id(model).to_string(),
                serves: found
                    .serves
                    .iter()
                    .map(|word| purposes::normalize(word))
                    .collect(),
            })
            .collect();
        purposes::learn(&learned);
        let mut settings = self.user_settings();
        for entry in learned {
            if !settings.purposes.contains(&entry) {
                settings.purposes.push(entry);
            }
        }
        if let Err(error) = self.settings.save(&settings) {
            self.warn(format!("Could not save your settings: {error}"));
        }
    }

    /// DismissCapability: close the request.
    pub(crate) fn dismiss_capability(self: &Arc<Self>, request: &CapabilityRequestId) {
        if self.request(request).is_none() {
            let subject = Subject::Capability(request.clone());
            return self.refuse(subject, NO_REQUEST.to_string());
        }
        self.release(request, DISMISSED);
    }

    /// Close `request` without a model: a dispatch it held did not run,
    /// because of `why`, which the user is told in a notice and the Project
    /// Agent later, as a message.
    fn release(self: &Arc<Self>, request: &CapabilityRequestId, why: &str) {
        let closed = self.state().capabilities.remove(request);
        self.forget_held_dispatch(request);
        closed
            .iter()
            .for_each(|closed| self.remember_declined(closed.needs.clone()));
        if let Some((held, needs)) =
            closed.and_then(|closed| closed.held.map(|held| (held, closed.needs)))
        {
            let specialist = &held.specialist;
            self.emit(Event::Notice {
                level: NoticeLevel::Info,
                text: format!(
                    "{} didn't run: it needs a model that can {}.",
                    specialist.name,
                    describe_needs(&needs)
                ),
            });
            let output = format!(
                "Not run: {why} Tell the user plainly, and dispatch it again once they connect \
                 a model that can."
            );
            self.tell_later(held_news(&held.args.title, &output));
        }
    }
}

/// What a dispatch held for a model is told at once: it waits for the
/// user, and its call does not. In live run 8 (2026-11-11) a call waiting
/// on the user held its conversation, so a message sent meanwhile got no
/// turn; a held dispatch's call waited the same way.
pub(crate) fn held(title: &str) -> String {
    format!(
        "Held: “{title}” waits for a model that can handle its content, which the user is asked \
         to connect. It starts by itself once they do, and you'll hear how it went as a message; \
         don't dispatch it again."
    )
}

/// How the dispatch `title`, held for a model, went (`output`), as the
/// Project Agent is told it later.
fn held_news(title: &str, output: &str) -> String {
    format!("About “{title}”, which waited for a model: {output}")
}

/// Where `needs`, one agent stage's, stand as the resolver picks them,
/// passing over what `unfit` marks: the model to route to, a provider to
/// connect, or nothing known.
pub(crate) fn stage_status(
    needs: &[ContentNeed],
    (models, providers, order): &Snapshot,
    unfit: &UnfitMarks,
) -> CapabilityStatus {
    let side = |direction: Direction| {
        needs
            .iter()
            .filter(|need| need.direction == direction)
            .map(|need| need.mime.clone())
            .collect()
    };
    let need = StageNeed {
        purpose: capability::make_purpose(needs).map(str::to_string),
        stage: "the stage".to_string(),
        reads: side(Direction::Read),
        writes: side(Direction::Write),
        tools: false,
        clarity: Default::default(),
    };
    let catalog = Catalog {
        models,
        providers,
        order,
    };
    match routing::resolve_routed(&need, &catalog, Scope::Agent, unfit).pick {
        StagePick::Model { route, .. } => CapabilityStatus::Available { route },
        StagePick::Connect { offer } => CapabilityStatus::NeedsProvider { offer },
        StagePick::Offload { .. } | StagePick::Unknown { .. } => CapabilityStatus::Unknown,
    }
}

/// Whether `a` and `b` ask for the same content: each need of one is in
/// the other, by type, direction and purpose.
fn same_needs(a: &[ContentNeed], b: &[ContentNeed]) -> bool {
    let key = |need: &ContentNeed| (need.mime.clone(), need.direction, need.purpose.clone());
    let (a, b): (Vec<_>, Vec<_>) = (a.iter().map(key).collect(), b.iter().map(key).collect());
    a.iter().all(|one| b.contains(one)) && b.iter().all(|one| a.contains(one))
}

/// `status` for `needs`, in words for the Project Agent.
pub(crate) fn status_words(needs: &[ContentNeed], status: &CapabilityStatus) -> String {
    let needs = describe_needs(needs);
    match status {
        CapabilityStatus::Available { route } => format!(
            "A model the user has set up can {needs}: {}. Nothing needs connecting.",
            bare_id(&route.model)
        ),
        CapabilityStatus::NeedsProvider { offer } => {
            let models: Vec<&str> = offer.models.iter().map(|m| m.model.as_str()).collect();
            let models = if models.is_empty() {
                String::new()
            } else {
                format!(" ({})", models.join(", "))
            };
            format!(
                "No model the user has set up can {needs}, but {} has one{models}. PolyWright is \
                 offering to connect it; carry on, and check again once the user has.",
                offer.provider.name
            )
        }
        CapabilityStatus::Unknown => format!(
            "Nothing PolyWright knows of can {needs}. PolyWright is asking the user whether its \
             provider scout may search the web for a model that can."
        ),
    }
}

/// What the Project Agent is told to do when no project specialist handles
/// what its own model can't.
pub(crate) const NO_SPECIALIST_CAN: &str = "No project specialist in your list can: create one \
    with create_specialist, naming the kinds it consumes and produces, as the user's autonomy \
    setting allows; its blueprint must declare the ordered model choices for every stage.";

/// Every model `graph`'s stages name, by its bare name, each once, in the
/// order they are named.
pub(crate) fn named_models(graph: &Value) -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    let stages = graph["stages"].as_array().into_iter().flatten();
    let entries =
        stages.flat_map(|stage| stage["model"]["models"].as_array().into_iter().flatten());
    for entry in entries {
        let Some(model) = entry["model"].as_str() else {
            continue;
        };
        let name = bare_id(model).to_string();
        if !names.contains(&name) {
            names.push(name);
        }
    }
    names
}

/// Each of `needs` that no model `graph` names handles, as `models`
/// describes them: a model named bare is any provider's model of that id.
pub(crate) fn uncovered(
    graph: &Value,
    needs: &[ContentNeed],
    models: &[ModelInfo],
) -> Vec<ContentNeed> {
    let named = named_models(graph);
    let known: Vec<&ModelInfo> = models
        .iter()
        .filter(|model| named.iter().any(|name| name == bare_id(&model.model)))
        .collect();
    needs
        .iter()
        .filter(|need| {
            !known
                .iter()
                .any(|model| capability::handles(model, std::slice::from_ref(need)))
        })
        .cloned()
        .collect()
}

/// The name a way to connect goes by: the provider, or the endpoint's or
/// script's name.
fn connect_name(how: &ConnectHow) -> &str {
    match how {
        ConnectHow::ApiKey { provider, .. } | ConnectHow::SignIn { provider } => provider,
        ConnectHow::Endpoint { name, .. } | ConnectHow::Script { name, .. } => name,
    }
}

/// A backend failure in words the user can act on: the backend's own
/// explanation when it refused, else that it could not be reached.
pub(crate) fn plain(error: &BackendError) -> String {
    match error {
        BackendError::Rejected(why)
        | BackendError::NotFound(why)
        | BackendError::Blueprint(why)
        | BackendError::Unclear(why) => why.clone(),
        BackendError::Outdated { needs } => {
            polywright_core::provider_commands::outdated_message(needs)
        }
        BackendError::Unavailable(_) | BackendError::Transport(_) => {
            "the task runner couldn't be reached. Make sure it's running, then try again."
                .to_string()
        }
    }
}

/// An offer to connect what the scout found: a provider the backend knows,
/// or an endpoint, whose models are taken to handle `needs`.
pub(crate) fn offer_for(
    how: ConnectHow,
    providers: &[ProviderInfo],
    needs: &[ContentNeed],
) -> ProviderOffer {
    let (provider, models) = match &how {
        ConnectHow::ApiKey { provider, .. } => {
            (known(providers, provider, ProviderAuth::ApiKey), Vec::new())
        }
        ConnectHow::SignIn { provider } => {
            (known(providers, provider, ProviderAuth::SignIn), Vec::new())
        }
        ConnectHow::Endpoint {
            name,
            models,
            needs_key,
            ..
        }
        | ConnectHow::Script {
            name,
            models,
            needs_key,
            ..
        } => {
            let auth = if *needs_key {
                ProviderAuth::ApiKey
            } else {
                ProviderAuth::None
            };
            let provider = ProviderInfo {
                id: name.clone(),
                name: name.clone(),
                auth,
                configured: false,
            };
            let models = models
                .iter()
                .map(|model| ModelInfo {
                    provider: name.clone(),
                    model: model.clone(),
                    display_name: None,
                    input_types: types(needs, Direction::Read),
                    output_types: types(needs, Direction::Write),
                    supports_tools: false,
                    context_window: None,
                    configured: false,
                    pricing: None,
                })
                .collect();
            (provider, models)
        }
    };
    ProviderOffer {
        provider,
        models,
        how,
    }
}

/// The provider `id` as the backend knows it, or as the scout named it.
fn known(providers: &[ProviderInfo], id: &str, auth: ProviderAuth) -> ProviderInfo {
    providers
        .iter()
        .find(|provider| provider.id == id)
        .cloned()
        .unwrap_or_else(|| ProviderInfo {
            id: id.to_string(),
            name: id.to_string(),
            auth,
            configured: false,
        })
}

/// The mime types of `needs` in `direction`.
fn types(needs: &[ContentNeed], direction: Direction) -> Vec<String> {
    needs
        .iter()
        .filter(|need| need.direction == direction)
        .map(|need| need.mime.clone())
        .collect()
}

/// The backend's catalog in words, for the scout and the agent creator:
/// the models set up, those that take and make the same and call tools
/// alike on one line (a catalog of hundreds is otherwise most of every
/// prompt it is in), then the providers and their order.
pub(crate) fn catalog_text((models, providers, order): &Snapshot) -> String {
    let mut text = "Configured models:\n".to_string();
    let mut alike: Vec<(String, Vec<String>)> = Vec::new();
    for model in models.iter().filter(|model| model.configured) {
        let tools = match model.supports_tools {
            true => "tool calls",
            false => "no tool calls",
        };
        let (takes, makes) = (listed(&model.input_types), listed(&model.output_types));
        let does = format!("takes {takes}; produces {makes}; {tools}");
        // Named bare, as a design names it: Leviath picks the provider.
        let name = format!("{} ({})", bare_id(&model.model), model.provider);
        match alike.iter_mut().find(|(known, _)| *known == does) {
            Some((_, names)) => names.push(name),
            None => alike.push((does, vec![name])),
        }
    }
    if alike.is_empty() {
        text.push_str("- none\n");
    }
    for (does, names) in alike {
        text.push_str(&format!("- {}: {does}\n", names.join(", ")));
    }
    text.push_str("Providers it knows:\n");
    if providers.is_empty() {
        text.push_str("- none\n");
    }
    for provider in providers {
        let auth = match provider.auth {
            ProviderAuth::ApiKey => "an API key",
            ProviderAuth::SignIn => "a browser sign-in",
            ProviderAuth::None => "nothing",
            ProviderAuth::Other => "another way",
        };
        let set_up = if provider.configured {
            "set up"
        } else {
            "not set up"
        };
        text.push_str(&format!(
            "- {} ({}): connects with {auth}; {set_up}\n",
            provider.id, provider.name
        ));
    }
    text.push_str(&format!("Provider order: {}", listed(order)));
    text
}

/// `items` joined with commas, or "none".
fn listed(items: &[String]) -> String {
    if items.is_empty() {
        "none".to_string()
    } else {
        items.join(", ")
    }
}

#[cfg(test)]
mod tests;
