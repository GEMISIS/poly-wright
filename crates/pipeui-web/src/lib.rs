//! pipeui's webview surfaces.
//!
//! The generic parts of hosting a pipeui element in an OS webview: the
//! element protocol, the `window.pipeui` bridge (`on`, `ready`, `emit`,
//! `theme`), the content security policy, serving `panel/`, `lib/`,
//! `builtin/`, `pipe/` and `site/` roots under a scheme the host names,
//! and live reload. Elements with
//! [`pipeui_core::catalog::Surface::Web`] (video, audio, model3d, webview)
//! are drawn this way.
//!
//! Scope (filled in by its owner): the moves from `polywright-webview`, the
//! bridge, the new roots, live reload and the occlusion/parking fixes.

pub use pipeui_core;
