//! Workspace generation: the starting panels of a project the Project
//! Creator just set up.
//!
//! For a new project, the panel designer makes them. When the interview
//! ends, the service dispatches it directly, with the proposal the user
//! accepted, and the fresh Project Agent conversation waits for it: its
//! [`CreationStep::Panels`] reads "Designing panels", then "Building 3
//! panels" while its builders run in parallel, then "Checking". Its task is
//! applied at once, as the first scaffold is ([`crate::land`]), because the
//! user accepted the project its panels are part of. The Project Agent's
//! first turn then says what was added ([`summarize`]).
//!
//! When the designer cannot run (Leviath is not ready, say), fails or makes
//! no panels, and for a codebase that already exists (whose set-up promised
//! to change nothing in it), the Project Agent makes the panels itself on
//! its first turn: the fresh conversation is given [`GENERATE`] as its first
//! input, ahead of anything the user sent while the project was being set
//! up, and without a message in the transcript, since it is PolyWright
//! asking, not the user. Views it proposes during that one turn are accepted
//! at once; from the next turn on, views wait for the user again unless they
//! chose Autonomous.
//!
//! Either way, when the first turn ends, however it ends, the Panels step is
//! reported and then [`Event::CreationFinished`], so the project always
//! opens.

use std::collections::BTreeMap;
use std::sync::Arc;

use polywright_backend::tools::{DispatchArgs, PANEL_BUILDER_STAGE, ProposeProjectArgs};
use polywright_backend::{ReasonerError, TaskEvent};
use polywright_core::panel::PanelStorage;
use polywright_core::task::{TaskRecord, TaskStatus};
use polywright_core::worker::{CreationStep, Event, StepState};
use polywright_core::{ConversationId, TaskId};

use crate::context;
use crate::conversation::Conversation;
use crate::land::STARTING_PANELS;
use crate::panels::{Gathered, PANEL_DESIGNER, join};
use crate::service::{Service, State};
use crate::tasks::Launch;
use crate::turn::{End, conversation};

/// What the Project Agent is asked on its first turn in a new project.
pub(crate) const GENERATE: &str = "PolyWright has just set this project up with the user, and \
    its workspace has no panels yet. Propose 2-4 starting panels that fit this project, each with \
    propose_view: the views the user will actually reach for while building this product, such as \
    its roadmap, its architecture, its open questions or how its tests stand, filled in with what \
    you know about it. Read the project first if you need to. The user approved the project, so \
    these panels are added to the workspace straight away. Don't ask the user anything or \
    dispatch specialists for this. When the panels are in, say in a sentence or two what you \
    added and what the user might do next.";

/// The panel designer's task at creation.
pub(crate) const DESIGN_TASK: &str = "Design and build the starting panels for this new \
    project: the views the user will reach for while building it, such as its architecture, its \
    roadmap and its next steps, each bound to the docs and data files you write for it.";

/// The panel designer task's title at creation.
pub(crate) const DESIGN_TITLE: &str = "Design the starting panels";

/// How the panel designer's `request` starts at creation.
pub(crate) const STARTING_REQUEST: &str = "The starting panels for this new project.";

/// Where the panel designer's panels are kept.
// The user's panel storage setting (contract 16.4) chooses, once it exists.
pub(crate) const PANEL_STORAGE: PanelStorage = PanelStorage::Committed;

/// The Panels step while the designer surveys and plans.
pub(crate) const DESIGNING: &str = "Designing panels";

/// The Panels step while the designer's builders start.
pub(crate) const BUILDING: &str = "Building the panels";

/// The Panels step while the designer checks its builders' work.
pub(crate) const CHECKING: &str = "Checking";

/// Why the designer did not start, when it is not in the catalog.
pub(crate) const NO_DESIGNER: &str = "There is no panel designer in this build.";

/// How the Panels step's detail starts when the designer's panels could
/// not be applied.
pub(crate) const PANELS_WAITING: &str = "The panels are waiting in Changes: ";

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
    /// Whether the panel designer is still to start, or working: its
    /// conversation waits for it.
    pub(crate) fn designing(&self) -> bool {
        matches!(self.designer, Designer::Waiting(_) | Designer::Working(_))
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
    /// It added the panels with these titles. `waiting` says why they are
    /// in Changes rather than in the project, when they could not be
    /// applied.
    Built {
        /// The panels' titles, in order.
        titles: Vec<String>,
        /// Why they wait in Changes.
        waiting: Option<String>,
    },
}

/// What the panel designer's task has done so far.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Progress {
    /// The stage its run is in.
    pub(crate) stage: Option<String>,
    /// The most builders seen running at once: one per panel.
    pub(crate) builders: u32,
    /// What the Panels step last said.
    pub(crate) reported: String,
    /// The panels written into its worktree, as their id and title.
    pub(crate) added: Vec<(String, String)>,
}

impl Progress {
    /// What the Panels step says now.
    fn detail(&self) -> String {
        match (self.stage.as_deref(), self.builders) {
            (Some("build" | PANEL_BUILDER_STAGE), 0) => BUILDING.to_string(),
            (Some("build" | PANEL_BUILDER_STAGE), builders) => {
                format!("Building {}", panels_label(builders as usize))
            }
            (Some("check" | "error_recovery" | "summary"), _) => CHECKING.to_string(),
            _ => DESIGNING.to_string(),
        }
    }
}

impl Service {
    /// The instruction for `conversation`'s next turn when that turn is its
    /// workspace generation, which is now running; `None` otherwise.
    pub(crate) fn start_generation(&self, conversation: &mut Conversation) -> Option<String> {
        match &mut conversation.generation {
            Some(generation) if !generation.running => {
                generation.running = true;
                Some(match &generation.designer {
                    Designer::Built { titles, waiting } => summarize(titles, waiting.as_deref()),
                    _ => {
                        self.progress(CreationStep::Panels, StepState::Running, None);
                        GENERATE.to_string()
                    }
                })
            }
            _ => None,
        }
    }

    /// Whether the panel designer is to start, or working, on the starting
    /// panels of the conversation `id`.
    pub(crate) fn designing_for(&self, id: &ConversationId) -> bool {
        let state = self.state();
        let conversation = state.conversations.get(id);
        let generation = conversation.and_then(|conversation| conversation.generation.as_ref());
        generation.is_some_and(Generation::designing)
    }

    /// Whether the conversation `id` is running its workspace generation.
    pub(crate) fn generating(&self, id: &ConversationId) -> bool {
        conversation(&mut self.state(), id)
            .generation
            .as_ref()
            .is_some_and(|generation| generation.running)
    }

    /// Count the view `view` as one of the generation's panels.
    pub(crate) fn generated_panel(&self, id: &ConversationId, view: &str) {
        let mut state = self.state();
        let generation = conversation(&mut state, id).generation.iter_mut();
        generation.for_each(|generation| {
            generation.panels.retain(|known| known != view);
            generation.panels.push(view.to_string());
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
        self.emit(Event::CreationFinished {
            conversation: id.clone(),
        });
    }

    /// Start the panel designer for the conversation `id`'s generation,
    /// when it waits to. When it cannot start, the Project Agent's turn
    /// makes the panels instead.
    pub(crate) fn start_designer(self: &Arc<Self>, id: &ConversationId) {
        let request = {
            let mut state = self.state();
            let Some(generation) = conversation(&mut state, id).generation.as_mut() else {
                return;
            };
            let Designer::Waiting(request) = &generation.designer else {
                return;
            };
            let request = request.clone();
            generation.designer = Designer::Working(Progress {
                reported: DESIGNING.to_string(),
                ..Progress::default()
            });
            request
        };
        if let Err(problem) = self.launch_designer(id, request) {
            tracing::info!(%problem, "the panel designer could not start");
            self.fall_back(id);
        }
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
        let detail = Some(DESIGNING.to_string());
        self.progress(CreationStep::Panels, StepState::Running, detail);
        let project = context::project_block(self.manifest().as_ref(), &self.project.name);
        self.launch(Launch {
            args: DispatchArgs {
                specialist: PANEL_DESIGNER.to_string(),
                title: DESIGN_TITLE.to_string(),
                task: DESIGN_TASK.to_string(),
                constraints: Vec::new(),
                acceptance: Vec::new(),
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

    /// Show on the Panels step what the generation's designer task `task`
    /// is doing, after `event`.
    pub(crate) fn designer_progress(&self, task: &TaskId, event: &TaskEvent) {
        let detail = progress_detail(&mut self.state(), task, event);
        if let Some(detail) = detail {
            self.progress(CreationStep::Panels, StepState::Running, Some(detail));
        }
    }

    /// Note which panels a generation's designer task wrote.
    pub(crate) fn designer_gathered(&self, record: &TaskRecord, gathered: &Gathered) {
        let mut state = self.state();
        if let Some((_, progress)) = working(&mut state.conversations, record) {
            progress.added = gathered.added.clone();
        }
    }

    /// A generation's designer task ended: apply its panels and have the
    /// Project Agent say what was added, or, when it made none, have the
    /// Project Agent make them.
    pub(crate) fn designer_finished(self: &Arc<Self>, record: &TaskRecord) {
        let found = working(&mut self.state().conversations, record)
            .map(|(id, progress)| (id, std::mem::take(&mut progress.added)));
        let Some((id, added)) = found else {
            return;
        };
        if record.status != TaskStatus::Succeeded || added.is_empty() {
            return self.fall_back(&id);
        }
        let mut landed = record.clone();
        let waiting = self.land(&mut landed, STARTING_PANELS).err();
        if waiting.is_none() {
            self.load_workspace();
        }
        let next = {
            let mut state = self.state();
            let generation = conversation(&mut state, &id).generation.iter_mut();
            generation.for_each(|generation| {
                generation.panels = added.iter().map(|(id, _)| id.clone()).collect();
                let titles = added.iter().map(|(_, title)| title.clone()).collect();
                let waiting = waiting.clone();
                generation.designer = Designer::Built { titles, waiting };
            });
            self.decide(&mut state, &id)
        };
        self.resume(&id, next);
    }
}

/// The Panels step's new detail after `event` for the live task `task`,
/// when it is a generation's designer and the detail changed.
fn progress_detail(state: &mut State, task: &TaskId, event: &TaskEvent) -> Option<String> {
    let State {
        tasks,
        conversations,
        ..
    } = state;
    let (_, progress) = working(conversations, &tasks[task].record)?;
    match event {
        TaskEvent::Status {
            status: TaskStatus::Running { stage },
            ..
        } => progress.stage.clone_from(stage),
        TaskEvent::SubAgents { running, .. } => progress.builders = progress.builders.max(*running),
        _ => return None,
    }
    let detail = progress.detail();
    (detail != progress.reported).then(|| {
        progress.reported.clone_from(&detail);
        detail
    })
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
         Kind: {}\nStack: {}\nWhy: {}",
        args.name,
        args.description,
        args.kind,
        args.stack.join(", "),
        args.rationale
    );
    if !args.scaffold.trim().is_empty() {
        request.push_str(&format!("\nScaffold: {}", args.scaffold.trim()));
    }
    request
}

/// What the Project Agent is asked on its first turn once the panel
/// designer added the panels titled `titles`, which wait in Changes for
/// the reason `waiting`, if any.
pub(crate) fn summarize(titles: &[String], waiting: Option<&str>) -> String {
    let titles: Vec<&str> = titles.iter().map(String::as_str).collect();
    let added = join(&titles);
    let landed = match waiting {
        None => "They are in the project now.".to_string(),
        Some(reason) => format!(
            "PolyWright couldn't apply them, so they wait in Changes ({reason}): tell the user to \
             review and apply them there."
        ),
    };
    format!(
        "PolyWright has just set this project up with the user, and the panel designer added \
         these panels to its workspace: {added}. {landed} Say what was added in a sentence or \
         two, such as \"Added Architecture, Roadmap and Next steps. Ask for any other panel any \
         time.\" Don't ask the user anything, propose views or dispatch specialists for this."
    )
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
    if let Designer::Built {
        waiting: Some(reason),
        ..
    } = &generation.designer
    {
        return Some((StepState::Done, Some(format!("{PANELS_WAITING}{reason}"))));
    }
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
