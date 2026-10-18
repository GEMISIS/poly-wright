//! PolyWright's native egui shell.
//!
//! The shell runs entirely on the UI thread and never blocks it: all I/O goes
//! to the background worker as a [`polywright_core::Command`], every control
//! acknowledges input in the same frame with a visual response and a sound
//! cue, and anything in flight is always visible in the Activity indicator.
//!
//! Every interactive control comes from [`widgets`], so the acknowledgement
//! rules live in one place.

mod a2ui_bridge;
mod activity;
mod app;
mod debug;
mod diff;
mod frame_stats;
mod launch;
mod markdown;
mod model;
pub mod pace;
mod settings;
mod theme;
mod views;
pub mod widgets;

#[cfg(test)]
mod tests;

pub use app::{CueSink, PolyWrightApp};
pub use launch::{APP_ID, APP_NAME, LaunchConfig, native_options, window_title};
