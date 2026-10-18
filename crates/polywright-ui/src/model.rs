//! The shell's state, and the pure reducer that applies the worker's events
//! and the UI's own commands to it.
//!
//! Nothing here draws or does I/O, so every rule about what the user sees and
//! hears is unit-tested directly.

pub(crate) mod conversation;
pub(crate) mod ledger;
pub(crate) mod notices;
pub(crate) mod setup;
pub(crate) mod tasks;
pub(crate) mod workspace;

use polywright_audio::Cue;
use polywright_core::manifest::ProjectManifest;
use polywright_core::{Command, Event, ProjectSummary, Subject};

use crate::activity::Activities;
use crate::pace::Pace;
use crate::widgets::Feedback;
use conversation::Conversation;
use ledger::Ledger;
use notices::Notices;
use setup::SetupState;
use tasks::{DiffState, NeedsInput, TaskAction, Tasks};
use workspace::Workspace;

/// Where the project summary is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum SummaryState {
    /// Asked for; the worker is reading the folder.
    Loading,
    /// Read.
    Loaded(ProjectSummary),
    /// It could not be read, for this reason.
    Failed(String),
}

/// What the shell knows.
pub(crate) struct Model {
    /// The project summary.
    pub(crate) summary: SummaryState,
    /// Work in flight and recently finished.
    pub(crate) activities: Activities,
    /// What PolyWright needs, and what is missing.
    pub(crate) setup: SetupState,
    /// The open conversation.
    pub(crate) conversation: Conversation,
    /// Specialist tasks.
    pub(crate) tasks: Tasks,
    /// The decision ledger.
    pub(crate) ledger: Ledger,
    /// The generated workspace.
    pub(crate) workspace: Workspace,
    /// Notices outside any conversation.
    pub(crate) notices: Notices,
    /// What agents did over the last minute.
    pub(crate) pace: Pace,
    /// The project's own configuration; `None` until it is read, or when the
    /// project has no `.polywright/` yet.
    pub(crate) project_config: Option<ProjectManifest>,
    /// Whether a command could not be sent because the worker has stopped.
    pub(crate) worker_stopped: bool,
    /// Commands an event calls for, such as a fresh summary once
    /// `.polywright/` exists, which the shell sends with the frame's own.
    follow_ups: Vec<Command>,
}

/// What the shell says when the worker has gone away.
pub(crate) const WORKER_STOPPED: &str = "PolyWright's background worker has stopped, so the \
    project cannot be read. Restart PolyWright to try again.";

impl Default for Model {
    fn default() -> Self {
        Self {
            summary: SummaryState::Loading,
            activities: Activities::default(),
            setup: SetupState::default(),
            conversation: Conversation::default(),
            tasks: Tasks::default(),
            ledger: Ledger::default(),
            workspace: Workspace::default(),
            notices: Notices::default(),
            pace: Pace::default(),
            project_config: None,
            worker_stopped: false,
            follow_ups: Vec::new(),
        }
    }
}

impl Model {
    /// Apply one event from the worker, received at `now`, queueing any cue
    /// it deserves.
    pub(crate) fn apply(&mut self, event: Event, now: f64, feedback: &mut Feedback) {
        match event {
            Event::Refused { subject, message } => self.refused(subject, message, feedback),
            Event::ActivityStarted {
                id,
                label,
                kind,
                cancellable,
            } => self.activities.start(id, label, kind, cancellable, now),
            Event::ActivityUpdated { id, detail } => self.activities.update(id, detail),
            Event::Actions(count) => self.pace.add(count, now),
            Event::ActivityFinished { id, outcome } => {
                if let Some(cue) = self.activities.finish(id, outcome, now) {
                    feedback.push(cue);
                }
            }
            Event::SummaryLoaded(Ok(summary)) => self.summary = SummaryState::Loaded(summary),
            Event::SummaryLoaded(Err(message)) => self.summary = SummaryState::Failed(message),
            Event::Setup(report) => self.setup.loaded(report),
            Event::ProjectStateReady => {
                self.setup.state_ready();
                // The Overview says whether .polywright/ exists.
                self.follow_ups.push(Command::LoadSummary);
            }
            Event::ConversationOpened {
                conversation,
                messages,
                kind,
            } => self
                .conversation
                .opened(conversation, messages, kind.is_creator()),
            // For the creator's progress screen, which is not drawn yet.
            Event::CreationProgress(_) | Event::CreationFinished { .. } => {}
            Event::MessageAdded {
                conversation,
                message,
            } => self.conversation.added(&conversation, message),
            Event::TurnStarted { conversation, turn } => {
                self.conversation.turn_started(&conversation, turn);
            }
            Event::ReplyDelta {
                conversation,
                turn,
                text,
            } => self.conversation.reply_delta(&conversation, turn, &text),
            Event::ThinkingDelta {
                conversation,
                turn,
                text,
            } => self.conversation.thinking_delta(&conversation, turn, &text),
            Event::TurnFinished { conversation, turn } => {
                self.conversation.turn_finished(&conversation, &turn);
            }
            Event::TaskUpdated(record) => self.tasks.updated(*record, feedback),
            Event::Tasks(records) => self.tasks.loaded(records),
            Event::TaskNeedsInput {
                task,
                interaction,
                prompt,
                door,
            } => self.tasks.needs(
                task,
                NeedsInput {
                    interaction,
                    prompt,
                    door,
                },
            ),
            Event::Diff { task, diff } => self.tasks.diff(task, diff, feedback),
            Event::Decisions(records) => self.ledger.loaded(records),
            Event::DecisionRecorded(record) => self.ledger.recorded(record),
            Event::Workspace(manifest) => self.workspace.loaded(manifest),
            Event::ProjectConfig(config) => self.project_config = config,
            Event::Notice { level, text } => {
                self.notices.push(level, text, feedback);
                self.tasks.notice();
            }
        }
    }

    /// A command was refused: clear exactly the pending state shown for
    /// what it was about, keep the reason to show in its place, and sound
    /// an error.
    fn refused(&mut self, subject: Subject, message: String, feedback: &mut Feedback) {
        feedback.push(Cue::Error);
        match subject {
            Subject::Task(task) => self.tasks.refused(task, message),
            Subject::Question(question) => self.conversation.answer_refused(question, message),
            Subject::Decision(decision) => self.conversation.change_refused(decision, message),
            Subject::View(view) => self.workspace.refused(view, message),
            Subject::Activity(id) => self.activities.cancel_refused(id, message),
            Subject::Settings => self.setup.refused(message),
            Subject::Conversation(conversation) => {
                self.conversation.refused(&conversation, message);
            }
        }
    }

    /// The commands events have called for since the last call.
    pub(crate) fn take_follow_ups(&mut self) -> Vec<Command> {
        std::mem::take(&mut self.follow_ups)
    }

    /// Show the pending state of `command` at once, before the worker
    /// answers, and drop any refusal it tries again after.
    pub(crate) fn sent(&mut self, command: &Command) {
        self.retrying(command);
        self.pending(command);
    }

    /// Drop the refusal about what `command` is about: the user is trying
    /// again.
    fn retrying(&mut self, command: &Command) {
        match command {
            Command::SetCredentialSource(_)
            | Command::SetAutonomy(_)
            | Command::SetProjectAutonomy(_)
            | Command::SetModel { .. }
            | Command::StoreApiKey { .. }
            | Command::InitProjectState
            | Command::SaveProjectConfig(_)
            | Command::InitGit => self.setup.clear_refusal(),
            Command::SendMessage { .. }
            | Command::StopTurn(_)
            | Command::NewConversation
            | Command::StartCreator(_) => self.conversation.refusal = None,
            Command::AnswerQuestion { question, .. } => {
                self.conversation.answer_refusals.remove(question);
            }
            Command::ChangeAssumption { decision, .. } => {
                self.conversation.change_refusals.remove(decision);
            }
            Command::AnswerTask { task, .. }
            | Command::CancelTask(task)
            | Command::LoadDiff(task)
            | Command::ApplyTask(task)
            | Command::DiscardTask(task) => {
                self.tasks.refusals.remove(task);
            }
            Command::AcceptView(view)
            | Command::RemoveView(view)
            | Command::RenameView { view, .. }
            | Command::MoveView { view, .. }
            | Command::ViewAction { view, .. } => {
                self.workspace.refusals.remove(view);
            }
            Command::LoadSummary
            | Command::Cancel(_)
            | Command::LoadSetup
            | Command::LoadProjectConfig
            | Command::OpenConversation
            | Command::LoadTasks
            | Command::LoadDecisions
            | Command::LoadWorkspace => {}
        }
    }

    /// Show the pending state of `command`.
    fn pending(&mut self, command: &Command) {
        match command {
            Command::LoadSummary => self.summary = SummaryState::Loading,
            Command::Cancel(id) => {
                self.activities.request_cancel(*id);
            }
            Command::LoadSetup => self.setup.loading = true,
            Command::InitProjectState => self.setup.initializing_state = true,
            Command::InitGit => self.setup.initializing_git = true,
            Command::SetCredentialSource(_)
            | Command::SetAutonomy(_)
            | Command::SetProjectAutonomy(_)
            | Command::SetModel { .. }
            | Command::SaveProjectConfig(_) => {
                self.setup.saving = true;
            }
            Command::StoreApiKey { .. } => self.setup.saving_key = true,
            Command::OpenConversation | Command::NewConversation | Command::StartCreator(_) => {
                self.conversation.opening = true;
            }
            Command::SendMessage { text, .. } => self.conversation.outgoing.push(text.clone()),
            Command::AnswerQuestion {
                question, answer, ..
            } => {
                self.conversation
                    .answering
                    .insert(question.clone(), answer.clone());
            }
            Command::ChangeAssumption { decision, .. } => {
                self.conversation.changing.insert(decision.clone());
            }
            Command::StopTurn(_) => self.conversation.stopping = true,
            Command::AnswerTask { task, .. } => {
                self.tasks.answering.insert(task.clone());
            }
            Command::CancelTask(task) => {
                self.tasks.cancelling.insert(task.clone());
            }
            Command::LoadTasks => self.tasks.loading = true,
            Command::LoadDiff(task) => {
                self.tasks.diffs.insert(task.clone(), DiffState::Loading);
            }
            Command::ApplyTask(task) => {
                self.tasks.acting.insert(task.clone(), TaskAction::Apply);
            }
            Command::DiscardTask(task) => {
                self.tasks.acting.insert(task.clone(), TaskAction::Discard);
            }
            Command::LoadDecisions => self.ledger.loading = true,
            Command::LoadWorkspace => self.workspace.loading = true,
            Command::LoadProjectConfig => {}
            Command::AcceptView(view)
            | Command::RemoveView(view)
            | Command::RenameView { view, .. }
            | Command::MoveView { view, .. } => {
                self.workspace.pending.insert(view.clone());
            }
            Command::ViewAction { view, action, .. } => {
                self.workspace
                    .sent_actions
                    .insert(view.clone(), action.clone());
            }
        }
    }

    /// The worker has stopped and will never answer what was sent: undo
    /// every pending state, so nothing waits forever, and say so.
    pub(crate) fn send_failed(&mut self) {
        self.worker_stopped = true;
        if self.summary == SummaryState::Loading {
            self.summary = SummaryState::Failed(WORKER_STOPPED.to_string());
        }
        self.activities.cancels_failed();
        self.setup.worker_stopped();
        self.conversation.worker_stopped();
        self.tasks.worker_stopped();
        self.ledger.loading = false;
        self.workspace.worker_stopped();
    }
}

#[cfg(test)]
mod tests;
