//! Notifications: whether a desktop notification says when setting a
//! project up finishes, or a task finishes, fails or needs the user, while
//! PolyWright is in the background. It is the user's own preference, kept
//! with the window's, on for everyone until they turn it off.

use eframe::egui::Ui;

use super::{UserCtx, group, row};
use crate::widgets::switch;

/// What the switch says.
pub(crate) const NOTIFY: &str = "Notify me when setup finishes or a task needs me";

/// What the switch's note says.
pub(crate) const NOTIFY_NOTE: &str = "Only while PolyWright is in the background or the project \
    isn’t on screen. Clicking a notification opens the project where it needs you.";

/// Draw Notifications.
pub(crate) fn show(ui: &mut Ui, user: &mut UserCtx<'_>) {
    let prefs = &mut *user.prefs;
    group(ui, None, |ui| {
        row(ui, NOTIFY, Some(NOTIFY_NOTE), |ui| {
            switch(ui, &mut prefs.notify, NOTIFY);
        });
    });
}
