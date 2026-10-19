//! The start-up check's sheet: on a launch after first-run setup, when
//! something PolyWright needs is missing, a sheet over the window asks for
//! just that, with the same cards as "Get connected". It stays until each
//! item is taken care of, so the window behind is ready when the user goes
//! on; the task runner can always be set aside.

use eframe::egui::{self, Align, Id, Layout, Margin, Ui};

use super::Needs;
use super::connect::{self, ConnectCtx};
use crate::icons;
use crate::theme::{Text, colors, radius, space};
use crate::widgets::{Button, Size};

/// The sheet's width, in points.
pub(crate) const WIDTH: f32 = 560.0;

/// What the sheet's button says.
pub(crate) const CONTINUE: &str = "Continue";

/// The sheet's title.
pub(crate) const TITLE: &str = "Finish setting up";

/// The line under the title, for what is missing.
pub(crate) fn subtitle(needs: Needs) -> &'static str {
    match (needs.key, needs.runner) {
        (true, true) => "PolyWright needs two things before you start.",
        (true, false) => "Connect a model so the Project Agent can talk with you.",
        (false, _) => "Specialists need the task runner to make changes in your projects.",
    }
}

/// Show the sheet for `needs`. Returns whether the user went on.
pub(crate) fn show(ui: &Ui, needs: Needs, ctx: &mut ConnectCtx<'_>) -> bool {
    let p = colors(ui);
    let frame = egui::Frame::NONE
        .fill(p.overlay)
        .stroke(egui::Stroke::new(1.0, p.border))
        .corner_radius(radius::DIALOG)
        .shadow(ui.visuals().window_shadow)
        .inner_margin(Margin::same(space::S32 as i8));
    // Escape and a click outside do nothing: the sheet closes only once
    // what it asks for is done.
    let mut done = false;
    egui::Modal::new(Id::unique("polywright-setup-sheet"))
        .frame(frame)
        .backdrop_color(p.scrim)
        .show(ui.ctx(), |ui| {
            done = contents(ui, needs, ctx);
        });
    done
}

/// The sheet's contents.
fn contents(ui: &mut Ui, needs: Needs, ctx: &mut ConnectCtx<'_>) -> bool {
    let p = colors(ui);
    ui.set_width(WIDTH - 2.0 * space::S32);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = space::S12;
        icons::logo(ui, 36.0);
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = space::S2;
            ui.label(Text::Title.color(TITLE, p.text));
            ui.label(Text::Callout.color(subtitle(needs), p.text_secondary));
        });
    });
    ui.add_space(space::S24);
    if needs.key {
        connect::model_card(ui, ctx);
        ui.add_space(space::S12);
    }
    if needs.runner {
        connect::runner_card(ui, ctx);
        ui.add_space(space::S12);
    }
    let key_ready = !needs.key || ctx.state.key_ready(ctx.setup);
    let runner_ready = !needs.runner || connect::runner_ready(ctx.setup, ctx.prefs);
    let ready = key_ready && runner_ready;
    ui.add_space(space::S12);
    let mut done = false;
    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
        let button = Button::primary(CONTINUE)
            .size(Size::Large)
            .enabled(ready)
            .min_width(140.0)
            .show(ui);
        done = button.clicked();
    });
    done
}
