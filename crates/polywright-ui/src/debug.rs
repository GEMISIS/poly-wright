//! The debug window: frame timing, what the web views and the menu bar
//! were told (the jank counters), build facts, egui's own inspectors, and
//! a button per sound cue for tuning them by ear. F12 or Cmd+Option+I
//! shows and hides it.

use eframe::egui::{self, Ui};
use pipeui_web::WebStats;
use polywright_audio::Cue;

use crate::frame_stats::{FrameStats, HITCH_SECS, StatsSummary};
use crate::prefs::Prefs;
use crate::screens::project::status_bar::VERSION;
use crate::theme::{Text, colors, space};
use crate::widgets::{Button, Size, disclosure};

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

/// The window's title.
pub(crate) const TITLE: &str = "Debug tools";

/// What the debug window asks the shell to do.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub(crate) struct DebugOut {
    /// Cues to play now, whatever the chime setting, to hear them.
    pub(crate) auditioned: Vec<Cue>,
}

/// The jank counters: what the web views and the native menu bar were
/// told over the last second. A smooth window shows 0 hides and 0 menu
/// rebuilds a second while menus, popovers and tooltips come and go.
#[derive(Debug, Default, Clone, Copy, PartialEq)]
pub(crate) struct Jank {
    /// The web host's counts, when there is a host.
    pub(crate) web: Option<WebStats>,
    /// Native menu bar rebuilds over the last second.
    pub(crate) menu_rebuilds_per_s: f64,
}

/// What the web section says with no web host.
pub(crate) const NO_WEB_HOST: &str = "No web host: web views draw as placeholders.";

/// Show the debug window while the preference says it is open. Closing it
/// with its title bar's button turns the preference off.
pub(crate) fn window(
    ctx: &egui::Context,
    prefs: &mut Prefs,
    stats: &FrameStats,
    jank: &Jank,
    out: &mut DebugOut,
) {
    let mut open = prefs.debug_window;
    // Start at the top right, below the toolbar, so it does not cover the
    // view being debugged. It can be dragged anywhere.
    let corner = ctx.content_rect().right_top() + egui::vec2(-16.0, 64.0);
    egui::Window::new(TITLE)
        .open(&mut open)
        .collapsible(false)
        .pivot(egui::Align2::RIGHT_TOP)
        .default_pos(corner)
        .default_width(380.0)
        .show(ctx, |ui| contents(ui, stats, jank, out));
    prefs.debug_window = open;
}

fn contents(ui: &mut Ui, stats: &FrameStats, jank: &Jank, out: &mut DebugOut) {
    let p = colors(ui);
    section(ui, "Frame timing");
    fact(ui, "First frame", &ms_or_dash(stats.first_frame()));
    match stats.snapshot() {
        Some(summary) => timing(ui, &summary),
        None => {
            ui.label(Text::Callout.color(
                "No frame times yet. The renderer reports them from the second frame on.",
                p.text_secondary,
            ));
        }
    }

    section(ui, "Build");
    fact(ui, "Version", VERSION);
    fact(ui, "Profile", BUILD_PROFILE);
    fact(ui, "OS", OS);
    fact(ui, "Arch", ARCH);

    section(ui, "Layout");
    debug_on_hover(ui);
    disclosure(ui, "egui inspection", |ui| {
        let ctx = ui.ctx().clone();
        ctx.inspection_ui(ui);
    });

    section(ui, "Sound cues");
    ui.horizontal_wrapped(|ui| {
        for cue in Cue::ALL {
            if Button::secondary(cue.label())
                .size(Size::Small)
                .show(ui)
                .clicked()
            {
                out.auditioned.push(cue);
            }
        }
    });

    section(ui, "Web views and menus");
    web_counts(ui, jank);
}

fn timing(ui: &mut Ui, summary: &StatsSummary) {
    fact(ui, "Frames sampled", &summary.frames.to_string());
    fact(ui, "Median (p50)", &ms(summary.p50));
    fact(ui, "p95", &ms(summary.p95));
    fact(ui, "Slowest", &ms(summary.max));
    let hitches = format!("Hitches over {}", ms(HITCH_SECS));
    fact(ui, &hitches, &summary.hitches.to_string());
}

/// The jank counters, one fact each.
fn web_counts(ui: &mut Ui, jank: &Jank) {
    match &jank.web {
        Some(web) => {
            fact(ui, "Hides/s", &rate(web.hides_per_s));
            fact(ui, "Parks/s", &rate(web.parks_per_s));
            fact(ui, "Resizes/s", &rate(web.resizes_per_s));
            fact(ui, "Moves/s", &rate(web.moves_per_s));
            fact(
                ui,
                "Views",
                &format!("{} ({} showing)", web.views, web.showing),
            );
        }
        None => {
            let p = colors(ui);
            ui.label(Text::Callout.color(NO_WEB_HOST, p.text_secondary));
        }
    }
    fact(ui, "Menu rebuilds/s", &rate(jank.menu_rebuilds_per_s));
}

/// A rate, such as `2.0`.
pub(crate) fn rate(per_s: f64) -> String {
    format!("{per_s:.1}")
}

fn section(ui: &mut Ui, title: &str) {
    ui.add_space(space::S8);
    ui.label(Text::Label.color(title, colors(ui).text_tertiary));
}

fn fact(ui: &mut Ui, name: &str, value: &str) {
    let p = colors(ui);
    ui.horizontal(|ui| {
        ui.label(Text::Callout.color(name, p.text_secondary));
        ui.label(Text::Mono.color(value, p.text));
    });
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
fn debug_on_hover(ui: &mut Ui) {
    let ctx = ui.ctx().clone();
    let mut on = ctx.debug_on_hover();
    if crate::widgets::toggle(ui, &mut on, "Debug on hover").changed() {
        ctx.set_debug_on_hover(on);
    }
}

/// egui has debug-on-hover only in debug builds, so a release build says so
/// instead of offering a switch that would do nothing.
#[cfg(not(debug_assertions))]
fn debug_on_hover(ui: &mut Ui) {
    ui.label(Text::Callout.color(DEBUG_ON_HOVER_RELEASE, colors(ui).text_secondary));
}

#[cfg(test)]
mod tests;
