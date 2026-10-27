//! pipeui's egui renderer.
//!
//! Draws a pipeui panel natively with egui: every element of
//! [`pipeui_core::catalog::Catalog::baseline`], fed by the
//! [`pipeui_core::engine::Update`]s the driver presents, and sending
//! [`pipeui_core::engine::ElementEvent`]s back for each port an element
//! emits.
//!
//! - [`PanelView`]: one panel's element tree, the latest value on each
//!   element port and each element's UI state. [`PanelView::apply`] takes
//!   updates, [`PanelView::show`] draws and returns the user's events, and
//!   [`PanelView::ui_state`] / [`PanelView::restore`] save and restore
//!   tabs, folds, split positions, sorts and drafts.
//! - [`Controls`]: the interactive widgets, so a host keeps its own look;
//!   [`RawControls`] draws them with plain egui.
//! - [`RenderHost`]: what the host provides: controls, [`Theme`], web
//!   surfaces (video, audio, model3d, webview), decoded pictures, the
//!   approval strip, "Ask the agent to fix", extension elements, and live
//!   app views' frames ([`FrameHost`]). [`StandaloneHost`] is a complete
//!   host for standalone use and tests.
//!
//! It never blocks: no I/O, no decoding, no locks held across frames.

pub mod chart;
pub mod controls;
pub mod decode;
mod editor;
mod elements;
pub mod fit;
pub mod form;
pub mod frame;
mod graph;
pub mod host;
mod inputs;
pub mod layout;
mod live_view;
pub mod log;
mod markdown;
pub mod mdparse;
pub mod media;
pub mod page;
pub mod schema;
pub mod subject;
pub mod table;
pub mod text;
pub mod texture;
pub mod theme;
mod tree;
mod view;

/// The look of a tree element's rows, for a host that draws a tree of its
/// own, such as a file browser, so both look the same: [`tree_look::paint`]
/// paints a [`tree_look::Row`], with its indent guides, chevron, icon
/// ([`tree_look::Glyph`], by a file's extension) and tints.
pub mod tree_look {
    pub use crate::tree::icon::{Glyph, Kind};
    pub use crate::tree::row::{INDENT, Look, ROW, Row, paint};
}

pub use controls::{
    ButtonSpec, ButtonStyle, Controls, FieldSpec, NumberSpec, RawControls, paint_icon,
};
pub use elements::ASK_FIX;
pub use frame::{CpuImage, Damage, Frame, FrameHost, FrameImage, NoFrames, RESERVED};
pub use host::{
    Extension, ImageCache, ImageKey, ImageRequest, ImageSource, Picture, RenderHost,
    StandaloneHost, Surface, WantedImage,
};
pub use inputs::{number_json, options_of};
pub use live_view::{NO_APP, UNTITLED};
pub use pipeui_core;
pub use theme::Theme;
pub use view::{INBOX_CAP, PanelView, SavedElement, UiState};

/// Whether this renderer draws `kind` itself (rather than handing it to
/// [`RenderHost::extension`]).
pub fn renders(kind: &str) -> bool {
    elements::renderer(kind).is_some()
}

#[cfg(test)]
mod tests;
