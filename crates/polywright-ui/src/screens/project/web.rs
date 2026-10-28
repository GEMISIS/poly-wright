//! What a project window does for its web views (contract §16.8): it gives
//! them the project and the user's network decisions before they draw,
//! keeps the decisions they collect, and forgets the views of panels that
//! are gone.

use eframe::egui::Context;

use super::{Ctx, ProjectScreen};
use crate::prefs::Prefs;
use crate::web;

/// Before the window draws: give the web views the project and its
/// network decisions.
pub(crate) fn before(egui: &Context, screen: &ProjectScreen, prefs: &mut Prefs) {
    let root = &screen.project.root;
    let origins = prefs
        .project(&root.display().to_string())
        .web_origins
        .clone();
    web::project(egui, root, origins);
}

/// After the window drew: keep the decisions made, and forget the views of
/// panels that are gone.
pub(crate) fn after(egui: &Context, ctx: &mut Ctx<'_>) {
    let decided = web::state(egui, |web| std::mem::take(&mut web.decided));
    let key = ctx.project_key();
    for (panel, origin, allow) in decided {
        ctx.prefs
            .project(&key)
            .web_origins
            .entry(panel)
            .or_default()
            .insert(origin, allow);
    }
    let panels = &ctx.model.panels;
    if !ctx.model.workspace.loading {
        let keep = |panel: &str| panels.get(panel).is_some();
        web::retain_panels(egui, &keep);
    }
}
