//! A toast: a brief word floating above the bottom of the window, such as
//! "Setup continues. We'll let you know when it's ready." It takes no
//! clicks and goes away on its own; the shell decides how long it stays and
//! fades it in and out.
//!
//! ```ignore
//! toast(ui.ctx(), "Setup continues. We'll let you know when it's ready.", 1.0);
//! ```

use eframe::egui::{self, Align2, Context, Frame, Id, Margin, Order, Rect, Sense, Ui, Vec2, vec2};

use crate::icons::{self, Icon};
use crate::theme::{Text, colors, radius, space};

/// How wide a toast may grow, in points.
pub const TOAST_WIDTH: f32 = 420.0;

/// Show `text` as the window's toast, at `opacity` (0 to 1), over
/// everything else.
pub fn toast(ctx: &Context, text: &str, opacity: f32) {
    egui::Area::new(Id::unique("polywright-toast"))
        .anchor(Align2::CENTER_BOTTOM, vec2(0.0, -space::S32))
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
