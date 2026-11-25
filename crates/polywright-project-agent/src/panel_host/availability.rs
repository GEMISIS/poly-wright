//! Whether each agent can run now, for its status badge and its buttons:
//! the same check a press does before it starts one (the task runner is
//! reachable; an agent saved in the old format never runs), worked out on
//! the worker and kept per agent, so resolving a panel never waits on it.
//! It is worked out when the project opens, when the
//! agents or the models change (an agent saved, a model connected), and
//! when the user asks again (Check again beside a button, or a press of
//! one); what changed goes to the views with the rest of the model
//! ([`polywright_core::worker::ModelSnapshot::unavailable`]). Checking
//! never starts anything: a press does that.
//!
//! Each `command` item is kept the same way, by its key (`command/<id>`,
//! which no agent id is): whether the program it names is there
//! ([`super::runner::unavailable`]), for its run buttons. It is looked at
//! when the project opens, when the command items change, on Check again
//! or a press, and when a run ends: a build's run makes the program
//! another command runs, so its button comes on without asking again.

use std::collections::BTreeMap;
use std::sync::Mutex;

use polywright_backend::BackendStatus;
use polywright_core::command::CommandCategory;
use polywright_core::worker::Event;

use super::lock;
use crate::service::Service;

/// Which agents (by id) and commands (by key) can't run, with why.
#[derive(Debug, Default)]
pub(crate) struct Availability {
    /// The agents and commands that can't run now, as last checked.
    blocked: Mutex<BTreeMap<String, String>>,
    /// Held while a check runs, so two never interleave their writes.
    checking: Mutex<()>,
}

impl Availability {
    /// The agents (by id) and commands (by key) that can't run now, with
    /// why.
    pub(crate) fn blocked(&self) -> BTreeMap<String, String> {
        lock(&self.blocked).clone()
    }
}

/// Whether `event` may change what the agents can run on: the agents, a
/// model connected, or the task runner looked at.
pub(crate) fn changes_availability(event: &Event) -> bool {
    matches!(
        event,
        Event::Agents(_) | Event::CapabilityResolved { .. } | Event::Setup(_)
    )
}

impl Service {
    /// Why no agent can run, as the task runner was last found (a check
    /// never probes it: what probes it says so with [`Event::Setup`]);
    /// `None` while it was never looked at.
    fn known_problem(&self) -> Option<String> {
        if !self.store.exists() {
            return Some(crate::calls::NO_STATE.to_owned());
        }
        let status = lock(&self.backend_status).clone();
        match status {
            BackendStatus::Unknown => None,
            known => crate::tasks::backend_problem(&known),
        }
    }

    /// Check again whether the agents and commands `only` names (by id
    /// and by key; every one, for `None`) can run, keep what was found,
    /// and tell the views when it changed. Nothing is started.
    pub(crate) fn check_agents(&self, only: Option<&[String]>) {
        let _checking = lock(&self.panels.availability.checking);
        let wanted = |id: &str| only.is_none_or(|only| only.iter().any(|one| one == id));
        let problem = self.known_problem();
        let mut found = BTreeMap::new();
        let agents = self.button_agents();
        for id in agents.iter().filter(|id| wanted(id)) {
            // One saved in the old format never runs, and says what to do.
            let why = self.old_agent_problem(id).or_else(|| problem.clone());
            if let Some(why) = why {
                found.insert(id.clone(), why);
            }
        }
        let commands = self.command_items();
        let root = &self.project.root;
        // Another command that builds the project, by its title: what may
        // make a program that isn't there yet.
        let build = |key: &str| {
            commands
                .iter()
                .find(|(other, spec)| {
                    other != key && matches!(spec.category, CommandCategory::Make)
                })
                .map(|(_, spec)| spec.label())
        };
        for (key, spec) in commands.iter().filter(|(key, _)| wanted(key)) {
            if let Some(why) = super::runner::unavailable(root, &self.surroundings.apps, spec) {
                found.insert(key.clone(), super::runner::with_build(why, build(key)));
            }
        }
        let known = |id: &str| {
            agents.iter().any(|agent| agent == id) || commands.iter().any(|(key, _)| key == id)
        };
        let changed = {
            let mut blocked = lock(&self.panels.availability.blocked);
            let before = blocked.clone();
            blocked.retain(|id, _| !wanted(id) && known(id));
            blocked.extend(found);
            *blocked != before
        };
        if changed {
            self.emit_model();
        }
    }
}

#[cfg(test)]
mod tests;
