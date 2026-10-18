//! The shell, driven headlessly through egui_kittest against a fake worker.
//!
//! This file holds the rig and the tests of the shell itself; each view's
//! tests are in `tests/`.

mod banners;
mod changes;
mod conversation;
mod decisions;
mod generated;
mod refusals;
mod settings;
mod tasks;

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use eframe::App as _;
use egui::os::OperatingSystem;
use egui::{Key, Modifiers, Role, ViewportId};
use egui_kittest::Harness;
use egui_kittest::kittest::{NodeT, Queryable};
use polywright_core::conversation::{ConversationKind, Message};
use polywright_core::setup::SetupReport;
use polywright_core::worker::NoticeLevel;
use polywright_core::workspace::WorkspaceManifest;
use polywright_core::{
    ActivityId, ActivityKind, ActivityOutcome, Entry, EntryKind, Event, Project, ProjectSummary,
    WorkerEndpoint, channel,
};
use polywright_testkit::{FakeStorage, Recorder, tracing_guard};

use super::*;
use crate::activity::LINGER_SECS;
use crate::model::WORKER_STOPPED;
use crate::settings::DEFAULT_VOLUME;
use crate::tests::fixtures::{conv, ready_report};
use crate::views::top_bar::{PATH_CHARS, truncate_start};
use crate::widgets::tests::pulse_around;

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
        project: Some(project()),
        debug_ui: false,
        exit_after_frames: None,
        launched_at: Instant::now(),
        creator: false,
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

/// What the first frame sends, for a project or for a new one.
fn startup_commands(creator: bool) -> Vec<Command> {
    let conversation = if creator {
        Command::StartCreator(CreatorMode::NewProject)
    } else {
        Command::OpenConversation
    };
    vec![
        Command::LoadSummary,
        Command::LoadSetup,
        conversation,
        Command::LoadTasks,
        Command::LoadDecisions,
        Command::LoadWorkspace,
    ]
}

/// The shell under test, its fake worker, and what it played.
pub(crate) struct Rig {
    pub(crate) harness: Harness<'static, PolyWrightApp>,
    pub(crate) endpoint: Option<WorkerEndpoint>,
    pub(crate) cues: Recorder<(Cue, f32)>,
}

pub(crate) struct Setup {
    pub(crate) config: LaunchConfig,
    pub(crate) storage: Option<FakeStorage>,
    pub(crate) theme: egui::Theme,
    pub(crate) max_steps: u64,
    pub(crate) worker_alive: bool,
    /// Draw missing glyphs as boxes instead of panicking: egui's own
    /// inspection ui uses emoji the bundled fonts lack. The real app falls
    /// back to the system's fonts.
    pub(crate) tofu: bool,
    /// The platform egui is told it runs on, which decides how shortcuts are
    /// spelled.
    pub(crate) os: OperatingSystem,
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
            os: OperatingSystem::Nix,
        }
    }
}

impl Setup {
    pub(crate) fn build(self) -> Rig {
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
            .with_os(self.os)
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
    pub(crate) fn new() -> Self {
        Setup::default().build()
    }

    fn endpoint(&self) -> &WorkerEndpoint {
        self.endpoint.as_ref().expect("the fake worker is running")
    }

    pub(crate) fn emit(&self, event: Event) {
        assert!(self.endpoint().emit(event), "the shell dropped its link");
    }

    /// Every command the shell has sent since the last call.
    pub(crate) fn commands(&self) -> Vec<Command> {
        let mut commands = Vec::new();
        while let Some(command) = self.endpoint().try_recv() {
            commands.push(command);
        }
        commands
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
    /// real worker does: setup ready, an empty conversation, and nothing
    /// else yet.
    pub(crate) fn answer_startup(&self, report: SetupReport, messages: Vec<Message>) {
        self.emit(Event::Setup(report));
        self.emit(Event::ConversationOpened {
            conversation: conv(),
            messages,
            kind: ConversationKind::ProjectAgent,
        });
        self.emit(Event::Tasks(Vec::new()));
        self.emit(Event::Decisions(Vec::new()));
        self.emit(Event::Workspace(WorkspaceManifest::default()));
    }

    /// Check the first frame's commands and answer them, but not the summary.
    pub(crate) fn startup(&self) {
        assert_eq!(self.commands(), startup_commands(false));
        self.answer_startup(ready_report(), Vec::new());
    }

    /// Answer the first frame's LoadSummary the way the real worker does, and
    /// let the shell settle.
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
        self.harness.query_by_label(label).is_some()
    }

    pub(crate) fn has_label_containing(&self, label: &str) -> bool {
        self.harness.query_by_label_contains(label).is_some()
    }

    pub(crate) fn label_count(&self, label: &str) -> usize {
        self.harness.query_all_by_label(label).count()
    }

    /// Click `label`, then draw one more frame so its effect is on screen.
    pub(crate) fn click(&mut self, label: &str) {
        self.harness.get_by_label(label).click();
        self.harness.step();
        self.harness.step();
    }

    /// Activate the control `label` the way a screen reader does, which
    /// works wherever it is scrolled to.
    pub(crate) fn reveal_and_click(&mut self, label: &str) {
        self.harness.get_by_label(label).click_accesskit();
        self.harness.step();
        self.harness.step();
    }

    /// Show the view `label` and let the shell settle.
    pub(crate) fn show(&mut self, label: &str) {
        self.click(label);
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

    /// The text a toolbar button shows, which is its accessible value.
    pub(crate) fn value_of(&self, label: &str) -> String {
        self.harness
            .get_by_role_and_label(Role::Button, label)
            .value()
            .unwrap_or_default()
    }

    pub(crate) fn app(&self) -> &PolyWrightApp {
        self.harness.state()
    }

    /// The cues played since the last call, without their volume.
    pub(crate) fn played(&self) -> Vec<Cue> {
        self.cues.take().into_iter().map(|(cue, _)| cue).collect()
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
fn the_first_frame_asks_for_everything_once_and_shows_it_loading() {
    let _trace = tracing_guard();
    let mut rig = Rig::new();
    assert_eq!(rig.commands(), startup_commands(false));
    assert!(rig.has_label("PolyWright"));
    assert!(rig.has_label("Opening the conversation..."));
    assert!(rig.has_label("Checking setup..."));
    assert_eq!(rig.value_of("Activity"), "Idle");
    rig.click("Overview");
    assert!(rig.has_label("Reading the project folder..."));
    assert!(rig.has_label("Checking..."));
    assert!(rig.has_label(overview::AGENTS_NOTE));
    assert!(rig.has_label(overview::VERSION));
    rig.harness.run_steps(3);
    assert!(rig.commands().is_empty(), "each is sent only once");
}

#[test]
fn a_new_project_starts_the_project_creator() {
    let _trace = tracing_guard();
    let rig = Setup {
        config: LaunchConfig {
            creator: true,
            ..config()
        },
        ..Setup::default()
    }
    .build();
    assert_eq!(rig.commands(), startup_commands(true));
    assert_eq!(
        first_commands(true)[1],
        Command::StartCreator(CreatorMode::NewProject)
    );
}

#[test]
fn the_scan_shows_in_activity_then_the_entries_fill_in_quietly() {
    let _trace = tracing_guard();
    let mut rig = Rig::new();
    rig.startup();
    rig.start(SCAN.0, "Scanning todo-web", ActivityKind::Background, false);
    rig.harness.step();
    assert_eq!(rig.value_of("Activity"), "1 running");

    rig.emit(Event::SummaryLoaded(Ok(summary(sample_entries(), false))));
    rig.finish(SCAN.0, ActivityOutcome::Succeeded);
    rig.harness.run();
    rig.show("Overview");
    assert_eq!(rig.value_of("Activity"), "Done: Scanning todo-web");
    assert!(rig.has_label("assets/"));
    assert!(rig.has_label("index.html"));
    assert!(rig.has_label("latest (other)"));
    assert!(rig.has_label("3 entries"));
    assert!(!rig.has_label("Reading the project folder..."));
    assert!(rig.has_label("Not created yet. Opening a folder never creates it."));
    assert_eq!(rig.played(), [Cue::Click], "only the view switch sounds");
}

#[test]
fn a_scan_that_starts_and_ends_within_a_frame_still_shows_in_activity() {
    let _trace = tracing_guard();
    let mut rig = Rig::new();
    rig.startup();
    // The real worker reports the start, the result and the finish within
    // microseconds, so the shell sees all three in one frame.
    rig.load(Ok(summary(sample_entries(), false)));
    let finished_at = rig.harness.ctx.input(|input| input.time);
    assert_eq!(rig.value_of("Activity"), "Done: Scanning todo-web");
    assert!(
        rig.repaint_delay() > Duration::ZERO,
        "no spinning while it lingers"
    );

    while rig.harness.ctx.input(|input| input.time) - finished_at < LINGER_SECS - 1.0 {
        rig.harness.step();
    }
    assert_eq!(rig.value_of("Activity"), "Done: Scanning todo-web");
    rig.harness.run_steps(6);
    assert_eq!(rig.value_of("Activity"), "Idle");
    assert!(rig.cues.is_empty(), "a background scan finishing is quiet");
}

#[test]
fn a_project_with_a_marker_says_so() {
    let _trace = tracing_guard();
    let mut rig = Rig::new();
    rig.startup();
    let mut marked = summary(sample_entries(), false);
    marked.polywright_dir = true;
    rig.load(Ok(marked));
    rig.show("Overview");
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
    assert!(rig.has_label_containing("Background - "));
    assert!(
        rig.repaint_delay() > Duration::ZERO,
        "no spinning while idle"
    );

    // Four seconds after it finished, the scan drops off the list.
    rig.harness.run_steps(20);
    assert!(!rig.has_label("Scanning todo-web"));
    assert!(rig.has_label("Nothing is running."));
    assert_eq!(rig.value_of("Activity"), "Idle");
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
    assert_eq!(rig.value_of("Activity"), "1 agent running");
    rig.click("Activity");
    rig.harness.step();
    assert!(rig.has_label("Running"));
    assert!(rig.has_label_containing("Agent - "));

    rig.click("Cancel");
    assert_eq!(rig.commands(), [Command::Cancel(ActivityId(7))]);
    assert!(rig.has_label("Cancelling"));
    assert!(!rig.has_label("Cancel"), "no second cancel");
    assert_eq!(rig.cues.take(), [(Cue::Click, DEFAULT_VOLUME); 2]);

    rig.finish(7, ActivityOutcome::Cancelled);
    rig.harness.run();
    assert!(rig.has_label("Cancelled"));
    assert_eq!(rig.value_of("Activity"), "Cancelled: Coder: add a button");
    assert!(rig.cues.is_empty(), "a cancel the user asked for is quiet");
}

#[test]
fn an_agent_s_progress_shows_in_the_popover() {
    let _trace = tracing_guard();
    let mut rig = Rig::new().loaded();
    rig.start(8, "coder: Add dark mode", ActivityKind::Agent, false);
    rig.emit(Event::ActivityUpdated {
        id: ActivityId(8),
        detail: "implement".to_string(),
    });
    rig.harness.step();
    rig.click("Activity");
    rig.harness.step();
    assert!(rig.has_label("implement"));
}

#[test]
fn failures_sound_an_error_and_finished_agents_chime() {
    let _trace = tracing_guard();
    let mut rig = Rig::new().loaded();
    rig.start(2, "Coder", ActivityKind::Agent, false);
    rig.start(3, "Indexing", ActivityKind::Background, false);
    rig.harness.step();
    assert_eq!(rig.value_of("Activity"), "1 agent + 1 more running");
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
    assert_eq!(rig.value_of("Activity"), "Failed: Indexing");
    rig.click("Activity");
    rig.harness.run();
    assert!(rig.has_label("Failed: disk full"));
}

#[test]
fn a_cue_queued_twice_in_a_frame_plays_once() {
    let _trace = tracing_guard();
    let mut rig = Rig::new().loaded();
    rig.start(2, "A", ActivityKind::Agent, false);
    rig.start(3, "B", ActivityKind::Agent, false);
    rig.harness.step();
    rig.finish(2, ActivityOutcome::Succeeded);
    rig.finish(3, ActivityOutcome::Succeeded);
    rig.harness.run();
    assert_eq!(rig.played(), [Cue::Done]);
    assert_eq!(
        distinct(vec![Cue::Error, Cue::Done, Cue::Error]),
        [Cue::Error, Cue::Done]
    );
}

#[test]
fn notices_show_on_every_view_styled_by_level() {
    let _trace = tracing_guard();
    let mut rig = Rig::new().loaded();
    for (level, text) in [
        (NoticeLevel::Info, "For your information."),
        (NoticeLevel::Warning, "Check this."),
        (NoticeLevel::Error, "That failed."),
    ] {
        rig.emit(Event::Notice {
            level,
            text: text.to_string(),
        });
    }
    rig.harness.run();
    assert_eq!(rig.played(), [Cue::Error], "only an error sounds");
    rig.show("Decisions");
    for label in [
        "Note",
        "Warning",
        "Error",
        "For your information.",
        "That failed.",
    ] {
        assert!(rig.has_label(label), "{label}");
    }
    assert_eq!(rig.label_count("Dismiss"), 3);
}

#[test]
fn a_failed_scan_explains_itself_and_can_be_retried() {
    let _trace = tracing_guard();
    let mut rig = Rig::new();
    rig.startup();
    rig.load(Err("permission denied".to_string()));
    assert_eq!(rig.cues.take(), [(Cue::Error, DEFAULT_VOLUME)]);
    rig.show("Overview");
    assert!(rig.has_label("Could not read the project: permission denied"));
    assert!(rig.has_label("Unknown"));
    assert_eq!(rig.value_of("Activity"), "Failed: Scanning todo-web");
    rig.cues.take();

    rig.click("Retry");
    assert_eq!(rig.commands(), [Command::LoadSummary]);
    assert!(rig.has_label("Reading the project folder..."));
    assert_eq!(rig.cues.take(), [(Cue::Click, DEFAULT_VOLUME)]);
}

#[test]
fn a_truncated_folder_says_it_has_more() {
    let _trace = tracing_guard();
    let mut rig = Rig::new();
    rig.startup();
    let many: Vec<Entry> = (0..1000)
        .map(|i| entry(&format!("file-{i:04}.txt"), EntryKind::File))
        .collect();
    rig.load(Ok(summary(many, true)));
    rig.show("Overview");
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
    rig.startup();
    rig.load(Ok(summary(Vec::new(), false)));
    rig.show("Overview");
    assert!(rig.has_label("This folder is empty."));
}

#[test]
fn the_top_bar_truncates_the_path_and_shows_it_whole_on_hover() {
    let _trace = tracing_guard();
    let mut rig = Rig::new().loaded();
    rig.show("Overview");
    let short = truncate_start(ROOT, PATH_CHARS);
    assert!(short.starts_with("..."));
    assert_eq!(rig.label_count(ROOT), 1, "the Overview shows it whole");
    rig.harness.get_by_label(&short).hover();
    rig.harness.run_steps(4);
    assert_eq!(rig.label_count(ROOT), 2, "and so does the tooltip");
}

#[test]
fn the_views_list_switches_between_every_built_in_view() {
    let _trace = tracing_guard();
    let mut rig = Rig::new().loaded();
    assert_eq!(rig.app().ui_state.view, ViewId::Conversation);
    for view in ViewId::BUILT_IN {
        rig.show(view.label());
        assert_eq!(rig.app().ui_state.view, view);
    }
    assert_eq!(rig.played(), [Cue::Click; 5]);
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
    rig.finish(
        SCAN.0,
        ActivityOutcome::Failed {
            message: "late".to_string(),
        },
    );
    rig.start(5, "Coder", ActivityKind::Agent, false);
    rig.finish(5, ActivityOutcome::Succeeded);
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
fn the_keyboard_sets_the_volume_and_each_step_is_heard() {
    let _trace = tracing_guard();
    let mut rig = Rig::new().loaded();
    rig.click("Volume");
    rig.harness.run();
    assert_eq!(rig.cues.take(), [(Cue::Click, DEFAULT_VOLUME)]);
    rig.harness
        .get_by_role_and_label(Role::Slider, "Cue volume")
        .focus();
    rig.harness.run();
    assert!(rig.cues.is_empty(), "focus is quiet");

    rig.harness.key_press(Key::ArrowRight);
    rig.harness.run();
    let louder = rig.app().settings.volume;
    assert!(louder > DEFAULT_VOLUME, "{louder}");
    rig.harness.key_press(Key::ArrowLeft);
    rig.harness.key_press(Key::ArrowLeft);
    rig.harness.run();
    let quieter = rig.app().settings.volume;
    assert!(quieter < DEFAULT_VOLUME, "{quieter}");
    assert_eq!(rig.played(), [Cue::Click; 3]);
    assert_eq!(rig.value_of("Volume"), volume_label(quieter));
}

fn volume_label(volume: f32) -> String {
    crate::views::top_bar::volume_text(volume)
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

impl Rig {
    /// Whether the top bar's Debug switch shows on.
    fn debug_switch_on(&self) -> bool {
        self.harness
            .get_by_role_and_label(Role::Switch, "Debug")
            .accesskit_node()
            .toggled()
            == Some(egui::accesskit::Toggled::True)
    }
}

#[test]
fn f12_flips_the_debug_switch_exactly_like_a_click() {
    let _trace = tracing_guard();
    let mut rig = Rig::new().loaded();
    assert!(!rig.has_label("Debug tools"));
    let switch = rig
        .harness
        .get_by_role_and_label(Role::Switch, "Debug")
        .rect();

    // The frame F12 goes down, the switch flips, sounds and pulses.
    rig.harness.key_down(Key::F12);
    rig.harness.step();
    assert!(rig.app().debug.open);
    assert_eq!(rig.cues.take(), [(Cue::ToggleOn, DEFAULT_VOLUME)]);
    assert!(
        pulse_around(rig.harness.output(), switch).is_some(),
        "the Debug switch pulses"
    );
    rig.harness.key_up(Key::F12);
    rig.harness.run();
    assert!(rig.debug_switch_on());
    assert!(rig.has_label("Debug tools"));
    assert!(rig.has_label("First frame: -"));
    assert!(
        rig.has_label("No frame times yet. The renderer reports them from the second frame on.")
    );

    rig.harness.key_press(Key::F12);
    rig.harness.run();
    assert!(!rig.has_label("Debug tools"));
    assert!(!rig.debug_switch_on());
    assert_eq!(rig.cues.take(), [(Cue::ToggleOff, DEFAULT_VOLUME)]);
}

#[test]
fn cmd_or_ctrl_shift_d_flips_the_debug_switch_too() {
    let _trace = tracing_guard();
    let mut rig = Rig::new().loaded();
    // Cmd+Shift+D, as a Mac reports it.
    let mac = Modifiers::MAC_CMD | Modifiers::COMMAND | Modifiers::SHIFT;
    rig.harness.key_press_modifiers(mac, Key::D);
    rig.harness.run();
    assert!(rig.has_label("Debug tools"));
    assert!(rig.debug_switch_on());
    // Ctrl+Shift+D, as Windows and Linux report it.
    let others = Modifiers::CTRL | Modifiers::COMMAND | Modifiers::SHIFT;
    rig.harness.key_press_modifiers(others, Key::D);
    rig.harness.run();
    assert!(!rig.has_label("Debug tools"));
    assert_eq!(
        rig.cues.take(),
        [
            (Cue::ToggleOn, DEFAULT_VOLUME),
            (Cue::ToggleOff, DEFAULT_VOLUME)
        ]
    );

    // D alone, or without Shift, is not the shortcut.
    rig.harness.key_press(Key::D);
    rig.harness.key_press_modifiers(Modifiers::COMMAND, Key::D);
    rig.harness.run();
    assert!(!rig.app().debug.open);
    assert!(rig.cues.is_empty());
}

#[test]
fn the_debug_switch_names_its_shortcuts_on_hover() {
    let _trace = tracing_guard();
    let mut rig = Rig::new().loaded();
    rig.harness
        .get_by_role_and_label(Role::Switch, "Debug")
        .hover();
    rig.harness.run_steps(4);
    assert!(rig.has_label("Shortcut: F12 or Ctrl+Shift+D"));

    let mut mac = Setup {
        os: OperatingSystem::Mac,
        ..Setup::default()
    }
    .build()
    .loaded();
    mac.harness
        .get_by_role_and_label(Role::Switch, "Debug")
        .hover();
    mac.harness.run_steps(4);
    assert!(mac.has_label("Shortcut: F12 or Shift+Cmd+D"));
}

#[test]
fn closing_the_debug_window_sounds_like_turning_the_switch_off() {
    let _trace = tracing_guard();
    let mut rig = Rig::new().loaded();
    rig.harness
        .get_by_role_and_label(Role::Switch, "Debug")
        .click();
    rig.harness.run();
    assert!(rig.app().debug.open);
    assert!(rig.has_label("Debug tools"));
    assert_eq!(rig.cues.take(), [(Cue::ToggleOn, DEFAULT_VOLUME)]);

    // The title bar's close button.
    rig.click("Close window");
    rig.harness.run();
    assert!(!rig.app().debug.open);
    assert!(!rig.has_label("Debug tools"));
    assert!(!rig.debug_switch_on());
    assert_eq!(rig.cues.take(), [(Cue::ToggleOff, DEFAULT_VOLUME)]);

    // Turning it off with the switch sounds once, not twice.
    for _ in 0..2 {
        rig.harness
            .get_by_role_and_label(Role::Switch, "Debug")
            .click();
        rig.harness.run();
    }
    assert!(!rig.app().debug.open);
    assert_eq!(
        rig.cues.take(),
        [
            (Cue::ToggleOn, DEFAULT_VOLUME),
            (Cue::ToggleOff, DEFAULT_VOLUME)
        ]
    );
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

/// The shell with the debug window open from the first frame.
fn debug_rig() -> Rig {
    Setup {
        config: LaunchConfig {
            debug_ui: true,
            ..config()
        },
        tofu: true,
        ..Setup::default()
    }
    .build()
    .loaded()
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
    assert_eq!(
        rig.cues.take(),
        [
            (Cue::ToggleOn, DEFAULT_VOLUME),
            (Cue::ToggleOff, DEFAULT_VOLUME)
        ]
    );
}

#[cfg(not(debug_assertions))]
#[test]
fn a_release_build_says_debug_on_hover_needs_a_debug_build() {
    let _trace = tracing_guard();
    let rig = debug_rig();
    assert!(rig.has_label(debug::DEBUG_ON_HOVER_RELEASE));
    assert!(
        !rig.has_label("Debug on hover"),
        "no switch that does nothing"
    );
}

#[test]
fn the_egui_inspection_section_opens_and_closes_with_toggle_cues() {
    let _trace = tracing_guard();
    let mut rig = debug_rig();
    assert!(!rig.has_label("Total ui frames:"));
    rig.click("egui inspection");
    rig.harness.run();
    assert!(rig.has_label("Total ui frames:"));
    assert_eq!(rig.cues.take(), [(Cue::ToggleOn, DEFAULT_VOLUME)]);

    rig.click("egui inspection");
    rig.harness.run();
    assert!(!rig.has_label("Total ui frames:"));
    assert_eq!(rig.cues.take(), [(Cue::ToggleOff, DEFAULT_VOLUME)]);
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
    assert_eq!(rig.played(), Cue::ALL);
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
    /// Answer the first frame without running the harness to rest.
    fn load_quietly(&self) {
        self.answer_startup(ready_report(), Vec::new());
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
fn settings_are_saved_every_two_seconds_not_every_thirty() {
    let _trace = tracing_guard();
    let rig = Rig::new();
    assert_eq!(rig.app().auto_save_interval(), Duration::from_secs(2));
    assert_eq!(AUTO_SAVE_INTERVAL, Duration::from_secs(2));
}

#[test]
fn a_changed_setting_asks_for_a_frame_to_save_it_in() {
    let _trace = tracing_guard();
    let mut rig = Setup {
        storage: Some(FakeStorage::default()),
        ..Setup::default()
    }
    .build();
    // No scan, so nothing lingers and asks for frames of its own.
    rig.load_quietly();
    rig.harness.run();
    assert!(rig.repaint_delay() > AUTO_SAVE_INTERVAL, "nothing to save");

    rig.harness
        .get_by_role_and_label(Role::Switch, "Sound")
        .click();
    rig.harness.run();
    // Idle, but eframe saves only from a frame, so one is due when the save
    // interval is up.
    assert_eq!(rig.repaint_delay(), AUTO_SAVE_INTERVAL);

    let mut storage = FakeStorage::default();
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
    rig.harness
        .get_by_role_and_label(Role::Switch, "Sound")
        .click();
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
    assert!(!rig.has_label("Checking setup..."));
    rig.show("Overview");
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
    assert_eq!(rig.value_of("Activity"), "Done: Scanning todo-web");
}

#[test]
fn a_failed_scan_lingers_in_the_indicator_in_the_light_theme_too() {
    let _trace = tracing_guard();
    let mut rig = Setup {
        theme: egui::Theme::Light,
        ..Setup::default()
    }
    .build();
    rig.startup();
    rig.load(Err("permission denied".to_string()));
    assert_eq!(rig.value_of("Activity"), "Failed: Scanning todo-web");
}
