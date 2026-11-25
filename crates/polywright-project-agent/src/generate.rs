//! Workspace generation: the starting panels of a project the Project
//! Creator just set up.
//!
//! For a new project, the panel designer makes them, as one task
//! ([`crate::designer`]), once the Project Agent's conversation opens, with
//! the proposal the user accepted; set up through its jobs, from those
//! jobs instead ([`crate::setup_flow`]). Its [`CreationStep::Panels`] reads
//! "Planning panels" while it plans, then "Writing panels" while its
//! writers write and check, then "Checking" while it reports. Its task
//! lands like every task ([`crate::land`]).
//!
//! The Project Agent's conversation never waits for it: like every
//! task's, the designer's progress is on the setup progress and the
//! toolbar's activity, and the user's messages are answered at once
//! meanwhile. When it ends, a card says what was added ([`added_card`]),
//! with no model turn, like a finished task's.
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
use polywright_core::worker::{CreationStep, StepState};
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

/// How the proposal the user accepted starts, in the starting request.
pub(crate) const ACCEPTED_LEAD: &str = "The proposal the user accepted:";

/// The Panels step while the designer surveys and plans.
pub(crate) const PLANNING: &str = "Planning panels";

/// The Panels step while the designer's writers write and check.
pub(crate) const WRITING: &str = "Writing panels";

/// The Panels step while the designer reports what was written.
pub(crate) const CHECKING: &str = "Checking";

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
    /// project is set up through its jobs ([`crate::setup_flow`]).
    Held,
}

/// What starting a generation's panel designer comes to.
enum Next {
    /// Start it, with this request.
    Launch(String),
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
        // Set up through its jobs, the panels' gap review comes next.
        if self
            .creation_record()
            .is_some_and(|record| record.jobs_first && !record.finished)
        {
            return self.advance_setup();
        }
        self.finish_creation(id.clone());
    }

    /// Whether the panel designer is in the gap review's round: setting up
    /// through its jobs, its gaps sent back.
    fn gap_round(&self) -> bool {
        self.creation_record()
            .is_some_and(|record| record.jobs_first && !record.finished && record.gap_rounds > 0)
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
    /// when it waits to. When it cannot start, that is reported
    /// ([`Service::designer_failed`]). While setting up's panels wait for
    /// its agents ([`crate::setup_flow::panels_wait`]) it keeps waiting,
    /// and says so: the last agent's end starts it
    /// ([`crate::setup_agents`]). In a setup read back as the project
    /// opened it is withheld, and keeps waiting too: the user's continue
    /// starts it ([`crate::setup_pause`]).
    pub(crate) fn start_designer(self: &Arc<Self>, id: &ConversationId) {
        // No designer makes a setup's panels any more: each kind gets its
        // own ([`crate::retired_panels`]).
        if !self.legacy_panels() {
            return self.own_panels(id);
        }
        let waiting = {
            let mut state = self.state();
            let generation = conversation(&mut state, id).generation.as_ref();
            generation.is_some_and(|known| matches!(known.designer, Designer::Waiting(_)))
        };
        let record = self.creation_record();
        if let Some(record) = record.filter(crate::setup_flow::panels_wait) {
            if waiting {
                self.await_agents(&record);
            }
            return;
        }
        // Asked outside the state's lock: withholding it says so.
        if waiting && self.withhold_designer() {
            return;
        }
        let next = {
            let mut state = self.state();
            let Some(generation) = conversation(&mut state, id).generation.as_mut() else {
                return;
            };
            match &generation.designer {
                Designer::Waiting(request) => {
                    let request = request.clone();
                    generation.designer = Designer::Working(Progress::default());
                    Next::Launch(request)
                }
                Designer::Ended(why) => Next::Failed(why.clone()),
                Designer::Working(_) | Designer::Held => Next::Nothing,
            }
        };
        match next {
            Next::Launch(request) => {
                if let Err(problem) = self.launch_designer(id, request) {
                    tracing::info!(%problem, "the panel designer could not start");
                    self.designer_failed(id, &problem);
                }
            }
            Next::Failed(why) => self.designer_failed(id, &why),
            Next::Nothing => {}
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
                copy: Vec::new(),
                repairing: None,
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
                count: None,
                missing: false,
                file: None,
                inputs: Default::default(),
            },
            definition,
            conversation: id.clone(),
            caller: None,
            scout: None,
            context: [("project", project), ("request", request)]
                .into_iter()
                .map(|(name, text)| (name.to_string(), text))
                .collect(),
            allow: Vec::new(),
            filing: false,
            resolving: None,
        })
    }

    /// Show on the Panels step where the new project's panel designer
    /// task `task` stands, after `event`: writing once its writers start,
    /// checking once it reports.
    pub(crate) fn designer_progress(&self, task: &TaskId, event: &TaskEvent) {
        let TaskEvent::Status {
            status: TaskStatus::Running { stage: Some(stage) },
            ..
        } = event
        else {
            return;
        };
        let detail = match stage.as_str() {
            "write" | "write_panel" => WRITING,
            "summary" => CHECKING,
            _ => return,
        };
        if self.state().starting_task.as_ref() == Some(task) {
            let detail = Some(detail.to_string());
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
                    crate::repair::push_new(&mut record.panels, id.clone());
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
        "{STARTING_REQUEST}\n\n{ACCEPTED_LEAD}\nName: {}\nDescription: {}\n\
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
