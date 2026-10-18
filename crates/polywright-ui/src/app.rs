//! The application: state, frame loop, and persistence.
//!
//! Each frame:
//!
//! 1. applies every event the worker has sent since the last frame, through
//!    the pure reducer in [`crate::model`];
//! 2. draws the top bar, the views list, the current view and the debug
//!    window, collecting commands and sound cues as controls fire;
//! 3. sends the commands, showing their pending state at once;
//! 4. schedules the next repaint only if something is animating, running or
//!    about to expire, and plays the frame's cues unless sound is muted.

use eframe::egui::{self, Key, Modifiers, ViewportCommand};
use polywright_audio::Cue;
use polywright_core::{Command, WorkerLink};

use crate::LaunchConfig;
use crate::debug::{self, DebugState};
use crate::frame_stats::FrameStats;
use crate::launch::{BudgetStep, FrameBudget};
use crate::model::Model;
use crate::settings::Settings;
use crate::theme;
use crate::views::{ViewId, nav, overview, top_bar};
use crate::widgets::Feedback;

/// Where the shell sends sound cues, with the volume to play them at.
///
/// The shell never calls it while sound is muted. The binary wires it to the
/// audio device; tests record what it receives.
pub type CueSink = Box<dyn Fn(Cue, f32) + Send>;

/// The PolyWright shell.
pub struct PolyWrightApp {
    config: LaunchConfig,
    worker: WorkerLink,
    cues: CueSink,
    settings: Settings,
    model: Model,
    view: ViewId,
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
            debug_on_hover: false,
        };
        let budget = FrameBudget::new(config.exit_after_frames);
        Self {
            config,
            worker,
            cues,
            settings: Settings::load(storage),
            model: Model::default(),
            view: ViewId::Overview,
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
        let elapsed = self.config.launched_at.elapsed();
        tracing::info!(
            ms = elapsed.as_secs_f64() * 1000.0,
            project = %self.config.project.name,
            "time to first frame"
        );
        self.outbox.push(Command::LoadSummary);
    }

    /// Send every queued command, showing its pending state at once, or
    /// undoing it if the worker has stopped.
    fn send_commands(&mut self) {
        for command in std::mem::take(&mut self.outbox) {
            self.model.sent(&command);
            if !self.worker.send(command.clone()) {
                tracing::warn!(?command, "the background worker has stopped");
                self.model.send_failed(&command);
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

    /// Ask for the next frame only when something needs it.
    fn schedule_repaint(&mut self, ctx: &egui::Context, frame: u64, now: f64) {
        if let Some(secs) = self.model.activities.next_expiry(now) {
            ctx.request_repaint_after_secs(secs as f32);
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

    /// Play the frame's cues, unless sound is muted.
    fn flush_cues(&mut self) {
        let cues = self.feedback.take();
        if self.settings.sound_enabled {
            for cue in cues {
                (self.cues)(cue, self.settings.volume);
            }
        }
    }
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
        if !self.started {
            self.started = true;
            self.first_frame();
        }
        self.measure(frame_number, frame.info().cpu_usage);
        self.model.activities.prune(now);
        if ctx.input_mut(|input| input.consume_key(Modifiers::NONE, Key::F12)) {
            self.debug.open = !self.debug.open;
        }

        top_bar::show(
            ui,
            top_bar::TopBar {
                project: &self.config.project,
                activities: &self.model.activities,
                now,
                settings: &mut self.settings,
                debug_open: &mut self.debug.open,
                feedback: &mut self.feedback,
                outbox: &mut self.outbox,
            },
        );
        nav::show(ui, &mut self.view, &mut self.feedback);
        let content =
            egui::Frame::central_panel(ui.style()).inner_margin(egui::Margin::symmetric(20, 14));
        egui::CentralPanel::default()
            .frame(content)
            .show(ui, |ui| match self.view {
                ViewId::Overview => overview::show(
                    ui,
                    &self.config.project,
                    &self.model.summary,
                    &mut self.feedback,
                    &mut self.outbox,
                ),
            });
        debug::window(&ctx, &mut self.debug, &self.stats, &mut self.feedback);

        self.send_commands();
        self.schedule_repaint(&ctx, frame_number, now);
        self.flush_cues();
    }

    fn save(&mut self, storage: &mut dyn eframe::Storage) {
        self.settings.save(storage);
    }
}

#[cfg(test)]
mod tests;
