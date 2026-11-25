//! Specialist tasks: dispatching one to the backend in its own workspace (a
//! private copy of the project, [`polywright_core::landing`]), following its
//! events, and landing its changes.
//!
//! Each task has a watcher on its own blocking task. The backend's sink only
//! queues events for it, so they are handled in order. A task the Project
//! Agent dispatches runs on its own: the dispatch is told at once that it
//! started, and the conversation goes on. When it finishes, its changes
//! land in the project ([`crate::land`]) and its card is posted in the
//! conversation, with no turn of its own unless it failed ([`crate::task_news`]);
//! the next turn reads its result in the `tasks` context
//! ([`crate::task_tools`]). The scaffolder and the agent
//! creator are the exception: their call waits for the result, which does
//! what [`After`] says. A task picked up again after a restart
//! ([`crate::restart`]) has no call either.

use std::collections::BTreeMap;
use std::sync::{Arc, mpsc::Receiver};

use polywright_backend::tools::{CreateSpecialistArgs, DispatchArgs, ProposedAgent};
use polywright_backend::{Interaction, SpecialistDefinition, TaskEvent, TaskRequest, TaskSink};
use polywright_core::clock::Timestamp;
use polywright_core::contain;
use polywright_core::conversation::{MessageContent, Role, shown_summary};
use polywright_core::landing::Workspace;
use polywright_core::progress::Doing;
use polywright_core::store::StoreError;
use polywright_core::task::{TaskDisposition, TaskRecord, TaskResult, TaskStatus};
use polywright_core::worker::{Event, NoticeLevel, Subject, with_details};
use polywright_core::{
    ActivityId, ActivityKind, ActivityOutcome, CapabilityRequestId, ConversationId, TaskId,
};

use crate::agent_blueprints::why;
pub(crate) use crate::approvals::answer_help;
pub(crate) use crate::backend_problem::backend_problem;
use crate::calls::NO_STATE;
use crate::conversation::{Outstanding, Purpose};
use crate::designing::Ready;
use crate::land::landing_outcome;
use crate::mend::Checked;
use crate::policy;
use crate::prereqs::Made;
use crate::resolve::Resolving;
use crate::retired::{Again, Retry};
use crate::run::shortfall::Told;
use crate::service::{Service, Target};
use crate::spec_first::Refused;
pub(crate) use crate::task_report::{plural, task_report};
use crate::task_tools::Began;
use crate::turn::{STOPPED, conversation};
pub(crate) use batch::each;
use begin::Begun;
pub(crate) use question::dispatch_question;
pub(crate) use words::{
    NO_DIFF, ORPHANED, STOP_FAILED, activity_outcome, changed_file, failed, status_detail,
    task_label,
};

/// What the user is told about a task that is not running.
pub(crate) const NOT_RUNNING: &str = "That task is not running any more.";

/// The input every specialist takes last: how much the user wants to be
/// consulted, in words ([`policy::for_specialists`]).
pub(crate) const AUTONOMY: &str = "autonomy";

/// What a task's result says when the backend stopped reporting on it.
pub(crate) const LOST_CONTACT: &str = "The backend stopped reporting on this task before it \
    finished; check Leviath for its run.";

/// Why a task could not start: its workspace could not be made.
pub(crate) const NO_COPY: &str = "PolyWright couldn't make a private copy of the project for \
    the task.";

/// A task that is still running.
#[derive(Debug, Clone)]
pub(crate) struct LiveTask {
    /// Its record, as last saved.
    pub(crate) record: TaskRecord,
    /// Its activity.
    pub(crate) activity: ActivityId,
    /// The tool call waiting for its result, when this session dispatched it.
    pub(crate) caller: Option<Caller>,
    /// For the provider scout: the capability request it researches for.
    pub(crate) scout: Option<CapabilityRequestId>,
    /// Whether it is the bug filer, whose answer is a filed issue.
    pub(crate) filing: bool,
    /// What it asked the user, by the backend's id.
    pub(crate) interactions: BTreeMap<String, Interaction>,
    /// Whether the user asked it to stop: whatever it ends with, nothing it
    /// did lands.
    pub(crate) stopping: bool,
    /// What its agent is doing now: its stage and its last tool.
    pub(crate) doing: Doing,
    /// Whether it takes messages where it stands now, as the backend last
    /// said; `None` while it has not said.
    pub(crate) accepts: Option<bool>,
    /// Whether it starts again when its models are gone ([`crate::retired`]).
    pub(crate) retry: Retry,
    /// For a built-in, what its run starts from, until its watcher resolves
    /// it ([`crate::agent_blueprints`]).
    pub(crate) blueprint: Option<crate::agent_blueprints::Planned>,
    /// Its request, while it waits to start for its agent's installed copy
    /// to be settled ([`crate::agent_blueprints::session`]).
    pub(crate) waiting: Option<Box<TaskRequest>>,
    /// Whether its watcher is working its agent's installed copy out.
    pub(crate) resolving: bool,
    /// The user's answers to its yes-or-no questions, as PolyWright passed them on.
    pub(crate) confirmed: Vec<crate::model_registry::Confirmed>,
    /// Whether its failure opened a request to the user for a model, whose
    /// card then speaks for it ([`crate::task_news`]).
    pub(crate) asked: bool,
}

impl LiveTask {
    /// Whether it is the Project Creator's scaffolder.
    pub(crate) fn scaffolds(&self) -> bool {
        self.caller
            .as_ref()
            .is_some_and(|caller| matches!(caller.after, After::Scaffold(_)))
    }
}

/// The tool call that started a task.
#[derive(Debug, Clone)]
pub(crate) struct Caller {
    /// The conversation that dispatched it.
    pub(crate) conversation: ConversationId,
    /// The tool call, which waits for its result when [`Caller::waits`].
    pub(crate) call: String,
    /// What its result does.
    pub(crate) after: After,
}

impl Caller {
    /// Whether the call waits for the task's result: the scaffolder's, and
    /// the agent creator's until its design is saved or proposed (never for
    /// the user's answer to a proposal, which comes later as a message). The
    /// Project Agent's dispatch was told the task started, and the
    /// conversation went on without it, and the proposal's call that sets a
    /// new project's agents up was answered when setting up began.
    pub(crate) fn waits(&self) -> bool {
        !matches!(
            self.after,
            After::Report | After::Starting(_) | After::Setup(_)
        )
    }
}

/// What a dispatched task's result does once it finishes.
#[derive(Debug, Clone)]
pub(crate) enum After {
    /// The Project Agent's dispatch: the call is told the task started, and
    /// no call waits for its result, which is posted as its card.
    Report,
    /// The Project Creator's scaffolder, for the new project with this name:
    /// the creator interview ends.
    Scaffold(String),
    /// The agent creator's design, for this request: it is checked, routed
    /// and saved or proposed to the user, and the call waits until then;
    /// the user's answer to a proposal comes later as a message.
    Design(Box<CreateSpecialistArgs>),
    /// The agent creator's design of an agent the accepted proposal sets up
    /// ([`crate::starting`]): checked, routed and proposed like
    /// [`After::Design`], under the proposal's id, with no call waiting.
    Starting(Box<ProposedAgent>),
    /// A part of setting a project up ([`crate::setup_flow`]): its end
    /// carries setting up on, with no call waiting.
    Setup(String),
}

impl After {
    /// For the agent creator's task, what it was asked to design, and the
    /// id the design must have when one was proposed for it.
    pub(crate) fn design_request(&self) -> Option<(CreateSpecialistArgs, Option<&str>)> {
        match self {
            Self::Design(args) => Some(((**args).clone(), None)),
            Self::Starting(agent) => Some((agent.create_args(), Some(agent.id.as_str()))),
            Self::Report | Self::Scaffold(_) | Self::Setup(_) => None,
        }
    }
}

/// Everything a task needs to start.
#[derive(Debug, Clone)]
pub(crate) struct Launch {
    /// What to do, and which specialist does it.
    pub(crate) args: DispatchArgs,
    /// The specialist, with its graph as it will run.
    pub(crate) definition: SpecialistDefinition,
    /// The conversation it belongs to.
    pub(crate) conversation: ConversationId,
    /// The call its result goes back to, if one waits.
    pub(crate) caller: Option<Caller>,
    /// For the provider scout, its request.
    pub(crate) scout: Option<CapabilityRequestId>,
    /// The named context it is given, such as `("project", "...")`.
    pub(crate) context: Vec<(String, String)>,
    /// The tools it may call without asking, which the user confirmed.
    pub(crate) allow: Vec<String>,
    /// Whether it is the bug filer.
    pub(crate) filing: bool,
    /// For the conflict resolver, the task whose conflicts it settles and
    /// the files to write into its workspace before it starts.
    pub(crate) resolving: Option<Resolving>,
}

/// How a task's watcher begins.
#[derive(Debug)]
pub(crate) enum Begin {
    /// Start a new run.
    Start(Box<TaskRequest>),
    /// Start a new run whose agent's installed copy is already settled.
    Ready(Box<TaskRequest>),
    /// Follow the run it was given before PolyWright last closed.
    Follow(String),
    /// Continue its finished run with what its landing found
    /// ([`crate::run::shortfall`]).
    Continue(Box<Told>),
    /// It never got a run: PolyWright closed before the backend accepted it.
    Orphaned,
}

impl Service {
    /// dispatch_specialist: check it can run, ask first under Guide me, then
    /// start it, and say it started. It runs on its own from there.
    pub(crate) fn dispatch(
        self: &Arc<Self>,
        id: &ConversationId,
        call: &str,
        args: DispatchArgs,
    ) -> Result<Option<String>, String> {
        let args = self.runnable(id, args)?;
        // The media editor resolves its file and models once, then asks.
        if args.specialist == polywright_agents::MEDIA_EDITOR_ID {
            return self.dispatch_edit((id, call), args);
        }
        if policy::ask_before_dispatch(&self.preferences(), self.spends(&args.specialist)) {
            let question = self.question_for(&args);
            self.pose(id, call, question, Purpose::Dispatch(Box::new(args)));
            return Ok(None);
        }
        let title = args.title.clone();
        let began = self.begin_task(id, call, args, None)?;
        Ok(Some(began.words(&title)))
    }

    /// `args` as it will run, once it can: routed, with a specialist that
    /// can run now and inputs and items it can be handed.
    pub(crate) fn runnable(
        &self,
        id: &ConversationId,
        args: DispatchArgs,
    ) -> Result<DispatchArgs, String> {
        self.runnable_after(id, args, &[])
    }

    /// [`Service::runnable`] for a step of a plan, the pieces `made` by
    /// the steps before it counted as there ([`crate::prereqs`]).
    pub(crate) fn runnable_after(
        &self,
        id: &ConversationId,
        args: DispatchArgs,
        made: &[Made],
    ) -> Result<DispatchArgs, String> {
        let args = self.fit_after(args, made)?;
        // Checking can take a while (the probe may start Leviath): a stop
        // that came meanwhile means nothing starts.
        if self.stopped(id) {
            return Err(STOPPED.to_string());
        }
        Ok(args)
    }

    /// `args` routed, once its specialist can run now, its inputs and
    /// items can be handed and every piece it is made from is there or
    /// `made` by an earlier step of its plan: what a dispatch is held to
    /// whenever it starts, a plan's later step too ([`crate::chains`]).
    pub(crate) fn fit_after(
        &self,
        args: DispatchArgs,
        made: &[Made],
    ) -> Result<DispatchArgs, String> {
        let args = self.routed(args)?;
        let problem = self.dispatch_problem(&args.specialist);
        let problem = problem.or_else(|| self.inputs_problem(&args));
        let problem = problem.or_else(|| self.items_problem(&args));
        match problem.or_else(|| self.prerequisite_problem(&args, made)) {
            Some(problem) => Err(problem),
            None => Ok(args),
        }
    }

    /// Whether the turn running in `id` was asked to stop.
    pub(crate) fn stopped(&self, id: &ConversationId) -> bool {
        self.state()
            .conversations
            .get(id)
            .and_then(|conversation| conversation.running.as_ref())
            .is_some_and(|turn| turn.cancel.is_cancelled())
    }

    /// Why `specialist` cannot run now, in words that say what to do.
    pub(crate) fn dispatch_problem(&self, specialist: &str) -> Option<String> {
        if !self.knows_agent(specialist) {
            let known = self.known_agents().join(", ");
            return Some(format!(
                "There is no specialist called \"{specialist}\". Choose one of: {known}."
            ));
        }
        self.run_problem()
    }

    /// Why no specialist can run now, in words that say what to do: tasks
    /// need project state and a ready backend. Git is not needed: each task
    /// works in its own copy of the project.
    pub(crate) fn run_problem(&self) -> Option<String> {
        if !self.store.exists() {
            return Some(NO_STATE.to_string());
        }
        backend_problem(&self.probe_backend())
    }

    /// Start the dispatch `args` for `call`, whose result then does
    /// `creator`'s step (the scaffolder's) or is posted as the task's card.
    /// A built-in specialist starts at once. A project specialist with
    /// content needs starts once a model handles them: routed to it when one
    /// does, or held until the user connects one. Returns whether it
    /// started or is held; when it cannot start, says why.
    pub(crate) fn begin_task(
        self: &Arc<Self>,
        id: &ConversationId,
        call: &str,
        args: DispatchArgs,
        creator: Option<String>,
    ) -> Result<Began, String> {
        let after = creator.map_or(After::Report, After::Scaffold);
        if args.specialist == polywright_agents::MEDIA_EDITOR_ID {
            return self.begin_edit((id, call), args, after);
        }
        if let Some(definition) = self.catalog.specialist(&args.specialist).cloned() {
            return self
                .begin_call(id, call, args, after, definition)
                .map(Began::Started);
        }
        // A hookup of an installed blueprint starts by its name ([`crate::run`]).
        if let Some(hookup) = self.hooked(&args.specialist) {
            let begun = self.begin_hooked((id, call), args, after, &hookup);
            return begun.map(Began::Started);
        }
        let Some(specialist) = self.project_specialist(&args.specialist) else {
            return self
                .begin_installed(id, call, args, after)
                .map(Began::Started);
        };
        match self.ready(&specialist)? {
            Ready::Run(definition) => self
                .begin_call(id, call, args, after, *definition)
                .map(Began::Started),
            Ready::Hold(waiting) => {
                let (need, status) = *waiting;
                let needs = (need.content(), status);
                self.hold((id, call), args, after, specialist, needs);
                Ok(Began::Held)
            }
        }
    }

    /// [`Service::launch_task`], for a caller that does not need the task.
    pub(crate) fn launch(self: &Arc<Self>, launch: Launch) -> Result<(), String> {
        self.launch_task(launch).map(drop)
    }

    /// Show the task's activity at once, then set it up and start it.
    /// Returns the task; when it cannot start, its activity fails with the
    /// reason, which is returned.
    pub(crate) fn launch_task(self: &Arc<Self>, launch: Launch) -> Result<TaskId, String> {
        self.launch_with(launch, None).map_err(String::from)
    }

    /// [`Service::launch_task`], refused with the item's fields to fill
    /// when that is why ([`Refused`]), for a panel to say where, or with
    /// an item not saved yet, for the Project Agent's call to say which tool
    /// saves it.
    pub(crate) fn launch_refusing(self: &Arc<Self>, launch: Launch) -> Result<TaskId, Refused> {
        self.launch_with(launch, None)
    }

    /// [`Service::launch_task`], for a task started again because its
    /// models were gone, which `note` says: it never starts again itself.
    pub(crate) fn launch_again(
        self: &Arc<Self>,
        launch: Launch,
        note: String,
    ) -> Result<TaskId, String> {
        self.launch_with(launch, Some(note)).map_err(String::from)
    }

    /// [`Service::launch_task`], `note` saying why when it starts again.
    fn launch_with(
        self: &Arc<Self>,
        mut launch: Launch,
        note: Option<String>,
    ) -> Result<TaskId, Refused> {
        let retry = self.retry_for(&launch, note);
        // How it was asked, before PolyWright's own inputs: what a plan's
        // dispatch is started with again ([`crate::spec_first`]).
        let began = crate::retired::began(&launch);
        self.give_inputs(&mut launch);
        let label = task_label(&launch.args.specialist, &launch.args.title);
        let activity = self.announce(label, ActivityKind::Agent, true);
        let started = self.start_task(launch, activity, (retry, began));
        if let Err(problem) = &started {
            let message = problem.said.clone();
            let outcome = ActivityOutcome::Failed { message };
            self.emit(Event::ActivityFinished {
                id: activity,
                outcome,
            });
        }
        started
    }

    /// Start `launch` in a new workspace, as `activity`, and follow it,
    /// starting again as `retry` says; `began` is how it was asked.
    fn start_task(
        self: &Arc<Self>,
        launch: Launch,
        activity: ActivityId,
        (retry, began): (Retry, Again),
    ) -> Result<TaskId, Refused> {
        let Launch {
            args,
            definition,
            conversation: owner,
            caller,
            scout,
            mut context,
            allow,
            filing,
            resolving,
        } = launch;
        let task = TaskId::generate();
        let workspace = self
            .lander
            .open(&task)
            .map_err(|error| Refused::from(with_details(NO_COPY, &error.to_string())))?;
        // Its items are handed from its copy: what the copy lacks goes as
        // bytes, or is said to be out of reach.
        let found = self.hand_or_plan(&args, &definition.graph, &workspace.dir);
        let (mut handed, ask) = match found {
            Ok(found) => found,
            Err(problem) => {
                let _ = self.lander.close(&workspace);
                return Err(problem);
            }
        };
        // A part whose spec the item can complete is planned first: this
        // task asks for the item's values ([`crate::spec_first`]).
        let mut graph = definition.graph;
        let planning = ask.is_some();
        let (args, pending) = match ask {
            Some(ask) => self.plan_first(
                &task,
                (ask, &mut graph),
                (&owner, args, &mut context),
                &began,
            ),
            None => (args, None),
        };
        // A sound or clip asked longer than a model was recorded to make
        // runs on the next model of the agent's list, and says so.
        if !planning {
            self.pass_over_short(&args, &mut graph, &mut handed.plan);
            context.extend(self.told_models(&args, &graph, handed.plan.as_ref()));
        }
        context.extend(handed.context.clone());
        context.extend(handed.guide.clone());
        context.extend(handed.animation.clone());
        context.extend(handed.pieces.clone());
        // What it was handed to place elsewhere, not to change. A plan of
        // an item's values places nothing: the part's own run gets it.
        if !planning {
            let copied = self.hand_copied(&args, &graph, &workspace.dir);
            handed.attachments.extend(copied.attachments);
            context.extend(copied.context);
        }
        if let Some(resolving) = &resolving {
            resolving.seed(&workspace);
        }
        let workdir = workspace.dir.clone();
        let record = TaskRecord {
            id: task.clone(),
            conversation: Some(owner.clone()),
            specialist: args.specialist.clone(),
            title: args.title.clone(),
            instructions: args.task.clone(),
            constraints: args.constraints.clone(),
            workdir: workdir.clone(),
            branch: None,
            base: None,
            created_at: Timestamp::now(),
            status: TaskStatus::Queued,
            run_id: None,
            result: None,
            disposition: TaskDisposition::Pending,
            sub_agents: 0,
            auto_approved: Vec::new(),
            landing: handed.landing(),
            resolves: resolving.map(|resolving| resolving.task),
            ambiguous: args.ambiguous,
            runs_as: None,
            inputs: args.inputs.clone(),
            refused: Default::default(),
            never_launched: false,
        };
        if let Err(error) = self.keep_task(&record, scout.is_some()) {
            return Err(self.abandon(&workspace, &error).into());
        }
        // A plan's dispatch is kept once its task is, and holds the call.
        let caller = self.spec_plans().hold(&task, pending, caller);
        self.record_task(caller.as_ref(), &args.specialist, &task);
        let metadata = BTreeMap::from([
            ("polywright.project".to_string(), self.project.name.clone()),
            ("polywright.task".to_string(), task.0.clone()),
            ("polywright.conversation".to_string(), owner.0.clone()),
        ]);
        let asked = caller.is_some();
        let mut state = self.state();
        state.targets.insert(activity, Target::Task(task.clone()));
        self.emit(Event::TaskUpdated(Box::new(record.clone())));
        // The conflict resolver works for another task's card: it posts
        // nothing of its own.
        if record.resolves.is_none() {
            let conversation = conversation(&mut state, &owner);
            if let Some(caller) = caller.as_ref().filter(|caller| caller.waits()) {
                conversation
                    .outstanding
                    .retain(|waiting| waiting.call != caller.call);
                conversation.outstanding.push(Outstanding {
                    call: caller.call.clone(),
                    asked: None,
                });
            }
            self.post(
                &owner,
                conversation,
                Role::System,
                MessageContent::TaskStarted {
                    task: task.clone(),
                    specialist: args.specialist.clone(),
                    title: args.title.clone(),
                },
            );
        }
        state.tasks.insert(
            task.clone(),
            LiveTask {
                record,
                activity,
                caller,
                scout,
                filing,
                interactions: BTreeMap::new(),
                stopping: false,
                doing: Doing::default(),
                accepts: None,
                blueprint: None,
                waiting: None,
                resolving: false,
                confirmed: Vec::new(),
                retry,
                asked: false,
            },
        );
        self.track_designer(&mut state, &task, &args.specialist, &owner, asked);
        drop(state);
        // A built-in runs by its installed blueprint's name unless what
        // follows changes its graph for this run.
        let mut tracker = self.track_blueprint(&args.specialist, &graph);
        // A panel designer writes its panels through the context tools,
        // held to its scope by its desk.
        self.designer_desk(&task, &workdir, &mut graph);
        // One building a proposal starts from its approved draft.
        self.seed_build(&task, &args.constraints, &workdir, &mut graph);
        // The item writer proposes through them, within what its task
        // names.
        if args.specialist == polywright_agents::ITEM_WRITER_ID {
            self.writer_desk(&task, &args, &workdir, &mut graph);
        }
        // The model designer checks its model through the context tools.
        if args.specialist == self.catalog.model_designer.id {
            self.model_desk(&task, &workdir, &mut graph);
        }
        tracker.note(&graph, why::DESK);
        // An agent drawing a job's frames or pieces runs the job's graph.
        let built = crate::job_graph::for_plan(&graph, handed.plan.as_ref());
        let replaced = built.is_some();
        if let Some(built) = built {
            graph = built;
        }
        tracker.note(&graph, why::JOB);
        // A project agent's graph is a design, so what this task sends is
        // declared on it; a built-in graph declares its own inputs, and a
        // plan's is built whole.
        let designed = self.project_specialist(&args.specialist);
        if let Some(specialist) = designed.filter(|_| !planning) {
            // A saved agent may predate the rules: its conversation is
            // kept a dialogue, and a gated brief is seeded before the
            // context is declared, so the brief's input binds its region.
            crate::regions::keep_dialogue(&mut graph);
            // And its media stages for different kinds may run one after
            // another: they branch by the task, as a new design's do.
            if let (false, Ok((catalog, _))) = (replaced, self.kinds()) {
                let made = (specialist.produces.as_slice(), &catalog);
                crate::repair::route_by_kind(&mut graph, &specialist.stages, made);
            }
            // Its report, a job's included, hands back its verdict in
            // fields.
            crate::self_check::hold(&mut graph);
            self.seed_briefs(&args, &mut graph, &mut context);
            // It works on the model through its context tools, fed and
            // fenced by its desk.
            let what = (&specialist, &args);
            self.give_context(&task, what, &workdir, &mut context, &mut graph);
            crate::declared::declare_context(&mut graph, &context);
            crate::declared::declare_brief(&mut graph, &args.constraints, &args.acceptance);
            // A stage that makes video sees its frames and no other picture.
            if handed.filming {
                crate::video_frames::hand_frames(&mut graph, &handed.attachments);
            }
        }
        // However its context tools went, Leviath is sent no mark of
        // PolyWright's own.
        crate::context_mcp::unmark(&mut graph);
        // And every model by its bare name, so Leviath picks the provider,
        // in the user's order: an agent saved before designs were held to
        // that may still name one.
        crate::bare_names::bare_models(&mut graph);
        self.partition_reviews(&definition.roles, &mut graph);
        tracker.note(&graph, why::REVIEWS);
        if let Some(planned) = tracker.planned() {
            let mut state = self.state();
            let live = state.tasks.get_mut(&task).expect("entered above");
            live.blueprint = Some(planned);
        }
        self.note_output(&task, &graph);
        let program = crate::context_mcp::own_program();
        let allow = crate::launch_allow::launch_allows(&graph, allow, &program);
        let request = TaskRequest {
            task: task.clone(),
            specialist: args.specialist,
            title: args.title,
            instructions: args.task,
            // What it is handed may add to its constraints for this run alone.
            constraints: [args.constraints, handed.constraints].concat(),
            acceptance: args.acceptance,
            workdir,
            graph,
            context,
            metadata,
            unattended: !definition.read_only,
            run_without_asking: self.user_settings().run_without_asking,
            allow,
            attachments: handed.attachments,
            blueprint: None,
            inputs: handed.inputs,
        };
        self.spawn_watcher(task.clone(), Begin::Start(Box::new(request)));
        Ok(task)
    }

    /// The task record could not be saved: remove the workspace just made
    /// for it, and say what happened.
    fn abandon(&self, workspace: &Workspace, error: &StoreError) -> String {
        let mut problem = format!("Could not save the task record: {error}");
        if let Err(close) = self.lander.close(workspace) {
            problem.push_str(&format!(
                " Its workspace could not be removed either: {close}"
            ));
        }
        problem
    }

    /// Follow the live task `task` on its own blocking task, beginning with
    /// `begin`, its made desk read meanwhile ([`Service::poll_made`]). A bug
    /// in following it fails just the task.
    pub(crate) fn spawn_watcher(self: &Arc<Self>, task: TaskId, begin: Begin) {
        self.poll_made(&task);
        self.watch(task, begin);
    }

    /// [`Service::spawn_watcher`], for a task whose made desk is read
    /// already: one that waited for its agent's installed copy.
    pub(crate) fn watch(self: &Arc<Self>, task: TaskId, begin: Begin) {
        let (sender, events) = std::sync::mpsc::channel();
        let sink: TaskSink = Arc::new(move |event| {
            let _ = sender.send(event);
        });
        self.spawn(Box::new(move |service| {
            let followed = contain::catch(|| match service.begin(&task, begin, sink) {
                Begun::Running => service.follow_events(&task, &events),
                Begun::Ended(status) => service.task_finished(&task, status, None),
                Begun::Unfollowed(reason) => service.unfollowed(&task, reason),
                // It waits, parked, for its agent's installed copy: what
                // settles it starts it again.
                Begun::Waiting => {}
            });
            if let Err(panic) = followed {
                service.task_hit_bug(&task, &panic);
            }
        }));
    }

    /// Handle the task's events until it finishes. If the backend lets go of
    /// it first, it failed, unless PolyWright is closing: then the task
    /// keeps running in the backend and its record is left as it is.
    pub(crate) fn follow_events(self: &Arc<Self>, task: &TaskId, events: &Receiver<TaskEvent>) {
        for event in events {
            if self.task_event(task, event) {
                return;
            }
        }
        if self.closing.load(std::sync::atomic::Ordering::SeqCst) {
            return;
        }
        self.task_finished(task, failed(LOST_CONTACT.to_string()), None);
    }

    /// Handle one event; `true` once the task has finished.
    fn task_event(self: &Arc<Self>, task: &TaskId, event: TaskEvent) -> bool {
        self.designer_progress(task, &event);
        match event {
            TaskEvent::Accepted { run_id, .. } => {
                self.update_task(task, &mut |live| {
                    live.record.run_id = Some(run_id.clone());
                    None
                });
            }
            TaskEvent::Status { status, .. } => {
                let detail = status_detail(&status);
                self.update_task(task, &mut |live| {
                    live.record.status = status.clone();
                    detail.clone()
                });
                if let TaskStatus::Running { stage } = &status {
                    self.report_doing(task, |doing| doing.stage.clone_from(stage));
                }
            }
            TaskEvent::Tool { tool, .. } => {
                self.report_doing(task, |doing| doing.tool = Some(tool));
            }
            TaskEvent::Activity { detail, .. } => {
                let (id, scaffolding) = {
                    let state = self.state();
                    let live = &state.tasks[task];
                    (live.activity, live.scaffolds())
                };
                self.report_detail(id, scaffolding, detail);
            }
            TaskEvent::SubAgents { running, .. } => {
                self.update_task(task, &mut |live| {
                    live.record.sub_agents = running;
                    None
                });
            }
            TaskEvent::Agents { tree, .. } => self.agents_moved(task, tree),
            TaskEvent::SubmissionRefused { keys, .. } => self.note_refusal(task, keys),
            TaskEvent::Actions { count, .. } => self.actions.add(count),
            TaskEvent::NeedsInput { interaction, .. } => self.needs_input(task, interaction),
            TaskEvent::InputSettled { interaction, .. } => self.input_settled(task, &interaction),
            TaskEvent::Messages { accepts, .. } => self.takes_messages(task, accepts),
            TaskEvent::Finished { status, result, .. } => {
                self.log_stage_times(task);
                self.task_finished(task, status, result);
                return true;
            }
        }
        false
    }

    /// Change a running task's record, save it and show it; `change` returns
    /// what the task's activity is doing now, if that changed.
    /// Nothing happens when the task has finished meanwhile.
    pub(crate) fn update_task(
        &self,
        task: &TaskId,
        change: &mut dyn FnMut(&mut LiveTask) -> Option<String>,
    ) {
        self.update_task_saying(task, None, change);
    }

    /// [`Service::update_task`], emitting `first`, when the task is live,
    /// once the change is made and saved and before the updated record.
    pub(crate) fn update_task_saying(
        &self,
        task: &TaskId,
        first: Option<Event>,
        change: &mut dyn FnMut(&mut LiveTask) -> Option<String>,
    ) {
        // Saved under the lock that ends a task: a task finishing meanwhile is
        // either still live here, and saves its final record after this one,
        // or already gone, and this change is dropped. Saving after letting go
        // would let a stale "running" record overwrite a finished one.
        let updated = {
            let mut state = self.state();
            state.tasks.get_mut(task).map(|live| {
                let detail = change(live);
                crate::approvals::hold_for_requests(live);
                let record = live.record.clone();
                self.save_task(&record);
                (record, live.activity, live.scaffolds(), detail)
            })
        };
        let Some((record, activity, scaffolding, detail)) = updated else {
            return;
        };
        if let Some(first) = first {
            self.emit(first);
        }
        self.emit(Event::TaskUpdated(Box::new(record)));
        if let Some(detail) = detail {
            self.report_detail(activity, scaffolding, detail);
        }
    }

    /// `change` what the live task `task`'s agent is doing (its stage, or
    /// its last tool), and show it: on its activity, and on the step of
    /// setting the project up it runs, if it runs one.
    fn report_doing(&self, task: &TaskId, change: impl FnOnce(&mut Doing)) {
        let (activity, doing) = {
            let mut state = self.state();
            let live = state
                .tasks
                .get_mut(task)
                .expect("a watched task stays live until it finishes");
            change(&mut live.doing);
            (live.activity, live.doing.clone())
        };
        if let Some(step) = self.creation_step_of(task) {
            self.emit(Event::CreationDoing {
                step,
                doing: doing.clone(),
            });
        }
        self.emit(Event::ActivityDoing {
            id: activity,
            task: Some(task.clone()),
            doing,
        });
    }

    /// Show what a task's `activity` is doing now; for the Project
    /// Creator's scaffolder, on its Scaffold step too.
    fn report_detail(&self, activity: ActivityId, scaffolding: bool, detail: String) {
        if scaffolding {
            self.scaffold_detail(&detail);
        }
        self.emit(Event::ActivityUpdated {
            id: activity,
            detail,
        });
    }

    /// Stop following `task`, which is no longer live.
    fn take_live(&self, task: &TaskId) -> LiveTask {
        let mut state = self.state();
        let live = state
            .tasks
            .remove(task)
            .expect("a watched task stays live until it finishes");
        state.targets.remove(&live.activity);
        crate::readers::stop_readers(&mut state, task);
        live
    }

    /// Leviath could not be reached to follow the task's run: its record is
    /// left as it is (the run goes on in Leviath), and following it is tried
    /// again on the next LoadSetup or LoadTasks.
    fn unfollowed(&self, task: &TaskId, error: String) {
        let live = self.take_live(task);
        let title = &live.record.title;
        let warning = format!(
            "Could not reconnect to Leviath to follow task \"{title}\"; it will be followed when \
             Leviath is reachable."
        );
        // Ready to try again before the user hears of it.
        self.state().unfollowed.insert(task.clone(), live.record);
        self.emit(Event::ActivityFinished {
            id: live.activity,
            outcome: ActivityOutcome::Failed {
                message: format!("Could not reconnect to Leviath: {error}"),
            },
        });
        self.warn(warning);
    }

    /// Store the task's result, land its changes, post its card, and return
    /// it to the call that dispatched it, if one waits.
    pub(crate) fn task_finished(
        self: &Arc<Self>,
        task: &TaskId,
        status: TaskStatus,
        result: Option<TaskResult>,
    ) {
        let mut live = self.take_live(task);
        let stopped = live.stopping;
        let status = match live.stopping {
            true => TaskStatus::Cancelled,
            false => {
                // A task whose models are gone starts again, or says why not.
                let plain = crate::refusals::plain(status, &live.record.refused);
                match self.gone_models(&mut live, plain.clone()) {
                    same if same == plain => self.failed_as(&mut live, same),
                    recovered => recovered,
                }
            }
        };
        let result = crate::retired::note_retry(result, &live.retry);
        let result = crate::pass_over::note_passed_over(result, (&live.record, &status));
        let (mut record, result, checked, told) =
            self.collect((live.record, live.activity), status, result);
        // A hooked-up agent's run that broke a contract goes on with it.
        if let Some(told) = told {
            return self.go_on(LiveTask { record, ..live }, told);
        }
        if record.resolves.is_some() {
            self.emit(Event::ActivityFinished {
                id: live.activity,
                outcome: activity_outcome(&record.status),
            });
            return self.resolver_finished(record, &result);
        }
        self.settle(&mut record);
        // Once what it made is in the project, a proposal's build goes on.
        self.build_ended(&record, &record.status, &result);
        let news = self.failed_task_news((live.caller.as_ref(), live.asked), &record, &checked);
        // A part that breaks its contract is sent for repair once what it
        // made is in the project.
        self.mend(&mut record, checked);
        // A plan of an item's values starts what it stood in for.
        self.plan_ended(&mut record);
        // A step of a plan in order ended: its next starts, or it stops.
        let news = self.chain_task_ended(&record, news);
        self.setup_task_spent(&record);
        // Landing keeps only what reached the project among its changed
        // files.
        let result = record.result.clone().unwrap_or(result);
        // An agent that answers in JSON shows a line, its answer behind Details.
        let (summary, details) = shown_summary(&result.summary);
        let finished = MessageContent::TaskFinished {
            task: task.clone(),
            status: record.status.clone(),
            summary,
            details,
        };
        let outcome = activity_outcome(&record.status);
        let Some(caller) = live.caller else {
            // Picked up after a restart, or the provider scout: no call waits
            // for it. Show the result where the user can see it.
            {
                let mut state = self.state();
                let open = record
                    .conversation
                    .as_ref()
                    .filter(|id| state.conversations.contains_key(*id));
                if let Some(id) = open {
                    self.post(id, conversation(&mut state, id), Role::System, finished);
                }
            }
            self.emit(Event::ActivityFinished {
                id: live.activity,
                outcome,
            });
            if let Some(request) = &live.scout {
                self.scouted(request, &record, &result);
            }
            if live.filing {
                self.filed(&record, &result);
            }
            self.designer_finished(&record);
            // A panel's heavy step waits for its media reader's answer.
            self.heavy_ended(&TaskRecord {
                result: Some(result.clone()),
                ..record.clone()
            });
            self.setup_task_ended(&record);
            self.offer_panel_update();
            return;
        };
        let home = self.design_home(&self.state(), &caller);
        let id = &home;
        if let Some((args, asked)) = caller.after.design_request() {
            {
                let mut state = self.state();
                self.post(id, conversation(&mut state, id), Role::System, finished);
            }
            self.emit(Event::ActivityFinished {
                id: live.activity,
                outcome,
            });
            return self.designed(&caller, (&args, asked), (&record, stopped), &result);
        }
        let landed = match &caller.after {
            After::Scaffold(_) if record.status == TaskStatus::Succeeded => {
                Some(landing_outcome(&record))
            }
            _ => None,
        };
        let wire_live_view = matches!(landed, Some(Ok(())));
        let (open, next) = {
            let mut state = self.state();
            self.post(id, conversation(&mut state, id), Role::System, finished);
            self.emit(Event::ActivityFinished {
                id: live.activity,
                outcome,
            });
            // A dispatch of the Project Agent's was answered when it started:
            // its card is the result, and no turn follows.
            if caller.waits() {
                let failed = record.status != TaskStatus::Succeeded;
                let report = task_report(&record, &result);
                self.complete_locked(&mut state, id, &caller.call, report, failed);
            }
            let open = match &caller.after {
                After::Scaffold(name) => {
                    self.scaffolded(&mut state, id, name, &record.status, landed)
                }
                _ => id.clone(),
            };
            let next = self.decide(&mut state, &open);
            (open, next)
        };
        let held = wire_live_view && self.hold_live_view();
        self.resume(&open, next);
        self.start_designer(&open);
        if wire_live_view && !held {
            self.start_live_view(&open);
        }
        match &caller.after {
            After::Setup(part) => self.setup_part_ended(part, &record),
            After::Scaffold(_) => self.advance_setup(),
            _ => self.refresh_finished(&record),
        }
        self.offer_panel_update();
        self.tell_failure(news);
    }

    /// Gather the task's result, with the files its workspace changed as
    /// the lander sees them, not as the specialist says. Saves and shows the
    /// record. And the parts its landing checked, to repair those that
    /// break their contract. Its `activity` says what is done meanwhile.
    fn collect(
        self: &Arc<Self>,
        (mut record, activity): (TaskRecord, polywright_core::ActivityId),
        status: TaskStatus,
        result: Option<TaskResult>,
    ) -> (TaskRecord, TaskResult, Checked, Option<Told>) {
        // The panel designer's panels are in its workspace already, and it
        // is fenced; one stopped lands nothing, so its panels get no look.
        let ending = crate::panels::Ending {
            stopped: status == TaskStatus::Cancelled,
            activity: Some(activity),
        };
        let panels = self.gather_panels(&record, result.as_ref(), &ending);
        let mut result = result.unwrap_or_default();
        // The floor comes first: PolyWright's own item records, written
        // next, are not the agent's. What the agent reported in its
        // answer's fields are read before PolyWright adds to its summary.
        self.hold_floor(&mut record, &mut result);
        self.read_report(&record, &status, &mut result);
        // What its agents made only to check their work never lands.
        self.clear_scratch(&record);
        // What its run handed back joins the workspace's changes as items.
        let kept = self.keep_outputs(&record, &status, &mut result);
        let told = self.shortfall(&mut record, &kept.checked);
        // And a file any task wrote where an item keeps a slot's.
        self.keep_code_files(&record, &status, &mut result);
        // A run that ended is not a task that did its job: a project agent
        // whose own check failed, or that landed none of the media its
        // graph makes, failed.
        // But a part that landed holding its contract is kept, with what
        // its agent's own check found said first.
        let held = !kept.checked.sound.is_empty() && kept.checked.findings.is_empty();
        crate::self_check::keep_held(&mut result, held);
        let status = self.judged(&record, status, &result, kept.missing.clone());
        let changed = self
            .lander
            .find(&record.id)
            .map(|workspace| self.lander.changes(&workspace))
            .unwrap_or_else(|| Ok(Vec::new()));
        if let Some(panels) = &panels {
            panels.report(&mut result);
            panels.hold(&mut record);
        }
        let status = match &panels {
            Some(panels) => panels.outcome(status, &mut result),
            None => status,
        };
        // What its files were kept as is said only of a task that succeeded.
        let checked = kept.checked.clone();
        kept.say(&status, &mut result);
        match changed {
            Ok(changed) => result.changed_files = changed.iter().map(changed_file).collect(),
            Err(error) => result.notes.push(format!(
                "PolyWright couldn't list the files the task changed: {error}"
            )),
        }
        self.mark_areas(&record, &mut result);
        record.status = status;
        // Whatever ran below it is over with it.
        record.sub_agents = 0;
        record.result = Some(result.clone());
        // A run that goes on has not ended ([`crate::run::shortfall`]).
        if told.is_none() {
            self.save_and_show(&record);
        }
        (record, result, checked, told)
    }

    /// StopTask, CancelTask, or Cancel of a task's activity (`subject` says
    /// which). A running task's run is cancelled; when it ends, its
    /// workspace is closed and it reads as stopped, and nothing it did
    /// lands. A task that ended without landing has its workspace closed
    /// the same way.
    pub(crate) fn stop_task(self: &Arc<Self>, task: &TaskId, subject: Subject) {
        let running = self.state().tasks.get_mut(task).map(|live| {
            live.stopping = true;
        });
        if running.is_none() {
            let task = task.clone();
            return self.spawn(Box::new(move |service| service.discard(&task, subject)));
        }
        // It never started: its agent's installed copy is being settled.
        if self.stop_unstarted(task) {
            return;
        }
        let task = task.clone();
        self.spawn(Box::new(move |service| {
            if let Err(error) = service
                .runtime
                .block_on(service.backend.cancel(task.clone()))
            {
                // It runs on, unless it ended meanwhile.
                let mut state = service.state();
                let live = state.tasks.get_mut(&task).into_iter();
                live.for_each(|live| live.stopping = false);
                drop(state);
                let message = with_details(STOP_FAILED, &error.to_string());
                service.refuse_with(NoticeLevel::Error, subject, message);
            }
        }));
    }

    /// Close the workspace of `task`, which ended without landing, and mark
    /// it stopped; refuse when there is nothing to stop.
    fn discard(&self, task: &TaskId, subject: Subject) {
        let kept = self.task_record(task).filter(|record| {
            record.status.is_terminal() && record.disposition == TaskDisposition::Pending
        });
        let Some(mut record) = kept else {
            return self.refuse_with(NoticeLevel::Warning, subject, NOT_RUNNING.to_string());
        };
        self.close_workspace(&record);
        record.disposition = TaskDisposition::Discarded;
        self.save_task(&record);
        self.emit(Event::TaskUpdated(Box::new(record)));
    }

    /// The saved record of `task`.
    pub(crate) fn task_record(&self, task: &TaskId) -> Option<TaskRecord> {
        self.store
            .load_tasks()
            .unwrap_or_default()
            .into_iter()
            .find(|record| record.id == *task)
    }

    /// LoadDiff: what the task's landing did, or what its workspace changed
    /// when it has not landed, on its own task.
    pub(crate) fn load_diff(self: &Arc<Self>, task: TaskId) {
        self.spawn(Box::new(move |service| {
            let diff = service
                .lander
                .diff(&task)
                .map_err(|error| with_details(NO_DIFF, &error.to_string()));
            service.emit(Event::Diff { task, diff });
        }));
    }
}

mod batch;
mod begin;
mod call;
mod question;
mod words;

#[cfg(test)]
mod tests;
