//! The notices at the top of every page: the project service stopping, and
//! notices from it that belong to no conversation, each a calm tinted row.

use eframe::egui::{self, Align, Layout, Margin, Ui};
use polywright_core::worker::NoticeLevel;

use crate::icons::{self, Icon};
use crate::model::notices::Notices;
use crate::theme::{Text, Tone, colors, radius, space};
use crate::widgets::IconButton;

/// What the shell says on every page once the project service has stopped.
pub(crate) const WORKER_GONE: &str = "PolyWright's background worker has stopped, so nothing \
    here can reach your project. Restart PolyWright to continue.";

/// The tone of a notice of `level`.
pub(crate) fn level_tone(level: NoticeLevel) -> Tone {
    match level {
        NoticeLevel::Info => Tone::Info,
        NoticeLevel::Warning => Tone::Warning,
        NoticeLevel::Error => Tone::Danger,
    }
}

/// Draw the notices, newest first, each with a way to dismiss it.
pub(crate) fn show(ui: &mut Ui, notices: &mut Notices, worker_stopped: bool) {
    if worker_stopped {
        row(ui, Tone::Danger, WORKER_GONE, None);
    }
    let mut dismissed = None;
    for notice in notices.items().iter().rev() {
        let tone = level_tone(notice.level);
        if row(ui, tone, &notice.text, Some(notice.id)) {
            dismissed = Some(notice.id);
        }
    }
    if let Some(id) = dismissed {
        notices.dismiss(id);
    }
}

/// One notice in `tone`, dismissible when it has an `id`. Returns whether
/// it was dismissed.
fn row(ui: &mut Ui, tone: Tone, text: &str, id: Option<u64>) -> bool {
    let p = colors(ui);
    let mut dismissed = false;
    egui::Frame::NONE
        .fill(p.tone_subtle(tone))
        .corner_radius(radius::CONTROL)
        .inner_margin(Margin::symmetric(space::S12 as i8, space::S8 as i8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                let icon = if tone == Tone::Info {
                    Icon::Info
                } else {
                    Icon::Warning
                };
                icons::show(ui, icon, 16.0, p.tone(tone));
                if let Some(id) = id {
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let name = format!("Dismiss notice {id}");
                        dismissed = IconButton::new(Icon::Close, name).show(ui).clicked();
                        ui.add(egui::Label::new(Text::Callout.color(text, p.text)).wrap());
                    });
                } else {
                    ui.add(egui::Label::new(Text::Callout.color(text, p.text)).wrap());
                }
            });
        });
    ui.add_space(space::S8);
    dismissed
}
