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
//! no panels, the Panels step fails with the reason and a notice in the
//! conversation says so ([`Service::designer_failed`]); there is no other
//! way to make panels, so the user can ask the Project Agent for them again
//! once the designer can run. Either way, once the designer's panels are in
//! or that is reported, the Panels step is reported and then
//! [`Event::CreationFinished`], so the project always opens.

use std::collections::BTreeMap;
use std::sync::Arc;

use polywright_backend::TaskEvent;
use polywright_backend::tools::{DispatchArgs, ProposeProjectArgs};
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
use crate::turn::conversation;

/// The panel designer's task at creation.
pub(crate) const DESIGN_TASK: &str = "Design and build the starting panels for this new \
    project: the panels the user will reach for while doing its work, chosen by what the project \
    is. Each workflow stage that makes or changes one of its kinds gets an editor of those \
    items, which starts the agent that makes them; the rest show where its work stands, what is \
    scheduled, the files it keeps or how it fits together, from the docs and data files you \
    write for them. Buttons run the project's own declared commands.";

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

/// Why the panel designer's task made no panels.
pub(crate) const NO_PANELS_MADE: &str = "The panel designer didn't add any panels.";

/// The Panels step's failure when the designer could not make the panels.
pub(crate) const PANELS_FAILED: &str = "The panel designer couldn't make the starting panels. \
    Ask the Project Agent for them any time.";

/// A conversation's workspace generation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Generation {
    /// The panel designer's part in it.
    pub(crate) designer: Designer,
}

/// Where the panel designer stands in a generation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Designer {
    /// It is to start, with this request.
    Waiting(String),
    /// Its task is running.
    Working(Progress),
    /// Its task ended, with no panels, before the conversation opened, or
    /// has no request to start from: this is why.
    Ended(String),
    /// It waits for the project's jobs, which it plans from, while the
    /// project is set up slice first ([`crate::slice`]).
    Held,
}

/// What starting a generation's panel designer comes to.
enum Next {
    /// Start it, with this request.
    Launch(String),
    /// Its planner started early: let it build.
    Release(TaskId),
    /// It made no panels: report why.
    Failed(String),
    /// Nothing: it is done.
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
    /// Report how the generation in `id` ended, then that setting the project
    /// up is over.
    pub(crate) fn finish_generation(
        self: &Arc<Self>,
        id: &ConversationId,
        state: StepState,
        detail: Option<String>,
    ) {
        self.progress(CreationStep::Panels, state, detail);
        // Set up slice first, the panels' gap review comes next.
        if self
            .creation_record()
            .is_some_and(|record| record.slice_first && !record.finished)
        {
            return self.advance_setup();
        }
        self.change_record(&mut |record| record.finished = true);
        self.emit(Event::CreationFinished {
            conversation: id.clone(),
            made: self.setup_made(),
        });
    }

    /// Whether the panel designer is in the gap review's round: setting up
    /// slice first, its gaps sent back.
    fn gap_round(&self) -> bool {
        self.creation_record()
            .is_some_and(|record| record.slice_first && !record.finished && record.gap_rounds > 0)
    }

    /// The panel designer could not make the starting panels, for `problem`:
    /// say so in the conversation and on the Panels step, and finish setting
    /// up. The Project Agent never makes panels itself.
    pub(crate) fn designer_failed(self: &Arc<Self>, id: &ConversationId, problem: &str) {
        {
            let mut state = self.state();
            let conversation = conversation(&mut state, id);
            conversation.generation = None;
            let text = format!(
                "The starting panels weren't made: {problem} Ask the Project Agent for them \
                 once that is fixed.",
            );
            let tone = NoticeTone::Warning;
            let notice = MessageContent::Notice { text, tone };
            self.post(id, conversation, Role::System, notice);
        }
        let failed = StepState::Failed(PANELS_FAILED.to_string());
        self.finish_generation(id, failed, Some(problem.to_string()));
    }

    /// Start the panel designer for the conversation `id`'s generation,
    /// when it waits to; when its planner started early, while the
    /// scaffolder built, let it build now. When it cannot start, that is
    /// reported ([`Service::designer_failed`]).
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
                Designer::Ended(why) => Next::Failed(why.clone()),
                Designer::Held => Next::Nothing,
            }
        };
        match next {
            Next::Launch(request) => {
                if let Err(problem) = self.launch_designer(id, request, None) {
                    tracing::info!(%problem, "the panel designer could not start");
                    self.designer_failed(id, &problem);
                }
            }
            Next::Failed(why) => self.designer_failed(id, &why),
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
            let plan = service.scaffold_plan(run);
            if let Err(problem) = service.launch_designer(&creator, request.clone(), plan) {
                tracing::info!(%problem, "the panel designer could not start early");
                // Its start at the end of setting up tries again, and says
                // so when it cannot.
                service.state().starting_panels = Some(request);
            }
        }));
    }

    /// Dispatch the panel designer in the conversation `id`, with no call
    /// waiting for it, once it can run.
    fn launch_designer(
        self: &Arc<Self>,
        id: &ConversationId,
        request: String,
        plan: Option<String>,
    ) -> Result<(), String> {
        let definition = self.catalog.specialist(PANEL_DESIGNER).cloned();
        let definition = definition.ok_or_else(|| NO_DESIGNER.to_string())?;
        if let Some(problem) = self.run_problem() {
            return Err(problem);
        }
        let detail = Some(PLANNING.to_string());
        self.progress(CreationStep::Panels, StepState::Running, detail);
        let project = context::project_block(self.manifest().as_ref(), &self.project.name);
        // The gaps' round asks only for new panels.
        let (title, task) = match request.contains(crate::gaps::GAPS_BACK) {
            true => (crate::gaps::GAP_TITLE, crate::gaps::GAP_TASK),
            false => (DESIGN_TITLE, DESIGN_TASK),
        };
        self.launch(Launch {
            args: DispatchArgs {
                specialist: PANEL_DESIGNER.to_string(),
                title: title.to_string(),
                task: task.to_string(),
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
            },
            definition,
            conversation: id.clone(),
            caller: None,
            scout: None,
            context: [("project", project), ("request", request)]
                .into_iter()
                .map(|(name, text)| (name.to_string(), text))
                .chain(plan.map(|plan| ("scaffold_plan".to_string(), plan)))
                .collect(),
            allow: Vec::new(),
            filing: false,
            resolving: None,
        })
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
    /// up; when it made none, say so ([`Service::designer_failed`]). One that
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
        if added.is_empty() && self.gap_round() {
            // The gaps' round planned no new panel: it is skipped, and the
            // review reports what is left.
            conversation(&mut self.state(), &id).generation = None;
            let detail = Some(crate::gaps::NO_NEW_PANELS.to_string());
            return self.finish_generation(&id, StepState::Done, detail);
        }
        if added.is_empty() {
            return self.designer_failed(&id, NO_PANELS_MADE);
        }
        let waiting = landing_outcome(record).err();
        let ids: Vec<String> = added.iter().map(|(id, _)| id.clone()).collect();
        if waiting.is_none() {
            self.load_workspace();
            // The gaps' round adds to the panels the first made.
            self.change_record(&mut |record| {
                for id in &ids {
                    if !record.panels.contains(id) {
                        record.panels.push(id.clone());
                    }
                }
            });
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

/// "1 panel", "3 panels".
pub(crate) fn panels_label(count: usize) -> String {
    match count {
        1 => "1 panel".to_string(),
        count => format!("{count} panels"),
    }
}

#[cfg(test)]
mod tests;
