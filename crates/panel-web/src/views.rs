//! The webviews' lifecycle, frame by frame, behind the [`PanelView`] seam,
//! with nothing about what the pages say: [`crate::Host`] adds the page
//! bridge on top, and an older host can add its own.
//!
//! Each frame the UI reports every web view to keep and where each goes
//! ([`Frame`]). [`Views::sync`] makes a webview the first time its view
//! shows, and closes it when the view goes or its page changes. In
//! between, the jank fixes:
//!
//! - **Park, don't hide.** A view that is covered or clipped is parked
//!   ([`PanelView::park`]): moved off-window at its size. Its page keeps
//!   its timers and animation frames, so coming back is a move, not a
//!   repaint, a relayout or a flash. A view is hidden (`set_visible(false)`)
//!   only when its page stops being shown (another page, or keep-alive
//!   eviction), which the UI says with [`Placement::Hide`].
//! - **Coalesce size changes.** A move is applied at once; a new size at
//!   most every [`RESIZE_EVERY`] seconds while it keeps changing, and the
//!   final size once it settles ([`Views::next_wake`] says when to sync
//!   again to apply it).
//! - **Count everything** ([`Views::stats`]), for the debug window.

use std::collections::BTreeMap;

use crate::stats::{Change, Stats};
use crate::{PixelRect, Theme, WebPage, WebStats};

/// The fewest seconds between two size changes of one webview.
pub const RESIZE_EVERY: f64 = 0.1;

/// Where [`PanelView::park`] puts a webview by default: far off-window.
pub const PARK_AT: i32 = -100_000;

/// One webview, as the host drives it. The host's adapter implements it
/// with the OS webview (`wry`); tests record the calls.
pub trait PanelView {
    /// Move and size it, in the window's physical pixels.
    fn set_bounds(&self, bounds: PixelRect);
    /// Show or hide it.
    fn set_visible(&self, visible: bool);
    /// Run `script` in its page.
    fn evaluate(&self, script: &str);
    /// Give the keyboard back to the window.
    fn focus_parent(&self);
    /// Move it off-window, keeping its size (`bounds` is where it was), so
    /// its page keeps running unseen. By default, far up and to the left.
    fn park(&self, bounds: PixelRect) {
        self.set_bounds(PixelRect {
            x: PARK_AT,
            y: PARK_AT,
            ..bounds
        });
    }
}

/// Where a view goes this frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Placement {
    /// Shown at this rectangle.
    Show(PixelRect),
    /// Out of sight for now (covered, clipped or scrolled away): parked
    /// off-window at its size, its page still running.
    Park,
    /// Not shown at all (another page, or kept alive in the background):
    /// hidden, its page throttled.
    Hide,
}

/// One web view in this frame.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Surface {
    /// What it shows.
    pub page: WebPage,
    /// Where it goes.
    pub placement: Placement,
}

/// What the UI reports each frame.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Frame {
    /// Every web view to keep. One left out has its webview closed.
    pub surfaces: Vec<Surface>,
    /// The theme.
    pub theme: Theme,
    /// Whether the user pressed somewhere in the window outside every web
    /// view this frame, which takes the keyboard back from a webview.
    pub pressed_outside: bool,
    /// The UI's clock, in seconds.
    pub now: f64,
}

/// What a webview is doing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum State {
    /// Showing.
    Shown,
    /// Off-window, at its size.
    Parked,
    /// Invisible (and how a new webview starts).
    Hidden,
}

/// A webview the host made.
struct Live<V> {
    /// What it shows.
    page: WebPage,
    /// The webview.
    view: V,
    /// What it is doing.
    state: State,
    /// The bounds it was last given while showing.
    applied: PixelRect,
    /// The bounds it should have once its size may change again.
    pending: Option<PixelRect>,
    /// When its size last changed.
    resized_at: f64,
}

/// What [`Views::sync`] did besides placing views.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Synced {
    /// Views whose webview could not be made, by key, with why.
    pub failures: Vec<(String, String)>,
    /// Views whose webview was just made, by key.
    pub created: Vec<String>,
    /// Views whose webview was closed, by key.
    pub closed: Vec<String>,
}

/// The webviews.
pub struct Views<V> {
    /// Each view's webview, by key.
    views: BTreeMap<String, Live<V>>,
    /// Pages whose webview could not be made, not tried again while the
    /// view shows the same page.
    failed: BTreeMap<String, WebPage>,
    /// The theme pages were last given.
    theme: Theme,
    /// The script that hands a page a theme.
    theme_script: fn(&Theme) -> String,
    /// The view whose page has the keyboard, if one does.
    focused: Option<String>,
    /// What the webviews were told, counted.
    stats: Stats,
    /// The UI's clock at the last sync.
    now: f64,
}

impl<V: PanelView> Views<V> {
    /// No webviews; a new theme is handed to pages by `theme_script`.
    pub fn new(theme_script: fn(&Theme) -> String) -> Self {
        Self {
            views: BTreeMap::new(),
            failed: BTreeMap::new(),
            theme: Theme::default(),
            theme_script,
            focused: None,
            stats: Stats::default(),
            now: 0.0,
        }
    }

    /// The views with a webview, by key.
    pub fn keys(&self) -> Vec<&str> {
        self.views.keys().map(String::as_str).collect()
    }

    /// The pages with a webview, by key.
    pub fn pages(&self) -> Vec<&WebPage> {
        self.views.values().map(|live| &live.page).collect()
    }

    /// The page the view `key`'s webview shows, if it has one.
    pub fn page(&self, key: &str) -> Option<&WebPage> {
        self.views.get(key).map(|live| &live.page)
    }

    /// The theme pages were last given.
    pub fn theme(&self) -> &Theme {
        &self.theme
    }

    /// The view whose page has the keyboard, if one does.
    pub fn focused(&self) -> Option<&str> {
        self.focused.as_deref()
    }

    /// The view `key`'s page took the keyboard.
    pub fn focus(&mut self, key: &str) {
        self.focused = Some(key.to_owned());
    }

    /// The view `key`'s page gave the keyboard up.
    pub fn blur(&mut self, key: &str) {
        if self.focused.as_deref() == Some(key) {
            self.focused = None;
        }
    }

    /// Run `script` in the view `key`'s page, if it has a webview.
    pub fn evaluate(&self, key: &str, script: &str) {
        if let Some(live) = self.views.get(key) {
            live.view.evaluate(script);
        }
    }

    /// The counts, for the debug window.
    pub fn stats(&self) -> WebStats {
        let showing = self
            .views
            .values()
            .filter(|live| live.state == State::Shown)
            .count();
        self.stats.snapshot(self.now, self.views.len(), showing)
    }

    /// In how many seconds a held size change is due, if one is: the UI
    /// syncs again by then (`request_repaint_after`).
    pub fn next_wake(&self) -> Option<f64> {
        self.views
            .values()
            .filter(|live| live.pending.is_some())
            .map(|live| (live.resized_at + RESIZE_EVERY - self.now).max(0.0))
            .reduce(f64::min)
    }

    /// Bring the webviews in line with `frame`, making the ones that show
    /// for the first time with `create`, which gets the page and the
    /// theme.
    pub fn sync(
        &mut self,
        frame: &Frame,
        create: &mut dyn FnMut(&WebPage, &Theme) -> Result<V, String>,
    ) -> Synced {
        self.now = frame.now;
        let theme_changed = frame.theme != self.theme;
        self.theme = frame.theme.clone();
        let mut synced = Synced::default();
        let current = |page: &WebPage| frame.surfaces.iter().any(|s| &s.page == page);
        self.views.retain(|key, live| {
            let keep = current(&live.page);
            if !keep {
                synced.closed.push(key.clone());
            }
            keep
        });
        self.failed.retain(|_, page| current(page));
        if self
            .focused
            .as_ref()
            .is_some_and(|key| !self.views.contains_key(key))
        {
            self.focused = None;
        }
        for surface in &frame.surfaces {
            let key = &surface.page.key;
            if let Some(live) = self.views.get_mut(key) {
                if theme_changed {
                    live.view.evaluate(&(self.theme_script)(&self.theme));
                }
                place(live, surface.placement, self.now, &mut self.stats);
                if live.state != State::Shown && self.focused.as_ref() == Some(key) {
                    live.view.focus_parent();
                    self.focused = None;
                }
                continue;
            }
            let Placement::Show(_) = surface.placement else {
                continue;
            };
            if self.failed.contains_key(key) {
                continue;
            }
            match create(&surface.page, &self.theme) {
                Ok(view) => {
                    self.stats.record(Change::Create, self.now);
                    let mut live = Live {
                        page: surface.page.clone(),
                        view,
                        state: State::Hidden,
                        applied: PixelRect::default(),
                        pending: None,
                        resized_at: f64::NEG_INFINITY,
                    };
                    place(&mut live, surface.placement, self.now, &mut self.stats);
                    self.views.insert(key.clone(), live);
                    synced.created.push(key.clone());
                }
                Err(why) => {
                    self.failed.insert(key.clone(), surface.page.clone());
                    synced.failures.push((key.clone(), why));
                }
            }
        }
        if frame.pressed_outside
            && let Some(key) = self.focused.take()
            && let Some(live) = self.views.get(&key)
        {
            live.view.focus_parent();
        }
        synced
    }
}

/// Put `live` where `placement` says at `now`, telling the webview only
/// what changed, and counting it in `stats`. A webview is moved before it
/// is shown, so it never flashes where it was.
fn place<V: PanelView>(live: &mut Live<V>, placement: Placement, now: f64, stats: &mut Stats) {
    match (placement, live.state) {
        (Placement::Show(rect), State::Hidden) => {
            live.view.set_bounds(rect);
            live.view.set_visible(true);
            stats.record(Change::Show, now);
            settle(live, rect, now);
        }
        (Placement::Show(rect), State::Parked) => {
            live.view.set_bounds(rect);
            stats.record(Change::Move, now);
            if !rect.same_size(live.applied) {
                stats.record(Change::Resize, now);
            }
            settle(live, rect, now);
        }
        (Placement::Show(rect), State::Shown) => resize(live, rect, now, stats),
        (Placement::Park, State::Shown) => {
            live.view.park(live.applied);
            live.state = State::Parked;
            stats.record(Change::Park, now);
        }
        (Placement::Hide, State::Shown | State::Parked) => {
            live.view.set_visible(false);
            live.state = State::Hidden;
            stats.record(Change::Hide, now);
        }
        (Placement::Park, State::Parked | State::Hidden) | (Placement::Hide, State::Hidden) => {}
    }
}

/// `live` now shows at `rect`, its size just set at `now`.
fn settle<V>(live: &mut Live<V>, rect: PixelRect, now: f64) {
    live.state = State::Shown;
    live.applied = rect;
    live.pending = None;
    live.resized_at = now;
}

/// Move the showing `live` to `rect` at once, and size it to `rect` now if
/// its size may change, or later (keeping its size meanwhile).
fn resize<V: PanelView>(live: &mut Live<V>, rect: PixelRect, now: f64, stats: &mut Stats) {
    if rect.same_size(live.applied) {
        live.pending = None;
        if rect != live.applied {
            live.view.set_bounds(rect);
            live.applied = rect;
            stats.record(Change::Move, now);
        }
        return;
    }
    if now - live.resized_at >= RESIZE_EVERY {
        live.view.set_bounds(rect);
        stats.record(Change::Resize, now);
        settle(live, rect, now);
        return;
    }
    let moved = PixelRect {
        x: rect.x,
        y: rect.y,
        ..live.applied
    };
    if moved != live.applied {
        live.view.set_bounds(moved);
        live.applied = moved;
        stats.record(Change::Move, now);
    }
    live.pending = Some(rect);
}

#[cfg(test)]
mod tests;
