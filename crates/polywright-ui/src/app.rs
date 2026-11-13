//! The application: the window's screen, the shell around it, the frame
//! loop and persistence.
//!
//! Before the screen comes the welcome (see [`crate::welcome`]): first-run
//! setup over the whole window, or a sheet for whatever PolyWright needs
//! that is missing.
//!
//! Each frame:
//!
//! 1. applies what the native menu and the keyboard asked for;
//! 2. on a project screen, applies every event its service has sent since
//!    the last frame, through the pure reducer in [`crate::model`];
//! 3. draws the screen and, in a development build, the debug window,
//!    collecting commands and requests as controls fire;
//! 4. sends the commands, showing their pending state at once, and applies
//!    the requests (closing a project, opening one);
//! 5. keeps the window title and theme in step, schedules the next repaint
//!    only if something needs one, and plays the frame's chime only when the
//!    user turned it on and the window is in the background.

use std::time::{Duration, SystemTime};

use eframe::egui::{self, ViewportCommand};
use polywright_audio::Cue;
use polywright_core::launcher::{LauncherCommand, LauncherEvent, LauncherLink};
use polywright_core::{Project, WorkerLink};

use crate::LaunchConfig;
use crate::debug::{self, DebugOut};
use crate::frame_stats::FrameStats;
use crate::launch::{BudgetStep, FrameBudget};
use crate::menu::NativeMenu;
use crate::notify::{Notification, NotificationTarget, Notifier};
use crate::prefs::Prefs;
use crate::screens::project::{ProjectMode, ProjectScreen};
use crate::screens::settings::SettingsSection;
use crate::screens::start::{self, Created, StartScreen};
use crate::screens::{Screen, ShellCtx, ShellRequest};
use crate::sound::{self, SoundOut};
use crate::theme;
use crate::views::settings_view::Locations;
use crate::web::{self, WebPanels};
use crate::welcome::Welcome;
use crate::widgets::{self, indicator::FRAME_SECS};
use shell::Shell;

mod shell;
mod welcome;

/// How often eframe saves the preferences while the window is open.
///
/// eframe's default is 30 seconds, and a process stopped with Ctrl-C never
/// gets the save eframe makes on a clean close, so a change could be lost.
/// Saving writes a small file on eframe's own background thread, and only
/// when something changed.
pub(crate) const AUTO_SAVE_INTERVAL: Duration = Duration::from_secs(2);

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
    /// The web views' host, where the system has a webview; `None`
    /// elsewhere and in tests, which draw web views as placeholders.
    pub web_panels: Option<Box<dyn WebPanels>>,
    /// Desktop notifications, where the system can show them; `None` where
    /// it cannot, and then a toast in the window says what one would have.
    pub notifier: Option<Box<dyn Notifier>>,
    /// Where the sound files the user plays go: the binary's audio output,
    /// a fake in tests. Cues go through the [`CueSink`] beside it.
    pub sound: Box<dyn SoundOut>,
}

/// What the toast says when the window leaves a project being set up.
pub(crate) const SETUP_CONTINUES: &str = "Setup continues. We’ll let you know when it’s ready.";

/// What is said on leaving a project whose setting up is paused: it
/// starts nothing until the user comes back and continues it.
pub(crate) const SETUP_PAUSED: &str = "Setup is paused. Open the project to continue it.";

/// How long a toast stays, in seconds.
pub(crate) const TOAST_SECS: f64 = 4.0;

/// How long a toast takes to fade away at the end, in seconds.
pub(crate) const TOAST_FADE: f64 = 0.4;

/// A brief word at the bottom of the window.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Toast {
    /// What it says.
    pub(crate) text: String,
    /// When it goes, once it has been shown.
    pub(crate) until: Option<f64>,
}

impl Toast {
    fn new(text: &str) -> Self {
        Self {
            text: text.to_string(),
            until: None,
        }
    }
}

/// The PolyWright shell.
pub struct PolyWrightApp {
    /// What the window shows.
    screen: Screen,
    /// The Settings dialog's section, while it is open.
    settings: Option<SettingsSection>,
    /// The menus, the dialogs, and what the launcher tells the shell.
    shell: Shell,
    /// First-run setup and the start-up check, before the screen.
    welcome: Welcome,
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
    /// Whether this is a development build, the only kind that offers the
    /// debug window.
    dev_build: bool,
    /// How the sandbox is marked, or `None` for the real installation.
    sandbox: Option<&'static str>,
    /// The last frame whose timing was recorded. egui can run the ui twice
    /// in one frame, and a frame must be measured once.
    measured_frame: Option<u64>,
    /// Projects whose setting up, or interview, goes on while the window
    /// shows something else, oldest first. Their services keep running.
    background: Vec<ProjectScreen>,
    /// The toast on screen, if one is.
    toast: Option<Toast>,
    /// The web host's counts at the last frame, when there is a host.
    web_stats: Option<panel_web::WebStats>,
    /// How often the native menu bar was rebuilt, for the debug window.
    menu_rebuilds: crate::frame_stats::Rate,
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
        if config.debug_ui && config.dev_build {
            prefs.debug_window = true;
        }
        theme::install(ctx, prefs.appearance);
        let sandbox = config.profile.label();
        crate::launch::remember_sandbox(ctx, sandbox);
        let new_project = config.creator && config.project.is_none();
        let mut app = Self {
            screen: Screen::Start(StartScreen::opened(new_project)),
            settings: None,
            shell: Shell::new(Locations::for_profile(&config.profile)),
            welcome: Welcome::default(),
            services,
            cues,
            saved: prefs.clone(),
            appearance: prefs.appearance,
            prefs,
            persistent: storage.is_some(),
            title: crate::launch::window_title(None, &config.profile),
            stats: FrameStats::default(),
            budget: FrameBudget::new(config.exit_after_frames),
            launched_at: config.launched_at,
            started: false,
            dev_build: config.dev_build,
            sandbox,
            measured_frame: None,
            background: Vec::new(),
            toast: None,
            web_stats: None,
            menu_rebuilds: crate::frame_stats::Rate::default(),
        };
        app.shell.launcher.extend(Welcome::FIRST_COMMANDS);
        app.shell.launcher.extend(shell::FIRST_COMMANDS);
        if let Some(project) = config.project {
            app.open_project(project, config.creator);
        }
        app
    }

    /// Open `project` in this window, in place of whatever it showed: on the
    /// Project Creator when it was just created (`new`), otherwise on its
    /// workspace, or on setting it up when it has no `.polywright/` yet. A
    /// project still being set up in the background comes back as it is:
    /// on its progress while that runs, on the project once it is over.
    pub fn open_project(&mut self, project: Project, new: bool) {
        // The recents change as a project opens, and File > Open Recent
        // lists them in a project window too.
        self.shell.launcher.push(LauncherCommand::LoadRecents);
        let kept = self
            .background
            .iter()
            .position(|kept| kept.project.root == project.root);
        let screen = match kept {
            Some(index) => {
                let mut kept = self.background.remove(index);
                kept.reopened();
                Box::new(kept)
            }
            None => {
                let link = (self.services.open_project)(project.clone());
                Box::new(ProjectScreen::new(project, link, new, &mut self.prefs))
            }
        };
        let left = std::mem::replace(&mut self.screen, Screen::Project(screen));
        self.leave(left);
    }

    /// The window no longer shows `screen`: a project whose setting up or
    /// interview is under way goes on in the background (with a word that
    /// setting up continues, or is paused); anything else closes, which
    /// stops its service.
    fn leave(&mut self, screen: Screen) {
        if let Screen::Project(project) = screen
            && project.keeps_running()
        {
            let creation = &project.model.creation;
            if creation.under_way() {
                let said = match creation.paused {
                    true => SETUP_PAUSED,
                    false => SETUP_CONTINUES,
                };
                self.toast = Some(Toast::new(said));
            }
            self.background.push(*project);
        }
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

    /// Show the start page in place of the project. Its service stops,
    /// unless its setting up or interview is under way: then it goes on in
    /// the background, and opening the project again comes back to it.
    pub fn close_project(&mut self) {
        let left = std::mem::replace(&mut self.screen, Screen::Start(StartScreen::opened(false)));
        self.leave(left);
    }

    /// Open `project`, on screen, again with a new service: the one it had
    /// stopped. Its window goes first, and with it the stopped service's
    /// link, so it is never kept in the background; the window comes back on
    /// the project, as opening it does.
    fn reopen_project(&mut self, project: Project) {
        tracing::info!(project = %project.name, "reopening the project");
        let start = Screen::Start(StartScreen::opened(false));
        drop(std::mem::replace(&mut self.screen, start));
        self.open_project(project, false);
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
    /// or `PolyWright` on the start page, with ` — Sandbox` after
    /// it in the sandbox.
    pub fn title(&self) -> String {
        let title = match &self.screen {
            Screen::Start(start) => start.title(),
            Screen::Project(project) => project.title(),
        };
        crate::launch::sandboxed(title, self.sandbox)
    }

    /// The one-off work of the first frame: report how long start-up took.
    fn first_frame(&mut self) {
        if !self.started {
            self.started = true;
            let ms = self.launched_at.elapsed().as_secs_f64() * 1000.0;
            tracing::info!(ms, "time to first frame");
        }
    }

    /// Apply what the launcher answered: an opened project replaces the
    /// start page; the rest is the start page's.
    fn launcher_events(&mut self, now: f64) {
        for event in self.services.launcher.drain() {
            let Some(event) = self.welcome.apply(event, &mut self.prefs) else {
                continue;
            };
            let Some(event) = self.shell_event(event, now) else {
                continue;
            };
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

    /// Send what the shell and the start page queued for the launcher.
    fn send_launcher_commands(&mut self) {
        self.send_shell_commands();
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
                ShellRequest::ReopenProject(project) => self.reopen_project(project),
                ShellRequest::Reveal(path) => {
                    self.shell.launcher.push(LauncherCommand::Reveal(path));
                }
            }
        }
    }

    /// Tell the web host what the frame showed. While a page has the
    /// keyboard, no egui text field keeps it.
    fn web(&mut self, ctx: &egui::Context, window: &eframe::Frame, now: f64) {
        let Some(host) = self.services.web_panels.as_mut() else {
            return;
        };
        if matches!(self.screen, Screen::Start(_)) {
            web::no_project(ctx);
        }
        let frame = web::frame(ctx, now);
        web::failed(ctx, host.sync(window, &frame));
        // What the panels gave their views goes to the pages, what the
        // pages emitted goes to the panels next frame, and changed files
        // reload the live sites serving them. A page's own failures are
        // the host's log's.
        let (deliveries, files) = web::state(ctx, |web| {
            let deliveries = std::mem::take(&mut web.deliveries);
            (deliveries, std::mem::take(&mut web.files_changed))
        });
        for (key, port, signal) in &deliveries {
            if let Err(why) = host.deliver(key, port, signal) {
                tracing::debug!(%key, %port, %why, "a web view was not given a signal");
            }
        }
        let emitted = host.drain();
        if !emitted.is_empty() {
            web::emitted(ctx, emitted);
            ctx.request_repaint();
        }
        drop(host.take_page_problems());
        if !files.is_empty() {
            host.files_changed(&files);
        }
        if host.focused().is_some() {
            ctx.memory_mut(|memory| memory.stop_text_input());
        }
        if let Some(secs) = host.next_wake() {
            ctx.request_repaint_after(Duration::from_secs_f64(secs));
        }
        self.web_stats = Some(host.stats());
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
        if let Some(secs) = self.welcome.tick(now) {
            ctx.request_repaint_after_secs(secs as f32);
        }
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

    /// Keep the projects in the background going: apply their events, send
    /// their commands, pass on what deserves a notification, and let those
    /// that are done stop. The start page's cards say how each one stands.
    fn background_frame(&mut self, focused: bool, now: f64) {
        let mut notes = Vec::new();
        for kept in &mut self.background {
            kept.update(now);
            kept.finish_frame();
            notes.extend(kept.notifications().into_iter().map(|(note, _)| note));
            // The chime is for the project on screen.
            kept.take_cues();
        }
        self.background.retain(|kept| !kept.settled());
        for note in notes {
            self.deliver(note, focused, true);
        }
        if let Screen::Start(start) = &mut self.screen {
            start.busy = self
                .background
                .iter()
                .map(|kept| (kept.project.root.clone(), kept.busy()))
                .collect();
        }
    }

    /// Pass `note` on: as a desktop notification while the window is in
    /// the background and the user wants them; otherwise, for a project
    /// `behind` the one on screen (or a note toasted even in sight), as a
    /// toast in the window. Never both.
    fn deliver(&mut self, note: Notification, focused: bool, behind: bool) {
        let wanted = !focused && self.prefs.notify;
        match self.services.notifier.as_mut().filter(|_| wanted) {
            Some(notifier) => notifier.notify(note),
            None if behind => self.toast = Some(Toast::new(&note.title)),
            None => {}
        }
    }

    /// Bring the window forward on what each notification the user clicked
    /// opens.
    fn notification_clicks(&mut self, ctx: &egui::Context) {
        let clicked = self
            .services
            .notifier
            .as_mut()
            .map(|notifier| notifier.clicked())
            .unwrap_or_default();
        for target in clicked {
            self.go_to(ctx, target);
        }
    }

    /// Bring the window forward on `target`'s project, and on its task
    /// when it names one: the project on screen, one in the background, or
    /// one the launcher opens.
    fn go_to(&mut self, ctx: &egui::Context, target: NotificationTarget) {
        ctx.send_viewport_cmd(ViewportCommand::Minimized(false));
        ctx.send_viewport_cmd(ViewportCommand::Focus);
        let here = matches!(
            &self.screen,
            Screen::Project(project) if project.project.root == target.project
        );
        let kept = self
            .background
            .iter()
            .find(|kept| kept.project.root == target.project)
            .map(|kept| kept.project.clone());
        match (here, kept) {
            (true, _) => {}
            (false, Some(project)) => self.open_project(project, false),
            (false, None) => {
                let open = LauncherCommand::OpenProject(target.project);
                return self.shell.launcher.push(open);
            }
        }
        if let (Screen::Project(project), Some(task)) = (&mut self.screen, target.task) {
            project.show_task(task);
        }
    }

    /// Draw the toast while it lasts, fading it out at the end. It waits
    /// for the user: its time runs only while the window is `focused`.
    fn draw_toast(&mut self, ctx: &egui::Context, now: f64, focused: bool) {
        let Some(toast) = self.toast.as_mut() else {
            return;
        };
        if !focused {
            toast.until = None;
        }
        let until = *toast.until.get_or_insert(now + TOAST_SECS);
        let left = until - now;
        if left <= 0.0 {
            self.toast = None;
            return;
        }
        let avoid = web::state(ctx, |web| web.placed.clone());
        widgets::toast(
            ctx,
            &toast.text,
            (left / TOAST_FADE).min(1.0) as f32,
            &avoid,
        );
        let wait = if left > TOAST_FADE {
            left - TOAST_FADE
        } else {
            f64::from(FRAME_SECS)
        };
        ctx.request_repaint_after_secs(wait as f32);
    }
}

/// Put the window in front of the user for a request that needs them, when
/// it is in the background or minimized: un-minimize it, focus it, and ask
/// for their attention (the Dock bounces, or the taskbar flashes). A window
/// the user is looking at is left alone.
pub(crate) fn bring_forward(ctx: &egui::Context) {
    let (focused, minimized) = ctx.input(|input| {
        let viewport = input.viewport();
        (viewport.focused, viewport.minimized)
    });
    if focused == Some(false) || minimized == Some(true) {
        ctx.send_viewport_cmd(ViewportCommand::Minimized(false));
        ctx.send_viewport_cmd(ViewportCommand::Focus);
        ctx.send_viewport_cmd(ViewportCommand::RequestUserAttention(
            egui::UserAttentionType::Critical,
        ));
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
        web::begin(&ctx, self.services.web_panels.is_some());
        sound::begin(&ctx, self.services.sound.as_ref());
        self.launcher_events(now);
        for url in std::mem::take(&mut self.shell.urls) {
            // A sign-in the user started finishes in the browser.
            ctx.open_url(egui::OpenUrl::new_tab(url));
        }
        let menus = self.menus(&ctx);
        for action in self.commands(&ctx, &menus) {
            self.apply_action(&ctx, action);
        }
        if let Some(action) = self.strip(ui, &menus) {
            self.apply_action(&ctx, action);
        }

        let focused = ctx.input(|input| input.viewport().focused) != Some(false);
        self.notification_clicks(&ctx);
        self.background_frame(focused, now);
        let mut requests = Vec::new();
        let mut shell = ShellCtx {
            prefs: &mut self.prefs,
            settings: &mut self.settings,
            requests: &mut requests,
            now,
            wall: SystemTime::now(),
        };
        // The welcome takes the window first; behind it a project's
        // service still runs and its events still arrive.
        let covered = self.welcome.covers_screen();
        let mut notes = Vec::new();
        match &mut self.screen {
            Screen::Start(screen) if !covered => start::show(ui, screen, &mut shell),
            Screen::Start(_) => {}
            Screen::Project(project) => {
                project.update(now);
                notes = project.notifications();
                if project.wants_attention() {
                    bring_forward(&ctx);
                }
                if !covered {
                    project.show(ui, &mut shell);
                }
            }
        }
        for (note, toast) in notes {
            self.deliver(note, focused, toast);
        }
        let mut auditioned = self.welcome(ui, now);
        auditioned.extend(self.dialogs(ui, now));
        self.draw_toast(&ctx, now, focused);
        self.web(&ctx, frame, now);
        // The interface sounds preference doesn't gate it: a file the user
        // pressed Play on plays.
        let shown = match &self.screen {
            Screen::Project(project) => Some(project.project.root.as_path()),
            Screen::Start(_) => None,
        };
        sound::finish(&ctx, self.services.sound.as_ref(), shown);
        let cues = match &mut self.screen {
            Screen::Start(_) => Vec::new(),
            Screen::Project(project) => {
                project.finish_frame();
                project.take_cues()
            }
        };
        let mut debug_out = DebugOut::default();
        if self.dev_build {
            let jank = debug::Jank {
                web: self.web_stats,
                menu_rebuilds_per_s: self.menu_rebuilds.per_second(now),
            };
            debug::window(&ctx, &mut self.prefs, &self.stats, &jank, &mut debug_out);
        }
        debug_out.auditioned.extend(auditioned);

        self.apply_requests(requests);
        self.send_launcher_commands();
        self.sync_window(&ctx);
        self.sync_menus(&ctx, now);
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

    /// The window closes: what plays stops with it.
    fn on_exit(&mut self) {
        self.services.sound.stop();
    }
}

#[cfg(test)]
mod tests;
