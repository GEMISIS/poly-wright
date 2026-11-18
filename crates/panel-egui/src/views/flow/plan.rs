//! Where a chart goes in its canvas: which of its two layouts is drawn,
//! how tall the canvas is, and whether it keeps a band along its top for
//! its controls.
//!
//! One rule for every canvas: a page scrolls, and a component inside it
//! should not have to. The layout is chosen first by width: the one that
//! hides less across. In a pane with a share of the panel's first screen,
//! when both show whole across, the one that shows the whole chart largest
//! in that share is drawn; elsewhere the author's way is kept. The canvas
//! takes the whole height of the layout it draws, with no cap; one that
//! fills a pane is at least as tall as its pane and asks the pane for the
//! height it needs, the panel scrolling as a whole. So at rest nothing is
//! hidden above or below; only a chart too wide both ways, or one the user
//! zoomed, hides part of itself. Zoomed out, the canvas follows the chart
//! as drawn, so no tall empty room is left under it; zoomed in, it keeps
//! its height at rest and is a window on the chart.

use egui::{Rect, Ui, Vec2, vec2};

use super::laid::{Laid, size_of};
use super::{MARGIN, MIN_HEIGHT, edges, scale};
use crate::view::ViewCx;

/// Whether the canvas takes its pane's height: alone in a pane that has
/// one.
fn fills(ui: &Ui, cx: &ViewCx<'_>) -> bool {
    cx.fill && ui.available_height().is_finite()
}

/// The room across inside the margins: the width there is, less them.
pub fn across(ui: &Ui) -> f32 {
    ui.available_width() - 2.0 * MARGIN
}

/// Whether `laid`'s chart is drawn turned in this `ui`. In a pane with a
/// share of the panel's first screen (`cx.screen`), the layout that hides
/// less across, then the one that shows the whole chart largest in that
/// share ([`scale::turned_to_fit`]); elsewhere, by width alone: when its
/// author's way hides part of it across and the turned way hides less
/// ([`scale::turned`]). A chart a person zoomed keeps the way it
/// was drawn last frame (`kept`) while both ways show it whole across, so a
/// resize never takes their place away; it is chosen again at rest, or
/// when the way it was drawn no longer shows it whole across.
pub fn turned(ui: &Ui, cx: &ViewCx<'_>, laid: &Laid, kept: Option<bool>) -> bool {
    let floor = scale::floor(cx.theme);
    let room = across(ui);
    let seen = scale::seen(room, MARGIN);
    let author = size_of(&laid.author);
    if let Some(kept) = kept {
        let other = size_of(laid.other(ui, cx.theme)).x;
        let whole = |wide: f32| scale::shown(floor, wide, seen) >= 1.0;
        if whole(author.x) && whole(other) {
            return kept;
        }
    }
    let Some(screen) = cx.screen else {
        let other = || size_of(laid.other(ui, cx.theme)).x;
        return scale::turned(floor, author.x, other, seen);
    };
    let other = size_of(laid.other(ui, cx.theme));
    let room = vec2(room, screen - 2.0 * MARGIN);
    scale::turned_to_fit(floor, (author, other), room, seen)
}

/// The canvas's height and its band's (0 with none), for a chart of
/// `size` at scale 1 drawn at `zoom`, its buttons of `buttons` `gap`
/// apart. The band is kept when the chart at rest hides part of itself
/// across, or when it is zoomed: it depends on the chart and the pane,
/// never on the pan. The chart is as tall as drawn when zoomed out, and as
/// at rest otherwise. The height the view needs is said to its pane here.
pub fn height(
    ui: &Ui,
    cx: &ViewCx<'_>,
    size: Vec2,
    zoom: f32,
    buttons: (Vec2, Vec2),
    gap: f32,
) -> (f32, f32) {
    let floor = scale::floor(cx.theme);
    let room = across(ui);
    let at_rest = scale::shown(floor, size.x, scale::seen(room, MARGIN)) < 1.0;
    let band = if at_rest || zoom != 1.0 {
        let canvas = Rect::from_min_size(egui::Pos2::ZERO, vec2(ui.available_width(), 0.0));
        edges::band(canvas, buttons, gap).1
    } else {
        0.0
    };
    let rest = size.y * scale::fitted(floor, size.x, room);
    let chart = rest * zoom.min(1.0);
    let need = (chart + 2.0 * MARGIN + band).max(MIN_HEIGHT);
    crate::view::keep_least_height(ui, cx, need);
    let height = if fills(ui, cx) {
        ui.available_height().max(need)
    } else {
        need
    };
    (height, band)
}

#[cfg(test)]
mod tests;
