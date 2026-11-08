//! What setting a project up made, said once it is over
//! ([`Event::CreationFinished`](polywright_core::worker::Event::CreationFinished)):
//! its agents (and those that couldn't be set up), its panels, and the
//! model requests still open. `polywright chat` prints it under how each
//! step ended, so the end of setting up says what there is, not only that
//! it is over. A new project starts blank, so no items are listed: its
//! guided first step makes the first ones, with the user's approval.

use polywright_core::panel;

use crate::service::Service;
use crate::specialists::describe_needs;

impl Service {
    /// A line for each thing setting up made: its agents, its panels, and
    /// the requests still open.
    pub(crate) fn setup_made(&self) -> Vec<String> {
        let mut lines = Vec::new();
        let agents: Vec<String> = self
            .project_specialists()
            .into_iter()
            .map(|agent| agent.name)
            .collect();
        lines.push(listed("Agents", &agents, ", "));
        let failed: Vec<String> = self
            .state()
            .failed_agents
            .values()
            .map(|(name, why)| format!("{name} ({why})"))
            .collect();
        if !failed.is_empty() {
            lines.push(listed("Agents not set up", &failed, "; "));
        }
        let panels: Vec<String> = panel::read_panels(&self.project.root)
            .into_iter()
            .filter_map(|(_, panel)| panel.ok().map(|panel| panel.title))
            .collect();
        lines.push(listed("Panels", &panels, ", "));
        let open: Vec<String> = self
            .state()
            .capabilities
            .values()
            .map(|request| {
                let needs = describe_needs(&request.needs);
                format!("{} needs a model that can {needs}", request.for_what)
            })
            .collect();
        lines.push(listed("Open requests", &open, "; "));
        lines
    }
}

/// `names` after `what`, or that there are none.
fn listed(what: &str, names: &[String], between: &str) -> String {
    match names.is_empty() {
        true => format!("{what}: none"),
        false => format!("{what}: {}", names.join(between)),
    }
}
