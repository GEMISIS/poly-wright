//! PolyWright's native egui shell.
//!
//! The shell runs entirely on the UI thread and never blocks it: all I/O goes
//! to the background worker as a [`polywright_core::Command`], every control
//! acknowledges input in the same frame with a visual response and a sound
//! cue, and anything in flight is always visible in the Activity indicator.

mod app;
mod launch;

pub use app::{CueSink, PolyWrightApp};
pub use launch::{APP_ID, APP_NAME, LaunchConfig, native_options, window_title};
