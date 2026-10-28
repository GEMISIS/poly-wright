//! What a project window does for its web views (contract §16.8): it gives
//! them the project before they draw, and forgets the views of panels that
//! are gone.

use eframe::egui::Context;

use super::{Ctx, ProjectScreen};
use crate::web;

/// Before the window draws: give the web views the project.
pub(crate) fn before(egui: &Context, screen: &ProjectScreen) {
    web::project(egui, &screen.project.root);
}

/// After the window drew: forget the views of panels that are gone.
pub(crate) fn after(egui: &Context, ctx: &mut Ctx<'_>) {
    let panels = &ctx.model.panels;
    if !ctx.model.workspace.loading {
        let keep = |panel: &str| panels.get(panel).is_some();
        web::retain_panels(egui, &keep);
    }
}
