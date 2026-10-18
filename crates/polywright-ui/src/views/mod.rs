//! The shell's panels and the views its central area can show.

pub(crate) mod banners;
pub(crate) mod changes;
pub(crate) mod common;
pub(crate) mod conversation;
pub(crate) mod decisions;
pub(crate) mod generated;
pub(crate) mod messages;
pub(crate) mod nav;
pub(crate) mod notices;
pub(crate) mod overview;
pub(crate) mod settings_view;
pub(crate) mod task_card;
pub(crate) mod top_bar;

use std::collections::BTreeMap;

use polywright_core::{Command, DecisionId, QuestionId, TaskId};

use crate::a2ui_bridge::EditValue;
use crate::widgets::Feedback;

/// A view the central area can show, listed in the left panel.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) enum ViewId {
    /// The conversation with the Project Agent: the view a window opens on.
    #[default]
    Conversation,
    /// The project at a glance.
    Overview,
    /// The changes specialist tasks made, to review and apply.
    Changes,
    /// The decision ledger.
    Decisions,
    /// Settings and setup.
    Settings,
    /// A generated view, by its id.
    Generated(String),
}

impl ViewId {
    /// The built-in views, in the order the left panel lists them. Generated
    /// views follow.
    pub(crate) const BUILT_IN: [Self; 5] = [
        Self::Conversation,
        Self::Overview,
        Self::Changes,
        Self::Decisions,
        Self::Settings,
    ];

    /// The name the left panel shows for a built-in view. A generated view
    /// shows its own title.
    pub(crate) fn label(&self) -> &'static str {
        match self {
            Self::Conversation => "Conversation",
            Self::Overview => "Overview",
            Self::Changes => "Changes",
            Self::Decisions => "Decisions",
            Self::Settings => "Settings",
            Self::Generated(_) => "Generated view",
        }
    }
}

/// A step the user must confirm before it is taken.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Confirm {
    /// Merge a task's changes into the project.
    Apply(TaskId),
    /// Throw a task's changes away.
    Discard(TaskId),
    /// Make the project a git repository.
    InitGit,
    /// Use this model, which trains on what the user sends it.
    ShareData(String),
}

/// An edit a control in a generated view made, applied after the frame is
/// drawn.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ViewEdit {
    /// The view.
    pub(crate) view: String,
    /// Where in its data.
    pub(crate) path: String,
    /// The new value.
    pub(crate) value: EditValue,
}

/// What the views remember between frames that the worker does not know:
/// what is shown, typed and half-confirmed.
#[derive(Default)]
pub(crate) struct UiState {
    /// The view the central area shows.
    pub(crate) view: ViewId,
    /// The message being written.
    pub(crate) composer: String,
    /// Messages written before a conversation opened, sent once one does.
    pub(crate) unsent: Vec<String>,
    /// Whether the user said Not now to keeping state in `.polywright/`.
    pub(crate) consent_dismissed: bool,
    /// Free-text answers being written, by question.
    pub(crate) answer_drafts: BTreeMap<QuestionId, String>,
    /// The assumption being changed, and the correction being written.
    pub(crate) assumption_edit: Option<(DecisionId, String)>,
    /// Notes being written for a specialist's request, by task.
    pub(crate) task_notes: BTreeMap<TaskId, String>,
    /// The task the Changes view shows.
    pub(crate) selected_task: Option<TaskId>,
    /// The step waiting for its confirmation.
    pub(crate) confirm: Option<Confirm>,
    /// The API key being entered. Sent as a `Secret` and cleared on save.
    pub(crate) api_key: String,
    /// Whether the key is also to be stored where Leviath reads it.
    pub(crate) share_key: bool,
    /// The model name being edited, once the user has changed it.
    pub(crate) model_draft: Option<String>,
    /// How many pages of earlier messages the user asked to see, beyond the
    /// latest page.
    pub(crate) history: usize,
    /// Edits made in generated views this frame.
    pub(crate) edits: Vec<ViewEdit>,
}

impl UiState {
    /// Show the Changes view on `task`, asking for its diff.
    pub(crate) fn open_changes(&mut self, task: &TaskId, outbox: &mut Vec<Command>) {
        self.view = ViewId::Changes;
        self.select_task(task, outbox);
    }

    /// Show `task` in the Changes view, asking for its diff.
    pub(crate) fn select_task(&mut self, task: &TaskId, outbox: &mut Vec<Command>) {
        self.selected_task = Some(task.clone());
        self.confirm = None;
        outbox.push(Command::LoadDiff(task.clone()));
    }
}

/// Where views send what they do: sound cues and commands for the worker.
pub(crate) struct Out<'a> {
    /// Cues to play at the end of the frame.
    pub(crate) feedback: &'a mut Feedback,
    /// Commands to send at the end of the frame.
    pub(crate) outbox: &'a mut Vec<Command>,
}

#[cfg(test)]
mod tests;
