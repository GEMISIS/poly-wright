//! The application: state, frame loop, and persistence.
//!
//! Each frame:
//!
//! 1. applies every event the worker has sent since the last frame, through
//!    the pure reducer in [`crate::model`], queueing any command an event
//!    calls for and returning refused messages to the composer;
//! 2. draws the top bar, the views list, the notices, the current view and
//!    the debug window, collecting commands, edits and sound cues as controls
//!    fire;
//! 3. sends the commands, showing their pending state at once, and writes
//!    the edits made in generated views;
//! 4. schedules the next repaint only if something is animating, running,
//!    about to expire or waiting to be saved, and plays the frame's cues
//!    unless sound is muted.

use std::time::{Duration, SystemTime};

use eframe::egui::{self, ViewportCommand};
use polywright_audio::Cue;
use polywright_core::conversation::CreatorMode;
use polywright_core::{Command, Project, WorkerLink};

use crate::LaunchConfig;
use crate::debug::{self, DebugState};
use crate::frame_stats::FrameStats;
use crate::launch::{BudgetStep, FrameBudget};
use crate::model::Model;
use crate::settings::Settings;
use crate::theme;
use crate::views::{
    Out, UiState, ViewId, changes, conversation, decisions, generated, nav, notices, overview,
    settings_view, top_bar,
};
use crate::widgets::Feedback;

/// How often eframe saves the settings while the window is open.
///
/// eframe's default is 30 seconds, and a process stopped with Ctrl-C never
/// gets the save eframe makes on a clean close, so a change could be lost.
/// Saving writes a small file on eframe's own background thread, and only
/// when something changed.
pub(crate) const AUTO_SAVE_INTERVAL: Duration = Duration::from_secs(2);

/// Where the shell sends sound cues, with the volume to play them at.
///
/// The shell never calls it while sound is muted. The binary wires it to the
/// audio device; tests record what it receives.
pub type CueSink = Box<dyn Fn(Cue, f32) + Send>;

/// The PolyWright shell.
pub struct PolyWrightApp {
    config: LaunchConfig,
    /// The window's project; a placeholder until the start page replaces this.
    project: Project,
    worker: WorkerLink,
    cues: CueSink,
    settings: Settings,
    /// The settings as last saved, or as loaded.
    saved: Settings,
    /// Whether eframe has storage to save settings in.
    persistent: bool,
    model: Model,
    /// What the views remember that the worker does not know, including
    /// which view is shown.
    ui_state: UiState,
    debug: DebugState,
    stats: FrameStats,
    budget: FrameBudget,
    feedback: Feedback,
    outbox: Vec<Command>,
    started: bool,
    /// The last frame whose timing was recorded. egui can run the ui twice
    /// in one frame, and a frame must be measured once.
    measured_frame: Option<u64>,
}

impl PolyWrightApp {
    /// Build the shell.
    ///
    /// `ctx` is the window's egui context, used to install the theme;
    /// `storage` holds settings from the last run, if any.
    pub fn new(
        ctx: &egui::Context,
        storage: Option<&dyn eframe::Storage>,
        config: LaunchConfig,
        worker: WorkerLink,
        cues: CueSink,
    ) -> Self {
        theme::install(ctx);
        let debug = DebugState {
            open: config.debug_ui,
        };
        let budget = FrameBudget::new(config.exit_after_frames);
        let settings = Settings::load(storage);
        let project = config.project.clone().unwrap_or(Project {
            root: std::path::PathBuf::new(),
            name: String::new(),
        });
        Self {
            config,
            project,
            worker,
            cues,
            settings,
            saved: settings,
            persistent: storage.is_some(),
            model: Model::default(),
            ui_state: UiState::default(),
            debug,
            stats: FrameStats::default(),
            budget,
            feedback: Feedback::default(),
            outbox: Vec::new(),
            started: false,
            measured_frame: None,
        }
    }

    /// The one-off work of the first frame: report how long start-up took
    /// and ask for the project summary.
    fn first_frame(&mut self) {
        let ms = self.config.launched_at.elapsed().as_secs_f64() * 1000.0;
        let project = &self.project.name;
        tracing::info!(ms, %project, "time to first frame");
        self.outbox.push(Command::LoadSummary);
        self.outbox.extend(first_commands(self.config.creator));
    }

    /// Send every queued command, showing its pending state at once, or
    /// undoing it if the worker has stopped.
    fn send_commands(&mut self) {
        for command in std::mem::take(&mut self.outbox) {
            self.model.sent(&command);
            if !self.worker.send(command.clone()) {
                tracing::warn!(?command, "the background worker has stopped");
                self.model.send_failed();
            }
        }
    }

    /// Write the edits made in generated views this frame, drawing each
    /// view again.
    fn apply_edits(&mut self) {
        for edit in std::mem::take(&mut self.ui_state.edits) {
            self.model
                .workspace
                .apply_edit(&edit.view, &edit.path, edit.value);
        }
    }

    /// Draw the view the central area shows.
    fn central(&mut self, ui: &mut egui::Ui) {
        let mut out = Out {
            feedback: &mut self.feedback,
            outbox: &mut self.outbox,
        };
        notices::show(
            ui,
            &mut self.model.notices,
            self.model.worker_stopped,
            out.feedback,
        );
        let wall = SystemTime::now();
        match self.ui_state.view.clone() {
            ViewId::Conversation => {
                conversation::show(ui, &self.model, &mut self.ui_state, &mut out, wall);
            }
            ViewId::Overview => overview::show(
                ui,
                &self.project,
                &self.model.summary,
                out.feedback,
                out.outbox,
            ),
            ViewId::Changes => changes::show(ui, &self.model.tasks, &mut self.ui_state, &mut out),
            ViewId::Decisions => decisions::show(ui, &self.model.ledger),
            ViewId::Settings => {
                settings_view::show(ui, &self.model.setup, &mut self.ui_state, &mut out);
            }
            ViewId::Generated(id) => generated::show(
                ui,
                &id,
                &self.model.workspace,
                &mut self.ui_state.edits,
                &mut out,
            ),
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

    /// Ask for the next frame only when something needs it.
    fn schedule_repaint(&mut self, ctx: &egui::Context, frame: u64, now: f64) {
        if let Some(secs) = self.model.activities.next_expiry(now) {
            ctx.request_repaint_after_secs(secs as f32);
        }
        // eframe saves only from a frame, so a changed setting asks for one
        // after the save interval, in case nothing else draws one.
        if self.persistent && self.settings != self.saved {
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

    /// Play the frame's cues, unless sound is muted. A cue queued twice in
    /// one frame plays once, so two reports of one finish (a task's record
    /// and its activity) chime once.
    fn flush_cues(&mut self) {
        let cues = distinct(self.feedback.take());
        if self.settings.sound_enabled {
            for cue in cues {
                (self.cues)(cue, self.settings.volume);
            }
        }
    }
}

/// What the first frame asks for after the summary: setup, the conversation
/// (the Project Creator's interview for a new project), tasks, the ledger and
/// the generated workspace.
pub(crate) fn first_commands(creator: bool) -> [Command; 5] {
    let conversation = if creator {
        Command::StartCreator(CreatorMode::NewProject)
    } else {
        Command::OpenConversation
    };
    [
        Command::LoadSetup,
        conversation,
        Command::LoadTasks,
        Command::LoadDecisions,
        Command::LoadWorkspace,
    ]
}

/// `cues` with repeats removed, in first-queued order.
pub(crate) fn distinct(cues: Vec<Cue>) -> Vec<Cue> {
    let mut seen = Vec::with_capacity(cues.len());
    for cue in cues {
        if !seen.contains(&cue) {
            seen.push(cue);
        }
    }
    seen
}

impl eframe::App for PolyWrightApp {
    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        let now = ctx.input(|input| input.time);
        // Counting the first frame as 1; a second pass of a frame repeats it.
        let frame_number = ctx.cumulative_frame_nr() + 1;
        for event in self.worker.drain() {
            self.model.apply(event, now, &mut self.feedback);
        }
        self.outbox.extend(self.model.take_follow_ups());
        conversation::return_refused(&mut self.model.conversation, &mut self.ui_state);
        if !self.started {
            self.started = true;
            self.first_frame();
        }
        self.measure(frame_number, frame.info().cpu_usage);
        self.model.activities.prune(now);

        top_bar::show(
            ui,
            top_bar::TopBar {
                project: &self.project,
                activities: &self.model.activities,
                now,
                settings: &mut self.settings,
                debug_open: &mut self.debug.open,
                feedback: &mut self.feedback,
                outbox: &mut self.outbox,
            },
        );
        nav::show(
            ui,
            &mut self.ui_state.view,
            &self.model.workspace,
            &mut self.feedback,
        );
        let content =
            egui::Frame::central_panel(ui.style()).inner_margin(egui::Margin::symmetric(20, 14));
        egui::CentralPanel::default()
            .frame(content)
            .show(ui, |ui| self.central(ui));
        debug::window(&ctx, &mut self.debug, &self.stats, &mut self.feedback);

        conversation::flush_unsent(&self.model, &mut self.ui_state, &mut self.outbox);
        self.send_commands();
        self.apply_edits();
        self.schedule_repaint(&ctx, frame_number, now);
        self.flush_cues();
    }

    fn save(&mut self, storage: &mut dyn eframe::Storage) {
        self.settings.save(storage);
        self.saved = self.settings;
    }

    fn auto_save_interval(&self) -> Duration {
        AUTO_SAVE_INTERVAL
    }
}

#[cfg(test)]
mod tests;
