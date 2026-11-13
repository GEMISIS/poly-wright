//! PolyWright's native egui shell.
//!
//! The shell runs entirely on the UI thread and never blocks it: all I/O goes
//! to a project's service as a [`polywright_core::Command`], every control
//! acknowledges input in the same frame, and anything in flight is always
//! visible in the status bar.
//!
//! - [`theme`]: every color, font, size and motion, for both themes.
//! - [`icons`]: painter-drawn line icons and the logo mark.
//! - [`widgets`]: every interactive control, and the display pieces beside
//!   them.
//! - [`menu`]: menu commands and the native menu bar's seam.
//!
//! A window shows the start page or one project; [`PolyWrightApp`] is the
//! whole shell, built from a [`LaunchConfig`] and [`Services`].

mod activity;
mod app;
mod debug;
mod detail;
mod diff;
mod doing;
mod format;
mod frame_stats;
mod illustrations;
mod launch;
mod markdown;
mod model;
pub mod pace;
mod prefs;
mod screens;
mod sound;
mod views;
mod web;
mod welcome;

pub mod icons;
pub mod menu;
pub mod notify;
pub mod theme;
pub mod widgets;

#[cfg(test)]
mod tests;

pub use app::{CueSink, OpenProject, PolyWrightApp, Services};
pub use launch::{APP_ID, APP_NAME, LaunchConfig, native_options, window_title};
pub use menu::{
    ItemChange, Menu, MenuAction, MenuChange, MenuItem, MenuPath, NativeMenu, StandardItem,
};
pub use notify::{Notification, NotificationTarget, Notifier};
pub use screens::settings::SettingsSection;
pub use sound::SoundOut;
pub use views::agents::proposal::text as proposal_text;
pub use views::asks_text;
pub use views::graph::preview as graph_preview;
pub use views::setup_text;
pub use web::WebPanels;
