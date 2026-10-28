//! Whether each agent can run now, for its status badge and its buttons:
//! the same check a press does before it starts one (the task runner is
//! reachable; a project agent's media stages have a model the user set
//! up), worked out on the worker and kept per agent, so resolving a panel
//! never waits on it. It is worked out when the project opens, when the
//! agents or the models change (an agent saved, a model connected), and
//! when the user asks again (Check again beside a button, or a press of
//! one); what changed goes to the views with the rest of the model
//! ([`polywright_core::worker::ModelSnapshot::unavailable`]). Checking
//! never starts anything: a press does that.

use std::collections::BTreeMap;
use std::sync::Mutex;

use polywright_backend::BackendStatus;
use polywright_core::capability::CapabilityStatus;
use polywright_core::capability::resolve::StageNeed;
use polywright_core::specialist::ProjectSpecialist;
use polywright_core::worker::Event;

use super::lock;
use crate::designing::Ready;
use crate::service::Service;

/// Which agents can't run, by id, with why.
#[derive(Debug, Default)]
pub(crate) struct Availability {
    /// The agents that can't run now, as last checked.
    blocked: Mutex<BTreeMap<String, String>>,
    /// Held while a check runs, so two never interleave their writes.
    checking: Mutex<()>,
}

impl Availability {
    /// The agents that can't run now, by id, with why.
    pub(crate) fn blocked(&self) -> BTreeMap<String, String> {
        lock(&self.blocked).clone()
    }
}

/// Why a stage waiting on a model can't run: what it needs, and what
/// could give it.
fn waiting(need: &StageNeed, status: &CapabilityStatus) -> String {
    let wanted = match need.writes.is_empty() {
        true => &need.reads,
        false => &need.writes,
    };
    let could = match status {
        CapabilityStatus::NeedsProvider { offer } => {
            format!("{} has one once you connect it", offer.provider.name)
        }
        _ => "nothing PolyWright knows of can yet".to_owned(),
    };
    format!(
        "no model you set up handles {} for its {} stage; {could}",
        wanted.join(", "),
        need.stage
    )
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

    /// Why the project agent `specialist` can't run now; `None` when it
    /// can.
    fn cannot_run(&self, specialist: &ProjectSpecialist) -> Option<String> {
        match self.ready(specialist) {
            Ok(Ready::Run(_)) => None,
            Ok(Ready::Hold(held)) => Some(waiting(&held.0, &held.1)),
            Err(why) => Some(why),
        }
    }

    /// Check again whether the agents `only` names (every agent, for
    /// `None`) can run, keep what was found, and tell the views when it
    /// changed. Nothing is started.
    pub(crate) fn check_agents(&self, only: Option<&[String]>) {
        let _checking = lock(&self.panels.availability.checking);
        let wanted = |id: &str| only.is_none_or(|only| only.iter().any(|one| one == id));
        let problem = self.known_problem();
        let mut found = BTreeMap::new();
        let agents = self.button_agents();
        for id in agents.iter().filter(|id| wanted(id)) {
            let why = match &problem {
                Some(problem) => Some(problem.clone()),
                None => self
                    .project_specialist(id)
                    .and_then(|specialist| self.cannot_run(&specialist)),
            };
            if let Some(why) = why {
                found.insert(id.clone(), why);
            }
        }
        let changed = {
            let mut blocked = lock(&self.panels.availability.blocked);
            let before = blocked.clone();
            blocked.retain(|id, _| !wanted(id) && agents.contains(id));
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
