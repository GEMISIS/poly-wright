//! Web views in the shell (contract §16.8): the seam the binary's web host
//! plugs into ([`WebPanels`]), and what the shell tells it each frame.
//!
//! A `WebView` or `Model3D` node draws a native frame where its webview
//! goes and records it as shown ([`show`]). After the frame is drawn, the
//! app turns what was shown into a [`WebFrame`] ([`frame`]): each view's
//! rectangle in physical pixels, cut to what its scroll area shows, or
//! hidden when it is scrolled away or any egui overlay (a popover, menu,
//! window, dialog, sheet or tooltip) covers part of it. Views shown before
//! in this project stay alive, hidden, so a panel comes back as it was left.
//!
//! What the shell keeps between frames lives in egui's memory
//! ([`WebState`]): whether there is a host, the project and the user's
//! network decisions, what was shown, the part selected in each 3D view, and
//! what the views asked the project window to do.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use eframe::egui::{self, Color32, Context, Id, Order, Rect};
use polywright_webview::{
    PanelReply, PanelRequest, PixelRect, Theme, WebFrame, WebPage, WebSurface,
};

use crate::theme::{palette, radius};

/// What a page is told when no project is open.
pub(crate) const NO_PROJECT: &str = "No project is open.";

/// How many web views of a project stay alive while not shown.
pub(crate) const KEEP_ALIVE: usize = 8;

/// The web host, as the shell drives it. The binary implements it with the
/// OS webview; tests record what it is told.
pub trait WebPanels {
    /// Bring the webviews in line with `frame`, as children of `window`.
    /// Returns each view whose webview could not be made, by instance key,
    /// with why.
    fn sync(&mut self, window: &eframe::Frame, frame: &WebFrame) -> Vec<(String, String)>;

    /// The checked requests the pages made since the last call.
    fn take_requests(&mut self) -> Vec<PanelRequest>;

    /// Hand `reply` to its page.
    fn respond(&mut self, reply: &PanelReply);

    /// The view whose page has the keyboard, by instance key, if one does.
    fn focused(&self) -> Option<String>;

    /// Where each player's playback stands, by instance key, as its page
    /// said since the last call.
    fn take_media(&mut self) -> BTreeMap<String, serde_json::Value>;

    /// Tell the player `key` to change its playback to `state`.
    fn control(&mut self, key: &str, state: &serde_json::Value);
}

/// Something a web view's native chrome asked the project window to do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum WebAction {
    /// Ask the Project Agent about a part of a 3D model.
    AskAboutPart {
        /// The panel.
        panel: String,
        /// The model's file.
        file: String,
        /// The part.
        part: String,
        /// What the panel says about it.
        detail: Option<String>,
    },
    /// Open a project file in the editor.
    OpenFile(String),
    /// Show a panel.
    OpenPanel(String),
}

/// A view drawn this frame.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Shown {
    /// Its page.
    pub(crate) page: WebPage,
    /// Where it was drawn, in points.
    pub(crate) rect: Rect,
    /// What its scroll area shows of the window, in points.
    pub(crate) clip: Rect,
}

/// What the shell keeps about web views, in egui's memory.
#[derive(Debug, Clone, Default)]
pub(crate) struct WebState {
    /// Whether the window can show web views: the binary gave it a host.
    pub(crate) live: bool,
    /// The open project's root.
    pub(crate) root: Option<PathBuf>,
    /// The user's network decisions in this project: by panel, each
    /// origin, allowed or not.
    pub(crate) origins: BTreeMap<String, BTreeMap<String, bool>>,
    /// Decisions made this frame: panel, origin, allowed.
    pub(crate) decided: Vec<(String, String, bool)>,
    /// The views drawn this frame.
    pub(crate) shown: Vec<Shown>,
    /// The views shown before in this project, most recent last.
    pub(crate) known: Vec<WebPage>,
    /// The part selected in each 3D view, by instance key.
    pub(crate) selected: BTreeMap<String, String>,
    /// Why a view's webview could not be made, by instance key.
    pub(crate) failed: BTreeMap<String, String>,
    /// What the views' chrome asked for this frame.
    pub(crate) actions: Vec<WebAction>,
    /// What each player said since it was last drawn, by instance key.
    pub(crate) reports: BTreeMap<String, serde_json::Value>,
    /// Each player's playback as synced with the panel, by instance key.
    pub(crate) synced: BTreeMap<String, crate::views::generated::playback::Synced>,
    /// What the players are to be told after this frame, by instance key.
    pub(crate) controls: Vec<(String, serde_json::Value)>,
}

/// Where [`WebState`] is kept.
fn key() -> Id {
    Id::unique("polywright-web")
}

/// Read or change the web state.
pub(crate) fn state<R>(ctx: &Context, change: impl FnOnce(&mut WebState) -> R) -> R {
    ctx.data_mut(|data| change(data.get_temp_mut_or_default::<WebState>(key())))
}

/// Start a frame: whether there is a host, and nothing shown yet.
pub(crate) fn begin(ctx: &Context, live: bool) {
    state(ctx, |web| {
        web.live = live;
        web.shown.clear();
    });
}

/// The project window is drawing `root`, whose network decisions are
/// `origins`. A different project forgets the last one's views.
pub(crate) fn project(
    ctx: &Context,
    root: &Path,
    origins: BTreeMap<String, BTreeMap<String, bool>>,
) {
    state(ctx, |web| {
        if web.root.as_deref() != Some(root) {
            web.known.clear();
            web.selected.clear();
            web.failed.clear();
            web.synced.clear();
            web.root = Some(root.to_path_buf());
        }
        web.origins = origins;
    });
}

/// No project is open: forget its views.
pub(crate) fn no_project(ctx: &Context) {
    state(ctx, |web| {
        web.root = None;
        web.known.clear();
        web.selected.clear();
        web.failed.clear();
    });
}

/// Record `page` as drawn at `rect`, inside what `ui`'s scroll area shows.
pub(crate) fn show(ui: &egui::Ui, page: WebPage, rect: Rect) {
    let clip = ui.clip_rect();
    state(ui.ctx(), |web| web.shown.push(Shown { page, rect, clip }));
}

/// The theme a page is given: the palette's tokens as CSS variables.
pub(crate) fn theme(ctx: &Context) -> Theme {
    let style = ctx.global_style();
    let dark = style.visuals.dark_mode;
    let p = palette(&style.visuals);
    let colors = [
        ("--pw-canvas", p.canvas),
        ("--pw-base", p.base),
        ("--pw-raised", p.raised),
        ("--pw-sunken", p.inset),
        ("--pw-hover", p.raised_hover),
        ("--pw-hairline", p.hairline),
        ("--pw-border", p.border),
        ("--pw-border-strong", p.border_strong),
        ("--pw-text", p.text),
        ("--pw-text-secondary", p.text_secondary),
        ("--pw-text-tertiary", p.text_tertiary),
        ("--pw-accent", p.accent),
        ("--pw-accent-text", p.accent_text),
        ("--pw-accent-subtle", p.accent_subtle),
        ("--pw-on-accent", p.on_accent),
        ("--pw-secondary", p.secondary),
        ("--pw-success", p.success),
        ("--pw-warning", p.warning),
        ("--pw-danger", p.danger),
        ("--pw-info", p.info),
    ];
    let mut vars: Vec<(String, String)> = colors
        .iter()
        .map(|(name, color)| ((*name).to_owned(), css(*color)))
        .collect();
    vars.extend([
        (
            "--pw-font".to_owned(),
            "-apple-system, BlinkMacSystemFont, \"Segoe UI\", system-ui, sans-serif".to_owned(),
        ),
        (
            "--pw-mono".to_owned(),
            "ui-monospace, SFMono-Regular, Menlo, Consolas, monospace".to_owned(),
        ),
        ("--pw-radius".to_owned(), format!("{}px", radius::CARD)),
        (
            "--pw-radius-control".to_owned(),
            format!("{}px", radius::CONTROL),
        ),
    ]);
    Theme { dark, vars }
}

/// `color` as CSS: `#rrggbb`, or `rgba(…)` when it is see-through.
pub(crate) fn css(color: Color32) -> String {
    let [r, g, b, a] = color.to_srgba_unmultiplied();
    match a {
        255 => format!("#{r:02x}{g:02x}{b:02x}"),
        a => format!("rgba({r}, {g}, {b}, {:.3})", f32::from(a) / 255.0),
    }
}

/// `rect` (points) in physical pixels at `pixels_per_point`.
pub(crate) fn pixels(rect: Rect, pixels_per_point: f32) -> PixelRect {
    let min = (rect.min.to_vec2() * pixels_per_point).round();
    let max = (rect.max.to_vec2() * pixels_per_point).round();
    PixelRect {
        x: min.x as i32,
        y: min.y as i32,
        width: (max.x - min.x).max(0.0) as u32,
        height: (max.y - min.y).max(0.0) as u32,
    }
}

/// The rectangles of every egui overlay showing: each visible layer above
/// the background (windows, popovers, menus, dialogs, sheets, tooltips).
pub(crate) fn overlays(ctx: &Context) -> Vec<Rect> {
    ctx.memory(|memory| {
        memory
            .areas()
            .visible_layer_ids()
            .into_iter()
            .filter(|layer| layer.order != Order::Background)
            .filter_map(|layer| memory.area_rect(layer.id))
            .collect()
    })
}

/// What to tell the host this frame: every view drawn, where it shows (cut
/// to its scroll area, hidden under an overlay or out of sight), and the
/// views shown before, hidden. `pressed` says whether the user pressed in
/// the window outside every view.
pub(crate) fn frame(ctx: &Context, now: f64) -> WebFrame {
    let overlays = overlays(ctx);
    let pixels_per_point = ctx.pixels_per_point();
    let pointer = ctx.input(|input| {
        input
            .pointer
            .any_pressed()
            .then(|| input.pointer.interact_pos())
            .flatten()
    });
    let theme = theme(ctx);
    state(ctx, |web| {
        let mut surfaces: Vec<WebSurface> = Vec::new();
        let mut pressed_outside = pointer.is_some();
        for shown in &web.shown {
            let visible = shown.rect.intersect(shown.clip);
            if pointer.is_some_and(|at| visible.contains(at)) {
                pressed_outside = false;
            }
            let covered = overlays.iter().any(|overlay| overlay.intersects(visible));
            let bounds = (visible.width() >= 1.0 && visible.height() >= 1.0 && !covered)
                .then(|| pixels(visible, pixels_per_point));
            surfaces.push(WebSurface {
                page: shown.page.clone(),
                bounds,
            });
            web.known.retain(|page| page.key != shown.page.key);
            web.known.push(shown.page.clone());
        }
        let excess = web.known.len().saturating_sub(KEEP_ALIVE);
        web.known.drain(..excess);
        for page in &web.known {
            if surfaces.iter().all(|surface| surface.page.key != page.key) {
                surfaces.push(WebSurface {
                    page: page.clone(),
                    bounds: None,
                });
            }
        }
        WebFrame {
            surfaces,
            theme,
            pressed_outside,
            now,
        }
    })
}

/// The views whose webview could not be made, with why.
pub(crate) fn failed(ctx: &Context, failures: Vec<(String, String)>) {
    state(ctx, |web| web.failed.extend(failures));
}

/// Keep only the views of panels `keep` says still exist.
pub(crate) fn retain_panels(ctx: &Context, keep: &dyn Fn(&str) -> bool) {
    state(ctx, |web| web.known.retain(|page| keep(&page.panel)));
}

#[cfg(test)]
mod tests;
