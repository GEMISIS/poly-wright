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
    let (mut add, mut drawn) = (Some(add), None);
    show(ui, id, None, &mut |ui| {
        drawn = add.take().map(|add| add(ui))
    });
    drawn.expect("a scroll area draws its content once")
}

/// Where a page's content lies, as [`scroll_to`] drew it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Scrolled {
    /// How tall all of its content is, scrolled or not.
    pub content_height: f32,
    /// Where on screen it shows its content: what the window shows of the
    /// page at once.
    pub viewport: egui::Rect,
}

/// [`scroll`], scrolled down `offset` points, with no scroll bar, and where
/// its content lies: what a camera needs to draw a whole page as the
/// window lays it out, one viewport at a time, each drawn scrolled down
/// one viewport further.
pub fn scroll_to<R>(
    ui: &mut Ui,
    id_salt: impl AsIdSalt,
    offset: f32,
    add: impl FnOnce(&mut Ui) -> R,
) -> (R, Scrolled) {
    let id = ui.make_persistent_id(id_salt);
    let (mut add, mut drawn) = (Some(add), None);
    let scrolled = show(ui, id, Some(offset), &mut |ui| {
        drawn = add.take().map(|add| add(ui));
    });
    (
        drawn.expect("a scroll area draws its content once"),
        scrolled,
    )
}

/// The page `id` [`scroll`] draws, scrolled down `offset` points with no
/// scroll bar when there is one, and where its content lies. Not generic,
/// so one copy of it serves every page.
fn show(ui: &mut Ui, id: Id, offset: Option<f32>, add: &mut dyn FnMut(&mut Ui)) -> Scrolled {
    let wide_id = id.with("pipeui-page-wide");
    let wide = is_wide(ui, wide_id);
    let area = match wide {
        true => ScrollArea::both(),
        false => ScrollArea::vertical(),
    };
    // Scrolled to for a camera, the page has no bar and no fade at its
    // edges, so its windows join seamlessly; what it holds keeps both.
    let fade = ui.spacing().scroll.fade;
    let area = match offset {
        Some(offset) => {
            ui.spacing_mut().scroll.fade.strength = 0.0;
            area.vertical_scroll_offset(offset)
                .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
        }
        None => area,
    };
    let viewport = ui.available_height();
    let shown = area.id_salt(id).auto_shrink([false, false]).show(ui, |ui| {
        ui.spacing_mut().scroll.fade = fade;
        note_viewport(ui, viewport);
        add(ui)
    });
    ui.spacing_mut().scroll.fade = fade;
    let over = shown.content_size.x - shown.inner_rect.width();
    let now = sideways(wide, over);
    if now != wide {
        ui.data_mut(|data| data.insert_temp(wide_id, now));
        ui.ctx().request_repaint();
    }
    Scrolled {
        content_height: shown.content_size.y,
        viewport: shown.inner_rect,
    }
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
