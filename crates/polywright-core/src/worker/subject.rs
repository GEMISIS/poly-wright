//! What a refusal ([`super::Event::Refused`]) is about.

use crate::{
    ActivityId, CapabilityRequestId, ConversationId, DecisionId, QuestionId, SpecialistProposalId,
    TaskId,
};

/// What a [`super::Event::Refused`] is about, so the UI can clear exactly
/// the pending state it showed for the refused command.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Subject {
    /// A task command: stop, answer, land, undo, resolve, diff.
    Task(TaskId),
    /// An answer to a question.
    Question(QuestionId),
    /// A change to a recorded decision.
    Decision(DecisionId),
    /// A view command: accept, remove, rename, move, action.
    View(String),
    /// Cancelling an activity.
    Activity(ActivityId),
    /// A settings or setup command.
    Settings,
    /// A message, stop, or other conversation command.
    Conversation(ConversationId),
    /// A capability request: connecting, web research, a script approval.
    Capability(CapabilityRequestId),
    /// A proposed project specialist: accepting or declining it.
    Specialist(SpecialistProposalId),
    /// Filing a bug report.
    BugReport,
    /// Opening or saving a project file in the editor, by its path.
    File(String),
    /// A provider command about the provider with this id: storing or
    /// forgetting its key, signing in or out, making it the default, or
    /// letting specialists use it. Nothing changed.
    Provider(String),
    /// Accepting, rejecting or retargeting the inbox entry with this id:
    /// nothing changed, and it is still in the inbox, or it is no longer
    /// there to answer. Named, so an answer under way is told from an
    /// inbox sent for another reason.
    InboxEntry(String),
    /// Trying again the agent setting up couldn't make, by its id
    /// ([`super::Command::RetrySetupAgent`]): it was not started again.
    SetupAgent(String),
    /// Settling a file of a task's landing the conflict resolver left to
    /// the user ([`super::Command::ResolveConflict`]): it is not settled.
    /// Named by the file as well as the task, so the answer for one file is
    /// never read as another's.
    Conflict {
        /// The task.
        task: TaskId,
        /// The file, relative to the project root.
        path: String,
    },
}
