//! What the project window's regions show: the pages the panel container
//! holds and the conversation the drawer holds, with the state they keep
//! between frames.
//!
//! The regions themselves (toolbar, nav, panel container, drawer, status
//! bar) are in [`crate::screens::project`]; these are their contents.

pub(crate) mod agents;
pub(crate) mod answers;
pub mod asks_text;
pub(crate) mod attachments;
pub(crate) mod banners;
pub(crate) mod common;
pub(crate) mod conflict;
pub(crate) mod conversation;
pub(crate) mod decisions;
pub(crate) mod diff_view;
pub(crate) mod editor;
pub(crate) mod graph;
pub(crate) mod history;
pub(crate) mod inbox;
pub(crate) mod job_approval;
pub(crate) mod key_form;
pub(crate) mod landing;
pub(crate) mod messages;
pub(crate) mod notices;
pub(crate) mod panel_frame;
pub(crate) mod project_start;
pub(crate) mod provider_words;
pub(crate) mod settings_view;
pub(crate) mod setup_checklist;
pub mod setup_text;
pub(crate) mod table;
pub(crate) mod task_card;
pub(crate) mod versions;

use std::collections::BTreeMap;

use polywright_core::conversation::FileContext;
use polywright_core::{Command, DecisionId, QuestionId, TaskId};

use polywright_core::decision::{AutonomyLevel, Preferences};
use polywright_core::manifest::ProjectManifest;

use crate::detail::AgentView;
use crate::screens::settings::SettingsSection;

/// A page the panel container can show: a built-in page or a generated
/// panel. The nav lists them.
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash)]
pub(crate) enum Page {
    /// The project at a glance: the first nav item, and where a window
    /// opens.
    #[default]
    ProjectStart,
    /// What changed in the project, newest first, to see and undo: every
    /// change to the model, and every task's landing.
    History,
    /// Agents' outputs waiting for the user to place them.
    Inbox,
    /// The decision ledger.
    Decisions,
    /// The specialists the Project Agent hands work to.
    Agents,
    /// One agent's page, by its id: what it is and how it works.
    Agent(String),
    /// A generated panel, by its view id.
    Panel(String),
    /// A project file in the editor, by its path from the project root.
    File(String),
}

impl Page {
    /// The name the nav and the panel header show for a built-in page. A
    /// generated panel shows its own title.
    pub(crate) fn label(&self) -> &'static str {
        match self {
            Self::ProjectStart => "Project start",
            Self::History => "History",
            Self::Inbox => "Inbox",
            Self::Decisions => "Decisions",
            Self::Agents => "Agents",
            Self::Agent(_) => "Agent",
            Self::Panel(_) => "Panel",
            Self::File(_) => "File",
        }
    }

    /// How the page is remembered between runs, such as `history` or
    /// `panel:roadmap`.
    pub(crate) fn key(&self) -> String {
        match self {
            Self::ProjectStart => "start".to_string(),
            Self::History => "history".to_string(),
            Self::Inbox => "inbox".to_string(),
            Self::Decisions => "decisions".to_string(),
            Self::Agents => "agents".to_string(),
            Self::Agent(id) => format!("agent:{id}"),
            Self::Panel(id) => format!("panel:{id}"),
            Self::File(path) => format!("file:{path}"),
        }
    }

    /// The page remembered as `key`, or Project start for anything else.
    /// Changes, which History replaced, opens History.
    pub(crate) fn from_key(key: &str) -> Self {
        match key {
            "history" | "changes" => Self::History,
            "inbox" => Self::Inbox,
            "decisions" => Self::Decisions,
            "agents" => Self::Agents,
            other => {
                if let Some(id) = other.strip_prefix("agent:") {
                    return Self::Agent(id.to_string());
                }
                match (other.strip_prefix("panel:"), other.strip_prefix("file:")) {
                    (Some(id), _) => Self::Panel(id.to_string()),
                    (None, Some(path)) => Self::File(path.to_string()),
                    (None, None) => Self::ProjectStart,
                }
            }
        }
    }

    /// The page the nav shows as current while this one is: an agent's
    /// page is one of the Agents page's.
    pub(crate) fn in_nav(&self) -> &Self {
        match self {
            Self::Agent(_) => &Self::Agents,
            other => other,
        }
    }
}

/// The drawer's tabs.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub(crate) enum DrawerTab {
    /// The conversation.
    #[default]
    Chat,
    /// The project's tasks.
    Tasks,
}

/// Where a task's action was asked from, so its confirmation opens there
/// alone when the task shows in two places.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Asked {
    /// Its card, in the conversation or the drawer's Tasks tab.
    Card,
    /// The History page.
    History,
}

/// A step the user must confirm before it is taken.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Confirm {
    /// Undo a task's landing.
    Undo(TaskId, Asked),
    /// Land what a task that did not finish did.
    LandAnyway(TaskId, Asked),
    /// Make the project a git repository.
    InitGit,
    /// Forget this provider's stored key, by its id.
    Forget(String),
    /// Use this model, which trains on what the user sends it.
    ShareData(String),
    /// Replace the built-in agent installed in Leviath as this blueprint,
    /// by its name, with PolyWright's.
    ReplaceAgent(String),
    /// Update every out-of-date built-in agent installed in Leviath.
    UpdateAllAgents,
}

/// What the project window remembers between frames that the worker does
/// not know: what is shown, typed and half-confirmed.
#[derive(Default)]
pub(crate) struct UiState {
    /// The page the panel container shows.
    pub(crate) page: Page,
    /// Whether the Project Agent drawer is open.
    pub(crate) drawer_open: bool,
    /// The drawer's tab.
    pub(crate) drawer_tab: DrawerTab,
    /// Focus the composer on the next frame, as "Ask Project Agent" does.
    pub(crate) focus_composer: bool,
    /// Open the Settings dialog at this section after the frame, as an
    /// "Open Settings" link asks.
    pub(crate) open_settings: Option<SettingsSection>,
    /// The message being written.
    pub(crate) composer: String,
    /// Messages written before a conversation opened, sent once one does.
    pub(crate) unsent: Vec<Unsent>,
    /// What the project's start keeps: the suggestions settled, the offer
    /// to plan it declined.
    pub(crate) start: conversation::start::StartUi,
    /// What to change about the plan, while the user writes it.
    pub(crate) plan_change: Option<String>,
    /// The parts of the plan the user unticked.
    pub(crate) plan_left_out: polywright_core::plan::LeftOut,
    /// Whether the user put the setting-up card away once it was over.
    pub(crate) setup_seen: bool,
    /// The project configuration being edited in Settings.
    pub(crate) config_draft: Option<ConfigDraft>,
    /// Free-text answers being written, by question.
    pub(crate) answer_drafts: BTreeMap<QuestionId, String>,
    /// The assumption being changed, and the correction being written.
    pub(crate) assumption_edit: Option<(DecisionId, String)>,
    /// Notes being written for a specialist's request, by task.
    pub(crate) task_notes: BTreeMap<TaskId, String>,
    /// Which task cards have their note for Deny open, and which is
    /// confirming "Allow everything from now on".
    pub(crate) answers: answers::AnswersUi,
    /// The task the History page shows.
    pub(crate) selected_task: Option<TaskId>,
    /// The change History shows, by its place in the log.
    pub(crate) selected_change: Option<u64>,
    /// What each Inbox entry's target field holds, by entry.
    pub(crate) inbox_targets: BTreeMap<String, String>,
    /// The conflict sheet, while it is open.
    pub(crate) conflict: Option<conflict::Sheet>,
    /// The step waiting for its confirmation.
    pub(crate) confirm: Option<Confirm>,
    /// The provider sign-ins, by id, the user stopped waiting for this
    /// frame; the window applies them to its model after the frame.
    pub(crate) stop_waiting: Vec<String>,
    /// The model name being edited, once the user has changed it.
    pub(crate) model_draft: Option<String>,
    /// How many pages of earlier messages the user asked to see, beyond the
    /// latest page.
    pub(crate) history: usize,
    /// What each panel's ask bar holds, by view id.
    pub(crate) asks: BTreeMap<String, String>,
    /// The versions dialog of a panel, while it is open.
    pub(crate) versions: Option<versions::VersionsDialog>,
    /// What a panel proposal's window remembers.
    pub(crate) proposal: crate::screens::project::proposal::ProposalUi,
    /// Whether the user hid the nav, from View > Hide Panels.
    pub(crate) nav_hidden: bool,
    /// Whether the project navigation is reduced to its icons.
    pub(crate) nav_compact: bool,
    /// What the Settings sections remember: fields being saved, the key
    /// form.
    pub(crate) settings: settings_view::SettingsUi,
    /// What Models & media's Find a model form remembers.
    pub(crate) media: settings_view::media::MediaUi,
    /// What the nav's file browser keeps between frames: the folders open,
    /// the selection, the filter, a name being written.
    pub(crate) files: crate::screens::project::files::FilesUi,
    /// The panel being renamed in the nav, if one is.
    pub(crate) renaming: Option<crate::screens::project::nav::Renaming>,
    /// Whether the nav still owes the page shown a scroll to its row.
    pub(crate) nav_reveal: crate::screens::project::nav::NavReveal,
    /// What the conversation and the drawer's Tasks tab keep between
    /// frames: chosen options, the reasoning toggle, the task shown.
    pub(crate) chat: conversation::ChatUi,
    /// What the agents' cards keep between frames: keys being entered.
    pub(crate) agents: agents::AgentsUi,
    /// What the permission dialog keeps between frames: whether it is up,
    /// the request shown, and the notes being written.
    pub(crate) permission: crate::screens::project::permission::PermissionUi,
    /// The decision the Decisions page scrolls to when it is next drawn,
    /// as a panel's `open` asked.
    pub(crate) reveal_decision: Option<DecisionId>,
    /// How the user watches agents work, from their preferences, kept in
    /// step every frame: it decides how much a progress line says.
    pub(crate) watch: AgentView,
    /// The part of a file the next message from the composer is about, as
    /// "Chat with agent about this" attached it.
    pub(crate) attached: Option<FileContext>,
    /// What the editor keeps between frames: find, the preview, the file
    /// shown.
    pub(crate) editor: editor::EditorUi,
    /// What the composer holds to attach, the attachment the viewer shows,
    /// and the pictures made textures.
    pub(crate) attachments: attachments::AttachmentsUi,
}

impl UiState {
    /// Show the History page on `task`, asking for its diff.
    pub(crate) fn open_history(&mut self, task: &TaskId, outbox: &mut Vec<Command>) {
        self.page = Page::History;
        self.select_task(task, outbox);
    }

    /// Show `task` on the History page, asking for its diff.
    pub(crate) fn select_task(&mut self, task: &TaskId, outbox: &mut Vec<Command>) {
        self.selected_task = Some(task.clone());
        self.confirm = None;
        outbox.push(Command::LoadDiff(task.clone()));
    }

    /// Show the project file at `path` in the editor.
    pub(crate) fn open_file(&mut self, path: &str) {
        self.page = Page::File(path.to_owned());
    }

    /// Open the drawer on the conversation with the composer focused and
    /// `file` attached to the next message, holding `text` if there is any,
    /// as "Chat with agent about this" does.
    pub(crate) fn ask_about(&mut self, file: FileContext, text: Option<&str>) {
        self.attached = Some(file);
        self.ask_agent(text);
    }

    /// Open the drawer on the conversation with the composer focused,
    /// holding `text` if there is any, as "Ask Project Agent" and "New
    /// panel" do.
    pub(crate) fn ask_agent(&mut self, text: Option<&str>) {
        self.drawer_open = true;
        self.drawer_tab = DrawerTab::Chat;
        self.focus_composer = true;
        if let Some(text) = text {
            self.composer = text.to_string();
        }
    }
}

/// The project configuration as Settings edits it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ConfigDraft {
    /// The configuration the edit started from.
    pub(crate) base: ProjectManifest,
    /// The project's name.
    pub(crate) name: String,
    /// What it is, in a sentence or two.
    pub(crate) description: String,
    /// What the project is, in the user's own words.
    pub(crate) kind: String,
    /// The tools its workflow uses, comma-separated.
    pub(crate) tools: String,
    /// The project's own autonomy level, or `None` to follow the user's
    /// default.
    pub(crate) autonomy: Option<AutonomyLevel>,
}

impl ConfigDraft {
    /// A draft of `base`, as it stands.
    pub(crate) fn of(base: &ProjectManifest) -> Self {
        Self {
            base: base.clone(),
            name: base.name.clone(),
            description: base.description.clone(),
            kind: base.kind.clone().unwrap_or_default(),
            tools: base.tools.join(", "),
            autonomy: base.preferences.autonomy,
        }
    }

    /// The configuration the draft describes, keeping everything else of
    /// its base.
    pub(crate) fn manifest(&self) -> ProjectManifest {
        let kind = self.kind.trim();
        ProjectManifest {
            name: self.name.trim().to_string(),
            description: self.description.trim().to_string(),
            kind: (!kind.is_empty()).then(|| kind.to_string()),
            tools: self
                .tools
                .split(',')
                .map(str::trim)
                .filter(|part| !part.is_empty())
                .map(str::to_string)
                .collect(),
            preferences: Preferences {
                autonomy: self.autonomy,
                ..self.base.preferences.clone()
            },
            ..self.base.clone()
        }
    }
}

/// A message written before a conversation opened.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Unsent {
    /// What was written.
    pub(crate) text: String,
    /// The panel it was asked from, if any.
    pub(crate) panel: Option<String>,
    /// The part of a file it is about, if any.
    pub(crate) file: Option<FileContext>,
    /// What was attached to it, as the worker staged it.
    pub(crate) attachments: Vec<polywright_core::attachment::StagedAttachment>,
}

/// Where views send what they do: commands for the worker.
pub(crate) struct Out<'a> {
    /// Commands to send at the end of the frame.
    pub(crate) outbox: &'a mut Vec<Command>,
}

#[cfg(test)]
mod tests;
