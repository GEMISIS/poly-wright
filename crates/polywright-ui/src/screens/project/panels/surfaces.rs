//! The rectangles a panel's views left for native surfaces, filled through
//! the window's web host when there is one.
//!
//! - **`view.web`**: its entry's folder served as a site, read only, under
//!   the site's strict content security policy, reloaded when its files
//!   change. With `ctl.web_bridge` it also gets the panel bridge
//!   (`window.pw`): the component's slice is delivered whenever it
//!   changes, and what the page proposes goes back to the pack
//!   ([`super::bridge`]).
//! - **`view.video`**: the built-in video page playing the item's file,
//!   driven by the component's transport (play, pause, seek).
//! - **`view.model3d`**: the built-in 3D viewer showing the item's file.
//! - **`view.preview_frame`** draws its frames itself
//!   ([`super::media::LiveFrames`]); nothing goes over it.
//!
//! With no web host (a test, a build without webviews), a web view says it
//! isn't available here, and a video or model shows what its view drew.

use std::path::Path;

use eframe::egui::{Align2, Ui};
use panel_egui::view::{SurfaceKind, SurfacePlacement};
use panel_spec::slice::Playback;
use pipeui_core::Catalog as Elements;
use pipeui_core::payload::{Payload, Signal};
use pipeui_web::page::{PROPOSE_PORT, SLICE_PORT, file_ref};
use pipeui_web::{Ports, Source, WebPage};
use serde_json::{Value, json};

use super::NOT_AVAILABLE;
use super::bridge::BridgeState;
use super::host::SliceCache;
use crate::theme::{Text, colors};

/// What a panel's surfaces are filled from.
pub(crate) struct Fill<'a> {
    /// The panel's id.
    pub(crate) panel: &'a str,
    /// The project's root.
    pub(crate) root: &'a Path,
    /// The panel's slices, for the files its videos and models show.
    pub(crate) cache: &'a SliceCache,
    /// Its web bridges.
    pub(crate) bridge: &'a BridgeState,
    /// Each component's playhead, as its view state keeps it.
    pub(crate) playback: &'a std::collections::BTreeMap<String, Playback>,
}

/// The instance key of `surface` of the panel `panel`, unique in the
/// window.
pub(crate) fn surface_key(panel: &str, surface: &SurfacePlacement) -> String {
    format!("{panel}:{}", surface.component)
}

/// Fill each of `surfaces`, which the panel drew this frame.
pub(crate) fn fill(ui: &mut Ui, fill: &Fill<'_>, surfaces: &[SurfacePlacement]) {
    let live = crate::web::state(ui.ctx(), |web| web.live);
    for surface in surfaces {
        let page = match (surface.kind, live) {
            (SurfaceKind::Web, true) => Some(web_page(fill, surface)),
            (SurfaceKind::Web, false) => {
                let p = colors(ui);
                ui.painter().text(
                    surface.rect.center(),
                    Align2::CENTER_CENTER,
                    NOT_AVAILABLE,
                    Text::Caption.font(),
                    p.text_tertiary,
                );
                None
            }
            (SurfaceKind::Video, true) => media_page(fill, surface, "video"),
            (SurfaceKind::Model, true) => media_page(fill, surface, "model3d"),
            (SurfaceKind::Video | SurfaceKind::Model | SurfaceKind::Preview, _) => None,
        };
        if let Some(page) = page {
            deliver(ui, fill, surface, &page);
            crate::web::show_pipe(ui, fill.panel, page, surface.rect);
        }
    }
}

/// The page a `view.web` component shows: its entry, a project file,
/// served with its folder as a site and reloaded when it changes; with the
/// panel bridge when the component has `ctl.web_bridge`.
pub(crate) fn web_page(fill: &Fill<'_>, surface: &SurfacePlacement) -> WebPage {
    let (dir, page) = match surface.source.rsplit_once('/') {
        Some((dir, page)) => (dir.to_owned(), page.to_owned()),
        None => (String::new(), surface.source.clone()),
    };
    let bridged = fill.bridge.slice(&surface.component).is_some();
    WebPage {
        key: surface_key(fill.panel, surface),
        root: fill.root.to_path_buf(),
        source: Source::Site {
            dir,
            page,
            live: true,
        },
        files: Vec::new(),
        network: Vec::new(),
        ports: match bridged {
            true => Ports::panel_bridge(),
            false => Ports::default(),
        },
        seeds: Vec::new(),
    }
}

/// The built-in page `name` showing the file of `surface`'s item, when
/// the slices say where it is.
fn media_page(fill: &Fill<'_>, surface: &SurfacePlacement, name: &str) -> Option<WebPage> {
    let slot = surface.slot.as_deref()?;
    let path = fill.cache.part_path(&surface.source, slot)?;
    // The built-in pages' ports are the baseline elements' of their name.
    let ports = Elements::baseline()
        .get(name)
        .map(Ports::of_spec)
        .unwrap_or_default();
    Some(WebPage {
        key: surface_key(fill.panel, surface),
        root: fill.root.to_path_buf(),
        source: Source::Builtin {
            name: name.to_owned(),
            query: String::new(),
        },
        files: Vec::new(),
        network: Vec::new(),
        ports,
        seeds: vec![("src".to_owned(), file_ref(&path))],
    })
}

/// A JSON event.
fn event(value: &Value) -> Signal {
    Signal::Event(Payload::json(value))
}

/// Give `page` what it needs this frame: a bridged page its slice, a
/// video its transport; and hand what a bridged page proposed to its
/// pack.
fn deliver(ui: &Ui, fill: &Fill<'_>, surface: &SurfacePlacement, page: &WebPage) {
    let ctx = ui.ctx();
    // Only a bridged page's proposals count; what others emit (a video's
    // time) is let go each frame.
    let emitted = crate::web::take_emitted(ctx, &page.key);
    let bridged = page.ports.accept(SLICE_PORT).is_some();
    if let Some(slice) = fill.bridge.slice(&surface.component).filter(|_| bridged) {
        let signal = Signal::Value(Payload::json(&slice));
        crate::web::offer(ctx, &page.key, SLICE_PORT, signal);
        for (port, value) in emitted {
            if port == PROPOSE_PORT {
                fill.bridge.propose(&surface.component, value);
            }
        }
        if fill.bridge.has_proposals() {
            ctx.request_repaint();
        }
    }
    if surface.kind == SurfaceKind::Video {
        let now = fill
            .playback
            .get(&surface.component)
            .copied()
            .unwrap_or_default();
        transport(ui, &page.key, now);
    }
}

/// Drive the video page `key` to `now`: play or pause when that changed,
/// and seek when the playhead was moved.
fn transport(ui: &Ui, key: &str, now: Playback) {
    let id = eframe::egui::Id::unique(("polywright-video-transport", key));
    let ctx = ui.ctx();
    let before: Option<Playback> = ctx.data(|data| data.get_temp(id));
    ctx.data_mut(|data| data.insert_temp(id, now));
    let before = before.unwrap_or_default();
    if before.position_ms != now.position_ms {
        let seconds = now.position_ms as f64 / 1_000.0;
        crate::web::offer(ctx, key, "seek", event(&json!(seconds)));
    }
    if before.playing != now.playing {
        let port = if now.playing { "play" } else { "pause" };
        crate::web::offer(ctx, key, port, event(&Value::Null));
    }
}

#[cfg(test)]
mod tests;
