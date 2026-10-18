//! The application: the window's screen, the shell around it, the frame
//! loop and persistence.
//!
//! Each frame:
//!
//! 1. applies what the native menu and the keyboard asked for;
//! 2. on a project screen, applies every event its service has sent since
//!    the last frame, through the pure reducer in [`crate::model`];
//! 3. draws the screen and the debug window, collecting commands and
//!    requests as controls fire;
//! 4. sends the commands, showing their pending state at once, and applies
//!    the requests (closing a project, opening one);
//! 5. keeps the window title and theme in step, schedules the next repaint
//!    only if something needs one, and plays the frame's chime only when the
//!    user turned it on and the window is in the background.

use std::time::{Duration, SystemTime};

use eframe::egui::{self, Key, KeyboardShortcut, Modifiers, ViewportCommand};
use polywright_audio::Cue;
use polywright_core::launcher::{LauncherEvent, LauncherLink};
use polywright_core::{Project, WorkerLink};

use crate::LaunchConfig;
use crate::debug::{self, DebugOut};
use crate::frame_stats::FrameStats;
use crate::launch::{BudgetStep, FrameBudget};
use crate::menu::{MenuAction, NativeMenu};
use crate::prefs::Prefs;
use crate::screens::project::{ProjectMode, ProjectScreen};
use crate::screens::settings::SettingsSection;
use crate::screens::start::{self, Created, StartScreen};
use crate::screens::{Screen, ShellCtx, ShellRequest};
use crate::theme;
use crate::views::Page;

/// How often eframe saves the preferences while the window is open.
///
/// eframe's default is 30 seconds, and a process stopped with Ctrl-C never
/// gets the save eframe makes on a clean close, so a change could be lost.
/// Saving writes a small file on eframe's own background thread, and only
/// when something changed.
pub(crate) const AUTO_SAVE_INTERVAL: Duration = Duration::from_secs(2);

/// The keys that show or hide the debug window from anywhere: F12, and
/// Cmd+Option+I on macOS (Ctrl+Alt+I elsewhere), since F12 is a media key
/// on a Mac keyboard.
pub(crate) const DEBUG_SHORTCUTS: [KeyboardShortcut; 2] = [
    KeyboardShortcut::new(Modifiers::NONE, Key::F12),
    KeyboardShortcut::new(Modifiers::COMMAND.plus(Modifiers::ALT), Key::I),
];

/// The key that opens Settings: Cmd+, on macOS, Ctrl+, elsewhere. The menu
/// bar shows it beside Settings….
pub(crate) const SETTINGS_SHORTCUT: KeyboardShortcut =
    KeyboardShortcut::new(Modifiers::COMMAND, Key::Comma);

/// Where the shell sends sound cues, with the volume to play them at.
///
/// The shell calls it only for the background chime (and for auditioning
/// cues in the debug window). The binary wires it to the audio device;
/// tests record what it receives.
pub type CueSink = Box<dyn Fn(Cue, f32) + Send>;

/// Starts a project's service on a background thread and returns the link
/// to it. Dropping the link stops the service.
pub type OpenProject = Box<dyn Fn(Project) -> WorkerLink>;

/// What the shell needs from the outside world.
pub struct Services {
    /// The launcher: recent projects, the folder picker, opening and
    /// creating projects. Always present.
    pub launcher: LauncherLink,
    /// Starts a project's service.
    pub open_project: OpenProject,
    /// The platform's menu bar, on macOS; `None` elsewhere and in tests.
    pub native_menu: Option<Box<dyn NativeMenu>>,
}

/// The PolyWright shell.
pub struct PolyWrightApp {
    /// What the window shows.
    screen: Screen,
    /// The Settings dialog's section, while it is open.
    settings: Option<SettingsSection>,
    services: Services,
    cues: CueSink,
    prefs: Prefs,
    /// The preferences as last saved, or as loaded.
    saved: Prefs,
    /// Whether eframe has storage to save preferences in.
    persistent: bool,
    /// The appearance last applied to the context.
    appearance: theme::Appearance,
    /// The window title last sent.
    title: String,
    stats: FrameStats,
    budget: FrameBudget,
    /// When the process started, for the time-to-first-frame log line.
    launched_at: std::time::Instant,
    /// Whether the first frame was logged.
    started: bool,
    /// The last frame whose timing was recorded. egui can run the ui twice
    /// in one frame, and a frame must be measured once.
    measured_frame: Option<u64>,
}

impl PolyWrightApp {
    /// Build the shell.
    ///
    /// `ctx` is the window's egui context, used to install the theme;
    /// `storage` holds preferences from the last run, if any. With a project
    /// in `config` the window opens on it, otherwise on the start page.
    pub fn new(
        ctx: &egui::Context,
        storage: Option<&dyn eframe::Storage>,
        config: LaunchConfig,
        services: Services,
        cues: CueSink,
    ) -> Self {
        let mut prefs = Prefs::load(storage);
        if config.debug_ui {
            prefs.debug_window = true;
        }
        theme::install(ctx, prefs.appearance);
        let new_project = config.creator && config.project.is_none();
        let mut app = Self {
            screen: Screen::Start(StartScreen::new(new_project)),
            settings: None,
            services,
            cues,
            saved: prefs.clone(),
            appearance: prefs.appearance,
            prefs,
            persistent: storage.is_some(),
            title: crate::APP_NAME.to_string(),
            stats: FrameStats::default(),
            budget: FrameBudget::new(config.exit_after_frames),
            launched_at: config.launched_at,
            started: false,
            measured_frame: None,
        };
        if let Some(project) = config.project {
            app.open_project(project, config.creator);
        }
        app
    }

    /// Open `project` in this window, replacing whatever it showed: on the
    /// Project Creator when it was just created (`new`), otherwise on its
    /// workspace, or on setting it up when it has no `.polywright/` yet.
    pub fn open_project(&mut self, project: Project, new: bool) {
        let link = (self.services.open_project)(project.clone());
        let screen = ProjectScreen::new(project, link, new, &mut self.prefs);
        self.screen = Screen::Project(Box::new(screen));
    }

    /// Open `project`, which the start page's New project page may have
    /// just `created`: under the name the user gave it, with their brief
    /// waiting to start the interview.
    fn open_created(&mut self, mut project: Project, new: bool, created: Option<Created>) {
        let brief = created.and_then(|created| {
            if !created.name.is_empty() {
                project.name = created.name;
            }
            created.brief
        });
        self.open_project(project, new);
        if let Screen::Project(screen) = &mut self.screen
            && let ProjectMode::Creating(flow) = &mut screen.mode
        {
            flow.brief = brief;
        }
    }

    /// Close the project, which stops its service, and show the start page.
    pub fn close_project(&mut self) {
        self.screen = Screen::Start(StartScreen::new(false));
    }

    /// Open the Settings dialog, at `section` or where it was left (General
    /// at first). Menus and links call this.
    pub fn open_settings(&mut self, section: Option<SettingsSection>) {
        self.settings = Some(section.or(self.settings).unwrap_or_default());
    }

    /// The Settings section shown, while the dialog is open.
    pub fn settings_section(&self) -> Option<SettingsSection> {
        self.settings
    }

    /// The window title for what the window shows: `<Project> — PolyWright`,
    /// or `PolyWright` on the start page.
    pub fn title(&self) -> String {
        match &self.screen {
            Screen::Start(start) => start.title(),
            Screen::Project(project) => project.title(),
        }
    }

    /// The one-off work of the first frame: report how long start-up took.
    fn first_frame(&mut self) {
        if !self.started {
            self.started = true;
            let ms = self.launched_at.elapsed().as_secs_f64() * 1000.0;
            tracing::info!(ms, "time to first frame");
        }
    }

    /// Apply what the native menu reports and what the keyboard asks for.
    fn commands(&mut self, ctx: &egui::Context) -> Vec<MenuAction> {
        let mut actions = self
            .services
            .native_menu
            .as_mut()
            .map(|menu| menu.take_actions())
            .unwrap_or_default();
        let debug = ctx.input_mut(|input| {
            DEBUG_SHORTCUTS
                .iter()
                .any(|shortcut| input.consume_shortcut(shortcut))
        });
        if debug {
            actions.push(MenuAction::ToggleDebug);
        }
        if ctx.input_mut(|input| input.consume_shortcut(&SETTINGS_SHORTCUT)) {
            actions.push(MenuAction::Settings);
        }
        actions
    }

    /// Apply one menu command.
    fn apply_action(&mut self, ctx: &egui::Context, action: MenuAction) {
        match (action, &mut self.screen) {
            (MenuAction::ToggleDebug, _) => self.prefs.debug_window = !self.prefs.debug_window,
            (MenuAction::CloseProject, Screen::Project(_)) => self.close_project(),
            (MenuAction::CloseWindow | MenuAction::Quit, _) => {
                ctx.send_viewport_cmd(ViewportCommand::Close);
            }
            (MenuAction::Minimize, _) => ctx.send_viewport_cmd(ViewportCommand::Minimized(true)),
            (MenuAction::ToggleFullScreen, _) => {
                let full = ctx.input(|input| input.viewport().fullscreen.unwrap_or(false));
                ctx.send_viewport_cmd(ViewportCommand::Fullscreen(!full));
            }
            (MenuAction::ToggleDrawer, Screen::Project(project)) => {
                project.ui_state.drawer_open = !project.ui_state.drawer_open;
            }
            (MenuAction::ShowProjectStart, Screen::Project(project)) => {
                project.ui_state.page = Page::ProjectStart;
            }
            (MenuAction::ShowChanges, Screen::Project(project)) => {
                project.ui_state.page = Page::Changes;
            }
            (MenuAction::ShowDecisions, Screen::Project(project)) => {
                project.ui_state.page = Page::Decisions;
            }
            (MenuAction::Settings, _) => self.open_settings(None),
            (MenuAction::NewProject, Screen::Start(start)) => start.new_project(),
            (MenuAction::OpenFolder, Screen::Start(start)) => start.pick_folder(),
            (other, _) => tracing::debug!(?other, "a menu command with nothing to do here"),
        }
    }

    /// Apply what the launcher answered: an opened project replaces the
    /// start page; the rest is the start page's.
    fn launcher_events(&mut self) {
        for event in self.services.launcher.drain() {
            match (event, &mut self.screen) {
                (LauncherEvent::ProjectOpened { project, new }, screen) => {
                    let created = match screen {
                        Screen::Start(start) if new => start.take_created(),
                        _ => None,
                    };
                    self.open_created(project, new, created);
                }
                (event, Screen::Start(start)) => start.apply(event),
                (event, Screen::Project(_)) => {
                    tracing::debug!(?event, "a launcher answer for a window showing a project");
                }
            }
        }
    }

    /// Send what the start page queued for the launcher.
    fn send_launcher_commands(&mut self) {
        if let Screen::Start(start) = &mut self.screen {
            for command in std::mem::take(&mut start.outbox) {
                if !self.services.launcher.send(command) {
                    tracing::warn!("the launcher has stopped");
                }
            }
        }
    }

    /// Apply what the screen asked for this frame.
    fn apply_requests(&mut self, requests: Vec<ShellRequest>) {
        for request in requests {
            match request {
                ShellRequest::CloseProject => self.close_project(),
            }
        }
    }

    /// Record the CPU time eframe reports during `frame` (it is the previous
    /// frame's), once per frame however many passes the frame takes.
    fn measure(&mut self, frame: u64, cpu_usage: Option<f32>) {
        if self.measured_frame != Some(frame) {
            self.measured_frame = Some(frame);
            self.stats.record(cpu_usage);
        }
    }

    /// Keep the theme and the window title in step with the preferences and
    /// the screen.
    fn sync_window(&mut self, ctx: &egui::Context) {
        if self.prefs.appearance != self.appearance {
            self.appearance = self.prefs.appearance;
            ctx.set_theme(self.appearance.preference());
        }
        let title = self.title();
        if title != self.title {
            ctx.send_viewport_cmd(ViewportCommand::Title(title.clone()));
            self.title = title;
        }
    }

    /// Ask for the next frame only when something needs it.
    fn schedule_repaint(&mut self, ctx: &egui::Context, frame: u64, now: f64) {
        if let Screen::Project(project) = &self.screen
            && let Some(secs) = project.next_expiry(now)
        {
            ctx.request_repaint_after_secs(secs as f32);
        }
        // eframe saves only from a frame, so a changed preference asks for
        // one after the save interval, in case nothing else draws one.
        if self.persistent && self.prefs != self.saved {
            ctx.request_repaint_after(AUTO_SAVE_INTERVAL);
        }
        match self.budget.step(frame) {
            BudgetStep::KeepGoing => ctx.request_repaint(),
            BudgetStep::Close => {
                tracing::info!(frame, "frame budget reached: closing the window");
                ctx.send_viewport_cmd(ViewportCommand::Close);
            }
            BudgetStep::Unlimited | BudgetStep::Closed => {}
        }
    }

    /// Play the frame's background chime: only when the user turned it on
    /// and the window is not focused, since a sound for something the user
    /// is watching is noise. Cues auditioned in the debug window always
    /// play.
    fn play(&mut self, ctx: &egui::Context, cues: Vec<Cue>, auditioned: Vec<Cue>) {
        let unfocused = ctx.input(|input| input.viewport().focused) == Some(false);
        if self.prefs.background_chime && unfocused {
            for cue in cues {
                (self.cues)(cue, self.prefs.volume);
            }
        }
        for cue in auditioned {
            (self.cues)(cue, self.prefs.volume);
        }
    }
}

impl eframe::App for PolyWrightApp {
    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        let now = ctx.input(|input| input.time);
        // Counting the first frame as 1; a second pass of a frame repeats it.
        let frame_number = ctx.cumulative_frame_nr() + 1;
        self.first_frame();
        self.measure(frame_number, frame.info().cpu_usage);
        for action in self.commands(&ctx) {
            self.apply_action(&ctx, action);
        }
        self.launcher_events();

        let mut requests = Vec::new();
        let mut shell = ShellCtx {
            prefs: &mut self.prefs,
            settings: &mut self.settings,
            requests: &mut requests,
            now,
            wall: SystemTime::now(),
        };
        let cues = match &mut self.screen {
            Screen::Start(screen) => {
                start::show(ui, screen, &mut shell);
                Vec::new()
            }
            Screen::Project(project) => {
                project.update(now);
                project.show(ui, &mut shell);
                project.finish_frame();
                project.take_cues()
            }
        };
        let mut debug_out = DebugOut::default();
        debug::window(&ctx, &mut self.prefs, &self.stats, &mut debug_out);

        self.apply_requests(requests);
        self.send_launcher_commands();
        self.sync_window(&ctx);
        self.schedule_repaint(&ctx, frame_number, now);
        self.play(&ctx, cues, debug_out.auditioned);
    }

    fn save(&mut self, storage: &mut dyn eframe::Storage) {
        self.prefs.save(storage);
        self.saved = self.prefs.clone();
    }

    fn auto_save_interval(&self) -> Duration {
        AUTO_SAVE_INTERVAL
    }
}

#[cfg(test)]
mod tests;
