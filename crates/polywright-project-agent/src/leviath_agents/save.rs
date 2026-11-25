//! Saving a project agent into Leviath, so every project lists it, and
//! removing one the user saved: each only from a gesture on the agent's
//! page.
//!
//! A save installs the agent's graph after the repairs every launch
//! applies that don't depend on the project (region shapes, the inputs
//! PolyWright sends declared with their regions, media stages briefed, its
//! dialogue kept, its report holding a verdict, its models by bare name)
//! under the name the user chose, which is never one of PolyWright's own.
//! What a launch adds for one project (the project's items and the context
//! tools that reach them, routing by kind, models re-routed for a run) the
//! saved copy doesn't carry, and the page says so; an agent that can't run
//! without them (one that works on the project's items) is refused, as is
//! one whose output workflow a launch would refuse. Leviath refuses a name already installed, so
//! nothing is replaced silently: the page is told what holds the name
//! ([`AgentPageEvent::NameTaken`]) and asks whether to replace it (pinned
//! to the revision the user saw), keep it, or choose another name.
//!
//! A removal is offered only for what the user saved from PolyWright
//! ([`polywright_core::saved_agents::SavedAgent`]), pinned to the revision
//! the user saw. Each save, replacement and removal is recorded as the
//! user's decision.

use polywright_backend::BackendError;
use polywright_core::agent_page::AgentPageEvent;
use polywright_core::decision::{DecisionCategory, DecisionStatus, Door, Impact};
use polywright_core::worker::Event;

use crate::service::Service;
use crate::specialists::user_decision;

/// Why an agent PolyWright didn't save can't be removed here.
pub(crate) const NOT_SAVED: &str =
    "PolyWright removes only the agents you saved from it. This one was installed another way.";

/// What a page's request about Leviath came to.
pub(crate) enum Answer {
    /// Show the page as it is now.
    Page,
    /// The installed agent the page showed is gone.
    Removed,
    /// Why not, in plain words.
    Refused(String),
}

impl Service {
    /// Install: saving the project agent `agent` into Leviath, refused. An
    /// agent saved in the old format no longer runs, here or there, and its
    /// page offers to update or recreate it instead
    /// ([`Service::old_agent_problem`]); a hookup of a block runs its
    /// block, which Leviath has already.
    pub(crate) fn install_agent(&self, agent: &str) {
        let why = self.old_agent_problem(agent).unwrap_or_else(|| {
            format!("There's no agent called \"{agent}\" in this project any more.")
        });
        self.answer_leviath(agent, Answer::Refused(why));
    }

    /// Uninstall: remove the blueprint `name`, at the revision `digest`,
    /// asked from the page of `agent`; then tell that page.
    pub(crate) fn uninstall_agent(&self, agent: &str, name: &str, digest: &str) {
        let answer = self.remove_saved(agent, name, digest);
        self.answer_leviath(agent, answer);
    }

    /// Tell the page of `agent` what its request came to, and list the
    /// agents again when anything changed.
    fn answer_leviath(&self, agent: &str, answer: Answer) {
        let agent = agent.to_string();
        let event = match answer {
            Answer::Page => {
                self.emit(Event::Agents(self.agent_summaries()));
                return self.emit_page(&agent);
            }
            Answer::Removed => {
                self.emit(Event::Agents(self.agent_summaries()));
                AgentPageEvent::Removed { agent }
            }
            Answer::Refused(problem) => AgentPageEvent::Refused {
                agent,
                problems: vec![problem],
            },
        };
        self.emit(Event::AgentPage(event));
    }

    /// Remove `name` at `digest`, which the user saved, from `agent`'s
    /// page. One Leviath no longer has is gone already.
    fn remove_saved(&self, agent: &str, name: &str, digest: &str) -> Answer {
        if !self.still_saved(name, digest) {
            return Answer::Refused(NOT_SAVED.to_string());
        }
        let removed = self.runtime.block_on(
            self.backend
                .remove_blueprint(name.to_string(), digest.to_string()),
        );
        self.forget_leviath();
        match removed {
            Ok(()) | Err(BackendError::NotFound(_)) => {}
            Err(error) => {
                return Answer::Refused(format!(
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
            Some("Save it again from its project's agent page.".to_string()),
        );
        self.record_decision(&mut self.state(), record);
        match self.project_specialist(agent) {
            Some(_) => Answer::Page,
            None => Answer::Removed,
        }
    }

    /// The copy the project agent `id` was saved as, among `listed`, while
    /// Leviath has the revision saved.
    pub(crate) fn saved_as(
        &self,
        id: &str,
        listed: &[polywright_backend::BlueprintAgent],
    ) -> Option<polywright_core::saved_agents::LeviathCopy> {
        let root = self.project.root.display().to_string();
        let settings = self.user_settings();
        let mine = |name: &String| {
            settings
                .saved_agents
                .get(name)
                .is_some_and(|saved| saved.agent == id && saved.project == root)
        };
        let agent = listed.iter().find(|agent| mine(&agent.name))?;
        Some(self.copy_of(agent)).filter(|copy| copy.saved)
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
