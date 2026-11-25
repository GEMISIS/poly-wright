//! Removing an agent the user saved into Leviath from PolyWright, so no
//! project lists it any more: only from a gesture on that installed
//! agent's page.
//!
//! A removal is offered only for what the user saved from PolyWright
//! ([`polywright_core::saved_agents::SavedAgent`]), pinned to the revision
//! the user saw, and recorded as the user's decision. Nothing saves an
//! agent into Leviath any more: an agent saved in the old format no longer
//! runs, and a hookup of a block runs its block, which Leviath has
//! already.

use polywright_backend::BackendError;
use polywright_core::agent_page::AgentPageEvent;
use polywright_core::decision::{DecisionCategory, DecisionStatus, Door, Impact};
use polywright_core::worker::Event;

use crate::service::Service;
use crate::specialists::user_decision;

/// Why an agent PolyWright didn't save can't be removed here.
pub(crate) const NOT_SAVED: &str =
    "PolyWright removes only the agents you saved from it. This one was installed another way.";

impl Service {
    /// Uninstall: remove the blueprint `name`, at the revision `digest`,
    /// asked from the page of `agent`; then tell that page that it is
    /// gone, or why not.
    pub(crate) fn uninstall_agent(&self, agent: &str, name: &str, digest: &str) {
        let agent = agent.to_string();
        let event = match self.remove_saved(name, digest) {
            Ok(()) => {
                self.emit(Event::Agents(self.agent_summaries()));
                AgentPageEvent::Removed { agent }
            }
            Err(problem) => AgentPageEvent::Refused {
                agent,
                problems: vec![problem],
            },
        };
        self.emit(Event::AgentPage(event));
    }

    /// Remove `name` at `digest`, which the user saved. One Leviath no
    /// longer has is gone already.
    fn remove_saved(&self, name: &str, digest: &str) -> Result<(), String> {
        if !self.still_saved(name, digest) {
            return Err(NOT_SAVED.to_string());
        }
        let removed = self.runtime.block_on(
            self.backend
                .remove_blueprint(name.to_string(), digest.to_string()),
        );
        self.forget_leviath();
        match removed {
            Ok(()) | Err(BackendError::NotFound(_)) => {}
            Err(error) => {
                return Err(format!(
                    "Leviath couldn't remove “{name}” ({error}). It may have changed since you \
                     looked: try again."
                ));
            }
        }
        self.record_in_settings(&format!("that you removed {name}"), &mut |settings| {
            settings.saved_agents.remove(name);
        });
        let record = user_decision(
            None,
            format!("Removed the agent \"{name}\" from Leviath"),
            "Remove it from every project".to_string(),
            (Door::TwoWay, DecisionCategory::Code, Impact::Low),
            DecisionStatus::Accepted,
            None,
        );
        self.record_decision(&mut self.state(), record);
        Ok(())
    }

    /// Whether PolyWright saved the revision `digest` installed as `name`.
    /// A record of another revision is stale (something else was
    /// installed there since), and is dropped now the user acts on it.
    fn still_saved(&self, name: &str, digest: &str) -> bool {
        let Some(saved) = self.user_settings().saved_agents.get(name).cloned() else {
            return false;
        };
        if saved.digest == digest {
            return true;
        }
        self.record_in_settings(&format!("that {name} changed"), &mut |settings| {
            settings.saved_agents.remove(name);
        });
        false
    }
}
