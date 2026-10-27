//! What a project agent's page offers besides Edit, in its "…" menu: put
//! it back as PolyWright designed it, after a confirmation, or ask the
//! agent creator, through the Project Agent, to design it again.

use eframe::egui::{Id, Ui};
use polywright_core::agent_page::AgentPage;
use polywright_core::agent_versions::{AgentChange, designed};

use crate::widgets::{Confirm, confirm_popover, menu_item, more_menu};

/// What Reset says in the menu.
pub(crate) const RESET: &str = "Reset to PolyWright's design…";

/// What Redesign says in the menu.
pub(crate) const REDESIGN: &str = "Redesign with the agent creator…";

/// What Reset's confirmation says happens.
pub(crate) const RESET_NOTE: &str = "Your changes stay among its versions, so you can undo this.";

/// What the user asked of the menu.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Action {
    /// Go back to the version PolyWright designed, by its number.
    Reset(u64),
    /// Ask the agent creator to design it again.
    Redesign,
}

/// What screen readers call the agent `name`'s menu.
pub(crate) fn menu_name(name: &str) -> String {
    format!("{name} actions")
}

/// The version Reset goes back to: the newest PolyWright designed, unless
/// the agent is that version now.
pub(crate) fn reset_to(page: &AgentPage) -> Option<u64> {
    let version = designed(&page.versions)?;
    let now = page.versions.first().map(|newest| newest.by);
    (now != Some(AgentChange::Designed)).then_some(version.seq)
}

/// The "…" menu of `page`'s agent, enabled unless a change is on its way,
/// and Reset's confirmation. Returns what was asked.
pub(crate) fn menu(ui: &mut Ui, page: &AgentPage, enabled: bool) -> Option<Action> {
    let agent = &page.specialist;
    let key = Id::unique(("polywright-agent-reset", &agent.id));
    let reset = reset_to(page);
    let mut asked = None;
    let menu = ui
        .add_enabled_ui(enabled, |ui| {
            more_menu(ui, &menu_name(&agent.name), |ui| {
                let can_reset = ui
                    .add_enabled_ui(reset.is_some(), |ui| menu_item(ui, None, RESET, false))
                    .inner;
                if can_reset.clicked() {
                    ui.data_mut(|data| data.insert_temp(key, true));
                }
                if menu_item(ui, None, REDESIGN, false).clicked() {
                    asked = Some(Action::Redesign);
                }
            })
        })
        .inner;
    let mut open = ui.data(|data| data.get_temp::<bool>(key)).unwrap_or(false);
    if open {
        let title = format!("Reset {} to PolyWright's design?", agent.name);
        let confirm = Confirm {
            title: &title,
            body: RESET_NOTE,
            confirm: "Reset",
            destructive: false,
        };
        if confirm_popover(&menu, &mut open, confirm) == Some(true) {
            asked = reset.map(Action::Reset);
        }
        ui.data_mut(|data| data.insert_temp(key, open));
    }
    asked
}
