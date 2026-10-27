//! The notices at the top of every page: the project service stopping, with
//! a way to reopen the project, and notices from it that belong to no
//! conversation, each a calm tinted [`banner`]: the plain sentence first,
//! wrapping under its icon, and any technical detail behind Details.

use eframe::egui::Ui;
use polywright_core::worker::{NoticeLevel, split_details};

use crate::model::notices::Notices;
use crate::theme::{Tone, space};
use crate::widgets::{Banner, Button, banner};

/// What the shell says on every page once the project service has stopped.
pub(crate) const WORKER_GONE: &str = "PolyWright's background worker for this project has \
    stopped, so nothing here can reach your project. Reopen the project to start it again.";

/// What the button that reopens the project says.
pub(crate) const REOPEN: &str = "Reopen project";

/// The tone of a notice of `level`.
pub(crate) fn level_tone(level: NoticeLevel) -> Tone {
    match level {
        NoticeLevel::Info => Tone::Info,
        NoticeLevel::Warning => Tone::Warning,
        NoticeLevel::Error => Tone::Danger,
    }
}

/// Draw the notices, newest first, each with a way to dismiss it. Returns
/// whether the user asked to reopen the project, whose service stopped.
pub(crate) fn show(ui: &mut Ui, notices: &mut Notices, worker_stopped: bool) -> bool {
    let mut reopen = false;
    if worker_stopped {
        banner(ui, Banner::new(Tone::Danger, WORKER_GONE));
        ui.add_space(space::S8);
        reopen = Button::secondary(REOPEN).show(ui).clicked();
        ui.add_space(space::S8);
    }
    let mut dismissed = None;
    for notice in notices.items().iter().rev() {
        let (text, details) = split_details(&notice.text);
        let name = format!("Dismiss notice {}", notice.id);
        let shown = Banner::new(level_tone(notice.level), text)
            .details(details)
            .dismiss(&name);
        if banner(ui, shown) {
            dismissed = Some(notice.id);
        }
        ui.add_space(space::S8);
    }
    if let Some(id) = dismissed {
        notices.dismiss(id);
    }
    reopen
}
