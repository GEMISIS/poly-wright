//! panel-spec's egui renderer: the view and controller halves of
//! PolyWright's model-view-controller panels, drawn with egui.
//!
//! - [`PanelView`] takes a validated [`panel_spec::PanelSpec`], lays it
//!   out, renders each component's view from the [`panel_spec::ModelSlice`]
//!   its binding resolves to, runs the attached controller packs after it,
//!   enforces each pack's `emits` whitelist, and keeps the named
//!   selections. Each frame it returns a [`FrameOutput`]: mutation
//!   batches, agent and run requests, errors, and whether the
//!   [`panel_spec::ViewState`] changed. It does no I/O.
//! - [`PanelHost`] is what the host gives it: bindings resolved to slices,
//!   kind schemas, pictures ([`ViewHost::image`], and decoded pixels with
//!   [`ViewHost::raster`] for compositing working copies), waveforms,
//!   durations, surface frames ([`ViewHost::frame`]), tombstones.
//! - [`ViewComponent`] and [`ControllerPack`] are the two traits a
//!   catalog entry is drawn with; [`Registry`] maps catalog ids to them.
//!   [`Registry::builtin`] has this crate's views (field grid, item card,
//!   table, gallery, text doc, tree, chart, log, graph, diagram, agent
//!   status, command, and the [`media`] views: image canvas, sprite sheet,
//!   animation, tile grid, lanes, audio, video, 3D model, preview frame,
//!   web) and packs (navigate, select, field edit, text edit, annotate,
//!   invoke, create, arrange, run, pixel edit, select region, sprite
//!   frames, tile paint, transport). `ctl.web_bridge` is the web host's,
//!   added with [`Registry::add_pack`].
//! - Rectangles left for native surfaces (a webview, a player) come back
//!   in [`FrameOutput::surfaces`]; playback is view state
//!   ([`panel_spec::ViewState::playback`]), advanced by [`playback`].
//!
//! - [`cutoff::cut_off`] lists what the last frame drew smaller than it
//!   holds (outside a collection scrolling its own rows), for tests, the
//!   gallery and the designer's look step.
//!
//! Views never hold a store; packs never write one. Nothing here blocks:
//! pictures come from the host as textures (uploaded through [`texture`],
//! which scales one larger than the GPU takes), and a panel never
//! overflows sideways.

pub mod controls;
pub mod cutoff;
pub mod delimited;
pub mod enforce;
pub mod fields;
pub mod fit;
pub mod highlight;
pub mod host;
pub mod mdparse;
pub mod media;
pub mod pack;
pub mod packs;
pub mod panel;
pub mod playback;
pub mod prompt;
pub mod registry;
pub mod screenplay;
pub mod selection;
pub mod states;
pub mod texture;
pub mod theme;
pub mod values;
pub mod view;
pub mod views;

pub use host::{FrameOutput, PanelHost, RefreshRequest, SoundShown, Submission, TimelinePress};
pub use pack::{
    ControllerPack, InvokeRequest, NoScope, PackCx, PackOutput, PendingCreate, RunRequest, Scope,
    SelectionWrite,
};
pub use panel::PanelView;
pub use playback::{Heard, Press};
pub use registry::Registry;
pub use theme::Theme;
pub use view::{
    ComponentState, FieldEdit, FileEdit, FrameRequest, MarkerMove, Props, Reorder, SurfaceKind,
    SurfacePlacement, Timeline, ViewComponent, ViewCx, ViewHost, ViewNeeds, ViewResponse,
};

#[cfg(test)]
mod tests;
