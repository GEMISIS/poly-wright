//! The page a panel scrolls on: down, and sideways too only while what it
//! shows is still wider than the page, so nothing is ever out of reach.
//!
//! Every element lays out to the width it is given, so the page should
//! never need to scroll sideways; this is the safety net for what still
//! doesn't fit (an extension, a host's control). Whether it scrolls
//! sideways is decided from the last frame's width, with some give either
//! way, so it never flickers between the two.

use egui::{AsIdSalt, Id, ScrollArea, Ui};

/// How much wider than the page its content must get before the page
/// scrolls sideways.
pub const WIDER_BY: f32 = 2.0;
/// How much wider than the page its content may be and still fit, for a
/// page scrolling sideways to stop (rounding, not overflow).
pub const FITS_BY: f32 = 0.5;

/// Draw `add` in a page that scrolls down, and sideways too while its
/// content was wider than the page last frame. `id_salt` names the page,
/// as [`ScrollArea::id_salt`] does.
pub fn scroll<R>(ui: &mut Ui, id_salt: impl AsIdSalt, add: impl FnOnce(&mut Ui) -> R) -> R {
    let id = ui.make_persistent_id(id_salt);
    let wide_id = id.with("pipeui-page-wide");
    let wide = is_wide(ui, wide_id);
    let area = match wide {
        true => ScrollArea::both(),
        false => ScrollArea::vertical(),
    };
    let viewport = ui.available_height();
    let shown = area.id_salt(id).auto_shrink([false, false]).show(ui, |ui| {
        note_viewport(ui, viewport);
        add(ui)
    });
    let over = shown.content_size.x - shown.inner_rect.width();
    let now = sideways(wide, over);
    if now != wide {
        ui.data_mut(|data| data.insert_temp(wide_id, now));
        ui.ctx().request_repaint();
    }
    shown.inner
}

/// Where the page's content starts (on screen, this frame) and how tall
/// the page is, noted by [`scroll`] for [`room_below`].
fn viewport_id() -> Id {
    Id::unique("pipeui-page-viewport")
}

/// Note that the page's content starts at the top of `ui` and its viewport
/// is `height` tall, as of this pass.
fn note_viewport(ui: &Ui, height: f32) {
    let pass = ui.ctx().cumulative_pass_nr();
    let top = ui.min_rect().top();
    ui.data_mut(|data| data.insert_temp(viewport_id(), (pass, top, height)));
}

/// How much of the page is left below `y` (on screen) without scrolling:
/// the same whatever the page is scrolled to. In a page that scrolls, its
/// viewport; elsewhere, what `ui` has left, when that has an end.
pub fn room_below(ui: &Ui, y: f32) -> Option<f32> {
    let pass = ui.ctx().cumulative_pass_nr();
    let noted = ui.data(|data| data.get_temp::<(u64, f32, f32)>(viewport_id()));
    match noted {
        Some((at, top, height)) if at == pass && height.is_finite() => Some(top + height - y),
        _ => {
            let left = ui.max_rect().bottom() - y;
            left.is_finite().then_some(left)
        }
    }
}

/// Whether the page `id` scrolled sideways last frame.
fn is_wide(ui: &Ui, id: Id) -> bool {
    ui.data(|data| data.get_temp(id)).unwrap_or(false)
}

/// Whether a page that scrolled sideways (`wide`) does now, its content
/// `over` points wider than it: once more than [`WIDER_BY`] over, until it
/// is within [`FITS_BY`] again.
pub fn sideways(wide: bool, over: f32) -> bool {
    match wide {
        true => over > FITS_BY,
        false => over > WIDER_BY,
    }
}
