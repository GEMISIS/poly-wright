//! pipeui's egui renderer.
//!
//! Draws a pipeui panel natively with egui: every element of
//! [`pipeui_core::catalog::Catalog::baseline`] that has
//! [`pipeui_core::catalog::Surface::Native`], fed by the
//! [`pipeui_core::engine::Update`]s the driver presents, and sending
//! [`pipeui_core::engine::ElementEvent`]s back for each port an element
//! emits.
//!
//! Scope (filled in by its owner):
//!
//! - `PanelView`: one panel's element tree and the latest value on each
//!   element port, drawn into a `Ui`.
//! - `Controls`: the interactive widgets (buttons, inputs, toggles), so a
//!   host keeps its own look; a raw-egui default for standalone use.
//! - `RenderHost`: what the host provides for web surfaces (video, audio,
//!   model3d, webview), images and the approval strip.
//! - A completeness test: every baseline kind has a renderer.
//!
//! It never blocks: no I/O, no locks held across frames.

pub use pipeui_core;
