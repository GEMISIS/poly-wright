//! The prompt a launch after a crash shows: "PolyWright quit unexpectedly"
//! ("PolyWright hit a bug and recovered" when it went on from each one),
//! with Create crash report, Not now, and Don't ask for this crash.
//!
//! Nothing is ever sent from here: creating a report opens the Report
//! dialog with the crash, the logs and the system info chosen, and
//! conversations left out.

use std::time::{Duration, SystemTime};

use eframe::egui::{self, Id, Margin, Stroke, Ui};
use polywright_core::diagnostics::CrashReport;

use crate::screens::start::recent::relative_time;
use crate::theme::{Text, Tone, colors, radius, space};
use crate::widgets::{Button, Size, dialog_close};

/// The prompt's width, in points.
pub(crate) const WIDTH: f32 = 460.0;

/// The prompt's title.
pub(crate) const TITLE: &str = "PolyWright quit unexpectedly";

/// The prompt's title when every crash was a bug PolyWright caught and went
/// on from, failing just what it was doing.
pub(crate) const RECOVERED: &str = "PolyWright hit a bug and recovered";

/// What the prompt explains.
pub(crate) const BODY: &str = "A crash report helps fix it. You choose what goes in, and \
    nothing leaves your computer until you open an issue.";

/// What the create button says.
pub(crate) const CREATE: &str = "Create crash report";

/// What the later button says.
pub(crate) const NOT_NOW: &str = "Not now";

/// What the dismiss button says, for one crash.
pub(crate) const DISMISS: &str = "Don’t ask for this crash";

/// What the dismiss button says, for several.
pub(crate) const DISMISS_ALL: &str = "Don’t ask for these crashes";

/// What the close control is called.
pub(crate) const CLOSE: &str = "Close the crash prompt";

/// What the user chose.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Choice {
    /// Make a crash report.
    Create,
    /// Ask again next launch.
    NotNow,
    /// Never ask about these crashes again.
    Dismiss,
}

/// The prompt's title for `crashes`: [`RECOVERED`] when PolyWright went on
/// from every one, otherwise [`TITLE`].
pub(crate) fn title(crashes: &[CrashReport]) -> &'static str {
    match crashes.iter().all(|crash| crash.contained) {
        true => RECOVERED,
        false => TITLE,
    }
}

/// When the newest of `crashes` happened, and how many there were, as the
/// prompt says it: "Today", "5 min ago", or "3 times, most recently today".
pub(crate) fn when(crashes: &[CrashReport], wall: SystemTime) -> String {
    let newest = crashes
        .iter()
        .map(|crash| crash.at)
        .max()
        .unwrap_or(polywright_core::clock::Timestamp::UNIX_EPOCH);
    let seconds = u64::try_from(newest.unix_seconds()).unwrap_or_default();
    let at = SystemTime::UNIX_EPOCH + Duration::from_secs(seconds);
    let ago = relative_time(at, wall);
    match crashes.len() {
        0 | 1 => capitalize(&ago),
        n => format!("{n} times, most recently {ago}"),
    }
}

/// `text` with its first letter in upper case.
fn capitalize(text: &str) -> String {
    let mut chars = text.chars();
    chars
        .next()
        .map(|first| first.to_uppercase().chain(chars).collect())
        .unwrap_or_default()
}

/// Show the prompt about `crashes`, returning what the user chose this
/// frame. Escape, a click outside and the close control are Not now.
pub(crate) fn show(ui: &Ui, crashes: &[CrashReport], wall: SystemTime) -> Option<Choice> {
    let p = colors(ui);
    let frame = egui::Frame::NONE
        .fill(p.overlay)
        .stroke(Stroke::new(1.0, p.border))
        .corner_radius(radius::DIALOG)
        .shadow(ui.visuals().window_shadow)
        .inner_margin(Margin::same(space::S32 as i8));
    let mut choice = None;
    let response = egui::Modal::new(Id::unique("polywright-crash-prompt"))
        .frame(frame)
        .backdrop_color(p.scrim)
        .show(ui.ctx(), |ui| {
            ui.set_width(WIDTH - 2.0 * space::S32);
            ui.set_max_width(WIDTH - 2.0 * space::S32);
            choice = contents(ui, crashes, wall);
            let dialog = ui.min_rect().expand(space::S32);
            if dialog_close(ui, dialog, CLOSE).clicked() {
                choice = Some(Choice::NotNow);
            }
        });
    if response.should_close() && choice.is_none() {
        choice = Some(Choice::NotNow);
    }
    choice
}

/// The prompt's contents, centered.
fn contents(ui: &mut Ui, crashes: &[CrashReport], wall: SystemTime) -> Option<Choice> {
    let p = colors(ui);
    let mut choice = None;
    ui.vertical_centered(|ui| {
        ui.add_space(space::S8);
        let (rect, _) = ui.allocate_exact_size(egui::vec2(52.0, 52.0), egui::Sense::hover());
        ui.painter()
            .circle_filled(rect.center(), 26.0, p.tone_subtle(Tone::Warning));
        let glyph = egui::Rect::from_center_size(rect.center(), egui::Vec2::splat(26.0));
        crate::icons::paint(ui.painter(), glyph, crate::icons::Icon::Warning, p.warning);
        ui.add_space(space::S16);
        ui.label(Text::Title.color(title(crashes), p.text));
        ui.add_space(space::S4);
        ui.label(Text::Callout.color(when(crashes, wall), p.text_tertiary));
        ui.add_space(space::S16);
        ui.add(egui::Label::new(Text::Body.color(BODY, p.text_secondary)).wrap());
        ui.add_space(space::S24);
        let create = Button::primary(CREATE).size(Size::Large).fill_width();
        if create.show(ui).clicked() {
            choice = Some(Choice::Create);
        }
        ui.add_space(space::S8);
        ui.columns(2, |columns| {
            if Button::secondary(NOT_NOW)
                .fill_width()
                .show(&mut columns[0])
                .clicked()
            {
                choice = Some(Choice::NotNow);
            }
            let dismiss = if crashes.len() > 1 {
                DISMISS_ALL
            } else {
                DISMISS
            };
            if Button::ghost(dismiss)
                .fill_width()
                .show(&mut columns[1])
                .clicked()
            {
                choice = Some(Choice::Dismiss);
            }
        });
    });
    choice
}
