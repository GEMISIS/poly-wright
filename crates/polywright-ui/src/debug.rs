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

/// The debug window's state.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub(crate) struct DebugState {
    /// Whether the window is open.
    pub(crate) open: bool,
    /// Whether egui outlines and describes the widget under the pointer.
    pub(crate) debug_on_hover: bool,
}

/// Show the debug window while `state.open` is set.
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
        .pivot(egui::Align2::RIGHT_TOP)
        .default_pos(corner)
        .default_width(380.0)
        .show(ctx, |ui| contents(ui, state, stats, feedback));
    state.open = open;
}

fn contents(ui: &mut Ui, state: &mut DebugState, stats: &FrameStats, feedback: &mut Feedback) {
    section(ui, "Frame timing");
    ui.label(format!("First frame: {}", ms_or_dash(stats.first_frame())));
    match stats.summary() {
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
    if widgets::toggle(ui, feedback, &mut state.debug_on_hover, "Debug on hover").changed() {
        set_debug_on_hover(ui.ctx(), state.debug_on_hover);
    }
    egui::CollapsingHeader::new("egui inspection").show(ui, |ui| {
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

/// Turn egui's debug-on-hover outlines on or off.
#[cfg(debug_assertions)]
fn set_debug_on_hover(ctx: &egui::Context, on: bool) {
    ctx.set_debug_on_hover(on);
}

/// egui only has debug-on-hover in debug builds; release builds ignore the
/// switch.
#[cfg(not(debug_assertions))]
fn set_debug_on_hover(_ctx: &egui::Context, _on: bool) {}

#[cfg(test)]
mod tests;
