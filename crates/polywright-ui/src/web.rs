//! Web views in the shell (contract §16.8): the seam the binary's web host
//! plugs into ([`WebPanels`]), and what the shell tells it each frame.
//!
//! An A2UI `WebView`, `Model3D` or `Video` node, or a pipeui web surface,
//! draws a native frame where its webview goes and records it as shown
//! ([`show`], [`show_pipe`]). After the frame is drawn, the app turns what
//! was shown into [`Frames`] ([`frame`]), one for each host: each view's
//! rectangle in physical pixels and where it goes, decided by
//! [`pipeui_web::occlusion::place`]. Only interactive layers (popups,
//! menus, windows, dialogs, sheets) move a view away, and then it is
//! parked off-window at its size, never hidden, so its page keeps running
//! and comes back without a flash. A view partly clipped or scrolled away
//! is parked the same way. Tooltips and toasts never move a view: they
//! move off it instead ([`clear_of`]). Views shown before in this project
//! stay alive, hidden, so a panel comes back as it was left.
//!
//! What the shell keeps between frames lives in egui's memory
//! ([`WebState`]): whether there is a host, the project and the user's
//! network decisions, what was shown, the part selected in each 3D view, and
//! what the views asked the project window to do.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use eframe::egui::{self, Color32, Context, Id, LayerId, Order, Rect, Vec2, emath::TSTransform};
use pipeui_core::payload::{ContentHash, Payload, Signal};
use pipeui_web::{Emitted, Layer, LayerKind, Placement, WebStats};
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
    /// Bring the webviews in line with `frames`, as children of `window`:
    /// A2UI's views with its host, pipeui's with pipeui-web's. Returns each
    /// view whose webview could not be made, by instance key, with why.
    fn sync(&mut self, window: &eframe::Frame, frames: &Frames) -> Vec<(String, String)>;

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

    /// Deliver `signal` to the pipeui view `key`'s input `port`.
    ///
    /// # Errors
    ///
    /// Why it can't be: no such view, a port it doesn't accept, or a
    /// payload that can't be handed over.
    fn deliver(&mut self, key: &str, port: &str, signal: &Signal) -> Result<(), String>;

    /// What the pipeui pages emitted since the last call, each checked
    /// against its view's declared ports.
    fn drain(&mut self) -> Vec<Emitted>;

    /// The project files `paths` changed: live sites serving them reload.
    fn files_changed(&mut self, paths: &[String]);

    /// The webviews' counts, for the debug window.
    fn stats(&self) -> WebStats;

    /// In how many seconds the host needs another sync, if it does (a
    /// size change it held back).
    fn next_wake(&self) -> Option<f64>;
}

/// What the shell tells the hosts each frame.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Frames {
    /// A2UI's views.
    pub a2ui: WebFrame,
    /// pipeui's views.
    pub pipe: pipeui_web::Frame,
}

/// What a view shows.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Page {
    /// An A2UI component's page.
    A2ui(WebPage),
    /// A pipeui web surface's page.
    Pipe {
        /// Its panel.
        panel: String,
        /// The page.
        page: pipeui_web::WebPage,
    },
}

impl Page {
    /// Its instance key, unique in the window.
    pub(crate) fn key(&self) -> &str {
        match self {
            Self::A2ui(page) => &page.key,
            Self::Pipe { page, .. } => &page.key,
        }
    }

    /// Its panel.
    pub(crate) fn panel(&self) -> &str {
        match self {
            Self::A2ui(page) => &page.panel,
            Self::Pipe { panel, .. } => panel,
        }
    }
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
    pub(crate) page: Page,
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
    pub(crate) known: Vec<Page>,
    /// Where the views shown last frame were, in points: tooltips and
    /// toasts keep clear of them.
    pub(crate) placed: Vec<Rect>,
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
    /// Signals for pipeui views' input ports, to deliver after this frame:
    /// key, port, signal.
    pub(crate) deliveries: Vec<(String, String, Signal)>,
    /// The value last delivered on each pipeui view's port, by key, then
    /// port, so a value goes to the host only when it changes.
    pub(crate) delivered: BTreeMap<String, BTreeMap<String, ContentHash>>,
    /// What each pipeui view's page emitted, by key, until its element
    /// takes it.
    pub(crate) emitted: BTreeMap<String, Vec<(String, Payload)>>,
    /// Project files that changed, for the host's live reload after this
    /// frame.
    pub(crate) files_changed: Vec<String>,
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
        web.deliveries.clear();
        web.files_changed.clear();
    });
}

/// The pipeui view `key` was drawn with `values` on its value ports and
/// `inbox` (events and chunks) since the last frame: queue each value that
/// changed and everything in the inbox for the host, and return what its
/// page emitted since the last frame, as `(port, payload)`.
pub(crate) fn offer(
    ctx: &Context,
    key: &str,
    values: &BTreeMap<String, Signal>,
    inbox: Vec<(String, Signal)>,
) -> Vec<(String, Payload)> {
    state(ctx, |web| {
        let delivered = web.delivered.entry(key.to_owned()).or_default();
        for (port, signal) in values {
            let fresh = signal
                .payload()
                .map(Payload::hash)
                .filter(|hash| delivered.get(port) != Some(hash));
            if let Some(hash) = fresh {
                delivered.insert(port.clone(), hash);
                let signal = signal.clone();
                web.deliveries.push((key.to_owned(), port.clone(), signal));
            }
        }
        for (port, signal) in inbox {
            web.deliveries.push((key.to_owned(), port, signal));
        }
        web.emitted.remove(key).unwrap_or_default()
    })
}

/// What the host's pipeui pages emitted, kept for their elements to take
/// next frame.
pub(crate) fn emitted(ctx: &Context, emitted: Vec<Emitted>) {
    state(ctx, |web| {
        for Emitted { key, port, signal } in emitted {
            if let Some(payload) = signal.payload() {
                let payload = payload.clone();
                web.emitted.entry(key).or_default().push((port, payload));
            }
        }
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
    record(ui, Page::A2ui(page), rect);
}

/// Record the pipeui `page` of `panel` as drawn at `rect`, inside what
/// `ui`'s scroll area shows.
pub(crate) fn show_pipe(ui: &egui::Ui, panel: &str, page: pipeui_web::WebPage, rect: Rect) {
    let panel = panel.to_owned();
    record(ui, Page::Pipe { panel, page }, rect);
}

/// Record `page` as drawn at `rect`, inside what `ui`'s scroll area shows.
fn record(ui: &egui::Ui, page: Page, rect: Rect) {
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

/// What the layer `layer` is, for [`pipeui_web::occlusion::place`]: the
/// toast is a toast, any other tooltip-order area a tooltip, a
/// foreground-order area (menu, popover, combo box, modal) a popup, and a
/// middle-order area (window, dialog, sheet) a window.
pub(crate) fn kind(layer: LayerId) -> LayerKind {
    match layer.order {
        Order::Tooltip if layer.id == crate::widgets::toast::id() => LayerKind::Toast,
        Order::Tooltip => LayerKind::Tooltip,
        Order::Foreground => LayerKind::Popup,
        Order::Middle => LayerKind::Window,
        Order::Background | Order::Debug => LayerKind::Other,
    }
}

/// Every egui layer showing above the background, with where it is in
/// points.
pub(crate) fn overlays(ctx: &Context) -> Vec<(LayerId, Rect)> {
    ctx.memory(|memory| {
        memory
            .areas()
            .visible_layer_ids()
            .into_iter()
            .filter(|layer| layer.order != Order::Background)
            .filter_map(|layer| memory.area_rect(layer.id).map(|rect| (layer, rect)))
            .collect()
    })
}

/// How soon a frame with a view parked under a menu or window draws
/// again, in seconds, to bring it back once that closes.
pub(crate) const RECHECK_SECS: f32 = 0.1;

/// The space between a tooltip or toast and the view it keeps clear of,
/// in points.
pub(crate) const CLEARANCE: f32 = 6.0;

/// Where `rect` goes to keep clear of every one of `obstacles`, inside
/// `bounds`: where it is when it overlaps none, else the nearest place
/// just above, below, left or right of one it overlaps that overlaps none
/// and fits, else where it is.
pub(crate) fn clear_of(rect: Rect, obstacles: &[Rect], bounds: Rect) -> Rect {
    let overlaps = |at: &Rect| obstacles.iter().any(|obstacle| obstacle.intersects(*at));
    if !overlaps(&rect) {
        return rect;
    }
    let from = |at: &Rect| (at.min - rect.min).length();
    obstacles
        .iter()
        .filter(|obstacle| obstacle.intersects(rect))
        .flat_map(|obstacle| {
            [
                Vec2::new(0.0, obstacle.top() - CLEARANCE - rect.bottom()),
                Vec2::new(0.0, obstacle.bottom() + CLEARANCE - rect.top()),
                Vec2::new(obstacle.left() - CLEARANCE - rect.right(), 0.0),
                Vec2::new(obstacle.right() + CLEARANCE - rect.left(), 0.0),
            ]
        })
        .map(|shift| rect.translate(shift))
        .filter(|at| bounds.contains_rect(*at) && !overlaps(at))
        .min_by(|a, b| from(a).total_cmp(&from(b)))
        .unwrap_or(rect)
}

/// What to tell the hosts this frame: every view drawn and where it goes
/// (shown, or parked while an interactive layer covers it or it is clipped
/// or scrolled away), and the views shown before, hidden. Tooltips over a
/// shown view move off it. `pressed_outside` says whether the user pressed
/// in the window outside every view.
pub(crate) fn frame(ctx: &Context, now: f64) -> Frames {
    let overlays = overlays(ctx);
    let pixels_per_point = ctx.pixels_per_point();
    let layers: Vec<Layer> = overlays
        .iter()
        .map(|(layer, rect)| Layer {
            kind: kind(*layer),
            rect: pixels(*rect, pixels_per_point),
        })
        .collect();
    let pointer = ctx.input(|input| {
        input
            .pointer
            .any_pressed()
            .then(|| input.pointer.interact_pos())
            .flatten()
    });
    let theme = theme(ctx);
    let bounds = ctx.content_rect();
    let (surfaces, pressed_outside, placed) = state(ctx, |web| {
        let mut surfaces: Vec<(Page, Placement)> = Vec::new();
        let mut placed = Vec::new();
        let mut pressed_outside = pointer.is_some();
        for shown in &web.shown {
            let visible = shown.rect.intersect(shown.clip);
            if pointer.is_some_and(|at| visible.contains(at)) {
                pressed_outside = false;
            }
            let rect = pixels(shown.rect, pixels_per_point);
            let clip = pixels(shown.clip, pixels_per_point);
            let placement = pipeui_web::place(rect, clip, &layers);
            if placement != Placement::Park {
                placed.push(shown.rect);
            }
            surfaces.push((shown.page.clone(), placement));
            web.known.retain(|page| page.key() != shown.page.key());
            web.known.push(shown.page.clone());
        }
        let excess = web.known.len().saturating_sub(KEEP_ALIVE);
        web.known.drain(..excess);
        let known = &web.known;
        let alive = |key: &String| known.iter().any(|page| page.key() == key);
        web.delivered.retain(|key, _| alive(key));
        web.emitted.retain(|key, _| alive(key));
        for page in &web.known {
            if surfaces.iter().all(|(shown, _)| shown.key() != page.key()) {
                surfaces.push((page.clone(), Placement::Hide));
            }
        }
        web.placed.clone_from(&placed);
        (surfaces, pressed_outside, placed)
    });
    // egui counts a layer as showing for a frame after it closes, so a view
    // parked under a menu comes back on a later frame: make sure there is
    // one.
    let parked = surfaces
        .iter()
        .any(|(_, placement)| *placement == Placement::Park);
    if parked && layers.iter().any(|layer| layer.kind.occludes()) {
        ctx.request_repaint_after_secs(RECHECK_SECS);
    }
    for (layer, rect) in overlays {
        let moved = clear_of(rect, &placed, bounds);
        if kind(layer) == LayerKind::Tooltip && moved != rect {
            let shift = TSTransform::from_translation(moved.min - rect.min);
            ctx.transform_layer_shapes(layer, shift);
        }
    }
    split(surfaces, theme, pressed_outside, now)
}

/// `surfaces` split between the hosts.
fn split(
    surfaces: Vec<(Page, Placement)>,
    theme: Theme,
    pressed_outside: bool,
    now: f64,
) -> Frames {
    let mut a2ui = Vec::new();
    let mut pipe = Vec::new();
    for (page, placement) in surfaces {
        match page {
            Page::A2ui(page) => a2ui.push(WebSurface { page, placement }),
            Page::Pipe { page, .. } => pipe.push(pipeui_web::Surface { page, placement }),
        }
    }
    Frames {
        a2ui: WebFrame {
            surfaces: a2ui,
            theme: theme.clone(),
            pressed_outside,
            now,
        },
        pipe: pipeui_web::Frame {
            surfaces: pipe,
            theme,
            pressed_outside,
            now,
        },
    }
}

/// The webviews' counts from several hosts, added up.
pub fn total_stats(all: &[WebStats]) -> WebStats {
    let mut total = WebStats::default();
    for stats in all {
        total.hides_per_s += stats.hides_per_s;
        total.parks_per_s += stats.parks_per_s;
        total.resizes_per_s += stats.resizes_per_s;
        total.moves_per_s += stats.moves_per_s;
        for (sum, count) in total.totals.iter_mut().zip(stats.totals) {
            *sum += count;
        }
        total.views += stats.views;
        total.showing += stats.showing;
    }
    total
}

/// The views whose webview could not be made, with why.
pub(crate) fn failed(ctx: &Context, failures: Vec<(String, String)>) {
    state(ctx, |web| web.failed.extend(failures));
}

/// Keep only the views of panels `keep` says still exist.
pub(crate) fn retain_panels(ctx: &Context, keep: &dyn Fn(&str) -> bool) {
    state(ctx, |web| web.known.retain(|page| keep(page.panel())));
}

#[cfg(test)]
mod tests;
