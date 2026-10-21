//! Web views in the shell (contract §16.8): the seam the binary's web host
//! plugs into ([`WebPanels`]), and what the shell tells it each frame.
//!
//! A pipeui web surface draws a native frame where its webview goes and
//! records it as shown ([`show_pipe`]). After the frame is drawn, the app
//! turns what was shown into a [`Frame`] ([`frame`]) for the host: each
//! view's rectangle in physical pixels and where it goes, decided by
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
//! network decisions, what was shown, and what goes to and comes from each
//! view's ports.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use eframe::egui::{self, Color32, Context, Id, LayerId, Order, Rect, Vec2, emath::TSTransform};
use pipeui_core::payload::{ContentHash, Payload, Signal};
use pipeui_web::{
    Emitted, Frame, Layer, LayerKind, PageProblems, PixelRect, Placement, Theme, WebStats,
};

use crate::theme::{palette, radius};

/// How many web views of a project stay alive while not shown.
pub(crate) const KEEP_ALIVE: usize = 8;

/// The web host, as the shell drives it. The binary implements it with the
/// OS webview; tests record what it is told.
pub trait WebPanels {
    /// Bring the webviews in line with `frame`, as children of `window`.
    /// Returns each view whose webview could not be made, by instance key,
    /// with why.
    fn sync(&mut self, window: &eframe::Frame, frame: &Frame) -> Vec<(String, String)>;

    /// The view whose page has the keyboard, by instance key, if one does.
    fn focused(&self) -> Option<String>;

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

    /// Each pipeui view whose page's problems changed since the last call,
    /// with all of them since it last loaded (none when it reloaded).
    fn take_page_problems(&mut self) -> Vec<PageProblems>;

    /// The project files `paths` changed: live sites serving them reload.
    fn files_changed(&mut self, paths: &[String]);

    /// The webviews' counts, for the debug window.
    fn stats(&self) -> WebStats;

    /// In how many seconds the host needs another sync, if it does (a
    /// size change it held back).
    fn next_wake(&self) -> Option<f64>;
}

/// What a view shows: a pipeui web surface's page, in its panel.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Page {
    /// Its panel.
    pub(crate) panel: String,
    /// The page.
    pub(crate) page: pipeui_web::WebPage,
}

impl Page {
    /// Its instance key, unique in the window.
    pub(crate) fn key(&self) -> &str {
        &self.page.key
    }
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
    /// Why a view's webview could not be made, by instance key.
    pub(crate) failed: BTreeMap<String, String>,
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
    /// The pages' problems the host reported, for their elements' issue
    /// strips next frame.
    pub(crate) page_problems: Vec<PageProblems>,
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
            web.failed.clear();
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
        web.failed.clear();
    });
}

/// Record the pipeui `page` of `panel` as drawn at `rect`, inside what
/// `ui`'s scroll area shows.
pub(crate) fn show_pipe(ui: &egui::Ui, panel: &str, page: pipeui_web::WebPage, rect: Rect) {
    let page = Page {
        panel: panel.to_owned(),
        page,
    };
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

/// What to tell the host this frame: every view drawn and where it goes
/// (shown, or parked while an interactive layer covers it or it is clipped
/// or scrolled away), and the views shown before, hidden. Tooltips over a
/// shown view move off it. `pressed_outside` says whether the user pressed
/// in the window outside every view.
pub(crate) fn frame(ctx: &Context, now: f64) -> Frame {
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
    let surfaces = surfaces
        .into_iter()
        .map(|(page, placement)| pipeui_web::Surface {
            page: page.page,
            placement,
        })
        .collect();
    Frame {
        surfaces,
        theme,
        pressed_outside,
        now,
    }
}

/// What went wrong in the host's pipeui pages, for their elements to
/// show next frame.
pub(crate) fn page_problems(ctx: &Context, problems: Vec<PageProblems>) {
    state(ctx, |web| web.page_problems.extend(problems));
}

/// The pages' problems reported since the last call, each with the panel
/// and the element (its id, or its pointer) whose view it is; a view no
/// longer known is left out.
pub(crate) fn take_page_problems(ctx: &Context) -> Vec<(String, String, PageProblems)> {
    state(ctx, |web| {
        let problems = std::mem::take(&mut web.page_problems);
        let known = &web.known;
        problems
            .into_iter()
            .filter_map(|problems| {
                let page = known.iter().find(|page| page.key() == problems.key)?;
                let prefix = format!("{}:", page.panel);
                let element = problems.key.strip_prefix(&prefix).unwrap_or(&problems.key);
                Some((page.panel.clone(), element.to_owned(), problems))
            })
            .collect()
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
