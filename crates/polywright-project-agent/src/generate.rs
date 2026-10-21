//! Workspace generation: the starting panels of a project the Project
//! Creator just set up.
//!
//! For a new project, the panel designer makes them, as one task in two runs
//! ([`crate::pipeline`]). Its planner starts as soon as the scaffolder has a
//! plan, while the scaffolder builds, with the proposal the user accepted
//! and the scaffolder's plan; with nothing to scaffold, when the interview
//! ends. Its builder starts once the scaffold has landed, and each panel
//! lands as soon as it is built. Its [`CreationStep::Panels`] reads
//! "Planning panels", then "4 panels planned", then "Building panels · 2 of
//! 4 left" while its builders run in parallel, then "Checking". Its task
//! lands like every task ([`crate::land`]).
//!
//! The fresh Project Agent conversation never waits for it: like every
//! task's, the designer's progress is on the setup progress, the toolbar's
//! activity and the panels popping in, and the user's messages are answered
//! at once meanwhile. When it ends, a card says what was added
//! ([`added_card`]), with no model turn, like a finished task's.
//!
//! When the designer cannot run (Leviath is not ready, say), fails or makes
//! no panels, and for a codebase that already exists (whose set-up promised
//! to change nothing in it), the Project Agent makes the panels itself, on
//! a turn of their own: the conversation is given [`GENERATE`] as a turn's
//! input once nothing the user sent waits for an answer, and without a
//! message in the transcript, since it is PolyWright asking, not the user.
//! Panels it proposes during that one turn are accepted at once; from the
//! next turn on, panels wait for the user again unless they chose
//! Autonomous.
//!
//! Either way, once the designer's panels are in, or that turn ends however
//! it ends, the Panels step is reported and then [`Event::CreationFinished`],
//! so the project always opens.

use std::collections::BTreeMap;
use std::sync::Arc;

use polywright_backend::tools::{DispatchArgs, ProposeProjectArgs, ProposedAgent};
use polywright_backend::{ReasonerError, TaskEvent};
use polywright_core::conversation::{MessageContent, NoticeTone, Role};
use polywright_core::panel::PanelStorage;
use polywright_core::task::{TaskRecord, TaskStatus};
use polywright_core::worker::{CreationStep, Event, StepState};
use polywright_core::{ConversationId, TaskId};

use crate::context;
use crate::conversation::Conversation;
use crate::land::landing_outcome;
use crate::panels::{Gathered, PANEL_DESIGNER, join};
use crate::service::Service;
use crate::tasks::Launch;
use crate::turn::{End, conversation};

/// What the Project Agent is asked on the turn in which it makes a new
/// project's panels itself.
pub(crate) const GENERATE: &str = "PolyWright has just set this project up with the user, and \
    its workspace has no panels yet. Propose 2-4 starting panels that fit this project, each with \
    propose_panel: the panels the user will actually reach for while doing this project's work, \
    chosen by what the project is (it may be any kind of work, not only code), such as where its \
    work items stand, what is scheduled, the files it keeps, its roadmap or how it fits \
    together, reading the project's own files through file sources, and starting from a recipe \
    where one fits. Read the project first if you need to. The user approved the project, so \
    these panels are added to the workspace straight away. Don't ask the user anything or \
    dispatch specialists for this. When the panels are in, say in a sentence or two what you \
    added and what the user might do next.";

/// The panel designer's task at creation.
pub(crate) const DESIGN_TASK: &str = "Design and build the starting panels for this new \
    project: the panels the user will reach for while doing its work, chosen by what the project \
    is. Each workflow stage that makes or changes one of its kinds gets an editor of those \
    items, which starts the agent that makes them; the rest show where its work stands, what is \
    scheduled, the files it keeps or how it fits together, from the docs and data files you \
    write for them. Buttons run the project's own declared commands.";

/// What follows [`GENERATE`] for a project that keeps kinds of its own,
/// before its kinds, agents and workflow.
pub(crate) const GENERATE_KINDS: &str = "This project keeps kinds of items of its own, listed \
    below with its agents and its workflow. Make its panels editors of those kinds, one per \
    workflow stage that makes or changes one, starting from the item-board, item-editor or \
    timeline recipe, each with an items source of its kind and a dispatch sink to the agent \
    that makes them, rather than viewers of files about them.";

/// The panel designer task's title at creation.
pub(crate) const DESIGN_TITLE: &str = "Design the starting panels";

/// How the panel designer's `request` starts at creation.
pub(crate) const STARTING_REQUEST: &str = "The starting panels for this new project.";

/// The Panels step while the designer surveys and plans.
pub(crate) const PLANNING: &str = "Planning panels";

/// The Panels step while the designer checks its builders' work.
pub(crate) const CHECKING: &str = "Checking";

/// The stages in which the panel builder checks its builders' work.
const CHECKING_STAGES: [&str; 2] = ["check", "summary"];

/// Why the designer did not start, when it is not in the catalog.
pub(crate) const NO_DESIGNER: &str = "There is no panel designer in this build.";

/// How the card that says which panels were added ends.
pub(crate) const ASK_ANY_TIME: &str = "Ask for any other panel any time.";

/// How the Panels step's detail starts when the designer's panels did not
/// all land.
pub(crate) const PANELS_WAITING: &str = "Some panels haven't landed yet: ";

/// The Panels step's failure when the model could not be used.
pub(crate) const NEEDS_MODEL: &str =
    "Connect a model so the Project Agent can make the starting panels.";

/// The Panels step's failure when the model call failed otherwise.
pub(crate) const GENERATION_FAILED: &str =
    "The Project Agent couldn't make the starting panels. You can ask it for some any time.";

/// The Panels step's failure when the user stopped the turn first.
pub(crate) const PANELS_STOPPED: &str =
    "Stopped before any panels were made. You can ask the Project Agent for some any time.";

/// The Panels step's failure when the turn ended without a panel.
pub(crate) const NO_PANELS: &str =
    "The Project Agent didn't add any panels. You can ask it for some any time.";

/// A conversation's workspace generation.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Generation {
    /// Whether its turn has started.
    pub(crate) running: bool,
    /// The ids of the panels it has added so far, in order.
    pub(crate) panels: Vec<String>,
    /// The panel designer's part in it.
    pub(crate) designer: Designer,
}

impl Generation {
    /// Whether the panel designer is still to start, or working: it, not
    /// the Project Agent, makes the panels.
    pub(crate) fn designing(&self) -> bool {
        self.designer != Designer::Off
    }
}

/// Where the panel designer stands in a generation.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) enum Designer {
    /// It has no part: the Project Agent's turn makes the panels.
    #[default]
    Off,
    /// It is to start, with this request.
    Waiting(String),
    /// Its task is running.
    Working(Progress),
}

/// What starting a generation's panel designer comes to.
enum Next {
    /// Start it, with this request.
    Launch(String),
    /// Its planner started early: let it build.
    Release(TaskId),
    /// Nothing: it has no part, or is done.
    Nothing,
}

/// What the panel designer's task has done so far.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Progress {
    /// The panels written into its workspace, as their id and title.
    pub(crate) added: Vec<(String, String)>,
}

/// What the Panels step says while `left` of `planned` panels are still
/// being built: "Building panels · 2 of 4 left".
pub(crate) fn countdown(left: usize, planned: usize) -> String {
    format!("Building panels · {left} of {planned} left")
}

/// What the Panels step says once `count` panels are planned: "4 panels
/// planned".
pub(crate) fn planned_label(count: usize) -> String {
    format!("{} planned", panels_label(count))
}

impl Service {
    /// The instruction for `conversation`'s next turn when that turn is its
    /// workspace generation, which is now running; `None` otherwise, and
    /// always while the panel designer makes the panels.
    pub(crate) fn start_generation(
        &self,
        conversation: &mut Conversation,
        starting: &BTreeMap<String, ProposedAgent>,
    ) -> Option<String> {
        let generation = conversation
            .generation
            .as_mut()
            .filter(|generation| !generation.running && !generation.designing())?;
        generation.running = true;
        self.progress(CreationStep::Panels, StepState::Running, None);
        let own = self.store.load_kinds().unwrap_or_default();
        Some(match own.is_empty() {
            true => GENERATE.to_string(),
            false => format!(
                "{GENERATE}\n\n{GENERATE_KINDS}\n\nKinds:\n{}\n\nWorkflow:\n{}",
                self.kinds_input_with(starting),
                self.workflow_input()
            ),
        })
    }

    /// Whether the conversation `id` is running its workspace generation.
    pub(crate) fn generating(&self, id: &ConversationId) -> bool {
        conversation(&mut self.state(), id)
            .generation
            .as_ref()
            .is_some_and(|generation| generation.running)
    }

    /// Count the panel `view` as one of the generation's panels.
    pub(crate) fn generated_panel(&self, id: &ConversationId, view: &str) {
        let mut state = self.state();
        let generation = conversation(&mut state, id).generation.iter_mut();
        generation.for_each(|generation| {
            generation.panels.retain(|known| known != view);
            generation.panels.push(view.to_string());
        });
        drop(state);
        self.change_record(&mut |record| {
            record.panels.retain(|known| known != view);
            record.panels.push(view.to_string());
        });
    }

    /// Report how the generation in `id` ended, then that setting the project
    /// up is over.
    pub(crate) fn finish_generation(
        &self,
        id: &ConversationId,
        state: StepState,
        detail: Option<String>,
    ) {
        self.progress(CreationStep::Panels, state, detail);
        self.change_record(&mut |record| record.finished = true);
        self.emit(Event::CreationFinished {
            conversation: id.clone(),
        });
    }

    /// Start the panel designer for the conversation `id`'s generation,
    /// when it waits to; when its planner started early, while the
    /// scaffolder built, let it build now. When it cannot start, the
    /// Project Agent's turn makes the panels instead.
    pub(crate) fn start_designer(self: &Arc<Self>, id: &ConversationId) {
        let next = {
            let mut state = self.state();
            let starting = state.starting_task.clone();
            let Some(generation) = conversation(&mut state, id).generation.as_mut() else {
                return;
            };
            match &generation.designer {
                Designer::Waiting(request) => {
                    let request = request.clone();
                    generation.designer = Designer::Working(Progress::default());
                    Next::Launch(request)
                }
                Designer::Working(_) => starting.map_or(Next::Nothing, Next::Release),
                Designer::Off => Next::Nothing,
            }
        };
        match next {
            Next::Launch(request) => {
                if let Err(problem) = self.launch_designer(id, request) {
                    tracing::info!(%problem, "the panel designer could not start");
                    self.fall_back(id);
                }
            }
            Next::Release(task) => self.release_panels(&task),
            Next::Nothing => {}
        }
    }

    /// The scaffolder `task` of a new project is now at `status`: once it
    /// has moved past its plan, start the panel designer's planner on the
    /// proposal and that plan, while it builds.
    pub(crate) fn scaffold_moved_on(self: &Arc<Self>, task: &TaskId, status: &TaskStatus) {
        let TaskStatus::Running { stage: Some(stage) } = status else {
            return;
        };
        let start = {
            let mut state = self.state();
            let scaffolder = state.tasks.get(task).filter(|live| live.scaffolds());
            let found = scaffolder.and_then(|live| {
                let creator = live
                    .caller
                    .as_ref()
                    .map(|caller| caller.conversation.clone());
                creator.zip(Some(live.record.run_id.clone()))
            });
            match found.filter(|_| stage != "plan") {
                Some(found) => state.starting_panels.take().map(|request| (found, request)),
                None => None,
            }
        };
        let Some(((creator, run), request)) = start else {
            return;
        };
        self.spawn(Box::new(move |service| {
            let request = service.with_scaffold_plan(request, run);
            if let Err(problem) = service.launch_designer(&creator, request) {
                tracing::info!(%problem, "the panel designer could not start early");
            }
        }));
    }

    /// Dispatch the panel designer in the conversation `id`, with no call
    /// waiting for it, once it can run.
    fn launch_designer(
        self: &Arc<Self>,
        id: &ConversationId,
        request: String,
    ) -> Result<(), String> {
        let definition = self.catalog.specialist(PANEL_DESIGNER).cloned();
        let definition = definition.ok_or_else(|| NO_DESIGNER.to_string())?;
        if let Some(problem) = self.run_problem() {
            return Err(problem);
        }
        let detail = Some(PLANNING.to_string());
        self.progress(CreationStep::Panels, StepState::Running, detail);
        let project = context::project_block(self.manifest().as_ref(), &self.project.name);
        self.launch(Launch {
            args: DispatchArgs {
                specialist: PANEL_DESIGNER.to_string(),
                title: DESIGN_TITLE.to_string(),
                task: DESIGN_TASK.to_string(),
                constraints: Vec::new(),
                acceptance: Vec::new(),
                live_view: false,
                items: Vec::new(),
                target: None,
                new_panels: Vec::new(),
            },
            definition,
            conversation: id.clone(),
            caller: None,
            scout: None,
            context: vec![
                ("project".to_string(), project),
                ("request".to_string(), request),
            ],
            allow: Vec::new(),
            filing: false,
            resolving: None,
        })
    }

    /// The designer will not make the panels: the generation's turn does.
    fn fall_back(self: &Arc<Self>, id: &ConversationId) {
        let next = {
            let mut state = self.state();
            let generation = conversation(&mut state, id).generation.iter_mut();
            generation.for_each(|generation| generation.designer = Designer::Off);
            self.decide(&mut state, id)
        };
        self.resume(id, next);
    }

    /// Show on the Panels step when the new project's panel designer task
    /// `task` checks its builders' work, after `event`.
    pub(crate) fn designer_progress(&self, task: &TaskId, event: &TaskEvent) {
        let TaskEvent::Status {
            status: TaskStatus::Running { stage: Some(stage) },
            ..
        } = event
        else {
            return;
        };
        let checking = CHECKING_STAGES.contains(&stage.as_str())
            && self.state().starting_task.as_ref() == Some(task)
            && self.building(task);
        if checking {
            let detail = Some(CHECKING.to_string());
            self.progress(CreationStep::Panels, StepState::Running, detail);
        }
    }

    /// Note which panels a generation's designer task wrote.
    pub(crate) fn designer_gathered(&self, record: &TaskRecord, gathered: &Gathered) {
        let mut state = self.state();
        if let Some((_, progress)) = working(&mut state.conversations, record) {
            progress.added = gathered.added.clone();
        }
    }

    /// A generation's designer task ended, its panels landed: post a card
    /// that says what was added, with no model turn, and finish setting
    /// up; when it made none, have the Project Agent make them. One that
    /// ended before the Project Agent's conversation opened leaves the
    /// panels to that conversation.
    pub(crate) fn designer_finished(self: &Arc<Self>, record: &TaskRecord) {
        let found = {
            let mut state = self.state();
            if state.starting_task.as_ref() == Some(&record.id) {
                state.starting_task = None;
            }
            working(&mut state.conversations, record)
                .map(|(id, progress)| (id, std::mem::take(&mut progress.added)))
        };
        let Some((id, added)) = found else {
            return;
        };
        if added.is_empty() {
            return self.fall_back(&id);
        }
        let waiting = landing_outcome(record).err();
        let ids: Vec<String> = added.iter().map(|(id, _)| id.clone()).collect();
        if waiting.is_none() {
            self.load_workspace();
            self.change_record(&mut |record| record.panels.clone_from(&ids));
        }
        let titles: Vec<&str> = added.iter().map(|(_, title)| title.as_str()).collect();
        let text = added_card(&titles, waiting.as_deref());
        let (tone, detail) = match &waiting {
            None => (NoticeTone::Success, panels_label(ids.len())),
            Some(reason) => (NoticeTone::Warning, format!("{PANELS_WAITING}{reason}")),
        };
        {
            let mut state = self.state();
            let conversation = conversation(&mut state, &id);
            conversation.generation = None;
            let card = MessageContent::Notice { text, tone };
            self.post(&id, conversation, Role::System, card);
        }
        self.finish_generation(&id, StepState::Done, Some(detail));
    }
}

/// The conversation whose generation the panel designer task `record` is
/// working for, and its progress.
fn working<'a>(
    conversations: &'a mut BTreeMap<ConversationId, Conversation>,
    record: &TaskRecord,
) -> Option<(ConversationId, &'a mut Progress)> {
    if record.specialist != PANEL_DESIGNER {
        return None;
    }
    let id = record.conversation.clone()?;
    let generation = conversations.get_mut(&id)?.generation.as_mut()?;
    match &mut generation.designer {
        Designer::Working(progress) => Some((id, progress)),
        _ => None,
    }
}

/// `storage` as the panel designer's `storage` input says it.
pub(crate) fn storage_word(storage: PanelStorage) -> &'static str {
    match storage {
        PanelStorage::Committed => "committed",
        PanelStorage::Local => "local",
    }
}

/// What the panel designer is asked for a new project: its starting panels,
/// and the proposal the user accepted, which says what the project will be
/// before its files do.
pub(crate) fn starting_request(args: &ProposeProjectArgs) -> String {
    let mut request = format!(
        "{STARTING_REQUEST}\n\nThe proposal the user accepted:\nName: {}\nDescription: {}\n\
         Kind: {}\nTools: {}\nWhy: {}",
        args.name,
        args.description,
        args.kind,
        args.tools.join(", "),
        args.rationale
    );
    if !args.starting_setup.trim().is_empty() {
        request.push_str(&format!("\nStarting setup: {}", args.starting_setup.trim()));
    }
    request
}

/// The card that says the panel designer added the panels titled
/// `titles` to a new project, which have not all landed for the reason
/// `waiting`, if any: "Added Overview, Pipeline and Calendar. Ask for any
/// other panel any time."
pub(crate) fn added_card(titles: &[&str], waiting: Option<&str>) -> String {
    let added = join(titles);
    match waiting {
        None => format!("Added {added}. {ASK_ANY_TIME}"),
        Some(reason) => format!(
            "Added {added}, but they haven't all landed in the project yet: {}. Its card shows \
             what is left.",
            reason.trim_end_matches('.')
        ),
    }
}

/// When `conversation`'s turn was its workspace generation, end it and say
/// how the Panels step ended, with its detail.
pub(crate) fn generation_outcome(
    conversation: &mut Conversation,
    end: &End,
) -> Option<(StepState, Option<String>)> {
    let generation = conversation
        .generation
        .take_if(|generation| generation.running)?;
    Some(match (generation.panels.len(), end) {
        (0, End::Failed(error)) => (
            StepState::Failed(failure(error).to_string()),
            Some(error.to_string()),
        ),
        (0, End::Cancelled) => (StepState::Failed(PANELS_STOPPED.to_string()), None),
        (0, _) => (StepState::Failed(NO_PANELS.to_string()), None),
        (count, _) => (StepState::Done, Some(panels_label(count))),
    })
}

/// Why the Panels step failed, in plain words, for a model error.
fn failure(error: &ReasonerError) -> &'static str {
    match error {
        ReasonerError::NoCredentials(_) | ReasonerError::Unauthorized(_) => NEEDS_MODEL,
        ReasonerError::RateLimited(_)
        | ReasonerError::Transport(_)
        | ReasonerError::Protocol(_) => GENERATION_FAILED,
    }
}

/// "1 panel", "3 panels".
pub(crate) fn panels_label(count: usize) -> String {
    match count {
        1 => "1 panel".to_string(),
        count => format!("{count} panels"),
    }
}

#[cfg(test)]
mod tests;
