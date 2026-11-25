//! The shell, driven headlessly through egui_kittest against fake project
//! services.
//!
//! This file holds the rig and the tests of the shell itself; each page's
//! and region's tests are in `tests/`.

mod about;
mod agent_advanced;
mod agent_editing;
mod agent_page;
mod agent_updates;
mod agents;
mod agents_in_leviath;
mod attachments;
mod attention;
mod background;
mod banners;
mod capability;
mod checklist;
mod conflicts;
mod conversation;
mod decisions;
mod drawer;
mod editor;
mod files;
mod filing;
mod history;
mod jobs;
mod media;
mod media_files;
mod menus;
mod nav_room;
mod new_panel;
mod panel_files;
mod panels;
mod permissions;
mod planning;
mod providers;
mod refusals;
mod release;
mod report;
mod saved_agents;
mod screens;
mod settings;
mod sound;
mod start;
mod task_agent_page;
mod task_agents;
mod tasks;
mod tell;
mod unattended;
mod versions;
mod welcome;
mod workspace;

use eframe::egui;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use eframe::App as _;
use egui::accesskit::Role;
use egui::os::OperatingSystem;
use egui::{Key, Modifiers, ViewportId};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use polywright_core::conversation::{ConversationKind, Message};
use polywright_core::launcher::{
    LauncherCommand, LauncherEndpoint, LauncherEvent, UserSetup, launcher_channel,
};
use polywright_core::manifest::ProjectManifest;
use polywright_core::profile::{BaseDirs, Profile};
use polywright_core::setup::SetupReport;
use polywright_core::workspace::WorkspaceManifest;
use polywright_core::{
    ActivityId, ActivityKind, ActivityOutcome, Command, Entry, EntryKind, Event, Project,
    ProjectSummary, WorkerEndpoint, channel,
};
use polywright_testkit::{FakeStorage, Recorder, tracing_guard};

use super::*;
use crate::menu::{Menu, MenuAction};
use crate::prefs::{DEFAULT_VOLUME, PREFS_KEY};
use crate::screens::project::first_commands;
use crate::tests::fixtures::{conv, ready_report, ready_user};
use crate::welcome::Welcome;

pub(crate) const ROOT: &str =
    "/Users/someone/Documents/projects/ai/personal/poly-wright/samples/todo-web";
pub(crate) const SCAN: ActivityId = ActivityId(1);

pub(crate) fn project() -> Project {
    Project {
        root: PathBuf::from(ROOT),
        name: "todo-web".to_string(),
    }
}

pub(crate) fn config() -> LaunchConfig {
    LaunchConfig {
        project: Some(project()),
        debug_ui: false,
        exit_after_frames: None,
        launched_at: Instant::now(),
        creator: false,
        dev_build: true,
        profile: Profile::real(BaseDirs::system()),
    }
}

pub(crate) fn summary(entries: Vec<Entry>, truncated: bool) -> ProjectSummary {
    ProjectSummary {
        name: "todo-web".to_string(),
        root: PathBuf::from(ROOT),
        polywright_dir: true,
        entries,
        truncated,
    }
}

pub(crate) fn entry(name: &str, kind: EntryKind) -> Entry {
    Entry {
        name: name.to_string(),
        kind,
    }
}

pub(crate) fn sample_entries() -> Vec<Entry> {
    vec![
        entry("assets", EntryKind::Dir),
        entry("index.html", EntryKind::File),
        entry("latest", EntryKind::Other),
    ]
}

/// What the first frame sends, for a project or for one made a moment
/// ago (`new`), whose `.polywright/` is written under its name first.
pub(crate) fn startup_commands(new: bool) -> Vec<Command> {
    let mut commands = Vec::new();
    if new {
        commands.push(Command::InitProjectState);
        let named = ProjectManifest::named("todo-web");
        commands.push(Command::SaveProjectConfig(named));
    }
    commands.push(Command::LoadSummary);
    commands.extend(first_commands());
    commands
}

/// A native menu bar whose chosen commands the test scripts. It keeps
/// every bar it shows, rebuilt or changed in place, and counts rebuilds.
pub(crate) struct FakeMenu {
    pub(crate) actions: Arc<Mutex<Vec<MenuAction>>>,
    pub(crate) synced: Arc<Mutex<Vec<Vec<Menu>>>>,
    pub(crate) rebuilds: Arc<Mutex<usize>>,
}

impl NativeMenu for FakeMenu {
    fn sync(&mut self, menus: &[Menu]) {
        *self.rebuilds.lock().expect("rebuilds") += 1;
        self.synced.lock().expect("synced").push(menus.to_vec());
    }

    fn update(&mut self, changes: &[crate::menu::ItemChange]) {
        let mut synced = self.synced.lock().expect("synced");
        let mut bar = synced.last().cloned().unwrap_or_default();
        crate::menu::diff::apply(&mut bar, changes);
        synced.push(bar);
    }

    fn take_actions(&mut self) -> Vec<MenuAction> {
        std::mem::take(&mut *self.actions.lock().expect("actions"))
    }
}

/// What the fake notifier was asked to show, and the clicks it reports
/// next.
#[derive(Clone, Default)]
pub(crate) struct NotifyLog {
    /// Every notification shown, oldest first.
    pub(crate) shown: Arc<Mutex<Vec<crate::notify::Notification>>>,
    /// The clicks it reports at the next frame.
    pub(crate) clicks: Arc<Mutex<Vec<crate::notify::NotificationTarget>>>,
}

impl NotifyLog {
    /// Every notification shown so far.
    pub(crate) fn shown(&self) -> Vec<crate::notify::Notification> {
        self.shown.lock().expect("shown").clone()
    }

    /// Say the user clicked a notification that opens `target`.
    pub(crate) fn click(&self, target: crate::notify::NotificationTarget) {
        self.clicks.lock().expect("clicks").push(target);
    }
}

/// A notifier that records what it shows.
struct FakeNotifier(NotifyLog);

impl crate::notify::Notifier for FakeNotifier {
    fn notify(&mut self, notification: crate::notify::Notification) {
        self.0.shown.lock().expect("shown").push(notification);
    }

    fn clicked(&mut self) -> Vec<crate::notify::NotificationTarget> {
        std::mem::take(&mut *self.0.clicks.lock().expect("clicks"))
    }
}

/// What the fake sound output was asked, and what it hears.
#[derive(Clone, Default)]
pub(crate) struct SoundLog {
    /// Every ask, oldest first.
    pub(crate) asked: Arc<Mutex<Vec<SoundAsk>>>,
    /// What it hears of the file last played.
    pub(crate) heard: Arc<Mutex<Option<polywright_audio::Heard>>>,
    /// Whether it is a computer with no sound output.
    pub(crate) silent: Arc<Mutex<bool>>,
    /// Whether its output is still opening.
    pub(crate) opening: Arc<Mutex<bool>>,
}

/// One ask of the fake sound output.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum SoundAsk {
    /// Play this file from this far in.
    Play(std::path::PathBuf, u64),
    /// Stop.
    Stop,
}

impl SoundLog {
    /// Every ask since the last call.
    pub(crate) fn take(&self) -> Vec<SoundAsk> {
        std::mem::take(&mut *self.asked.lock().expect("asked"))
    }

    /// Hear `heard` from now on.
    pub(crate) fn hear(&self, heard: polywright_audio::Heard) {
        *self.heard.lock().expect("heard") = Some(heard);
    }

    /// Be a computer with no sound output from now on.
    pub(crate) fn silence(&self) {
        *self.silent.lock().expect("silent") = true;
    }

    /// Have the output still opening (`true`) or open.
    pub(crate) fn opening(&self, opening: bool) {
        *self.opening.lock().expect("opening") = opening;
    }
}

/// A sound output that records what it is asked and never makes a sound.
struct FakeSound(SoundLog);

impl crate::sound::SoundOut for FakeSound {
    fn ready(&self) -> bool {
        !*self.0.opening.lock().expect("opening")
    }

    fn play(&self, path: &std::path::Path, from_ms: u64) -> Result<(), String> {
        if *self.0.silent.lock().expect("silent") {
            return Err(polywright_audio::NO_OUTPUT.to_owned());
        }
        let ask = SoundAsk::Play(path.to_path_buf(), from_ms);
        self.0.asked.lock().expect("asked").push(ask);
        *self.0.heard.lock().expect("heard") = Some(polywright_audio::Heard::Playing(from_ms));
        Ok(())
    }

    fn stop(&self) {
        self.0.asked.lock().expect("asked").push(SoundAsk::Stop);
        *self.0.heard.lock().expect("heard") = None;
    }

    fn heard(&self) -> polywright_audio::Heard {
        let heard = self.0.heard.lock().expect("heard").clone();
        heard.unwrap_or(polywright_audio::Heard::Quiet)
    }
}

/// What the fake web host was told, and what it says next.
#[derive(Clone, Default)]
pub(crate) struct WebLog {
    /// The view it says has the keyboard.
    pub(crate) focused: Arc<Mutex<Option<String>>>,
    /// The views it says it could not make, at the next sync.
    pub(crate) failures: Arc<Mutex<Vec<(String, String)>>>,
    /// Every web frame it was sent, oldest first.
    pub(crate) frames_sent: Arc<Mutex<Vec<panel_web::Frame>>>,
    /// Every signal the shell delivered to a web view, oldest first.
    pub(crate) delivered: Arc<Mutex<Vec<(String, String, panel_web::payload::Signal)>>>,
    /// What its web pages emit next.
    pub(crate) emitting: Arc<Mutex<Vec<panel_web::Emitted>>>,
    /// What its web pages report as having gone wrong next.
    pub(crate) problems: Arc<Mutex<Vec<panel_web::PageProblems>>>,
    /// Every batch of changed files the shell passed on, oldest first.
    pub(crate) files: Arc<Mutex<Vec<Vec<String>>>>,
    /// The counts it reports.
    pub(crate) stats: Arc<Mutex<panel_web::WebStats>>,
    /// When it says it needs another sync.
    pub(crate) wake: Arc<Mutex<Option<f64>>>,
}

impl WebLog {
    /// Every frame the host was sent, oldest first.
    pub(crate) fn frames(&self) -> Vec<panel_web::Frame> {
        self.frames_sent.lock().expect("frames sent").clone()
    }

    /// Say the view `key` has the keyboard, and the host wants another
    /// sync in `wake` seconds.
    pub(crate) fn focus_and_wake(&self, key: &str, wake: f64) {
        *self.focused.lock().expect("focused") = Some(key.to_owned());
        *self.wake.lock().expect("wake") = Some(wake);
    }
}

/// A web host that records what the shell tells it.
pub(crate) struct FakeWeb(pub(crate) WebLog);

impl crate::web::WebPanels for FakeWeb {
    fn sync(&mut self, _window: &eframe::Frame, frame: &panel_web::Frame) -> Vec<(String, String)> {
        let pipe = frame.clone();
        self.0.frames_sent.lock().expect("frames sent").push(pipe);
        std::mem::take(&mut *self.0.failures.lock().expect("failures"))
    }

    fn focused(&self) -> Option<String> {
        self.0.focused.lock().expect("focused").clone()
    }

    fn deliver(
        &mut self,
        key: &str,
        port: &str,
        signal: &panel_web::payload::Signal,
    ) -> Result<(), String> {
        let told = (key.to_owned(), port.to_owned(), signal.clone());
        self.0.delivered.lock().expect("delivered").push(told);
        // A page that won't pause, so a refused delivery is seen logged.
        match port {
            "refused" | "pause" => Err("refused".to_owned()),
            _ => Ok(()),
        }
    }

    fn drain(&mut self) -> Vec<panel_web::Emitted> {
        std::mem::take(&mut *self.0.emitting.lock().expect("emitting"))
    }

    fn take_page_problems(&mut self) -> Vec<panel_web::PageProblems> {
        std::mem::take(&mut *self.0.problems.lock().expect("problems"))
    }

    fn files_changed(&mut self, paths: &[String]) {
        self.0.files.lock().expect("files").push(paths.to_vec());
    }

    fn stats(&self) -> panel_web::WebStats {
        *self.0.stats.lock().expect("stats")
    }

    fn next_wake(&self) -> Option<f64> {
        *self.0.wake.lock().expect("wake")
    }
}

/// The shell under test, its fake project services, and what it played.
pub(crate) struct Rig {
    pub(crate) harness: Harness<'static, PolyWrightApp>,
    /// Every project service the shell opened, oldest first.
    pub(crate) endpoints: Arc<Mutex<Vec<WorkerEndpoint>>>,
    /// The projects the shell opened, oldest first.
    pub(crate) opened: Arc<Mutex<Vec<Project>>>,
    pub(crate) cues: Recorder<(Cue, f32)>,
    /// What the fake native menu reports next.
    pub(crate) menu: Arc<Mutex<Vec<MenuAction>>>,
    /// Every menu bar the shell sent the fake native menu, oldest first.
    pub(crate) synced: Arc<Mutex<Vec<Vec<Menu>>>>,
    /// How many times the fake native menu was rebuilt.
    pub(crate) rebuilds: Arc<Mutex<usize>>,
    /// The fake launcher.
    pub(crate) launcher: LauncherEndpoint,
    /// What the fake web host was told, when the setup gave it one.
    pub(crate) web: WebLog,
    /// What the fake notifier showed, when the setup gave it one.
    pub(crate) notes: NotifyLog,
    /// What the fake sound output was asked.
    pub(crate) sound: SoundLog,
    /// The commands drained from the latest service but not yet taken:
    /// the file browser's, and the rest.
    pub(crate) drained: std::cell::RefCell<Drained>,
}

/// Commands drained from a service, sorted: the file browser's, which the
/// nav sends as folders show, apart from the rest.
#[derive(Default)]
pub(crate) struct Drained {
    /// The file browser's.
    browse: Vec<polywright_core::worker::BrowseCommand>,
    /// The rest.
    rest: Vec<Command>,
}

pub(crate) struct Setup {
    pub(crate) config: LaunchConfig,
    pub(crate) storage: Option<FakeStorage>,
    pub(crate) theme: egui::Theme,
    pub(crate) size: egui::Vec2,
    pub(crate) max_steps: u64,
    /// Seconds between frames: short enough to catch an animation midway.
    pub(crate) step_dt: f32,
    pub(crate) worker_alive: bool,
    pub(crate) native_menu: bool,
    /// Draw missing glyphs as boxes instead of panicking: egui's own
    /// inspection ui uses emoji the bundled fonts lack. The real app falls
    /// back to the system's fonts.
    pub(crate) tofu: bool,
    /// The platform egui is told it runs on, which decides how shortcuts are
    /// spelled.
    pub(crate) os: OperatingSystem,
    /// What the launcher says the user has set up before the first frame,
    /// or nothing, to script the welcome.
    pub(crate) user: Option<UserSetup>,
    /// Whether the window has a (fake) web host.
    pub(crate) web: bool,
    /// Whether the system can show desktop notifications.
    pub(crate) notifier: bool,
    /// Points per pixel, as on a display scaled to 125% or 150%.
    pub(crate) scale: f32,
}

impl Default for Setup {
    fn default() -> Self {
        Self {
            config: config(),
            storage: None,
            theme: egui::Theme::Dark,
            size: egui::vec2(1280.0, 800.0),
            max_steps: 8,
            step_dt: 0.25,
            worker_alive: true,
            native_menu: false,
            tofu: false,
            os: OperatingSystem::Nix,
            user: Some(ready_user()),
            web: false,
            notifier: true,
            scale: 1.0,
        }
    }
}

impl Setup {
    pub(crate) fn build(self) -> Rig {
        let endpoints = Arc::new(Mutex::new(Vec::new()));
        let opened = Arc::new(Mutex::new(Vec::new()));
        let alive = self.worker_alive;
        let (keep, record) = (Arc::clone(&endpoints), Arc::clone(&opened));
        let open_project: OpenProject = Box::new(move |project: Project| {
            record.lock().expect("opened").push(project);
            let (link, endpoint) = channel(Arc::new(|| {}));
            if alive {
                keep.lock().expect("endpoints").push(endpoint);
            }
            link
        });
        let (launcher_link, launcher) = launcher_channel(Arc::new(|| {}));
        if let Some(user) = self.user.clone() {
            launcher.emit(LauncherEvent::UserSetup(user));
        }
        let menu = Arc::new(Mutex::new(Vec::new()));
        let synced = Arc::new(Mutex::new(Vec::new()));
        let rebuilds = Arc::new(Mutex::new(0));
        let native_menu = self.native_menu.then(|| {
            Box::new(FakeMenu {
                actions: Arc::clone(&menu),
                synced: Arc::clone(&synced),
                rebuilds: Arc::clone(&rebuilds),
            }) as Box<dyn NativeMenu>
        });
        let web = WebLog::default();
        let web_panels = self
            .web
            .then(|| Box::new(FakeWeb(web.clone())) as Box<dyn crate::web::WebPanels>);
        let notes = NotifyLog::default();
        let notifier = self
            .notifier
            .then(|| Box::new(FakeNotifier(notes.clone())) as Box<dyn crate::notify::Notifier>);
        let cues = Recorder::new();
        let sink_cues = cues.clone();
        let sink: CueSink = Box::new(move |cue, volume| sink_cues.push((cue, volume)));
        let sound = SoundLog::default();
        let sound_out = Box::new(FakeSound(sound.clone()));
        let Setup {
            config, storage, ..
        } = self;
        let mut builder = Harness::builder();
        if self.tofu {
            builder = builder.allow_missing_glyphs();
        }
        let harness = builder
            .with_size(self.size)
            .with_theme(self.theme)
            .with_max_steps(self.max_steps)
            .with_step_dt(self.step_dt)
            .with_os(self.os)
            .with_pixels_per_point(self.scale)
            .build_eframe(move |cc| {
                let storage = storage.as_ref().map(|s| s as &dyn eframe::Storage);
                let services = Services {
                    launcher: launcher_link,
                    open_project,
                    native_menu,
                    web_panels,
                    notifier,
                    sound: sound_out,
                };
                PolyWrightApp::new(&cc.egui_ctx, storage, config, services, sink)
            });
        Rig {
            harness,
            endpoints,
            opened,
            cues,
            sound,
            menu,
            synced,
            rebuilds,
            launcher,
            web,
            notes,
            drained: std::cell::RefCell::default(),
        }
    }
}

impl Rig {
    pub(crate) fn new() -> Self {
        Setup::default().build()
    }

    /// Every command the launcher was sent since the last call.
    pub(crate) fn launched_all(&self) -> Vec<LauncherCommand> {
        let mut commands = Vec::new();
        while let Some(command) = self.launcher.try_recv() {
            commands.push(command);
        }
        commands
    }

    /// The commands the launcher was sent since the last call, but the
    /// welcome's first requests, which every window makes.
    pub(crate) fn launched_by_screen(&self) -> Vec<LauncherCommand> {
        let mut commands = self.launched_all();
        commands.retain(|command| {
            !Welcome::FIRST_COMMANDS.contains(command)
                && !super::shell::FIRST_COMMANDS.contains(command)
        });
        commands
    }

    /// The latest project service, while it runs.
    pub(crate) fn endpoint(&self) -> std::sync::MutexGuard<'_, Vec<WorkerEndpoint>> {
        self.endpoints.lock().expect("endpoints")
    }

    pub(crate) fn emit(&self, event: Event) {
        let endpoints = self.endpoint();
        let endpoint = endpoints.last().expect("a project service is running");
        assert!(endpoint.emit(event), "the shell dropped its link");
    }

    /// Sort what the latest service was sent into [`Rig::drained`].
    fn drain(&self) -> std::cell::RefMut<'_, Drained> {
        let mut drained = self.drained.borrow_mut();
        if let Some(endpoint) = self.endpoint().last() {
            while let Some(command) = endpoint.try_recv() {
                match command {
                    Command::Browse(browse) => drained.browse.push(browse),
                    command => drained.rest.push(command),
                }
            }
        }
        drained
    }

    /// Every command the latest service was sent since the last call, but
    /// the file browser's, which the nav sends as folders show:
    /// [`Rig::browse_commands`] has those.
    pub(crate) fn commands(&self) -> Vec<Command> {
        std::mem::take(&mut self.drain().rest)
    }

    /// The file browser's commands the latest service was sent since the
    /// last call.
    pub(crate) fn browse_commands(&self) -> Vec<polywright_core::worker::BrowseCommand> {
        std::mem::take(&mut self.drain().browse)
    }

    pub(crate) fn start(&self, id: u64, label: &str, kind: ActivityKind, cancellable: bool) {
        self.emit(Event::ActivityStarted {
            id: ActivityId(id),
            label: label.to_string(),
            kind,
            cancellable,
        });
    }

    pub(crate) fn finish(&self, id: u64, outcome: ActivityOutcome) {
        self.emit(Event::ActivityFinished {
            id: ActivityId(id),
            outcome,
        });
    }

    /// Answer the first frame's requests (all but the summary) the way the
    /// real service does: setup ready, an empty conversation, and nothing
    /// else yet.
    pub(crate) fn answer_startup(&self, report: SetupReport, messages: Vec<Message>) {
        self.emit(Event::Setup(report));
        self.emit(Event::ConversationOpened {
            conversation: conv(),
            messages,
            kind: ConversationKind::ProjectAgent,
        });
        self.emit(Event::ProjectConfig(Some(ProjectManifest::named(
            "todo-web",
        ))));
        self.emit(Event::Tasks(Vec::new()));
        self.emit(Event::Decisions(Vec::new()));
        self.emit(Event::Workspace(WorkspaceManifest::default()));
        self.emit(Event::Agents(Vec::new()));
    }

    /// Check the first frame's commands and answer them, but not the summary.
    pub(crate) fn startup(&self) {
        assert_eq!(self.commands(), startup_commands(false));
        self.answer_startup(ready_report(), Vec::new());
    }

    /// Answer the first frame's LoadSummary the way the real service does,
    /// and let the shell settle.
    pub(crate) fn load(&mut self, summary: Result<ProjectSummary, String>) {
        let outcome = match &summary {
            Ok(_) => ActivityOutcome::Succeeded,
            Err(message) => ActivityOutcome::Failed {
                message: message.clone(),
            },
        };
        self.start(SCAN.0, "Scanning todo-web", ActivityKind::Background, false);
        self.emit(Event::SummaryLoaded(summary));
        self.finish(SCAN.0, outcome);
        self.harness.run();
    }

    /// The shell after its first frame was answered in full.
    pub(crate) fn loaded(mut self) -> Self {
        self.startup();
        self.load(Ok(summary(sample_entries(), false)));
        self
    }

    pub(crate) fn has_label(&self, label: &str) -> bool {
        self.harness.query_all_by_label(label).next().is_some()
    }

    pub(crate) fn has_label_containing(&self, label: &str) -> bool {
        self.harness
            .query_all_by_label_contains(label)
            .next()
            .is_some()
    }

    pub(crate) fn label_count(&self, label: &str) -> usize {
        self.harness.query_all_by_label(label).count()
    }

    /// The control named `label`: the first node so named that is not plain
    /// text.
    pub(crate) fn control<'a>(&'a self, label: &'a str) -> egui_kittest::Node<'a> {
        self.harness
            .query_all_by_label(label)
            .find(|node| node.accesskit_node().role() != Role::Label)
            .unwrap_or_else(|| panic!("no control named {label:?}"))
    }

    /// Click `label`, then draw two more frames so its effect is on screen.
    pub(crate) fn click(&mut self, label: &str) {
        self.control(label).click();
        self.harness.step();
        self.harness.step();
    }

    /// Activate the control `label` the way a screen reader does, which
    /// works wherever it is scrolled to.
    pub(crate) fn reveal_and_click(&mut self, label: &str) {
        self.control(label).click_accesskit();
        self.harness.step();
        self.harness.step();
    }

    /// Show the page `label` from the nav and let the shell settle.
    pub(crate) fn show(&mut self, label: &str) {
        self.harness
            .query_all_by_label(label)
            .find(|node| node.accesskit_node().role() == Role::Tab)
            .unwrap_or_else(|| panic!("no nav row {label:?}"))
            .click();
        self.harness.step();
        self.harness.run();
    }

    /// Type `text` into the text field named `name`.
    pub(crate) fn type_into(&mut self, role: Role, name: &str, text: &str) {
        let field = self.harness.get_by_role_and_label(role, name);
        field.focus();
        field.type_text(text);
        self.harness.step();
        self.harness.step();
    }

    pub(crate) fn app(&self) -> &PolyWrightApp {
        self.harness.state()
    }

    /// The project screen.
    pub(crate) fn project_screen(&self) -> &crate::screens::project::ProjectScreen {
        match &self.app().screen {
            crate::screens::Screen::Project(project) => project,
            crate::screens::Screen::Start(_) => panic!("no project is open"),
        }
    }

    /// The project screen, to change what it remembers.
    pub(crate) fn project_screen_mut(&mut self) -> &mut crate::screens::project::ProjectScreen {
        match &mut self.harness.state_mut().screen {
            crate::screens::Screen::Project(project) => project,
            crate::screens::Screen::Start(_) => panic!("no project is open"),
        }
    }

    /// The cues played since the last call, without their volume.
    pub(crate) fn played(&self) -> Vec<Cue> {
        self.cues.take().into_iter().map(|(cue, _)| cue).collect()
    }

    /// Tell the shell its window is (or is not) in the foreground.
    pub(crate) fn set_focused(&mut self, focused: bool) {
        self.harness
            .input_mut()
            .viewports
            .entry(ViewportId::ROOT)
            .or_default()
            .focused = Some(focused);
    }

    /// The viewport commands the last frame sent.
    pub(crate) fn viewport_commands(&self) -> Vec<egui::ViewportCommand> {
        self.harness.output().viewport_output[&ViewportId::ROOT]
            .commands
            .clone()
    }

    /// Whether the last frame asked the window to close.
    fn closed_this_frame(&self) -> bool {
        self.viewport_commands()
            .contains(&egui::ViewportCommand::Close)
    }

    /// What the status bar's summary says.
    pub(crate) fn activity(&self) -> String {
        self.control(crate::screens::project::status_bar::SUMMARY_NAME)
            .value()
            .unwrap_or_default()
    }

    /// What a nav row says beside its label: its badge and state.
    pub(crate) fn nav_value(&self, label: &str) -> String {
        self.harness
            .query_all_by_label(label)
            .find(|node| node.accesskit_node().role() == Role::Tab)
            .and_then(|node| node.value())
            .unwrap_or_default()
    }

    pub(crate) fn repaint_delay(&self) -> Duration {
        self.harness.output().viewport_output[&ViewportId::ROOT].repaint_delay
    }

    /// Answer the first frame without running the harness to rest.
    fn load_quietly(&self) {
        self.answer_startup(ready_report(), Vec::new());
        self.emit(Event::SummaryLoaded(Ok(summary(Vec::new(), false))));
    }
}

#[test]
fn the_first_frame_asks_for_everything_once_and_shows_it_loading() {
    let _trace = tracing_guard();
    let mut rig = Rig::new();
    assert_eq!(rig.commands(), startup_commands(false));
    assert_eq!(*rig.opened.lock().expect("opened"), [project()]);
    assert!(rig.has_label("todo-web"));
    assert!(rig.has_label("Opening the conversation…"));
    assert!(rig.has_label("Checking setup…"));
    assert_eq!(rig.activity(), "Project Agent ready");
    rig.harness.run();
    rig.reveal_and_click("Files");
    assert!(rig.has_label("Reading the project folder…"));
    rig.harness.run_steps(3);
    assert!(rig.commands().is_empty(), "each is sent only once");
}

#[test]
fn a_new_project_opens_on_its_workspace_and_is_asked_what_it_is() {
    use crate::views::conversation::start::{PLAN, WELCOME_TITLE};
    let _trace = tracing_guard();
    let mut rig = Setup {
        config: LaunchConfig {
            creator: true,
            ..config()
        },
        ..Setup::default()
    }
    .build();
    // Its `.polywright/` is written under its name, then everything loads.
    assert_eq!(rig.commands(), startup_commands(true));
    rig.answer_startup(ready_report(), Vec::new());
    rig.emit(Event::Found(polywright_core::suggestion::Found::default()));
    rig.harness.run();
    // The workspace, with the Project Agent's chat open on its question.
    assert!(rig.project_screen().ui_state.drawer_open);
    assert!(rig.has_label(WELCOME_TITLE));
    assert!(rig.has_label(PLAN));
    assert!(rig.has_label("Back to projects"), "the workspace's toolbar");
    assert!(rig.commands().is_empty(), "nothing starts on its own");
}

#[test]
fn opening_a_project_starts_no_work() {
    // Everything the first frame sends reads; planning and setting up
    // wait for the user to ask.
    for command in startup_commands(false) {
        let starts = matches!(
            command,
            Command::StartCreator(_)
                | Command::ContinueSetup
                | Command::LookDeeper
                | Command::InitProjectState
                | Command::SaveProjectConfig(_)
                | Command::SendMessage { .. }
        );
        assert!(!starts, "{command:?}");
    }
}

/// The sandbox.
fn sandbox() -> Profile {
    let dirs = BaseDirs {
        data: Some(PathBuf::from("/data")),
        ..BaseDirs::default()
    };
    Profile::sandbox(dirs).unwrap()
}

#[test]
fn a_sandbox_is_marked_in_the_title_on_the_start_page_and_in_the_toolbar() {
    let _trace = tracing_guard();
    let mut start = Setup {
        config: LaunchConfig {
            project: None,
            profile: sandbox(),
            ..config()
        },
        ..Setup::default()
    }
    .build();
    start.harness.run();
    assert!(start.has_label("Sandbox"));
    assert_eq!(start.app().title(), "PolyWright — Sandbox");

    let mut project = Setup {
        config: LaunchConfig {
            profile: sandbox(),
            ..config()
        },
        ..Setup::default()
    }
    .build();
    project.harness.run();
    assert!(project.has_label("Sandbox"));
    assert_eq!(project.app().title(), "todo-web — PolyWright — Sandbox");
}

#[test]
fn the_real_installation_is_not_marked() {
    let _trace = tracing_guard();
    let mut rig = Setup::default().build();
    rig.harness.run();
    assert!(!rig.has_label_containing("Sandbox"));
}

#[test]
fn a_sandbox_shows_its_own_locations() {
    let locations = Locations::for_profile(&sandbox());
    let root = PathBuf::from("/data/dev.polywright.app/profiles/sandbox");
    assert_eq!(locations.settings, Some(root.join("config/settings.toml")));
    assert_eq!(locations.recents, Some(root.join("config/recents.toml")));
    assert_eq!(locations.window, Some(root.join("storage")));
    let real = Locations::for_profile(&Profile::real(BaseDirs::system()));
    assert_eq!(real.window, eframe::storage_dir(crate::APP_ID));
}

#[test]
fn without_a_project_the_window_opens_on_the_start_page() {
    let _trace = tracing_guard();
    let mut rig = Setup {
        config: LaunchConfig {
            project: None,
            ..config()
        },
        ..Setup::default()
    }
    .build();
    rig.harness.run();
    assert!(rig.opened.lock().expect("opened").is_empty());
    assert!(rig.has_label(crate::screens::start::TITLE));
    assert!(rig.has_label(crate::screens::start::LOADING));
    assert_eq!(rig.app().title(), "PolyWright");
    assert!(rig.commands().is_empty(), "no project service");
}

#[test]
fn the_start_page_stacks_its_cards_in_a_narrow_window() {
    let _trace = tracing_guard();
    let mut rig = Setup {
        config: LaunchConfig {
            project: None,
            ..config()
        },
        size: egui::vec2(700.0, 600.0),
        ..Setup::default()
    }
    .build();
    rig.harness.run();
    let new = rig.control("New project").rect();
    let open = rig.control("Open a folder").rect();
    assert!(open.top() > new.bottom(), "stacked: {new:?} {open:?}");
}

#[test]
fn opening_and_closing_a_project_switch_the_window_and_its_title() {
    let _trace = tracing_guard();
    let mut rig = Rig::new().loaded();
    assert_eq!(rig.app().title(), "todo-web — PolyWright");
    rig.click("Back to projects");
    rig.harness.run();
    assert!(rig.has_label(crate::screens::start::TITLE));
    assert!(
        rig.viewport_commands()
            .contains(&egui::ViewportCommand::Title("PolyWright".to_string()))
            || rig.app().title == "PolyWright"
    );
    assert!(
        !rig.endpoint()[0].emit(Event::ProjectStateReady),
        "closing the project dropped its service's link"
    );
    rig.harness.state_mut().open_project(project(), false);
    rig.harness.run();
    assert_eq!(rig.app().title, "todo-web — PolyWright");
    assert_eq!(rig.opened.lock().expect("opened").len(), 2);
}

#[test]
fn the_window_title_follows_the_screen() {
    let _trace = tracing_guard();
    let mut rig = Rig::new();
    rig.harness.step();
    let title = egui::ViewportCommand::Title("todo-web — PolyWright".to_string());
    assert_eq!(rig.app().title, "todo-web — PolyWright");
    rig.harness.state_mut().close_project();
    rig.harness.step();
    assert!(
        rig.viewport_commands()
            .contains(&egui::ViewportCommand::Title("PolyWright".to_string())),
        "{:?}",
        rig.viewport_commands()
    );
    assert_ne!(
        title,
        egui::ViewportCommand::Title("PolyWright".to_string())
    );
}

#[test]
fn the_status_bar_summarizes_activity_and_its_popover_lists_it() {
    let _trace = tracing_guard();
    let mut rig = Rig::new().loaded();
    assert_eq!(rig.activity(), "Done: Scanning todo-web");
    rig.click(crate::screens::project::status_bar::SUMMARY_NAME);
    rig.harness.run();
    assert!(rig.has_label("Running and recent work"));
    assert!(rig.has_label("Scanning todo-web"));
    assert!(rig.has_label("Done"));
    assert!(rig.has_label_containing("Background · "));
    assert!(
        rig.repaint_delay() > Duration::ZERO,
        "no spinning while idle"
    );

    // Four seconds after it finished, the scan drops off the list.
    rig.harness.run_steps(20);
    assert!(!rig.has_label("Scanning todo-web"));
    assert!(rig.has_label("Nothing is running."));
    assert_eq!(rig.activity(), "Project Agent ready");
}

#[test]
fn background_work_shows_beside_the_summary_while_it_runs() {
    let _trace = tracing_guard();
    let mut rig = Rig::new();
    rig.startup();
    rig.start(SCAN.0, "Scanning todo-web", ActivityKind::Background, false);
    rig.harness.step();
    assert!(rig.has_label("Scanning todo-web…"));
    rig.start(4, "Indexing", ActivityKind::Background, false);
    rig.harness.step();
    assert!(rig.has_label("2 background jobs…"));
}

#[test]
fn agents_at_work_lead_the_summary() {
    let _trace = tracing_guard();
    let mut rig = Rig::new().loaded();
    rig.start(7, "Coder: add a button", ActivityKind::Agent, true);
    rig.harness.step();
    assert_eq!(rig.activity(), "1 task running");
    assert!(rig.has_label("Working"), "the toolbar's pill");
    rig.start(8, "Tester", ActivityKind::Agent, true);
    rig.harness.step();
    assert_eq!(rig.activity(), "2 tasks running");
    rig.emit(Event::TurnStarted {
        conversation: conv(),
        turn: polywright_core::TurnId("turn".to_string()),
    });
    rig.harness.step();
    assert_eq!(rig.activity(), "Project Agent thinking…");
}

#[test]
fn cancelling_shows_at_once_and_sends_cancel() {
    let _trace = tracing_guard();
    let mut rig = Rig::new().loaded();
    rig.start(7, "Coder: add a button", ActivityKind::Agent, true);
    rig.emit(Event::ActivityUpdated {
        id: ActivityId(7),
        detail: "implement".to_string(),
    });
    rig.harness.step();
    rig.click(crate::screens::project::status_bar::SUMMARY_NAME);
    rig.harness.step();
    assert!(rig.has_label("Running"));
    assert!(rig.has_label("implement"));
    assert!(rig.has_label_containing("Agent · "));

    rig.click("Cancel Coder: add a button");
    assert_eq!(rig.commands(), [Command::Cancel(ActivityId(7))]);
    assert!(rig.has_label("Cancelling"));
    assert!(
        !rig.has_label("Cancel Coder: add a button"),
        "no second cancel"
    );

    rig.finish(7, ActivityOutcome::Cancelled);
    rig.harness.run();
    assert!(rig.has_label("Cancelled"));
    assert_eq!(rig.activity(), "Cancelled: Coder: add a button");
    assert!(
        rig.cues.is_empty(),
        "nothing is ever played in the foreground"
    );
}

#[test]
fn a_refused_cancel_shows_why_in_the_popover() {
    let _trace = tracing_guard();
    let mut rig = Rig::new().loaded();
    rig.start(7, "Coder", ActivityKind::Agent, true);
    rig.harness.step();
    rig.click(crate::screens::project::status_bar::SUMMARY_NAME);
    rig.click("Cancel Coder");
    rig.emit(Event::Refused {
        subject: polywright_core::Subject::Activity(ActivityId(7)),
        message: "Too late to cancel.".to_string(),
    });
    rig.harness.run();
    assert!(rig.has_label("Too late to cancel."));
    rig.finish(
        7,
        ActivityOutcome::Failed {
            message: "disk full".to_string(),
        },
    );
    rig.harness.run();
    assert!(rig.has_label("Failed: disk full"));
}

#[test]
fn the_chime_plays_only_in_the_background_and_only_when_turned_on() {
    let _trace = tracing_guard();
    let mut rig = Rig::new().loaded();
    // Off by default, even in the background.
    rig.set_focused(false);
    rig.start(2, "Coder", ActivityKind::Agent, false);
    rig.harness.step();
    rig.finish(2, ActivityOutcome::Succeeded);
    rig.harness.run();
    assert!(rig.cues.is_empty(), "the chime starts off");

    // On, but the window is in front: silent.
    rig.harness.state_mut().prefs.background_chime = true;
    rig.set_focused(true);
    rig.start(3, "Coder", ActivityKind::Agent, false);
    rig.harness.step();
    rig.finish(3, ActivityOutcome::Succeeded);
    rig.harness.run();
    assert!(
        rig.cues.is_empty(),
        "nothing plays for work the user watches"
    );

    // On and in the background: once per kind of finish.
    rig.set_focused(false);
    rig.start(4, "A", ActivityKind::Agent, false);
    rig.start(5, "B", ActivityKind::Agent, false);
    rig.start(6, "C", ActivityKind::Agent, false);
    rig.harness.step();
    rig.finish(4, ActivityOutcome::Succeeded);
    rig.finish(5, ActivityOutcome::Succeeded);
    rig.finish(
        6,
        ActivityOutcome::Failed {
            message: "x".to_string(),
        },
    );
    rig.harness.run();
    assert_eq!(
        rig.cues.take(),
        [(Cue::Done, DEFAULT_VOLUME), (Cue::Error, DEFAULT_VOLUME)]
    );
}

#[test]
fn f12_and_cmd_option_i_show_and_hide_the_debug_window() {
    let _trace = tracing_guard();
    let mut rig = Setup {
        os: OperatingSystem::Mac,
        tofu: true,
        ..Setup::default()
    }
    .build()
    .loaded();
    assert!(!rig.has_label(debug::TITLE));
    rig.harness.key_press(Key::F12);
    rig.harness.run();
    assert!(rig.has_label(debug::TITLE));
    assert!(rig.app().prefs.debug_window);
    rig.harness.key_press_modifiers(
        Modifiers::COMMAND | Modifiers::MAC_CMD | Modifiers::ALT,
        Key::I,
    );
    rig.harness.run();
    assert!(!rig.has_label(debug::TITLE));
}

/// The shell with the debug window open from the first frame.
fn debug_rig() -> Rig {
    Setup {
        config: LaunchConfig {
            debug_ui: true,
            ..config()
        },
        tofu: true,
        // Tall enough for every section without scrolling.
        size: egui::vec2(1280.0, 1400.0),
        ..Setup::default()
    }
    .build()
    .loaded()
}

#[test]
fn the_debug_window_counts_what_the_web_views_and_menu_bar_were_told() {
    let _trace = tracing_guard();
    let rig = debug_rig();
    assert!(rig.has_label(debug::NO_WEB_HOST));
    assert!(rig.has_label("Menu rebuilds/s"));
    let mut rig = Setup {
        config: LaunchConfig {
            debug_ui: true,
            ..config()
        },
        tofu: true,
        web: true,
        native_menu: true,
        size: egui::vec2(1280.0, 1400.0),
        ..Setup::default()
    }
    .build()
    .loaded();
    *rig.web.stats.lock().expect("stats") = panel_web::WebStats {
        hides_per_s: 0.0,
        parks_per_s: 3.0,
        resizes_per_s: 2.0,
        moves_per_s: 1.0,
        totals: [0; 6],
        views: 2,
        showing: 1,
    };
    rig.harness.run();
    for label in [
        "Hides/s",
        "Parks/s",
        "Resizes/s",
        "Moves/s",
        "3.0",
        "2 (1 showing)",
    ] {
        assert!(rig.has_label(label), "{label}");
    }
    assert!(*rig.rebuilds.lock().expect("rebuilds") >= 1);
}

#[test]
fn the_debug_window_reports_measured_frames_and_closes() {
    let _trace = tracing_guard();
    let mut rig = debug_rig();
    assert!(
        rig.has_label("No frame times yet. The renderer reports them from the second frame on.")
    );
    rig.harness.state_mut().stats.record(Some(0.2));
    rig.harness.state_mut().stats.record(Some(0.004));
    rig.harness.state_mut().stats.record(Some(0.020));
    rig.harness.run();
    assert!(rig.has_label("200.0 ms"), "the first frame");
    assert!(rig.has_label("Frames sampled"));
    assert!(rig.has_label("4.0 ms"), "the median");
    assert_eq!(rig.label_count("20.0 ms"), 2, "p95 and the slowest");
    assert!(rig.has_label("Hitches over 16.7 ms"));
    assert!(rig.has_label(debug::BUILD_PROFILE));
    assert!(rig.has_label(debug::OS));
    rig.harness.get_by_label("Close window").click();
    rig.harness.run();
    assert!(!rig.app().prefs.debug_window, "closing it turns it off");
}

#[cfg(debug_assertions)]
#[test]
fn debug_on_hover_switches_egui_s_outlines() {
    let _trace = tracing_guard();
    let mut rig = debug_rig();
    let ctx = rig.harness.ctx.clone();
    rig.harness
        .get_by_role_and_label(Role::Switch, "Debug on hover")
        .click();
    rig.harness.run();
    assert!(ctx.debug_on_hover());
    rig.harness
        .get_by_role_and_label(Role::Switch, "Debug on hover")
        .click();
    rig.harness.run();
    assert!(!ctx.debug_on_hover());
}

#[cfg(not(debug_assertions))]
#[test]
fn a_release_build_says_debug_on_hover_needs_a_debug_build() {
    let _trace = tracing_guard();
    let rig = debug_rig();
    assert!(rig.has_label(debug::DEBUG_ON_HOVER_RELEASE));
}

#[test]
fn the_egui_inspection_section_opens_and_closes() {
    let _trace = tracing_guard();
    let mut rig = debug_rig();
    assert!(!rig.has_label("Total ui frames:"));
    rig.click("egui inspection");
    rig.harness.run();
    assert!(rig.has_label("Total ui frames:"));
    rig.click("egui inspection");
    rig.harness.run();
    assert!(!rig.has_label("Total ui frames:"));
}

#[test]
fn each_cue_button_plays_its_cue_whatever_the_chime_setting() {
    let _trace = tracing_guard();
    let mut rig = debug_rig();
    for cue in Cue::ALL {
        rig.harness
            .get_by_role_and_label(Role::Button, cue.label())
            .click();
        rig.harness.run();
    }
    assert_eq!(rig.played(), Cue::ALL);
}

#[test]
fn native_menu_commands_reach_the_window() {
    let _trace = tracing_guard();
    let mut rig = Setup {
        native_menu: true,
        tofu: true,
        ..Setup::default()
    }
    .build()
    .loaded();
    let choose = |rig: &mut Rig, action: MenuAction| {
        rig.menu.lock().expect("menu").push(action);
        rig.harness.run();
    };
    choose(&mut rig, MenuAction::ShowHistory);
    assert_eq!(
        rig.project_screen().ui_state.page,
        crate::views::Page::History
    );
    choose(&mut rig, MenuAction::ShowDecisions);
    assert_eq!(
        rig.project_screen().ui_state.page,
        crate::views::Page::Decisions
    );
    choose(&mut rig, MenuAction::Settings);
    assert_eq!(rig.app().settings_section(), Some(SettingsSection::General));
    rig.harness.key_press(Key::Escape);
    rig.harness.run();
    assert_eq!(rig.app().settings_section(), None);
    choose(&mut rig, MenuAction::ShowProjectStart);
    assert_eq!(
        rig.project_screen().ui_state.page,
        crate::views::Page::ProjectStart
    );
    assert!(rig.project_screen().ui_state.drawer_open);
    choose(&mut rig, MenuAction::ToggleDrawer);
    assert!(!rig.project_screen().ui_state.drawer_open);
    choose(&mut rig, MenuAction::ToggleDebug);
    assert!(rig.app().prefs.debug_window);
    choose(&mut rig, MenuAction::About);
    rig.menu.lock().expect("menu").push(MenuAction::Minimize);
    rig.harness.step();
    assert!(
        rig.viewport_commands()
            .contains(&egui::ViewportCommand::Minimized(true))
    );
    rig.menu
        .lock()
        .expect("menu")
        .push(MenuAction::ToggleFullScreen);
    rig.harness.step();
    assert!(
        rig.viewport_commands()
            .contains(&egui::ViewportCommand::Fullscreen(true))
    );
    choose(&mut rig, MenuAction::CloseProject);
    assert!(rig.has_label(crate::screens::start::TITLE));
    choose(&mut rig, MenuAction::ShowHistory);
    assert!(
        rig.has_label(crate::screens::start::TITLE),
        "nothing to show"
    );
    rig.menu.lock().expect("menu").push(MenuAction::CloseWindow);
    rig.harness.step();
    assert!(rig.closed_this_frame());
    let menus = FakeMenu {
        actions: Arc::new(Mutex::new(Vec::new())),
        synced: Arc::new(Mutex::new(Vec::new())),
        rebuilds: Arc::new(Mutex::new(0)),
    };
    let mut native: Box<dyn NativeMenu> = Box::new(menus);
    native.sync(&[Menu {
        label: "File".to_string(),
        items: vec![crate::menu::MenuItem::Separator],
    }]);
}

#[test]
fn the_frame_budget_closes_the_window_once_then_goes_quiet() {
    let _trace = tracing_guard();
    let mut rig = Setup {
        config: LaunchConfig {
            exit_after_frames: Some(4),
            ..config()
        },
        max_steps: 0,
        ..Setup::default()
    }
    .build();
    // Building the harness ran frames 1 and 2.
    assert!(!rig.closed_this_frame());
    assert_eq!(rig.repaint_delay(), Duration::ZERO, "frames keep coming");
    rig.load_quietly();
    rig.harness.step();
    assert!(!rig.closed_this_frame(), "frame 3");
    rig.harness.step();
    assert!(rig.closed_this_frame(), "frame 4");
    rig.harness.step();
    assert!(!rig.closed_this_frame(), "the close is sent once");
    rig.harness.step();
    assert!(!rig.closed_this_frame());
    assert!(rig.repaint_delay() > Duration::ZERO, "and repaints stop");
}

#[test]
fn preferences_load_from_storage_and_save_back() {
    let _trace = tracing_guard();
    let mut storage = FakeStorage::default();
    let mut prefs = crate::prefs::Prefs {
        background_chime: true,
        volume: 0.25,
        appearance: crate::theme::Appearance::Light,
        ..crate::prefs::Prefs::default()
    };
    let remembered = prefs.project(ROOT);
    remembered.drawer_open = false;
    remembered.last_page = Some("decisions".to_string());
    prefs.save(&mut storage);
    let mut rig = Setup {
        storage: Some(storage),
        ..Setup::default()
    }
    .build()
    .loaded();
    assert!(rig.app().prefs.background_chime);
    assert_eq!(
        rig.project_screen().ui_state.page,
        crate::views::Page::Decisions
    );
    assert!(!rig.project_screen().ui_state.drawer_open);
    assert_eq!(rig.app().appearance, crate::theme::Appearance::Light);
    rig.show("History");
    rig.click(crate::screens::project::toolbar::AGENT_BUTTON);
    rig.harness.run();

    let mut saved = FakeStorage::default();
    rig.harness.state_mut().save(&mut saved);
    assert!(saved.values.contains_key(PREFS_KEY));
    let reloaded = crate::prefs::Prefs::load(Some(&saved));
    let project = &reloaded.projects[ROOT];
    assert_eq!(project.last_page.as_deref(), Some("history"));
    assert!(project.drawer_open);
    assert!(project.drawer_width >= crate::theme::shell::DRAWER_MIN);
    assert!(reloaded.nav_width >= crate::theme::shell::NAV_MIN);
}

#[test]
fn preferences_are_saved_every_two_seconds_not_every_thirty() {
    let _trace = tracing_guard();
    let rig = Rig::new();
    assert_eq!(rig.app().auto_save_interval(), Duration::from_secs(2));
    assert_eq!(AUTO_SAVE_INTERVAL, Duration::from_secs(2));
}

#[test]
fn a_changed_preference_asks_for_a_frame_to_save_it_in() {
    let _trace = tracing_guard();
    let mut rig = Setup {
        storage: Some(FakeStorage::default()),
        ..Setup::default()
    }
    .build();
    rig.load_quietly();
    rig.harness.run();
    let mut storage = FakeStorage::default();
    rig.harness.state_mut().save(&mut storage);
    rig.harness.run();
    assert!(rig.repaint_delay() > AUTO_SAVE_INTERVAL, "nothing to save");

    rig.harness.state_mut().prefs.background_chime = true;
    rig.harness.run();
    assert_eq!(rig.repaint_delay(), AUTO_SAVE_INTERVAL);

    rig.harness.state_mut().save(&mut storage);
    rig.harness.step();
    assert!(
        rig.repaint_delay() > AUTO_SAVE_INTERVAL,
        "saved: nothing due"
    );
}

#[test]
fn without_storage_nothing_waits_to_be_saved() {
    let _trace = tracing_guard();
    let mut rig = Rig::new();
    rig.load_quietly();
    rig.harness.run();
    rig.harness.state_mut().prefs.background_chime = true;
    rig.harness.run();
    assert!(rig.repaint_delay() > AUTO_SAVE_INTERVAL);
}

#[test]
fn a_stopped_worker_is_reported_instead_of_waiting_forever() {
    let _trace = tracing_guard();
    let mut rig = Setup {
        worker_alive: false,
        ..Setup::default()
    }
    .build();
    rig.harness.run();
    assert!(rig.has_label(crate::views::notices::WORKER_GONE));
    assert!(rig.has_label("No conversation is open."));
    assert!(!rig.has_label("Checking setup…"));
    rig.reveal_and_click("Files");
    let message = format!(
        "Could not read the project: {}",
        crate::model::WORKER_STOPPED
    );
    assert!(rig.has_label(&message));
}

/// The project's service thread ended without a word, between commands:
/// once everything it sent is read, the window says so, and reopening the
/// project starts it a new one.
#[test]
fn a_worker_that_dies_is_shown_and_the_project_can_be_reopened() {
    let _trace = tracing_guard();
    let mut rig = Rig::new().loaded();
    assert!(!rig.has_label(crate::views::notices::WORKER_GONE));
    rig.endpoint().clear();
    rig.harness.run();
    assert!(rig.has_label(crate::views::notices::WORKER_GONE));
    rig.click(crate::views::notices::REOPEN);
    rig.harness.run();
    assert_eq!(rig.opened.lock().expect("opened").len(), 2);
    assert!(!rig.has_label(crate::views::notices::WORKER_GONE));
}

#[test]
fn a_cancel_the_worker_never_got_is_withdrawn() {
    let _trace = tracing_guard();
    let mut rig = Rig::new().loaded();
    rig.start(9, "Investigator", ActivityKind::Agent, true);
    rig.harness.step();
    rig.click(crate::screens::project::status_bar::SUMMARY_NAME);
    rig.harness.step();
    rig.endpoint().clear();
    rig.click("Cancel Investigator");
    assert!(rig.has_label("Running"));
    assert!(
        rig.has_label("Cancel Investigator"),
        "it can be tried again"
    );
}

#[test]
fn the_shell_works_in_the_light_theme() {
    let _trace = tracing_guard();
    let mut rig = Setup {
        theme: egui::Theme::Light,
        config: LaunchConfig {
            debug_ui: true,
            ..config()
        },
        tofu: true,
        ..Setup::default()
    }
    .build()
    .loaded();
    rig.click(crate::screens::project::status_bar::SUMMARY_NAME);
    rig.harness.run();
    assert_eq!(rig.activity(), "Done: Scanning todo-web");
}

#[test]
fn the_appearance_follows_the_preference() {
    let _trace = tracing_guard();
    let mut rig = Rig::new().loaded();
    assert_eq!(rig.app().appearance, crate::theme::Appearance::System);
    rig.harness
        .key_press_modifiers(Modifiers::COMMAND, Key::Comma);
    rig.harness.run();
    assert_eq!(rig.app().settings_section(), Some(SettingsSection::General));
    rig.click("Dark");
    rig.harness.run();
    assert_eq!(rig.app().prefs.appearance, crate::theme::Appearance::Dark);
    assert_eq!(
        rig.harness.ctx.options(|o| o.theme_preference),
        egui::ThemePreference::Dark
    );
}
