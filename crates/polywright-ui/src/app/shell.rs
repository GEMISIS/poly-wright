//! The shell around the screen: the menus (kept in sync with the native menu
//! bar, or drawn as a strip in the window), every menu command, the About
//! and Settings dialogs, and what the launcher says that is not the start
//! page's to handle.

use std::path::PathBuf;

use eframe::egui::{self, Key, KeyboardShortcut, Modifiers, OpenUrl, Ui, ViewportCommand};
use polywright_audio::Cue;
use polywright_core::diagnostics::CrashReport;
use polywright_core::launcher::{
    LauncherCommand, LauncherEvent, LauncherSubject, PickPurpose, WindowRequest,
};

use super::PolyWrightApp;
use crate::menu::{
    self, MenuAction, MenuState, ProjectMenu, RELEASE_NOTES_URL, REPOSITORY_URL, RecentItem,
    menu_model,
};
use crate::screens::Screen;
use crate::screens::about::{self, About};
use crate::screens::project::ProjectMode;
use crate::screens::report::crash::{self as crash_prompt, Choice};
use crate::screens::report::{self, Report};
use crate::screens::settings::{self, SettingsSection};
use crate::views::conversation::REPORT_BUG_PROMPT;
use crate::views::settings_view::{
    FolderState, Locations, ProjectCtx, UserCtx, project_section, user_section,
};
use crate::views::{Out, Page, UiState};

/// F12, which shows and hides the debug window from anywhere; the menus
/// carry Cmd+Option+I (Ctrl+Alt+I elsewhere), since F12 is a media key on
/// a Mac keyboard.
pub(crate) const DEBUG_KEY: KeyboardShortcut = KeyboardShortcut::new(Modifiers::NONE, Key::F12);

/// What the shell keeps beyond the screen.
pub(crate) struct Shell {
    /// The projects folder, and a change of it in flight.
    pub(crate) folder: FolderState,
    /// Where things are stored, for Settings > Advanced.
    pub(crate) locations: Locations,
    /// The About dialog, while it is open.
    pub(crate) about: Option<About>,
    /// The recent projects, for File > Open Recent.
    pub(crate) recents: Vec<RecentItem>,
    /// The menus as last drawn or sent to the native menu bar.
    pub(crate) menus: Vec<menu::Menu>,
    /// Commands for the launcher, sent after the frame.
    pub(crate) launcher: Vec<LauncherCommand>,
    /// The Report a problem dialog, while it is open.
    pub(crate) report: Option<Report>,
    /// The crash reports the user has not dismissed, newest first.
    pub(crate) crashes: Vec<CrashReport>,
    /// Whether the crash prompt was answered in this window, so it does not
    /// ask again until the next launch.
    pub(crate) crash_answered: bool,
    /// Whether the crash prompt has shown in this window.
    pub(crate) crash_offered: bool,
    /// Sign-in pages the launcher asked to open, opened on the next frame.
    pub(crate) urls: Vec<String>,
}

/// What the shell asks the launcher as a window opens, beside the
/// welcome's own first requests.
pub(crate) const FIRST_COMMANDS: [LauncherCommand; 1] = [LauncherCommand::LoadCrashes];

impl Shell {
    /// The shell of a new window, knowing where this system stores things.
    pub(crate) fn new(locations: Locations) -> Self {
        Self {
            folder: FolderState::default(),
            locations,
            about: None,
            recents: Vec::new(),
            menus: Vec::new(),
            launcher: Vec::new(),
            report: None,
            crashes: Vec::new(),
            crash_answered: false,
            crash_offered: false,
            urls: Vec::new(),
        }
    }
}

impl PolyWrightApp {
    /// Open the About dialog. The menus call this.
    pub fn open_about(&mut self) {
        self.shell.about = Some(About::default());
    }

    /// Whether the About dialog is open.
    pub fn about_open(&self) -> bool {
        self.shell.about.is_some()
    }

    /// Open the Report a problem dialog, about this window's project if it
    /// shows one. Help > Report a Bug… and About call this.
    pub fn open_report(&mut self) {
        self.open_report_with(Vec::new());
    }

    /// Open the Report a problem dialog with the crash reports `crashes`
    /// chosen.
    fn open_report_with(&mut self, crashes: Vec<String>) {
        let (report, list) = Report::new(self.project_root(), crashes);
        self.shell.report = Some(report);
        self.shell.launcher.push(list);
    }

    /// Whether the Report a problem dialog is open.
    pub fn report_open(&self) -> bool {
        self.shell.report.is_some()
    }

    /// Whether the crash prompt shows: there are crashes to report, the
    /// user has not answered it, and nothing else is in front. It waits for
    /// first-run setup, and shows over the setup sheet.
    pub fn crash_prompt_open(&self) -> bool {
        !self.shell.crashes.is_empty()
            && !self.shell.crash_answered
            && self.shell.report.is_none()
            && self.shell.about.is_none()
            && self.settings.is_none()
            && !self.welcome.covers_screen()
    }

    /// The folder of the project this window shows, if any.
    fn project_root(&self) -> Option<PathBuf> {
        match &self.screen {
            Screen::Start(_) => None,
            Screen::Project(project) => Some(project.project.root.clone()),
        }
    }

    /// Open the Report dialog with a draft the Project Agent sent, if one
    /// is waiting and no report is open.
    fn take_draft(&mut self) {
        let root = self.project_root();
        let Screen::Project(project) = &mut self.screen else {
            return;
        };
        if self.shell.report.is_some() {
            return;
        }
        if let Some(draft) = project.model.bug_report.draft.take() {
            let conversation = project.model.conversation.id.clone();
            let (report, list) = Report::drafted(root, draft, conversation);
            self.shell.report = Some(report);
            self.shell.launcher.push(list);
        }
    }

    /// Keep the Report dialog in step with the project's service: whether
    /// the task runner can reach GitHub, and how filing went.
    fn sync_report(&mut self) {
        let Some(report) = self.shell.report.as_mut() else {
            return;
        };
        let news = match &self.screen {
            Screen::Project(project) => Some(&project.model.bug_report),
            Screen::Start(_) => None,
        };
        report.github = news.is_some_and(|news| news.github_mcp);
        let refusal = news.and_then(|news| news.refusal.as_ref());
        let filed = news.and_then(|news| news.filed.as_ref());
        report.filing_news(refusal, filed);
    }

    /// The user answered the crash prompt.
    fn crash_chosen(&mut self, choice: Choice) {
        self.shell.crash_answered = true;
        match choice {
            Choice::Create => {
                let ids = self
                    .shell
                    .crashes
                    .iter()
                    .map(|crash| crash.id.clone())
                    .collect();
                self.open_report_with(ids);
            }
            Choice::NotNow => {}
            Choice::Dismiss => {
                let dismissals = self
                    .shell
                    .crashes
                    .iter()
                    .map(|crash| LauncherCommand::DismissCrash(crash.id.clone()));
                self.shell.launcher.extend(dismissals);
            }
        }
    }

    /// Everything the menus depend on now.
    fn menu_state(&self, ctx: &egui::Context) -> MenuState {
        let project = match &self.screen {
            Screen::Start(_) => None,
            Screen::Project(project) => Some(ProjectMenu {
                workspace: project.mode == ProjectMode::Workspace,
                drawer_open: project.ui_state.drawer_open,
                nav_visible: !project.ui_state.nav_hidden,
                panels: project.panel_items(),
            }),
        };
        MenuState {
            mac: ctx.os() == egui::os::OperatingSystem::Mac,
            recents: self.shell.recents.clone(),
            dev_build: self.dev_build,
            debug_open: self.prefs.debug_window,
            full_screen: ctx.input(|input| input.viewport().fullscreen.unwrap_or(false)),
            project,
        }
    }

    /// The menus as the window stands now.
    pub(super) fn menus(&self, ctx: &egui::Context) -> Vec<menu::Menu> {
        menu_model(&self.menu_state(ctx))
    }

    /// Send the menus to the native menu bar if they changed this frame:
    /// in place when only labels, enabled and check states changed, else
    /// rebuilt (counted at `now`, for the debug window). Called once the
    /// frame is drawn, so the bar shows what the window shows without
    /// waiting for another frame.
    pub(super) fn sync_menus(&mut self, ctx: &egui::Context, now: f64) {
        let menus = self.menus(ctx);
        if menus != self.shell.menus {
            if let Some(native) = self.services.native_menu.as_mut() {
                match menu::diff::diff(&self.shell.menus, &menus) {
                    Some(changes) => native.update(&changes),
                    None => {
                        native.sync(&menus);
                        self.menu_rebuilds.record(now);
                    }
                }
            }
            self.shell.menus = menus;
        }
    }

    /// What the native menu and the keyboard asked for: F12 in a
    /// development build, and the menus' own shortcuts when no native menu
    /// bar handles them.
    pub(super) fn commands(
        &mut self,
        ctx: &egui::Context,
        menus: &[menu::Menu],
    ) -> Vec<MenuAction> {
        let native = self.services.native_menu.as_mut();
        let in_window = native.is_none();
        let mut actions = native.map(|menu| menu.take_actions()).unwrap_or_default();
        if self.dev_build && ctx.input_mut(|input| input.consume_shortcut(&DEBUG_KEY)) {
            actions.push(MenuAction::ToggleDebug);
        }
        if in_window {
            for (shortcut, action) in menu::shortcuts(menus) {
                if ctx.input_mut(|input| input.consume_shortcut(&shortcut)) {
                    actions.push(action);
                }
            }
        }
        actions
    }

    /// Draw the menu strip where menus live in the window (no native menu
    /// bar, and not macOS), returning the command chosen from it.
    pub(super) fn strip(&mut self, ui: &mut Ui, menus: &[menu::Menu]) -> Option<MenuAction> {
        let mac = ui.ctx().os() == egui::os::OperatingSystem::Mac;
        if self.services.native_menu.is_some() || mac {
            return None;
        }
        menu::strip::show(ui, menus)
    }

    /// Apply one menu command.
    pub(super) fn apply_action(&mut self, ctx: &egui::Context, action: MenuAction) {
        match action {
            MenuAction::About => self.open_about(),
            MenuAction::Settings => self.open_settings(None),
            MenuAction::Quit | MenuAction::CloseWindow => {
                ctx.send_viewport_cmd(ViewportCommand::Close);
            }
            MenuAction::NewProject => self.new_project(),
            MenuAction::OpenFolder => self.open_folder(),
            MenuAction::OpenRecent(path) => self.open_recent(path),
            MenuAction::ClearRecents => self.shell.launcher.push(LauncherCommand::ClearRecents),
            MenuAction::NewWindow => self
                .shell
                .launcher
                .push(LauncherCommand::OpenWindow(WindowRequest::Start)),
            MenuAction::CloseProject => {
                if matches!(self.screen, Screen::Project(_)) {
                    self.close_project();
                }
            }
            MenuAction::ToggleDebug => {
                // Only a development build has the debug window to show.
                self.prefs.debug_window = self.dev_build && !self.prefs.debug_window;
            }
            MenuAction::ToggleFullScreen => {
                let full = ctx.input(|input| input.viewport().fullscreen.unwrap_or(false));
                ctx.send_viewport_cmd(ViewportCommand::Fullscreen(!full));
            }
            MenuAction::Minimize => ctx.send_viewport_cmd(ViewportCommand::Minimized(true)),
            MenuAction::Zoom => {
                let zoomed = ctx.input(|input| input.viewport().maximized.unwrap_or(false));
                ctx.send_viewport_cmd(ViewportCommand::Maximized(!zoomed));
            }
            MenuAction::ReportBug => self.open_report(),
            MenuAction::ReportBugWithAgent => self.on_project(Box::new(|ui| {
                ui.ask_agent(Some(REPORT_BUG_PROMPT));
            })),
            MenuAction::OpenGitHub => ctx.open_url(OpenUrl::new_tab(REPOSITORY_URL)),
            MenuAction::ReleaseNotes => ctx.open_url(OpenUrl::new_tab(RELEASE_NOTES_URL)),
            MenuAction::ToggleDrawer => {
                self.on_project(Box::new(|ui| ui.drawer_open = !ui.drawer_open));
            }
            MenuAction::ToggleNav => self.on_project(Box::new(|ui| ui.nav_hidden = !ui.nav_hidden)),
            MenuAction::ShowProjectStart => self.show_page(Page::ProjectStart),
            MenuAction::ShowPanel(id) => self.show_page(Page::Panel(id)),
            MenuAction::ShowHistory => self.show_page(Page::History),
            MenuAction::ShowDecisions => self.show_page(Page::Decisions),
        }
    }

    /// Show `page`, in a project window.
    fn show_page(&mut self, page: Page) {
        self.on_project(Box::new(move |ui| ui.page = page));
    }

    /// Change the project window's state with `change`; on the start page
    /// there is nothing to change.
    fn on_project(&mut self, change: Box<dyn FnOnce(&mut UiState) + '_>) {
        match &mut self.screen {
            Screen::Project(project) => change(&mut project.ui_state),
            Screen::Start(_) => tracing::debug!("a project command on the start page"),
        }
    }

    /// File > New Project…: the New project form on the start page, or a
    /// new window on it from a project.
    fn new_project(&mut self) {
        match &mut self.screen {
            Screen::Start(start) => start.new_project(),
            Screen::Project(_) => self
                .shell
                .launcher
                .push(LauncherCommand::OpenWindow(WindowRequest::NewProject)),
        }
    }

    /// File > Open Folder…: the folder picker, for the start page or, from
    /// a project, for a window of its own.
    fn open_folder(&mut self) {
        match &mut self.screen {
            Screen::Start(start) => start.pick_folder(),
            Screen::Project(_) => self
                .shell
                .launcher
                .push(LauncherCommand::PickFolder(PickPurpose::OpenProject)),
        }
    }

    /// File > Open Recent: the project in this window from the start page,
    /// or in a window of its own from a project.
    fn open_recent(&mut self, path: PathBuf) {
        let command = match &self.screen {
            Screen::Start(_) => LauncherCommand::OpenProject(path),
            Screen::Project(_) => LauncherCommand::OpenWindow(WindowRequest::Project(path)),
        };
        self.shell.launcher.push(command);
    }

    /// Take what the launcher said that is the shell's: the recents and the
    /// projects folder, a folder picked for the shell, and refusals about
    /// either. Returns the event when the screen should see it too.
    pub(super) fn shell_event(&mut self, event: LauncherEvent, now: f64) -> Option<LauncherEvent> {
        let in_project = matches!(self.screen, Screen::Project(_));
        let folder = &mut self.shell.folder;
        match &event {
            LauncherEvent::Recents(cards) => {
                self.shell.recents = cards
                    .iter()
                    .map(|card| RecentItem {
                        name: card.name.clone(),
                        path: card.path.clone(),
                    })
                    .collect();
            }
            LauncherEvent::Defaults { projects_folder } => {
                folder.loaded(projects_folder.clone(), now);
            }
            LauncherEvent::FolderPicked {
                purpose: PickPurpose::ProjectsFolder,
                path,
            } if folder.picking => {
                if let Some(command) = folder.picked(path.clone()) {
                    self.shell.launcher.push(command);
                }
                return None;
            }
            LauncherEvent::FolderPicked {
                purpose: PickPurpose::OpenProject,
                path: Some(path),
            } if in_project => {
                let window = WindowRequest::Project(path.clone());
                self.shell
                    .launcher
                    .push(LauncherCommand::OpenWindow(window));
                return None;
            }
            LauncherEvent::Refused {
                about: LauncherSubject::Settings,
                message,
            } => {
                folder.refused(message.clone());
                return None;
            }
            LauncherEvent::BundleItems(items) => {
                if let Some(report) = self.shell.report.as_mut() {
                    report.listed(items.clone());
                }
                return None;
            }
            LauncherEvent::BundleBuilt(result) => {
                if let Some(report) = self.shell.report.as_mut() {
                    let follow = report.built(result.clone());
                    self.shell.launcher.extend(follow);
                }
                return None;
            }
            LauncherEvent::BundleFiles { path, files } => {
                if let Some(report) = self.shell.report.as_mut() {
                    report.files_read(path, files.clone());
                }
                return None;
            }
            LauncherEvent::OpenInBrowser { url } => {
                if crate::views::messages::safe_url(url) {
                    self.shell.urls.push(url.clone());
                }
                return None;
            }
            LauncherEvent::Crashes(crashes) => {
                // Fields are plain identifiers: see `polywright_core::store`.
                let count = crashes.len();
                tracing::info!(count, "crash reports to offer");
                self.shell.crashes = crashes.clone();
                return None;
            }
            LauncherEvent::Refused {
                about: LauncherSubject::Picker,
                message,
            } if folder.picking => {
                folder.refused(message.clone());
                return None;
            }
            _ => {}
        }
        Some(event)
    }

    /// Send what the shell queued for the launcher.
    pub(super) fn send_shell_commands(&mut self) {
        for command in std::mem::take(&mut self.shell.launcher) {
            if !self.services.launcher.send(command) {
                tracing::warn!("the launcher has stopped");
            }
        }
    }

    /// Draw the About and Settings dialogs when they are open, returning the
    /// cues auditioned in Settings.
    pub(super) fn dialogs(&mut self, ui: &mut Ui, now: f64) -> Vec<Cue> {
        if about::show(ui, &mut self.shell.about) {
            self.open_report();
        }
        self.take_draft();
        self.sync_report();
        let mut commands = Vec::new();
        let mut out = report::view::Outs {
            launcher: &mut self.shell.launcher,
            commands: &mut commands,
        };
        report::show(ui, &mut self.shell.report, &mut out);
        if let Screen::Project(project) = &mut self.screen {
            project.outbox.extend(commands);
        }
        let offering = self.crash_prompt_open();
        if offering && !self.shell.crash_offered {
            tracing::info!("offering to report a crash");
        }
        self.shell.crash_offered |= offering;
        if offering
            && let Some(choice) =
                crash_prompt::show(ui, &self.shell.crashes, std::time::SystemTime::now())
        {
            self.crash_chosen(choice);
        }
        let mut auditioned = Vec::new();
        let mut again = false;
        // Over first-run setup, Settings shows the user's own sections, as
        // the start page does, whichever screen is behind it.
        let onboarding = self.welcome.covers_screen();
        let mut user = UserCtx {
            prefs: &mut self.prefs,
            folder: &mut self.shell.folder,
            launcher: &mut self.shell.launcher,
            stats: &self.stats,
            dev_build: self.dev_build,
            auditioned: &mut auditioned,
            locations: &self.shell.locations,
            now,
            setup_again: &mut again,
            setup: self.welcome.setup.as_mut(),
            onboarding,
        };
        match &mut self.screen {
            Screen::Project(project) if !onboarding => {
                let screen = &mut **project;
                let mut out = Out {
                    outbox: &mut screen.outbox,
                };
                let mut ctx = ProjectCtx {
                    setup: &screen.model.setup,
                    config: screen.model.project_config.as_ref(),
                    ui_state: &mut screen.ui_state,
                    out: &mut out,
                };
                settings::show(
                    ui,
                    &mut self.settings,
                    &SettingsSection::ALL,
                    &mut |ui, section| {
                        project_section(ui, section, &mut user, &mut ctx);
                    },
                );
            }
            Screen::Start(_) | Screen::Project(_) => {
                settings::show(
                    ui,
                    &mut self.settings,
                    &SettingsSection::USER,
                    &mut |ui, section| {
                        user_section(ui, section, &mut user);
                    },
                );
            }
        }
        if again {
            self.run_setup_again();
        }
        auditioned
    }
}
