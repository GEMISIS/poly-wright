//! The nav: the project's own panels, then its tools, then Settings.
//!
//! "NORTHSTAR PANELS" (the project's name), Project start, the generated
//! panels in workspace
//! order and "New panel"; then a quieter group with Changes and Decisions.
//! Settings is not here: it is a dialog the menu bar opens. The nav is
//! resizable, and its width is remembered.

use eframe::egui::{self, Margin, Ui};
use polywright_core::TaskStatus;
use polywright_core::task::TaskDisposition;

use super::Ctx;
use crate::icons::Icon;
use crate::model::workspace::GeneratedView;
use crate::theme::{colors, shell, space};
use crate::views::Page;
use crate::widgets::{NavItem, NavState, nav_row, section_label};

/// What "New panel" puts in the composer.
pub(crate) const NEW_PANEL_PROMPT: &str = "Make a panel for ";

/// The nav state of a generated panel: proposed until kept, failed when it
/// cannot be drawn.
pub(crate) fn panel_state(view: &GeneratedView) -> NavState {
    if view.drawn.is_err() {
        NavState::Failed
    } else if !view.spec.accepted {
        NavState::Proposed
    } else {
        NavState::Idle
    }
}

/// How many tasks' changes wait for review.
pub(crate) fn waiting_for_review(ctx: &Ctx<'_>) -> usize {
    ctx.model
        .tasks
        .records
        .iter()
        .filter(|record| {
            record.disposition == TaskDisposition::Pending && record.status == TaskStatus::Succeeded
        })
        .count()
}

/// Draw the nav.
pub(crate) fn show(ui: &mut Ui, ctx: &mut Ctx<'_>) {
    let p = colors(ui);
    let frame = egui::Frame::NONE
        .fill(p.sidebar)
        .inner_margin(Margin::symmetric(space::S12 as i8, space::S16 as i8));
    let response = egui::Panel::left("polywright-nav")
        .frame(frame)
        .resizable(true)
        .default_size(ctx.prefs.nav_width)
        .size_range(shell::NAV_MIN..=shell::NAV_MAX)
        .show(ui, |ui| contents(ui, ctx));
    ctx.prefs.nav_width = response.response.rect.width().round();
}

fn contents(ui: &mut Ui, ctx: &mut Ctx<'_>) {
    ui.spacing_mut().item_spacing.y = 2.0;
    let label = format!("{} panels", ctx.project.name);
    egui::ScrollArea::vertical()
        .id_salt("polywright-nav-list")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.add_space(space::S4);
            section_label(ui, &label);
            ui.add_space(space::S4);
            page_row(ui, ctx, Page::ProjectStart, Icon::Home, None);
            let current = ctx.ui_state.page.clone();
            for view in &ctx.model.workspace.views {
                let page = Page::Panel(view.spec.id.clone());
                let item = NavItem {
                    label: &view.spec.title,
                    selected: current == page,
                    state: panel_state(view),
                    icon: Some(Icon::Panel),
                    ..NavItem::default()
                };
                if nav_row(ui, item).clicked() {
                    ctx.ui_state.page = page;
                }
            }
            let new_panel = NavItem {
                label: "New panel",
                icon: Some(Icon::Plus),
                subtle: true,
                ..NavItem::default()
            };
            if nav_row(ui, new_panel).clicked() {
                ctx.ui_state.ask_agent(Some(NEW_PANEL_PROMPT));
            }
            ui.add_space(space::S16);
            section_label(ui, "Project");
            ui.add_space(space::S4);
            let waiting = waiting_for_review(ctx);
            let waiting = (waiting > 0).then(|| waiting.to_string());
            page_row(ui, ctx, Page::Changes, Icon::Diff, waiting.as_deref());
            let decisions = ctx.model.ledger.records.len();
            let decisions = (decisions > 0).then(|| decisions.to_string());
            page_row(ui, ctx, Page::Decisions, Icon::Book, decisions.as_deref());
        });
}

/// A row for a built-in page.
fn page_row(ui: &mut Ui, ctx: &mut Ctx<'_>, page: Page, icon: Icon, badge: Option<&str>) {
    let item = NavItem {
        label: page.label(),
        badge,
        selected: ctx.ui_state.page == page,
        icon: Some(icon),
        ..NavItem::default()
    };
    if nav_row(ui, item).clicked() {
        ctx.ui_state.page = page;
    }
}
