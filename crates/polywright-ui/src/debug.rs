//! The debug window: frame timing, build facts, egui's own inspectors, and a
//! button per sound cue for tuning them by ear.

use eframe::egui::{self, RichText, Ui};
use polywright_audio::Cue;

use crate::frame_stats::{FrameStats, HITCH_SECS, StatsSummary};
use crate::views::overview::VERSION;
use crate::widgets::{self, Feedback};

/// The profile this binary was built with.
#[cfg(debug_assertions)]
pub(crate) const BUILD_PROFILE: &str = "debug";
/// The profile this binary was built with.
#[cfg(not(debug_assertions))]
pub(crate) const BUILD_PROFILE: &str = "release";

/// The operating system this binary was built for.
pub(crate) const OS: &str = std::env::consts::OS;

/// The CPU architecture this binary was built for.
pub(crate) const ARCH: &str = std::env::consts::ARCH;

/// What a release build says in place of the Debug on hover switch.
#[cfg(not(debug_assertions))]
pub(crate) const DEBUG_ON_HOVER_RELEASE: &str = "Debug on hover: debug builds only";

/// The debug window's state.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub(crate) struct DebugState {
    /// Whether the window is open.
    pub(crate) open: bool,
}

/// Show the debug window while `state.open` is set.
///
/// Closing it with its title bar's close button sounds the same as turning
/// the Debug switch off. The window does not collapse: its title bar's only
/// control is the close button.
pub(crate) fn window(
    ctx: &egui::Context,
    state: &mut DebugState,
    stats: &FrameStats,
    feedback: &mut Feedback,
) {
    let mut open = state.open;
    // Start at the top right, below the top bar, so it does not cover the
    // view being debugged. It can be dragged anywhere.
    let corner = ctx.content_rect().right_top() + egui::vec2(-16.0, 64.0);
    egui::Window::new("Debug tools")
        .open(&mut open)
        .collapsible(false)
        .pivot(egui::Align2::RIGHT_TOP)
        .default_pos(corner)
        .default_width(380.0)
        .show(ctx, |ui| contents(ui, stats, feedback));
    if state.open && !open {
        feedback.push(Cue::ToggleOff);
    }
    state.open = open;
}

fn contents(ui: &mut Ui, stats: &FrameStats, feedback: &mut Feedback) {
    section(ui, "Frame timing");
    ui.label(format!("First frame: {}", ms_or_dash(stats.first_frame())));
    match stats.snapshot() {
        Some(summary) => timing(ui, &summary),
        None => {
            ui.label(
                RichText::new(
                    "No frame times yet. The renderer reports them from the second frame on.",
                )
                .weak(),
            );
        }
    }

    section(ui, "Build");
    egui::Grid::new("polywright-debug-build")
        .num_columns(2)
        .show(ui, |ui| {
            fact(ui, "Version", VERSION);
            fact(ui, "Profile", BUILD_PROFILE);
            fact(ui, "OS", OS);
            fact(ui, "Arch", ARCH);
        });

    section(ui, "Layout");
    debug_on_hover(ui, feedback);
    widgets::collapsing(ui, feedback, "egui inspection", &mut |ui| {
        let ctx = ui.ctx().clone();
        ctx.inspection_ui(ui);
    });

    section(ui, "Sound cues");
    ui.horizontal_wrapped(|ui| {
        for cue in Cue::ALL {
            widgets::cue_button(ui, feedback, cue.label(), cue);
        }
    });
}

fn timing(ui: &mut Ui, summary: &StatsSummary) {
    egui::Grid::new("polywright-debug-timing")
        .num_columns(2)
        .show(ui, |ui| {
            fact(ui, "Frames sampled", &summary.frames.to_string());
            fact(ui, "Median (p50)", &ms(summary.p50));
            fact(ui, "p95", &ms(summary.p95));
            fact(ui, "Slowest", &ms(summary.max));
            let hitches = format!("Hitches over {}", ms(HITCH_SECS));
            fact(ui, &hitches, &summary.hitches.to_string());
        });
}

fn section(ui: &mut Ui, title: &str) {
    ui.add_space(6.0);
    ui.label(RichText::new(title).strong());
}

fn fact(ui: &mut Ui, name: &str, value: &str) {
    ui.label(RichText::new(name).weak());
    ui.label(value);
    ui.end_row();
}

/// `secs` in milliseconds, such as `4.2 ms`.
pub(crate) fn ms(secs: f32) -> String {
    format!("{:.1} ms", secs * 1000.0)
}

/// `secs` in milliseconds, or a dash when it is not known yet.
pub(crate) fn ms_or_dash(secs: Option<f32>) -> String {
    match secs {
        Some(secs) => ms(secs),
        None => "-".to_string(),
    }
}

/// The Debug on hover switch, which turns egui's outlines and descriptions
/// of the widget under the pointer on and off. egui keeps the setting.
#[cfg(debug_assertions)]
fn debug_on_hover(ui: &mut Ui, feedback: &mut Feedback) {
    let ctx = ui.ctx().clone();
    let mut on = ctx.debug_on_hover();
    if widgets::toggle(ui, feedback, &mut on, "Debug on hover").changed() {
        ctx.set_debug_on_hover(on);
    }
}

/// egui has debug-on-hover only in debug builds, so a release build says so
/// instead of offering a switch that would do nothing.
#[cfg(not(debug_assertions))]
fn debug_on_hover(ui: &mut Ui, _feedback: &mut Feedback) {
    ui.label(RichText::new(DEBUG_ON_HOVER_RELEASE).weak());
}

#[cfg(test)]
mod tests;
