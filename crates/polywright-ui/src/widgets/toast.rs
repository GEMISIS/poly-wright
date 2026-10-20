//! A toast: a brief word floating above the bottom of the window, such as
//! "Setup continues. We'll let you know when it's ready." It takes no
//! clicks and goes away on its own; the shell decides how long it stays and
//! fades it in and out.
//!
//! A web view draws above everything egui draws, so a toast never sits
//! over one: it moves to the nearest clear place instead ([`toast`]'s
//! `avoid`), and never makes the view move.
//!
//! ```ignore
//! toast(ui.ctx(), "Setup continues. We'll let you know when it's ready.", 1.0, &[]);
//! ```

use eframe::egui::{
    self, Align2, Context, Frame, Id, Margin, Order, Pos2, Rect, Sense, Ui, Vec2, vec2,
};

use crate::icons::{self, Icon};
use crate::theme::{Text, colors, radius, space};

/// How wide a toast may grow, in points.
pub const TOAST_WIDTH: f32 = 420.0;

/// How tall a toast is taken to be before it was first drawn, in points.
const TOAST_HEIGHT: f32 = 44.0;

/// The toast's area.
pub(crate) fn id() -> Id {
    Id::unique("polywright-toast")
}

/// Show `text` as the window's toast, at `opacity` (0 to 1), over
/// everything else, keeping clear of every rectangle in `avoid` (the web
/// views showing).
pub fn toast(ctx: &Context, text: &str, opacity: f32, avoid: &[Rect]) {
    let size = ctx
        .memory(|memory| memory.area_rect(id()))
        .map_or(vec2(TOAST_WIDTH, TOAST_HEIGHT), |rect| rect.size());
    let screen = ctx.content_rect();
    let bottom = Pos2::new(screen.center().x, screen.bottom() - space::S32);
    let wanted = Align2::CENTER_BOTTOM.anchor_size(bottom, size);
    let at = crate::web::clear_of(wanted, avoid, screen);
    egui::Area::new(id())
        .fixed_pos(at.min)
        .order(Order::Tooltip)
        .interactable(false)
        .show(ctx, |ui| bubble(ui, text, opacity));
}

fn bubble(ui: &mut Ui, text: &str, opacity: f32) {
    let p = colors(ui);
    ui.multiply_opacity(opacity.clamp(0.0, 1.0));
    Frame::NONE
        .fill(p.overlay)
        .stroke(egui::Stroke::new(1.0, p.border))
        .corner_radius(radius::DIALOG)
        .shadow(ui.visuals().popup_shadow)
        .inner_margin(Margin::symmetric(space::S16 as i8, space::S12 as i8))
        .show(ui, |ui| {
            ui.set_max_width(TOAST_WIDTH);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = space::S8;
                let (tile, _) = ui.allocate_exact_size(Vec2::splat(18.0), Sense::hover());
                let mark = Rect::from_center_size(tile.center(), Vec2::splat(14.0));
                icons::paint(ui.painter(), mark, Icon::Check, p.success);
                ui.add(egui::Label::new(Text::Callout.color(text, p.text)).wrap());
            });
        });
}
