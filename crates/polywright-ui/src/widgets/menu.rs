//! Menus and confirmations.
//!
//! ```ignore
//! more_menu(ui, "Roadmap actions", |ui| {
//!     if menu_item(ui, None, "Rename…", false).clicked() { .. }
//!     if menu_item(ui, None, "Remove panel", true).clicked() { .. }
//! });
//! context_menu(&row, |ui| { menu_item(ui, None, "Move up", false); });
//! let confirm = Confirm { title: "Discard these changes?", body: "…", confirm: "Discard", destructive: true };
//! // `confirm_popover_end` lines it up with a control's right edge instead,
//! // and `confirm_popover_keep` also names its way out, such as "Keep going".
//! match confirm_popover(&discard_button, &mut ui_state.confirming, confirm) {
//!     Some(true) => { /* do it */ }
//!     Some(false) | None => {}
//! }
//! ```

use eframe::egui::{
    Align, Context, Id, Layout, Popup, PopupCloseBehavior, Pos2, Rect, RectAlign, Response, Ui,
    Vec2, vec2,
};

use super::Size;
use super::button::{Button, IconButton};
use crate::icons::Icon;
use crate::theme::{Text, colors, space};

/// A "…" button that opens a menu of `add`'s items. `name` says whose
/// actions they are, such as `Roadmap actions`.
pub fn more_menu(ui: &mut Ui, name: &str, add: impl FnOnce(&mut Ui)) -> Response {
    let response = IconButton::new(Icon::More, name).show(ui);
    inside_bounds(Popup::menu(&response), RectAlign::BOTTOM_START, 200.0).show(|ui| {
        ui.set_min_width(200.0);
        add(ui);
    });
    response
}

/// `button`, which opens a menu of `options` to pick one, such as "Add a
/// model". Returns the option picked this frame, by its place.
pub fn pick_menu(ui: &mut Ui, button: Button, options: &[String]) -> Option<usize> {
    let response = button.show(ui);
    let mut picked = None;
    let width = response.rect.width().max(200.0);
    inside_bounds(Popup::menu(&response), RectAlign::BOTTOM_START, width).show(|ui| {
        ui.set_min_width(width);
        for (at, option) in options.iter().enumerate() {
            if super::menu_item(ui, None, option, false).clicked() {
                picked = Some(at);
            }
        }
    });
    picked
}

/// The menu a right click on `response` opens, with `add`'s items.
pub fn context_menu(response: &Response, add: impl FnOnce(&mut Ui)) {
    response.context_menu(|ui| {
        ui.set_min_width(200.0);
        add(ui);
    });
}

/// What a [`confirm_popover`] asks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Confirm<'a> {
    /// The question, such as "Discard these changes?".
    pub title: &'a str,
    /// What happens, in plain words.
    pub body: &'a str,
    /// The confirming button's label, such as "Discard".
    pub confirm: &'a str,
    /// Whether confirming destroys something, which colors it as danger.
    pub destructive: bool,
}

/// A popover under `anchor`, open while `open` is set, asking the user to
/// confirm a one-way door or a destructive step. Returns `Some(true)` the
/// frame they confirm and `Some(false)` the frame they cancel; either closes
/// it, as does a click outside or Escape.
pub fn confirm_popover(anchor: &Response, open: &mut bool, confirm: Confirm<'_>) -> Option<bool> {
    popover(anchor, open, confirm, None, CANCEL)
}

/// [`confirm_popover`] lined up with `anchor`'s right edge rather than its
/// left, for a control at the right of a row, such as a switch.
pub fn confirm_popover_end(
    anchor: &Response,
    open: &mut bool,
    confirm: Confirm<'_>,
) -> Option<bool> {
    popover(anchor, open, confirm, Some(RectAlign::BOTTOM_END), CANCEL)
}

/// [`confirm_popover_end`] whose way out says `keep` rather than Cancel,
/// where Cancel would read as the thing being confirmed, such as "Keep
/// going" for a confirmation to stop.
pub fn confirm_popover_keep(
    anchor: &Response,
    open: &mut bool,
    confirm: Confirm<'_>,
    keep: &str,
) -> Option<bool> {
    popover(anchor, open, confirm, Some(RectAlign::BOTTOM_END), keep)
}

/// [`confirm_popover`] whose way out says `keep` rather than Cancel, lined
/// up with `anchor`'s left edge, for a control at the left, such as Back.
pub fn confirm_popover_keep_start(
    anchor: &Response,
    open: &mut bool,
    confirm: Confirm<'_>,
    keep: &str,
) -> Option<bool> {
    popover(anchor, open, confirm, None, keep)
}

/// How wide a confirmation popover is.
const POPOVER_WIDTH: f32 = 320.0;

/// Where popups must stay while a dialog is open, in the context's
/// temporary data.
const BOUNDS: &str = "polywright-popup-bounds";

/// The key the bounds are kept under.
fn bounds_id() -> Id {
    Id::unique(BOUNDS)
}

/// Keep popups inside `bounds` (a dialog's rectangle, so a popover never
/// spills out of its sheet), or back to the whole window with `None`.
pub(crate) fn set_popup_bounds(ctx: &Context, bounds: Option<Rect>) {
    ctx.data_mut(|data| {
        if let Some(bounds) = bounds {
            data.insert_temp(bounds_id(), bounds);
        } else {
            data.remove::<Rect>(bounds_id());
        }
    });
}

/// `popup`, kept inside the dialog's bounds: on the side `preferred` says,
/// slid back in when it overhangs a little, or on whichever side fits when
/// that would cover the control it belongs to.
fn inside_bounds(popup: Popup<'_>, preferred: RectAlign, width: f32) -> Popup<'_> {
    let ctx = popup.ctx().clone();
    let Some(bounds) = ctx.data(|data| data.get_temp::<Rect>(bounds_id())) else {
        return popup;
    };
    let anchor = popup.get_anchor_rect().unwrap_or(Rect::NOTHING);
    let size = popup.get_expected_size().unwrap_or(vec2(width, 0.0));
    let corner = place(preferred, bounds, anchor, size);
    popup
        .anchor(Rect::from_min_size(corner, Vec2::ZERO))
        .align(RectAlign::BOTTOM_START)
        .align_alternatives(&[])
}

/// How far a popup may slide to get back inside the bounds before another
/// side is tried.
const SLIDE: f32 = 48.0;

/// Where the top left corner of a popup of `size` goes around `anchor` so it
/// stays inside `bounds` without covering `anchor`: on the `preferred` side,
/// slid up to [`SLIDE`] points; otherwise on the first side where that works
/// (any, at last); otherwise squeezed into the bounds on the preferred side.
pub(crate) fn place(preferred: RectAlign, bounds: Rect, anchor: Rect, size: Vec2) -> Pos2 {
    let slid = |align: RectAlign| {
        let rect = align.align_rect(&anchor, size, 0.0);
        // Pulled in from the far edges first, then from the near ones, so
        // a popup too big for the bounds keeps its top left corner in.
        let dx = (bounds.right() - rect.right()).min(0.0);
        let dx = dx + (bounds.left() - (rect.left() + dx)).max(0.0);
        let dy = (bounds.bottom() - rect.bottom()).min(0.0);
        let dy = dy + (bounds.top() - (rect.top() + dy)).max(0.0);
        (rect.translate(vec2(dx, dy)), vec2(dx, dy))
    };
    let candidates = std::iter::once(preferred)
        .chain(preferred.symmetries())
        .chain(RectAlign::MENU_ALIGNS);
    for align in candidates {
        let (rect, shift) = slid(align);
        let near = shift.x.abs() <= SLIDE && shift.y.abs() <= SLIDE;
        if near && bounds.contains_rect(rect) && !rect.shrink(0.5).intersects(anchor) {
            return rect.min;
        }
    }
    slid(preferred).0.min
}

/// What a confirmation's way out says unless told otherwise.
const CANCEL: &str = "Cancel";

/// A confirmation popover, lined up as `align` says, or egui's way, whose
/// way out says `dismiss`.
fn popover(
    anchor: &Response,
    open: &mut bool,
    confirm: Confirm<'_>,
    align: Option<RectAlign>,
    dismiss: &str,
) -> Option<bool> {
    let mut answer = None;
    let mut popup = Popup::from_response(anchor).id(anchor.id.with("confirm"));
    if let Some(align) = align {
        popup = popup.align(align);
    }
    // The id comes first: the popup's last size is looked up under it.
    inside_bounds(
        popup,
        align.unwrap_or(RectAlign::BOTTOM_START),
        POPOVER_WIDTH,
    )
    .open_bool(open)
    .close_behavior(PopupCloseBehavior::CloseOnClickOutside)
    .width(POPOVER_WIDTH)
    .show(|ui| {
        let p = colors(ui);
        ui.add_space(space::S4);
        ui.label(Text::Headline.color(confirm.title, p.text));
        ui.add_space(space::S4);
        ui.add(
            eframe::egui::Label::new(Text::Callout.color(confirm.body, p.text_secondary)).wrap(),
        );
        ui.add_space(space::S12);
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let button = if confirm.destructive {
                Button::destructive(confirm.confirm)
            } else {
                Button::primary(confirm.confirm)
            };
            if button.size(Size::Small).show(ui).clicked() {
                answer = Some(true);
            }
            if Button::secondary(dismiss)
                .size(Size::Small)
                .show(ui)
                .clicked()
            {
                answer = Some(false);
            }
        });
    });
    if answer.is_some() {
        *open = false;
    }
    answer
}
