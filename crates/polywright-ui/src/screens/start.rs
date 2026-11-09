//! The start page: what a window shows before it holds a project.
//!
//! Two pages share the window:
//!
//! - **Home** ([`home`]): the title, the two primary cards (New project and
//!   Open a folder), and the recent projects as cards, each with a "…" menu
//!   ([`recent`]). Arrow keys move between cards and Enter opens one;
//!   Cmd+N and Cmd+O (Ctrl elsewhere) start a project or open a folder.
//! - **New project** ([`new_project`]): the Project Creator's first step,
//!   the name, where it goes and a brief, in the creator's own frame, so
//!   creating a project reads as one flow into the interview.
//!
//! The page queues [`LauncherCommand`]s in [`StartScreen::outbox`]; the
//! shell sends them and applies what the launcher answers with
//! [`StartScreen::apply`]. When a project it created opens, the shell takes
//! the brief with [`StartScreen::take_created`] and sends it as the
//! interview's first message.

pub(crate) mod home;
pub(crate) mod new_project;
pub(crate) mod recent;

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use eframe::egui::{Key, KeyboardShortcut, Modifiers, Ui};
use polywright_core::launcher::{LauncherCommand, LauncherEvent, PickPurpose, ProjectCard};

use super::ShellCtx;
use new_project::NewProjectDraft;
pub(crate) use recent::Busy;

/// The page's title.
pub(crate) const TITLE: &str = "What do you want to work on?";

/// The line under the title.
pub(crate) const SUBTITLE: &str = "Open one focused project window, or start with the Project \
    Creator and let it shape a new workspace around what you’re building.";

/// What the Recent section says before there are recent projects.
pub(crate) const NO_RECENTS: &str = "Your recent projects will appear here.";

/// What screen readers hear while the recents load.
pub(crate) const LOADING: &str = "Loading your recent projects…";

/// The key that starts a new project: Cmd+N on macOS, Ctrl+N elsewhere.
pub(crate) const NEW_PROJECT_SHORTCUT: KeyboardShortcut =
    KeyboardShortcut::new(Modifiers::COMMAND, Key::N);

/// The key that opens a folder: Cmd+O on macOS, Ctrl+O elsewhere.
pub(crate) const OPEN_FOLDER_SHORTCUT: KeyboardShortcut =
    KeyboardShortcut::new(Modifiers::COMMAND, Key::O);

/// Which page the start screen shows.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub(crate) enum StartPage {
    /// The title, the primary cards and the recent projects.
    #[default]
    Home,
    /// The New project brief.
    NewProject(Box<NewProjectDraft>),
}

/// A project the New project page created, as the window opens it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Created {
    /// The name the user gave it.
    pub(crate) name: String,
    /// The brief, if they wrote one.
    pub(crate) brief: Option<String>,
}

/// The start page's state.
#[derive(Debug, Default)]
pub(crate) struct StartScreen {
    /// The recent projects, most recent first, or `None` while they load.
    pub(crate) recents: Option<Vec<ProjectCard>>,
    /// Where new projects are created.
    pub(crate) projects_folder: Option<PathBuf>,
    /// Which page it shows.
    pub(crate) page: StartPage,
    /// The launcher's last refusal on the home page, in plain words.
    pub(crate) refusal: Option<String>,
    /// Whether a project is being opened or created.
    pub(crate) opening: bool,
    /// The missing project whose folder the user is locating: the folder
    /// they choose replaces it in the recents.
    pub(crate) locating: Option<PathBuf>,
    /// The card to give keyboard focus on the next frame, by its place:
    /// 0 is New project, 1 Open a folder, then the recents in order.
    pub(crate) focus: Option<usize>,
    /// Commands for the launcher, sent after the frame.
    pub(crate) outbox: Vec<LauncherCommand>,
    /// The projects being set up in this window's background, by folder,
    /// as their cards show them; the shell refreshes it every frame.
    pub(crate) busy: BTreeMap<PathBuf, Busy>,
    /// Which example brief the New project page shows in this window.
    pub(crate) example: usize,
}

impl StartScreen {
    /// A fresh start page, asking for the recent projects, with the first
    /// example brief.
    pub(crate) fn new() -> Self {
        Self {
            outbox: vec![LauncherCommand::LoadRecents],
            ..Self::default()
        }
    }

    /// A fresh start page for a window that just opened, as [`Self::new`],
    /// its example brief picked by the wall clock so windows vary; on the
    /// New project page when `new_project` asks for it.
    pub(crate) fn opened(new_project: bool) -> Self {
        let since = SystemTime::now().duration_since(UNIX_EPOCH);
        let example = since.map_or(0, |since| since.as_secs() as usize);
        let mut screen = Self::new();
        screen.example = example;
        if new_project {
            screen.new_project();
        }
        screen
    }

    /// The window title while the start page shows.
    pub(crate) fn title(&self) -> String {
        match self.page {
            StartPage::Home => crate::APP_NAME.to_string(),
            StartPage::NewProject(_) => format!("New project — {}", crate::APP_NAME),
        }
    }

    /// Show the New project page, keeping what it holds if it is open.
    pub(crate) fn new_project(&mut self) {
        if self.page == StartPage::Home {
            self.page = StartPage::NewProject(Box::new(NewProjectDraft {
                example: self.example,
                ..NewProjectDraft::default()
            }));
        }
    }

    /// Ask for the folder picker, to open a folder as a project.
    pub(crate) fn pick_folder(&mut self) {
        self.refusal = None;
        self.outbox
            .push(LauncherCommand::PickFolder(PickPurpose::OpenProject));
    }

    /// Apply what the launcher answered. A chosen folder to open is asked
    /// for; an opened project is left to the shell.
    pub(crate) fn apply(&mut self, event: LauncherEvent) {
        match event {
            LauncherEvent::Recents(cards) => self.recents = Some(cards),
            LauncherEvent::Defaults { projects_folder } => {
                self.projects_folder = Some(projects_folder);
            }
            LauncherEvent::FolderPicked {
                purpose: PickPurpose::OpenProject,
                path: Some(path),
            } => {
                if let Some(old) = self.locating.take() {
                    self.outbox.push(LauncherCommand::Forget(old));
                }
                self.open(path);
            }
            LauncherEvent::FolderPicked {
                purpose: PickPurpose::NewProjectLocation,
                path: Some(path),
            } => {
                if let StartPage::NewProject(draft) = &mut self.page {
                    draft.located(path);
                }
            }
            LauncherEvent::FolderPicked { .. } => self.locating = None,
            LauncherEvent::ProjectOpened { .. }
            | LauncherEvent::UserSetup(_)
            | LauncherEvent::BundleItems(_)
            | LauncherEvent::BundleBuilt(_)
            | LauncherEvent::BundleFiles { .. }
            | LauncherEvent::Crashes(_)
            | LauncherEvent::OpenInBrowser { .. }
            | LauncherEvent::ProviderDone { .. } => {}
            LauncherEvent::Refused { about, message } => {
                self.opening = false;
                match &mut self.page {
                    StartPage::NewProject(draft) => draft.refused(about, message),
                    StartPage::Home => self.refusal = Some(message),
                }
            }
        }
    }

    /// Ask the launcher to open the project at `path`.
    pub(crate) fn open(&mut self, path: PathBuf) {
        self.opening = true;
        self.refusal = None;
        self.outbox.push(LauncherCommand::OpenProject(path));
    }

    /// The project the New project page created, now that it opens: its
    /// name and brief. The page goes back home behind it.
    pub(crate) fn take_created(&mut self) -> Option<Created> {
        let StartPage::NewProject(draft) = std::mem::take(&mut self.page) else {
            return None;
        };
        let brief = draft.brief.trim();
        Some(Created {
            name: draft.name.trim().to_string(),
            brief: (!brief.is_empty()).then(|| brief.to_string()),
        })
    }
}

/// Draw the start page, and the Settings dialog's user sections when it is
/// open.
pub(crate) fn show(ui: &mut Ui, screen: &mut StartScreen, _shell: &mut ShellCtx<'_>) {
    if ui.input_mut(|input| input.consume_shortcut(&NEW_PROJECT_SHORTCUT)) {
        screen.new_project();
    }
    if ui.input_mut(|input| input.consume_shortcut(&OPEN_FOLDER_SHORTCUT)) {
        screen.pick_folder();
    }
    // The page is taken while it draws, and put back unless it was left.
    match std::mem::take(&mut screen.page) {
        StartPage::Home => home::show(ui, screen),
        StartPage::NewProject(mut draft) => {
            if new_project::show(ui, screen, &mut draft) {
                screen.page = StartPage::NewProject(draft);
            }
        }
    }
}
