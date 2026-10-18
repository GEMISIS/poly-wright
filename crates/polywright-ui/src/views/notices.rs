//! The notices above every view: the worker stopping, and notices from the
//! worker that belong to no conversation, styled by level.

use eframe::egui::{self, Margin, RichText, Stroke, Ui};
use polywright_core::worker::NoticeLevel;

use crate::model::notices::Notices;
use crate::theme;
use crate::widgets::{self, Feedback};

/// What the shell says on every view once the worker has stopped.
pub(crate) const WORKER_GONE: &str = "PolyWright's background worker has stopped, so nothing \
    here can reach your project. Restart PolyWright to continue.";

/// The word a notice of `level` starts with.
pub(crate) fn level_word(level: NoticeLevel) -> &'static str {
    match level {
        NoticeLevel::Info => "Note",
        NoticeLevel::Warning => "Warning",
        NoticeLevel::Error => "Error",
    }
}

/// Draw the notices, each with a Dismiss button.
pub(crate) fn show(
    ui: &mut Ui,
    notices: &mut Notices,
    worker_stopped: bool,
    feedback: &mut Feedback,
) {
    let palette = theme::palette(ui.visuals());
    if worker_stopped {
        strip(ui, palette.bad, &mut |ui| {
            ui.label(RichText::new(WORKER_GONE).color(palette.bad));
        });
    }
    let mut dismissed = None;
    for notice in notices.items().iter().rev() {
        let color = match notice.level {
            NoticeLevel::Info => palette.accent,
            NoticeLevel::Warning => palette.warn,
            NoticeLevel::Error => palette.bad,
        };
        strip(ui, color, &mut |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    RichText::new(level_word(notice.level))
                        .strong()
                        .color(color),
                );
                ui.label(&notice.text);
                if widgets::button(ui, feedback, "Dismiss").clicked() {
                    dismissed = Some(notice.id);
                }
            });
        });
    }
    if let Some(id) = dismissed {
        notices.dismiss(id);
    }
}

fn strip(ui: &mut Ui, color: egui::Color32, add: &mut dyn FnMut(&mut Ui)) {
    egui::Frame::new()
        .stroke(Stroke::new(1.0, color))
        .corner_radius(theme::CORNER_RADIUS)
        .inner_margin(Margin::symmetric(10, 6))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            add(ui);
        });
    ui.add_space(6.0);
}
