//! The Project Creator: the interview that sets a project up, for a new
//! product or for a codebase that already exists.
//!
//! The creator runs the same loop as the Project Agent, with its own agent
//! definition for each [`CreatorMode`]. Its proposal is a one-way door, and
//! the question shows exactly what accepting it does: it saves the
//! project's configuration in `.polywright/`, makes the folder a git
//! repository when the question said so, and, for a new product with a
//! scaffold, dispatches the scaffolder. Each step is reported as
//! [`Event::CreationProgress`]. A scaffold that succeeds is applied at
//! once ([`crate::land`]), since the user accepted it with the project; one
//! that cannot be applied waits in Changes, and its step says why. Once the
//! scaffolder finishes (or at once, with nothing to scaffold) the interview
//! ends and a fresh Project Agent conversation opens on its workspace
//! generation ([`crate::generate`]), with a notice that says how setting up
//! went.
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
use polywright_core::decision::{DecisionCategory, DecisionStatus, Door, Impact, Preferences};
use polywright_core::manifest::{MANIFEST_SCHEMA, ProjectManifest};
use polywright_core::store::TranscriptRecord;
use polywright_core::task::TaskStatus;
use polywright_core::worker::{CreationStep, Event, StepState};
use polywright_core::{ActivityKind, ActivityOutcome, ConversationId, MARKER_DIR, QuestionId};

use crate::context;
use crate::conversation::{Conversation, Purpose, new_message};
use crate::generate::{Designer, Generation, Progress, starting_request};
use crate::service::{Service, State};
use crate::turn::conversation;

/// The specialist that sets a new project up.
pub(crate) const SCAFFOLDER: &str = "scaffolder";

/// What starts the existing-project creator's first turn: the model sees it,
/// the transcript does not show it.
pub(crate) const READ_FIRST: &str = "Set PolyWright up for the project in this folder. Read it \
    first, then tell me what you found.";

/// What the existing-project creator is told when it proposes a scaffold.
pub(crate) const NO_SCAFFOLD: &str = "This project already exists, so there is nothing to \
    scaffold: call propose_project again with scaffold left empty.";

/// The SaveConfig step's failure.
pub(crate) const SAVE_FAILED: &str = "Couldn't save the project's configuration.";

/// The VersionControl step's failure.
pub(crate) const GIT_FAILED: &str = "Couldn't make this folder a git repository. You can try \
    again from Settings.";

/// Why VersionControl was skipped for a folder that stopped being a
/// repository after the user accepted a proposal that did not mention git.
pub(crate) const GIT_NOT_AGREED: &str =
    "This folder isn't a git repository, and making it one wasn't part of what you accepted.";

/// The Scaffold step's failure when the scaffolder could not start.
pub(crate) const SCAFFOLD_NOT_STARTED: &str = "Couldn't start creating the project's first \
    files. You can ask the Project Agent to try again.";

/// How the Scaffold step's detail starts when the scaffold could not be
/// applied.
pub(crate) const SCAFFOLD_WAITING: &str = "The scaffold is waiting in Changes: ";

/// The Scaffold step's failure when the scaffolder finished without success.
pub(crate) const SCAFFOLD_FAILED: &str = "The project's first files weren't all created. Ask the \
    Project Agent what happened.";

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
    /// Whether the question said accepting makes the folder a git
    /// repository; only then may it.
    pub(crate) init_git: bool,
}

impl Proposal {
    /// Whether accepting runs the scaffolder.
    fn scaffolds(&self) -> bool {
        self.mode == CreatorMode::NewProject && !self.args.scaffold.trim().is_empty()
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
        let kind = conversation(&mut self.state(), id).kind;
        let proposal = match kind {
            ConversationKind::Creator(CreatorMode::ExistingProject) => {
                if !args.scaffold.trim().is_empty() {
                    return Err(NO_SCAFFOLD.to_string());
                }
                Proposal {
                    args,
                    mode: CreatorMode::ExistingProject,
                    init_git: !self.vcs.is_repo(),
                }
            }
            ConversationKind::Creator(CreatorMode::NewProject) | ConversationKind::ProjectAgent => {
                Proposal {
                    args,
                    mode: CreatorMode::NewProject,
                    init_git: true,
                }
            }
        };
        self.pose(
            id,
            call,
            project_question(&proposal),
            Purpose::Create(proposal),
        );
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

    /// Save the configuration, make the folder a git repository if the user
    /// agreed, record the decision, and scaffold or end the interview.
    /// Fails, saying why, only when the configuration could not be saved:
    /// then nothing was set up, and the interview goes on.
    fn set_up_project(
        self: &Arc<Self>,
        id: &ConversationId,
        call: &str,
        question: &Question,
        proposal: Proposal,
    ) -> Result<(), String> {
        let scaffolds = proposal.scaffolds();
        let args = proposal.args;
        let manifest = ProjectManifest {
            schema: MANIFEST_SCHEMA,
            name: args.name.clone(),
            description: args.description.clone(),
            kind: Some(args.kind.clone()),
            stack: args.stack.clone(),
            preferences: Preferences {
                autonomy: args.autonomy,
                categories: BTreeMap::new(),
            },
            panel_storage: None,
        };
        self.progress(CreationStep::SaveConfig, StepState::Running, None);
        if let Err(error) = self
            .init_state(&manifest)
            .and_then(|()| self.store.save_manifest(&manifest))
        {
            let failed = StepState::Failed(SAVE_FAILED.to_string());
            self.progress(CreationStep::SaveConfig, failed, Some(error.to_string()));
            return Err(format!("Could not create {MARKER_DIR}/: {error}"));
        }
        self.progress(CreationStep::SaveConfig, StepState::Done, None);
        if proposal.mode == CreatorMode::NewProject {
            self.state().starting_panels = Some(starting_request(&args));
        }
        self.version_control(proposal.init_git);
        self.refresh_setup();
        let stack = args.stack.join(", ");
        let choice = format!("{}: {} ({stack})", args.name, args.kind);
        self.decided(id, question, &choice, DecisionStatus::Accepted);
        if !scaffolds {
            self.progress(CreationStep::Scaffold, StepState::Skipped, None);
            let notice = format!(
                "{} is set up. Tell the Project Agent what to work on next.",
                args.name
            );
            let notice = (notice, NoticeTone::Success);
            self.close_interview(id, call, SET_UP.to_string(), false, notice);
            return Ok(());
        }
        self.progress(CreationStep::Scaffold, StepState::Running, None);
        let problem = match self.dispatch_problem(SCAFFOLDER) {
            Some(problem) => problem,
            None => {
                let scaffold = DispatchArgs {
                    specialist: SCAFFOLDER.to_string(),
                    title: format!("Scaffold {}", args.name),
                    task: args.scaffold,
                    constraints: Vec::new(),
                    acceptance: Vec::new(),
                };
                match self.begin_task(id, call, scaffold, Some(args.name.clone())) {
                    Ok(()) => return Ok(()),
                    Err(problem) => problem,
                }
            }
        };
        let failed = StepState::Failed(SCAFFOLD_NOT_STARTED.to_string());
        self.progress(CreationStep::Scaffold, failed, Some(problem.clone()));
        let notice = format!(
            "{} is set up, but its first files couldn't be created because the scaffolder could \
             not start. Ask the Project Agent to scaffold it when you're ready.",
            args.name
        );
        let result = format!(
            "The project is set up ({MARKER_DIR}/), but the scaffolder could not start: {problem}"
        );
        let notice = (notice, NoticeTone::Warning);
        self.close_interview(id, call, result, true, notice);
        Ok(())
    }

    /// The VersionControl step: make the folder a git repository when it is
    /// not one, only if `agreed`.
    fn version_control(&self, agreed: bool) {
        if self.vcs.is_repo() {
            return self.progress(CreationStep::VersionControl, StepState::Skipped, None);
        }
        if !agreed {
            let detail = Some(GIT_NOT_AGREED.to_string());
            return self.progress(CreationStep::VersionControl, StepState::Skipped, detail);
        }
        self.progress(CreationStep::VersionControl, StepState::Running, None);
        match self.vcs.init() {
            Ok(()) => self.progress(CreationStep::VersionControl, StepState::Done, None),
            Err(error) => self.progress(
                CreationStep::VersionControl,
                StepState::Failed(GIT_FAILED.to_string()),
                Some(error.to_string()),
            ),
        }
    }

    /// End the interview without a scaffolder task: give the proposal call
    /// its `result`, then open the Project Agent's conversation with
    /// `notice`, which starts generating the workspace.
    fn close_interview(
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
    }

    /// The scaffolder finished with `status`, and its changes were applied
    /// or not (`landed`, for a scaffolder that succeeded): report the
    /// Scaffold step, and end the interview. Returns the Project Agent's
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
                let notice = format!("{name} is set up. The scaffold is in your project.");
                (notice, NoticeTone::Success)
            }
            Some(Err(reason)) => {
                let waiting = format!("{SCAFFOLD_WAITING}{reason}");
                self.progress(CreationStep::Scaffold, StepState::Done, Some(waiting));
                let notice = format!(
                    "{name} is set up, but its scaffold is waiting in Changes: {reason}. Review \
                     it there and apply it when you're ready."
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
                let notice = format!(
                    "{name} is set up; the scaffolder {label}. Tell the Project Agent what to \
                     work on next."
                );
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
    /// open a fresh Project Agent conversation that starts with `notice`, in
    /// its tone, and generates the workspace: a new project's with the panel
    /// designer, otherwise on its first turn. Returns its id.
    pub(crate) fn end_creator(
        &self,
        state: &mut State,
        creator: &ConversationId,
        (notice, tone): (String, NoticeTone),
    ) -> ConversationId {
        let interview = conversation(state, creator);
        interview.resume = false;
        let carried = std::mem::take(&mut interview.queue);
        let id = ConversationId::generate();
        let mut fresh = self.fresh(&id, ConversationKind::ProjectAgent);
        self.record(
            &id,
            &mut fresh,
            TranscriptRecord::Message {
                message: new_message(Role::System, MessageContent::Notice { text: notice, tone }),
            },
        );
        for text in &carried {
            let content = MessageContent::Text { text: text.clone() };
            self.record(
                &id,
                &mut fresh,
                TranscriptRecord::Message {
                    message: new_message(Role::User, content),
                },
            );
        }
        fresh.queue = carried;
        let designer = match self.rehome_designer(state, &id, &mut fresh) {
            true => Designer::Working(Progress::default()),
            false => state
                .starting_panels
                .take()
                .map_or(Designer::Off, Designer::Waiting),
        };
        fresh.generation = Some(Generation {
            designer,
            ..Generation::default()
        });
        state.conversations.insert(id.clone(), fresh);
        state.current = Some(id.clone());
        self.opened(state, &id);
        id
    }
}

impl Service {
    /// Move the new project's panel designer task, when its planner started
    /// while the scaffolder built and it is still going, to the Project
    /// Agent's conversation `id` (`fresh`), whose generation it now makes;
    /// its card shows there. Says whether there was one.
    fn rehome_designer(
        &self,
        state: &mut State,
        id: &ConversationId,
        fresh: &mut Conversation,
    ) -> bool {
        let task = state.starting_task.clone();
        let Some(live) = task.and_then(|task| state.tasks.get_mut(&task)) else {
            return false;
        };
        live.record.conversation = Some(id.clone());
        let record = live.record.clone();
        self.save_task(&record);
        self.emit(Event::TaskUpdated(Box::new(record.clone())));
        let started = MessageContent::TaskStarted {
            task: record.id,
            specialist: record.specialist,
            title: record.title,
        };
        self.record(
            id,
            fresh,
            TranscriptRecord::Message {
                message: new_message(Role::System, started),
            },
        );
        true
    }
}

/// The confirmation question for a proposal: a one-way door, saying in plain
/// words what accepting it does.
pub(crate) fn project_question(proposal: &Proposal) -> Question {
    let args = &proposal.args;
    let stack = args.stack.join(", ");
    let (title, effect, accept) = match proposal.mode {
        CreatorMode::NewProject => (
            "Create",
            "This saves the project's configuration with the code, makes this folder a git \
             repository if it isn't one, and starts setting it up."
                .to_string(),
            "Create it",
        ),
        CreatorMode::ExistingProject => ("Set up", existing_effect(proposal.init_git), "Set it up"),
    };
    Question {
        id: QuestionId::generate(),
        prompt: format!(
            "{title} \"{}\"?\n\n{}\n\nKind: {}\nStack: {stack}\nWhy: {}\n\n{effect}",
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
        door: Door::OneWay,
        category: DecisionCategory::Architecture,
        impact: Impact::High,
    }
}

/// What setting up an existing project does, mentioning git only when the
/// folder is not a repository yet.
fn existing_effect(init_git: bool) -> String {
    let git = if init_git {
        " and makes this folder a git repository, with what is here now as its first commit, so \
         every change a specialist makes can be reviewed and undone"
    } else {
        ", so its panels and preferences travel with it"
    };
    format!(
        "This saves PolyWright's configuration with your code{git}. Nothing else in your project changes."
    )
}
