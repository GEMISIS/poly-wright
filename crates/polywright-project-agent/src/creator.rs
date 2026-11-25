//! The Project Creator: the interview that sets a project up, for a new
//! product or for a codebase that already exists.
//!
//! The creator runs the same loop as the Project Agent, with its own agent
//! definition for each [`CreatorMode`]. Its proposal is a one-way door, and
//! the question shows exactly what accepting it does: it saves the
//! project's configuration in `.polywright/` with the kinds of things it
//! keeps, has each agent it proposes designed, and, for a new product with
//! a scaffold, dispatches the scaffolder ([`crate::starting`] checks the
//! kinds, workflow and agents first, and sets them up). It never sets up version control:
//! the creator asks about that on its own, with the evidence, and only when
//! the project needs it ([`crate::evidence`]). Each step is reported as
//! [`Event::CreationProgress`], and kept in the project's creation record
//! ([`crate::record`]) so it picks up where it was after a restart. A
//! scaffold that succeeds lands like every task ([`crate::land`]); one
//! that does not land at once says why on its step. Once the
//! scaffolder finishes (or at once, with nothing to scaffold) the interview
//! ends and the Project Agent's conversation opens on its workspace
//! generation ([`crate::generate`]): the one the user had beside the
//! interview when it is free ([`crate::planning`]), else a fresh one, with
//! a notice that says how the scaffold went and that the agents and panels
//! are still on their way.
//! That the project is set up is said only once they are all over
//! ([`crate::setup_agents`]): in the live setup run of 2026-11-10 the
//! scaffolder's "is set up" came while three agent creators still ran.
//!
//! A step that fails after the configuration is saved does not stop the
//! rest: the project exists by then, so it still opens, with the failure
//! shown on its step.

use std::collections::BTreeMap;
use std::sync::Arc;

use polywright_backend::tools::{DispatchArgs, ProposeProjectArgs};
use polywright_core::conversation::{
    ConversationKind, CreatorMode, MessageContent, NoticeTone, Question, QuestionOption, Role,
};
use polywright_core::creation::CreationRecord;
use polywright_core::decision::{
    AutonomyLevel, DecisionCategory, DecisionStatus, Door, Impact, Preferences,
};
use polywright_core::manifest::{MANIFEST_SCHEMA, ProjectManifest};
use polywright_core::store::TranscriptRecord;
use polywright_core::task::TaskStatus;
use polywright_core::worker::{CreationStep, Event, StepState};
use polywright_core::{ActivityKind, ActivityOutcome, ConversationId, MARKER_DIR, QuestionId};

use crate::context;
use crate::conversation::{Purpose, new_message};
use crate::generate::{Designer, Generation, NO_PANELS_MADE, starting_request};
use crate::service::{Service, State};
use crate::setup_agents::STILL_SETTING_UP;
use crate::starting::{FIX_PROPOSAL, accepted_work, workflow_words};
use crate::turn::conversation;

/// The specialist that sets a new project up.
pub(crate) const SCAFFOLDER: &str = "scaffolder";

/// What starts the existing-project creator's first turn: the model sees it,
/// the transcript does not show it.
pub(crate) const READ_FIRST: &str = "Set PolyWright up for the project in this folder. Read it \
    first, then tell me what you found.";

/// What the existing-project creator is told when it proposes a scaffold.
pub(crate) const NO_SCAFFOLD: &str = "This project already exists, so there is nothing to \
    set up: call propose_project again with starting_setup left empty.";

/// The SaveConfig step's failure.
pub(crate) const SAVE_FAILED: &str = "Couldn't save the project's configuration.";

/// The Scaffold step's failure when the scaffolder could not start.
pub(crate) const SCAFFOLD_NOT_STARTED: &str = "Couldn't start the project's starting setup. \
    You can ask the Project Agent to try again.";

/// How the Scaffold step's detail starts when the scaffold did not land at
/// once.
pub(crate) const SCAFFOLD_WAITING: &str = "The starting setup hasn't fully landed yet: ";

/// The Scaffold step's failure when the scaffolder finished without success.
pub(crate) const SCAFFOLD_FAILED: &str = "The project's starting setup wasn't all \
    created. Ask the Project Agent what happened.";

/// What the creator's proposal call is told when there is nothing to
/// scaffold: the interview is over.
pub(crate) const SET_UP: &str =
    "The project is set up. The interview is over: the Project Agent takes it from here.";

/// The Project Creator's proposal, as the user was asked to confirm it.
#[derive(Debug, Clone)]
pub(crate) struct Proposal {
    /// What the creator proposed.
    pub(crate) args: ProposeProjectArgs,
    /// Which creator proposed it.
    pub(crate) mode: CreatorMode,
    /// The agents the user left out of it as they accepted it, by id
    /// ([`crate::planning::leave_out`]): they are gone from `args`, whose
    /// workflow steps still name them.
    pub(crate) left_out: Vec<String>,
}

impl Proposal {
    /// `args` as the creator in `mode` proposed them, nothing left out.
    pub(crate) fn new(args: ProposeProjectArgs, mode: CreatorMode) -> Self {
        Self {
            args,
            mode,
            left_out: Vec::new(),
        }
    }

    /// Whether accepting runs the scaffolder.
    pub(crate) fn scaffolds(&self) -> bool {
        self.mode == CreatorMode::NewProject && !self.args.starting_setup.trim().is_empty()
    }
}

impl Service {
    /// propose_project: ask the user to confirm the proposal. The
    /// existing-project creator may not propose a scaffold.
    pub(crate) fn propose_project(
        &self,
        id: &ConversationId,
        call: &str,
        args: ProposeProjectArgs,
    ) -> Result<Option<String>, String> {
        let problems = self.proposal_problems(&args);
        if !problems.is_empty() {
            return Err(format!("{FIX_PROPOSAL}\n- {}", problems.join("\n- ")));
        }
        let kind = conversation(&mut self.state(), id).kind;
        // Only a new project's formats are the creator's to choose: an
        // existing project's kinds are the files as they are.
        if kind != ConversationKind::Creator(CreatorMode::ExistingProject) {
            let advice = self.format_advice(id, &args);
            if !advice.is_empty() {
                return Err(advice);
            }
        }
        let proposal = match kind {
            ConversationKind::Creator(CreatorMode::ExistingProject) => {
                if !args.starting_setup.trim().is_empty() {
                    return Err(NO_SCAFFOLD.to_string());
                }
                Proposal::new(args, CreatorMode::ExistingProject)
            }
            ConversationKind::Creator(CreatorMode::NewProject)
            | ConversationKind::ProjectAgent
            | ConversationKind::PanelProposal => Proposal::new(args, CreatorMode::NewProject),
        };
        let lines = self.proposal_lines(&proposal.args);
        let question = project_question(&proposal, &lines);
        // What the user can leave out of it follows the question.
        let parts = crate::planning::plan_parts(&question, &proposal);
        self.pose(id, call, question, Purpose::Create(proposal));
        self.emit(Event::Plan(parts));
        Ok(None)
    }

    /// The user accepted the proposal: set the project up, on its own task,
    /// shown as the activity "Setting up <name>".
    pub(crate) fn create_project(
        self: &Arc<Self>,
        id: &ConversationId,
        call: &str,
        question: Question,
        proposal: Proposal,
    ) {
        let label = format!("Setting up {}", proposal.args.name);
        let activity = self.announce(label, ActivityKind::Background, false);
        let (id, call) = (id.clone(), call.to_string());
        self.spawn(Box::new(move |service| {
            let outcome = match service.set_up_project(&id, &call, &question, proposal) {
                Ok(()) => ActivityOutcome::Succeeded,
                Err(problem) => {
                    service.complete(&id, &call, problem.clone(), true);
                    ActivityOutcome::Failed { message: problem }
                }
            };
            service.emit(Event::ActivityFinished {
                id: activity,
                outcome,
            });
        }));
    }

    /// Save the configuration, record the decision, and scaffold or end the
    /// interview. Fails, saying why, only when the configuration could not
    /// be saved: then nothing was set up, and the interview goes on.
    fn set_up_project(
        self: &Arc<Self>,
        id: &ConversationId,
        call: &str,
        question: &Question,
        proposal: Proposal,
    ) -> Result<(), String> {
        let scaffolds = proposal.scaffolds();
        let mut record = CreationRecord::started(proposal.mode, &proposal.args.name, id, call);
        // The interview's turns so far count toward setting up.
        let interview = polywright_core::spend::CallFor::Conversation(id.clone());
        record.turns = self.calls_of(&interview);
        record.panels_request = Some(starting_request(&proposal.args));
        record.workflow = workflow_words(&proposal.args, &proposal.left_out);
        record.accepted = Some(accepted_work(&proposal.args, &proposal.left_out));
        record.jobs_first = self.jobs_first();
        record.live_view = Some(proposal.args.live_view.trim().to_string())
            .filter(|view| scaffolds && !view.is_empty());
        self.begin_record(record);
        let args = proposal.args;
        let manifest = ProjectManifest {
            schema: MANIFEST_SCHEMA,
            name: args.name.clone(),
            description: args.description.clone(),
            kind: Some(args.kind.clone()),
            tools: args.tools.clone(),
            preferences: Preferences {
                autonomy: args.autonomy,
                categories: BTreeMap::new(),
            },
            panel_storage: None,
            root_prefix: None,
            agent_prefix: None,
        };
        self.progress(CreationStep::SaveConfig, StepState::Running, None);
        // A new project's kinds get their folders; an existing project's
        // are where its files already are.
        let folders = proposal.mode == CreatorMode::NewProject;
        if let Err(error) = self
            .init_state(&manifest)
            .and_then(|()| self.store.save_manifest(&manifest))
            .and_then(|()| self.save_kinds(&args.kinds, folders))
        {
            let failed = StepState::Failed(SAVE_FAILED.to_string());
            self.progress(CreationStep::SaveConfig, failed, Some(error.to_string()));
            return Err(format!("Could not create {MARKER_DIR}/: {error}"));
        }
        self.progress(CreationStep::SaveConfig, StepState::Done, None);
        // The project has its folder now: its map is kept with it.
        let mapped = self.state().project_map.clone();
        if let Some(map) = mapped {
            self.keep_project_map(map);
        }
        let tools = args.tools.join(", ");
        let choice = format!("{}: {} ({tools})", args.name, args.kind);
        self.decided(id, question, &choice, DecisionStatus::Accepted);
        let proposal = Proposal { args, ..proposal };
        // The model is designed and reviewed before anything is made from
        // it ([`crate::model_design`]).
        if self.designs_models() {
            self.design_model(crate::model_design::PendingModel {
                conversation: id.clone(),
                call: call.to_string(),
                proposal,
            });
            return Ok(());
        }
        self.after_model(id, call, proposal);
        Ok(())
    }

    /// The project's model is in (the proposal's kinds, or the model
    /// designer's once approved): design its agents, scaffold it and plan
    /// its panels, or end the interview.
    pub(crate) fn after_model(
        self: &Arc<Self>,
        id: &ConversationId,
        call: &str,
        proposal: Proposal,
    ) {
        let scaffolds = proposal.scaffolds();
        let scouting = crate::limit_scout::Scouting::design(&proposal.args.kinds);
        self.scout_limits(id, scouting);
        let args = proposal.args;
        // Set up through its jobs, the panels wait for the jobs; otherwise
        // their designer starts once the scaffold lands.
        if self.jobs_first() {
            self.announce_setup_steps();
        } else {
            self.state().starting_panels = Some(starting_request(&args));
        }
        self.refresh_setup();
        // The kinds are in: the agents are designed while the project is
        // scaffolded and its panels are planned. (The scaffolder itself
        // waits for the model: it is told the kinds' folders to keep out
        // of, and its landing holds it to them.) Set up through its jobs,
        // the jobs are worked out in the Project Agent's conversation once
        // the interview ends: at once with nothing to scaffold, else once
        // the scaffold is in, since a job's commands come from the
        // project's own files, which the scaffold writes (issue #308).
        self.start_agents(id, call, &args.agents);
        if !scaffolds {
            self.progress(CreationStep::Scaffold, StepState::Skipped, None);
            let notice = crate::setup_agents::saved_notice(&args.name);
            let notice = (notice, NoticeTone::Success);
            return self.close_interview(id, call, SET_UP.to_string(), false, notice);
        }
        self.progress(CreationStep::Scaffold, StepState::Running, None);
        let problem = match self.dispatch_problem(SCAFFOLDER) {
            Some(problem) => problem,
            None => {
                let scaffold = DispatchArgs {
                    copy: Vec::new(),
                    repairing: None,
                    specialist: SCAFFOLDER.to_string(),
                    title: format!("Set up {}", args.name),
                    task: args.starting_setup,
                    constraints: self.scaffold_constraints(),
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
                };
                match self.begin_task(id, call, scaffold, Some(args.name.clone())) {
                    Ok(_) => return,
                    Err(problem) => problem,
                }
            }
        };
        let failed = StepState::Failed(SCAFFOLD_NOT_STARTED.to_string());
        self.progress(CreationStep::Scaffold, failed, Some(problem.clone()));
        let notice = format!(
            "{}'s starting setup couldn't be created because project setup could not start. \
             Ask the Project Agent to set it up when you're ready. {STILL_SETTING_UP}",
            args.name
        );
        let result = format!(
            "The project is set up ({MARKER_DIR}/), but project setup could not start: {problem}"
        );
        let notice = (notice, NoticeTone::Warning);
        self.close_interview(id, call, result, true, notice);
    }

    /// End the interview without a scaffolder task: give the proposal call
    /// its `result`, then open the Project Agent's conversation with
    /// `notice`, which starts generating the workspace.
    pub(crate) fn close_interview(
        self: &Arc<Self>,
        creator: &ConversationId,
        call: &str,
        result: String,
        is_error: bool,
        notice: (String, NoticeTone),
    ) {
        let (fresh, next) = {
            let mut state = self.state();
            self.complete_locked(&mut state, creator, call, result, is_error);
            let fresh = self.end_creator(&mut state, creator, notice);
            let next = self.decide(&mut state, &fresh);
            (fresh, next)
        };
        self.resume(&fresh, next);
        self.start_designer(&fresh);
        self.advance_setup();
    }

    /// The scaffolder finished with `status`, and its changes landed or not
    /// (`landed`, for a scaffolder that succeeded): report the Scaffold
    /// step, and end the interview. Returns the Project Agent's
    /// conversation.
    pub(crate) fn scaffolded(
        &self,
        state: &mut State,
        creator: &ConversationId,
        name: &str,
        status: &TaskStatus,
        landed: Option<Result<(), String>>,
    ) -> ConversationId {
        let notice = match landed {
            Some(Ok(())) => {
                self.progress(CreationStep::Scaffold, StepState::Done, None);
                let notice =
                    format!("{name}'s starting setup is in your project. {STILL_SETTING_UP}");
                (notice, NoticeTone::Success)
            }
            Some(Err(reason)) => {
                let waiting = format!("{SCAFFOLD_WAITING}{reason}");
                self.progress(CreationStep::Scaffold, StepState::Done, Some(waiting));
                let reason = reason.trim_end_matches('.');
                let notice = format!(
                    "{name}'s starting setup hasn't fully landed yet: {reason}. Its card shows \
                     what is left. {STILL_SETTING_UP}"
                );
                (notice, NoticeTone::Warning)
            }
            None => {
                let label = context::status_label(status);
                self.progress(
                    CreationStep::Scaffold,
                    StepState::Failed(SCAFFOLD_FAILED.to_string()),
                    Some(label.clone()),
                );
                let notice = format!("{name}'s project setup task {label}. {STILL_SETTING_UP}");
                (notice, NoticeTone::Warning)
            }
        };
        self.end_creator(state, creator, notice)
    }

    /// The scaffolder (for a running creator task) is doing `detail` now.
    pub(crate) fn scaffold_detail(&self, detail: &str) {
        let detail = Some(detail.to_string());
        self.progress(CreationStep::Scaffold, StepState::Running, detail);
    }

    /// End the interview: carry over anything the user sent meanwhile, and
    /// open the Project Agent's conversation, which goes on with `notice`,
    /// in its tone, and generates the workspace: a new project's with the
    /// panel designer, otherwise on a turn of its own. It is the one the
    /// user had beside the interview when that is free to carry on
    /// ([`Service::take_beside`]), so what they said there stays with what
    /// follows; otherwise a fresh one. Returns its id.
    pub(crate) fn end_creator(
        &self,
        state: &mut State,
        creator: &ConversationId,
        (notice, tone): (String, NoticeTone),
    ) -> ConversationId {
        let interview = conversation(state, creator);
        interview.resume = false;
        let carried = std::mem::take(&mut interview.queue);
        let (id, mut fresh) = self.take_beside(state, creator).unwrap_or_else(|| {
            let id = ConversationId::generate();
            let fresh = self.fresh(&id, ConversationKind::ProjectAgent);
            (id, fresh)
        });
        self.record(
            &id,
            &mut fresh,
            TranscriptRecord::Message {
                message: new_message(Role::System, MessageContent::Notice { text: notice, tone }),
            },
        );
        // Only the user's own words show as theirs: what PolyWright wrote
        // for the model (the explorer's map) is carried, never shown.
        for text in carried.iter().filter(|queued| queued.user) {
            let content = MessageContent::Text {
                text: text.text.clone(),
            };
            self.record(
                &id,
                &mut fresh,
                TranscriptRecord::Message {
                    message: new_message(Role::User, content),
                },
            );
        }
        fresh.queue = carried;
        let jobs_first = self
            .creation_record()
            .is_some_and(|record| record.jobs_first);
        // Set up through its jobs, the designer waits for them; otherwise it
        // starts with the request the proposal left, or says there is none.
        let designer = match (jobs_first, state.starting_panels.take()) {
            (true, _) => Designer::Held,
            (false, Some(request)) => Designer::Waiting(request),
            (false, None) => Designer::Ended(NO_PANELS_MADE.to_string()),
        };
        fresh.generation = Some(Generation { designer });
        state.conversations.insert(id.clone(), fresh);
        state.current = Some(id.clone());
        self.opened(state, &id);
        self.planning_ended(state);
        self.change_record(&mut |record| record.agent = Some(id.clone()));
        id
    }
}

/// What the scaffolder is told it must never do, before the folders.
pub(crate) const KIND_FOLDERS: &str = "Never write inside these folders: they belong to the \
    project's kinds of items, which only its agents and panels fill, never the starting setup:";

impl Service {
    /// What the scaffolder must not do: write inside a kind's folder
    /// ([`KIND_FOLDERS`]); nothing when the project has no such folder.
    pub(crate) fn scaffold_constraints(&self) -> Vec<String> {
        let folders = self.kind_folders();
        match folders.is_empty() {
            true => Vec::new(),
            false => vec![format!("{KIND_FOLDERS} {}.", folders.join(", "))],
        }
    }
}

/// The confirmation question for a proposal: a one-way door, saying in plain
/// words what accepting it does, with `lines` about its kinds, workflow and
/// agents ([`Service::proposal_lines`]).
pub(crate) fn project_question(proposal: &Proposal, lines: &str) -> Question {
    let args = &proposal.args;
    let tools = args.tools.join(", ");
    let (title, effect, accept) = match proposal.mode {
        CreatorMode::NewProject => (
            "Create",
            "This saves the project's configuration in its folder, and starts setting it up.",
            "Create it",
        ),
        CreatorMode::ExistingProject => ("Set up", EXISTING_EFFECT, "Set it up"),
    };
    let consulted = args.autonomy.map_or(String::new(), |level| {
        let level = match level {
            AutonomyLevel::GuideMe => "Guide me",
            AutonomyLevel::Balanced => "Balanced",
            AutonomyLevel::Autonomous => "Autonomous",
        };
        format!("\nHow much I check with you: {level}, as your settings say. Choose \"Change something\" to pick another.")
    });
    let agents = match args.agents.is_empty() {
        true => "",
        false => AGENTS_EFFECT,
    };
    Question {
        id: QuestionId::generate(),
        prompt: format!(
            "{title} \"{}\"?\n\n{}\n\nKind: {}\nTools: {tools}\nWhy: {}{consulted}{lines}\n\n\
             {effect}{agents}",
            args.name, args.description, args.kind, args.rationale
        ),
        options: vec![
            QuestionOption {
                label: accept.to_string(),
                description: "Set the project up as proposed.".to_string(),
            },
            QuestionOption {
                label: "Change something".to_string(),
                description: "Tell the Project Creator what to change first.".to_string(),
            },
        ],
        recommended: None,
        allow_free_text: true,
        long_answer: false,
        door: Door::OneWay,
        category: DecisionCategory::Architecture,
        impact: Impact::High,
    }
}

/// What accepting a proposal with agents does besides.
pub(crate) const AGENTS_EFFECT: &str = " Each of its agents is designed for it, and saved as \
    your preferences say, asking you first when it can change files.";

/// What setting up an existing project does.
pub(crate) const EXISTING_EFFECT: &str = "This saves PolyWright's configuration with your \
    project, so its panels and preferences travel with it, and has the panel designer make its starting panels. Nothing else in your project's own files changes.";
