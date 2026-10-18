//! The shell, driven headlessly through egui_kittest against a fake worker.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use eframe::App as _;
use egui::{Role, ViewportId};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use polywright_core::{
    ActivityId, ActivityKind, ActivityOutcome, Entry, EntryKind, Event, Project, ProjectSummary,
    WorkerEndpoint, channel,
};
use polywright_testkit::{FakeStorage, Recorder, tracing_guard};

use super::*;
use crate::model::WORKER_STOPPED;
use crate::settings::DEFAULT_VOLUME;
use crate::views::top_bar::{PATH_CHARS, truncate_start};

const ROOT: &str = "/Users/someone/Documents/projects/ai/personal/poly-wright/samples/todo-web";
const SCAN: ActivityId = ActivityId(1);

fn project() -> Project {
    Project {
        root: PathBuf::from(ROOT),
        name: "todo-web".to_string(),
    }
}

fn config() -> LaunchConfig {
    LaunchConfig {
        project: project(),
        debug_ui: false,
        exit_after_frames: None,
        launched_at: Instant::now(),
    }
}

fn summary(entries: Vec<Entry>, truncated: bool) -> ProjectSummary {
    ProjectSummary {
        name: "todo-web".to_string(),
        root: PathBuf::from(ROOT),
        polywright_dir: false,
        entries,
        truncated,
    }
}

fn entry(name: &str, kind: EntryKind) -> Entry {
    Entry {
        name: name.to_string(),
        kind,
    }
}

fn sample_entries() -> Vec<Entry> {
    vec![
        entry("assets", EntryKind::Dir),
        entry("index.html", EntryKind::File),
        entry("latest", EntryKind::Other),
    ]
}

/// The shell under test, its fake worker, and what it played.
struct Rig {
    harness: Harness<'static, PolyWrightApp>,
    endpoint: Option<WorkerEndpoint>,
    cues: Recorder<(Cue, f32)>,
}

struct Setup {
    config: LaunchConfig,
    storage: Option<FakeStorage>,
    theme: egui::Theme,
    max_steps: u64,
    worker_alive: bool,
    /// Draw missing glyphs as boxes instead of panicking: egui's own
    /// inspection ui uses emoji the bundled fonts lack. The real app falls
    /// back to the system's fonts.
    tofu: bool,
}

impl Default for Setup {
    fn default() -> Self {
        Self {
            config: config(),
            storage: None,
            theme: egui::Theme::Dark,
            max_steps: 4,
            worker_alive: true,
            tofu: false,
        }
    }
}

impl Setup {
    fn build(self) -> Rig {
        let (link, endpoint) = channel(Arc::new(|| {}));
        let endpoint = self.worker_alive.then_some(endpoint);
        let cues = Recorder::new();
        let sink_cues = cues.clone();
        let sink: CueSink = Box::new(move |cue, volume| sink_cues.push((cue, volume)));
        let Setup {
            config, storage, ..
        } = self;
        let mut builder = Harness::builder();
        if self.tofu {
            builder = builder.allow_missing_glyphs();
        }
        let harness = builder
            .with_size(egui::vec2(1280.0, 800.0))
            .with_theme(self.theme)
            .with_max_steps(self.max_steps)
            .build_eframe(move |cc| {
                let storage = storage.as_ref().map(|s| s as &dyn eframe::Storage);
                PolyWrightApp::new(&cc.egui_ctx, storage, config, link, sink)
            });
        Rig {
            harness,
            endpoint,
            cues,
        }
    }
}

impl Rig {
    fn new() -> Self {
        Setup::default().build()
    }

    fn endpoint(&self) -> &WorkerEndpoint {
        self.endpoint.as_ref().expect("the fake worker is running")
    }

    fn emit(&self, event: Event) {
        assert!(self.endpoint().emit(event), "the shell dropped its link");
    }

    /// Every command the shell has sent since the last call.
    fn commands(&self) -> Vec<Command> {
        let mut commands = Vec::new();
        while let Some(command) = self.endpoint().try_recv() {
            commands.push(command);
        }
        commands
    }

    fn start(&self, id: u64, label: &str, kind: ActivityKind, cancellable: bool) {
        self.emit(Event::ActivityStarted {
            id: ActivityId(id),
            label: label.to_string(),
            kind,
            cancellable,
        });
    }

    fn finish(&self, id: u64, outcome: ActivityOutcome) {
        self.emit(Event::ActivityFinished {
            id: ActivityId(id),
            outcome,
        });
    }

    /// Answer the first frame's LoadSummary the way the real worker does, and
    /// let the shell settle.
    fn load(&mut self, summary: Result<ProjectSummary, String>) {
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

    fn loaded(mut self) -> Self {
        assert_eq!(self.commands(), [Command::LoadSummary]);
        self.load(Ok(summary(sample_entries(), false)));
        self
    }

    fn has_label(&self, label: &str) -> bool {
        self.harness.query_by_label(label).is_some()
    }

    fn label_count(&self, label: &str) -> usize {
        self.harness.query_all_by_label(label).count()
    }

    /// Click `label`, then draw one more frame so its effect is on screen.
    fn click(&mut self, label: &str) {
        self.harness.get_by_label(label).click();
        self.harness.step();
        self.harness.step();
    }

    /// The text a toolbar button shows, which is its accessible value.
    fn value_of(&self, label: &str) -> String {
        self.harness
            .get_by_role_and_label(Role::Button, label)
            .value()
            .unwrap_or_default()
    }

    fn app(&self) -> &PolyWrightApp {
        self.harness.state()
    }

    /// Whether the last frame asked the window to close.
    fn closed_this_frame(&self) -> bool {
        self.harness.output().viewport_output[&ViewportId::ROOT]
            .commands
            .contains(&egui::ViewportCommand::Close)
    }

    fn repaint_delay(&self) -> Duration {
        self.harness.output().viewport_output[&ViewportId::ROOT].repaint_delay
    }
}

#[test]
fn the_first_frame_asks_for_the_summary_once_and_shows_it_loading() {
    let _trace = tracing_guard();
    let mut rig = Rig::new();
    assert_eq!(rig.commands(), [Command::LoadSummary]);
    assert!(rig.has_label("PolyWright"));
    assert!(rig.has_label("Reading the project folder..."));
    assert!(rig.has_label("Checking..."));
    assert_eq!(rig.value_of("Activity"), "Idle");
    assert!(rig.has_label(overview::AGENTS_NOTE));
    assert!(rig.has_label(overview::VERSION));
    rig.harness.run_steps(3);
    assert!(rig.commands().is_empty(), "LoadSummary is sent only once");
}

#[test]
fn the_scan_shows_in_activity_then_the_entries_fill_in_quietly() {
    let _trace = tracing_guard();
    let mut rig = Rig::new();
    assert_eq!(rig.commands(), [Command::LoadSummary]);
    rig.start(SCAN.0, "Scanning todo-web", ActivityKind::Background, false);
    rig.harness.step();
    assert_eq!(rig.value_of("Activity"), "1 running");

    rig.emit(Event::SummaryLoaded(Ok(summary(sample_entries(), false))));
    rig.finish(SCAN.0, ActivityOutcome::Succeeded);
    rig.harness.run();
    assert_eq!(rig.value_of("Activity"), "Idle");
    assert!(rig.has_label("assets/"));
    assert!(rig.has_label("index.html"));
    assert!(rig.has_label("latest (other)"));
    assert!(rig.has_label("3 entries"));
    assert!(!rig.has_label("Reading the project folder..."));
    assert!(rig.has_label("Not created yet. Opening a folder never creates it."));
    assert!(rig.cues.is_empty(), "a background scan finishing is quiet");
}

#[test]
fn a_project_with_a_marker_says_so() {
    let _trace = tracing_guard();
    let mut rig = Rig::new();
    let mut marked = summary(sample_entries(), false);
    marked.polywright_dir = true;
    rig.load(Ok(marked));
    assert!(rig.has_label("Present"));
}

#[test]
fn the_activity_popover_lists_work_and_finished_work_lingers() {
    let _trace = tracing_guard();
    let mut rig = Rig::new().loaded();
    rig.click("Activity");
    rig.harness.run();
    assert!(rig.has_label("Running and recent work"));
    assert!(rig.has_label("Scanning todo-web"));
    assert!(rig.has_label("Done"));
    assert!(
        rig.harness
            .query_by_label_contains("Background - ")
            .is_some()
    );
    assert!(
        rig.repaint_delay() > Duration::ZERO,
        "no spinning while idle"
    );

    // Four seconds after it finished, the scan drops off the list.
    rig.harness.run_steps(20);
    assert!(!rig.has_label("Scanning todo-web"));
    assert!(rig.has_label("Nothing is running."));
}

#[test]
fn an_empty_activity_popover_says_nothing_is_running() {
    let _trace = tracing_guard();
    let mut rig = Rig::new();
    rig.click("Activity");
    rig.harness.step();
    assert!(rig.has_label("Nothing is running."));
}

#[test]
fn cancelling_shows_at_once_and_sends_cancel() {
    let _trace = tracing_guard();
    let mut rig = Rig::new().loaded();
    rig.start(7, "Coder: add a button", ActivityKind::Agent, true);
    rig.harness.step();
    assert_eq!(rig.value_of("Activity"), "1 running");
    rig.click("Activity");
    rig.harness.step();
    assert!(rig.has_label("Running"));
    assert!(rig.harness.query_by_label_contains("Agent - ").is_some());

    rig.click("Cancel");
    assert_eq!(rig.commands(), [Command::Cancel(ActivityId(7))]);
    assert!(rig.has_label("Cancelling"));
    assert!(!rig.has_label("Cancel"), "no second cancel");
    assert_eq!(rig.cues.take(), [(Cue::Click, DEFAULT_VOLUME); 2]);

    rig.finish(7, ActivityOutcome::Cancelled);
    rig.harness.run();
    assert!(rig.has_label("Cancelled"));
    assert!(rig.cues.is_empty(), "a cancel the user asked for is quiet");
}

#[test]
fn failures_sound_an_error_and_finished_agents_chime() {
    let _trace = tracing_guard();
    let mut rig = Rig::new().loaded();
    rig.start(2, "Coder", ActivityKind::Agent, false);
    rig.start(3, "Indexing", ActivityKind::Background, false);
    rig.harness.step();
    assert_eq!(rig.value_of("Activity"), "2 running");
    rig.finish(2, ActivityOutcome::Succeeded);
    rig.finish(
        3,
        ActivityOutcome::Failed {
            message: "disk full".to_string(),
        },
    );
    rig.harness.run();
    assert_eq!(
        rig.cues.take(),
        [(Cue::Done, DEFAULT_VOLUME), (Cue::Error, DEFAULT_VOLUME)]
    );
    rig.click("Activity");
    rig.harness.run();
    assert!(rig.has_label("Failed: disk full"));
}

#[test]
fn a_failed_scan_explains_itself_and_can_be_retried() {
    let _trace = tracing_guard();
    let mut rig = Rig::new();
    assert_eq!(rig.commands(), [Command::LoadSummary]);
    rig.load(Err("permission denied".to_string()));
    assert!(rig.has_label("Could not read the project: permission denied"));
    assert!(rig.has_label("Unknown"));
    assert_eq!(rig.cues.take(), [(Cue::Error, DEFAULT_VOLUME)]);

    rig.click("Retry");
    assert_eq!(rig.commands(), [Command::LoadSummary]);
    assert!(rig.has_label("Reading the project folder..."));
    assert_eq!(rig.cues.take(), [(Cue::Click, DEFAULT_VOLUME)]);
}

#[test]
fn a_truncated_folder_says_it_has_more() {
    let _trace = tracing_guard();
    let mut rig = Rig::new();
    let many: Vec<Entry> = (0..1000)
        .map(|i| entry(&format!("file-{i:04}.txt"), EntryKind::File))
        .collect();
    rig.load(Ok(summary(many, true)));
    assert!(rig.has_label("Showing the first 1000 entries. The folder has more."));
    assert!(rig.has_label("file-0000.txt"));
    assert!(
        !rig.has_label("file-0999.txt"),
        "only visible rows are laid out"
    );
}

#[test]
fn an_empty_folder_says_so() {
    let _trace = tracing_guard();
    let mut rig = Rig::new();
    rig.load(Ok(summary(Vec::new(), false)));
    assert!(rig.has_label("This folder is empty."));
}

#[test]
fn the_top_bar_truncates_the_path_and_shows_it_whole_on_hover() {
    let _trace = tracing_guard();
    let mut rig = Rig::new().loaded();
    let short = truncate_start(ROOT, PATH_CHARS);
    assert!(short.starts_with("..."));
    assert_eq!(rig.label_count(ROOT), 1, "the Overview shows it whole");
    rig.harness.get_by_label(&short).hover();
    rig.harness.run_steps(4);
    assert_eq!(rig.label_count(ROOT), 2, "and so does the tooltip");
}

#[test]
fn the_views_list_selects_overview() {
    let _trace = tracing_guard();
    let mut rig = Rig::new().loaded();
    rig.click("Overview");
    rig.harness.run();
    assert_eq!(rig.app().view, ViewId::Overview);
    assert_eq!(rig.cues.take(), [(Cue::Click, DEFAULT_VOLUME)]);
}

#[test]
fn muting_silences_every_cue_until_sound_is_back() {
    let _trace = tracing_guard();
    let mut rig = Rig::new().loaded();
    rig.harness
        .get_by_role_and_label(Role::Switch, "Sound")
        .click();
    rig.harness.run();
    assert!(!rig.app().settings.sound_enabled);
    rig.click("Overview");
    rig.harness.run();
    assert!(rig.cues.is_empty(), "muted: not even the mute's own cue");

    rig.harness
        .get_by_role_and_label(Role::Switch, "Sound")
        .click();
    rig.harness.run();
    assert!(rig.app().settings.sound_enabled);
    assert_eq!(rig.cues.take(), [(Cue::ToggleOn, DEFAULT_VOLUME)]);
}

#[test]
fn the_volume_popover_sets_the_level_cues_play_at() {
    let _trace = tracing_guard();
    let mut rig = Rig::new().loaded();
    assert_eq!(rig.value_of("Volume"), "60%");
    rig.click("Volume");
    rig.harness.run();
    assert!(rig.has_label("Let go of the slider to hear the new level."));
    assert_eq!(rig.cues.take(), [(Cue::Click, DEFAULT_VOLUME)]);

    let rect = rig
        .harness
        .get_by_role_and_label(Role::Slider, "Cue volume")
        .rect();
    let start = egui::pos2(rect.left() + 30.0, rect.center().y);
    let end = egui::pos2(rect.left() + 2.0, rect.center().y);
    rig.harness.hover_at(start);
    rig.harness.drag_at(start);
    rig.harness.hover_at(end);
    rig.harness.drop_at(end);
    rig.harness.run();
    let volume = rig.app().settings.volume;
    assert!(volume < DEFAULT_VOLUME, "{volume}");
    assert_eq!(rig.cues.take(), [(Cue::Click, volume)]);
}

#[test]
fn the_volume_hint_explains_a_muted_slider() {
    let _trace = tracing_guard();
    let mut rig = Rig::new().loaded();
    rig.harness
        .get_by_role_and_label(Role::Switch, "Sound")
        .click();
    rig.harness.run();
    rig.click("Volume");
    rig.harness.run();
    assert!(rig.has_label("Sound is off. Turn on Sound to hear cues."));
}

#[test]
fn f12_and_the_debug_switch_open_and_close_the_debug_window() {
    let _trace = tracing_guard();
    let mut rig = Rig::new().loaded();
    assert!(!rig.has_label("Debug tools"));
    rig.harness.key_press(egui::Key::F12);
    rig.harness.run();
    assert!(rig.has_label("Debug tools"));
    assert!(rig.has_label("First frame: -"));
    assert!(
        rig.has_label("No frame times yet. The renderer reports them from the second frame on.")
    );
    rig.harness.key_press(egui::Key::F12);
    rig.harness.run();
    assert!(!rig.has_label("Debug tools"));

    rig.harness
        .get_by_role_and_label(Role::Switch, "Debug")
        .click();
    rig.harness.run();
    assert!(rig.app().debug.open);
    assert!(rig.has_label("Debug tools"));
    rig.click("Close window");
    rig.harness.run();
    assert!(!rig.app().debug.open);
}

#[test]
fn the_debug_window_reports_measured_frames() {
    let _trace = tracing_guard();
    let mut rig = Setup {
        config: LaunchConfig {
            debug_ui: true,
            ..config()
        },
        ..Setup::default()
    }
    .build()
    .loaded();
    rig.harness.state_mut().stats.record(Some(0.2));
    rig.harness.state_mut().stats.record(Some(0.004));
    rig.harness.state_mut().stats.record(Some(0.020));
    rig.harness.run();
    assert!(rig.has_label("First frame: 200.0 ms"));
    assert!(rig.has_label("Frames sampled"));
    assert!(rig.has_label("Median (p50)"));
    assert!(rig.has_label("4.0 ms"), "the median");
    assert_eq!(rig.label_count("20.0 ms"), 2, "p95 and the slowest");
    assert!(rig.has_label("Hitches over 16.7 ms"));
    assert!(rig.has_label(debug::BUILD_PROFILE));
    assert!(rig.has_label(debug::OS));
}

#[test]
fn debug_on_hover_and_the_egui_inspection_section() {
    let _trace = tracing_guard();
    let mut rig = Setup {
        config: LaunchConfig {
            debug_ui: true,
            ..config()
        },
        tofu: true,
        ..Setup::default()
    }
    .build()
    .loaded();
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

    rig.click("egui inspection");
    rig.harness.run();
    assert!(rig.has_label("Total ui frames:"));
}

#[test]
fn each_cue_button_plays_its_cue() {
    let _trace = tracing_guard();
    let mut rig = Setup {
        config: LaunchConfig {
            debug_ui: true,
            ..config()
        },
        ..Setup::default()
    }
    .build()
    .loaded();
    for cue in Cue::ALL {
        rig.harness
            .get_by_role_and_label(Role::Button, cue.label())
            .click();
        rig.harness.run();
    }
    let played: Vec<Cue> = rig.cues.take().into_iter().map(|(cue, _)| cue).collect();
    assert_eq!(played, Cue::ALL);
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
    // egui asks for one more frame after a viewport command, so the
    // integration sees it; after that nothing asks for more.
    rig.harness.step();
    assert!(!rig.closed_this_frame());
    assert!(rig.repaint_delay() > Duration::ZERO, "and repaints stop");
}

impl Rig {
    /// Deliver a summary without running the harness to rest.
    fn load_quietly(&self) {
        self.emit(Event::SummaryLoaded(Ok(summary(Vec::new(), false))));
    }
}

#[test]
fn settings_load_from_storage_and_save_back() {
    let _trace = tracing_guard();
    let mut storage = FakeStorage::default();
    crate::settings::Settings {
        sound_enabled: false,
        volume: 0.25,
    }
    .save(&mut storage);
    let mut rig = Setup {
        storage: Some(storage),
        ..Setup::default()
    }
    .build()
    .loaded();
    assert_eq!(rig.value_of("Volume"), "25%");
    assert!(!rig.app().settings.sound_enabled);

    rig.harness
        .get_by_role_and_label(Role::Switch, "Sound")
        .click();
    rig.harness.run();
    assert_eq!(rig.cues.take(), [(Cue::ToggleOn, 0.25)]);

    let mut saved = FakeStorage::default();
    rig.harness.state_mut().save(&mut saved);
    let reloaded = crate::settings::Settings::load(Some(&saved));
    assert!(reloaded.sound_enabled);
    assert_eq!(reloaded.volume, 0.25);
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
    let message = format!("Could not read the project: {WORKER_STOPPED}");
    assert!(rig.has_label(&message));
}

#[test]
fn a_cancel_the_worker_never_got_is_withdrawn() {
    let _trace = tracing_guard();
    let mut rig = Rig::new().loaded();
    rig.start(9, "Investigator", ActivityKind::Agent, true);
    rig.harness.step();
    rig.click("Activity");
    rig.harness.step();
    rig.endpoint = None;
    rig.click("Cancel");
    assert!(rig.has_label("Running"));
    assert!(rig.has_label("Cancel"), "it can be tried again");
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
        ..Setup::default()
    }
    .build()
    .loaded();
    rig.click("Activity");
    rig.harness.run();
    assert_eq!(
        rig.label_count("Done"),
        2,
        "the scan's state and the cue button"
    );
    assert!(!rig.app().debug.debug_on_hover);
}
