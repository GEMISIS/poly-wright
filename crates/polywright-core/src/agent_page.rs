//! One agent's page: what it is and how it works, so an agent is never a
//! black box. The Agents page opens it for any agent, built in, made for
//! the project or installed in Leviath.
//!
//! The worker answers [`AgentPageCommand::Load`] with an [`AgentPage`]: the
//! agent's definition, as a project agent's file holds it (a built-in one
//! shown the same way), and where it stands. Nothing on the page changes
//! the agent: a hookup of a block has no stage or model of its own to
//! change, and one saved in the old format is updated or recreated
//! instead.

use crate::saved_agents::LeviathCopy;
use crate::specialist::{AgentSummary, ProjectSpecialist};

/// What an agent's page shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentPage {
    /// The agent's definition: a project agent's file, or a built-in one's
    /// name, description and graph in the same shape.
    pub specialist: ProjectSpecialist,
    /// Whether it ships with PolyWright, so it can be seen but not changed.
    pub built_in: bool,
    /// Where it stands, as the Agents page lists it: what it needs a model
    /// for, and whether each stage that handles media can run now.
    pub summary: AgentSummary,
    /// For an agent installed in Leviath, the copy installed there: it can
    /// be seen here but not changed.
    pub installed: Option<LeviathCopy>,
}

/// What an agent's page asks of the worker.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AgentPageCommand {
    /// Read the agent with this id; answers with [`AgentPageEvent::Loaded`],
    /// or [`AgentPageEvent::Refused`] when there is no such agent or it
    /// can't be read.
    Load(String),
    /// Remove the blueprint `name`, at the revision `digest` the user saw,
    /// which the user saved from PolyWright, from the page of `agent`, the
    /// installed agent. Answers with [`AgentPageEvent::Removed`], or
    /// [`AgentPageEvent::Refused`] with why not.
    Uninstall {
        /// The agent whose page asked.
        agent: String,
        /// The blueprint's name.
        name: String,
        /// The revision the user saw.
        digest: String,
    },
}

impl AgentPageCommand {
    /// The agent the command is about.
    pub fn agent(&self) -> &str {
        match self {
            Self::Load(agent) | Self::Uninstall { agent, .. } => agent,
        }
    }
}

/// What the worker tells an agent's page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AgentPageEvent {
    /// The agent as it stands.
    Loaded(Box<AgentPage>),
    /// What the page asked could not be done.
    Refused {
        /// The agent.
        agent: String,
        /// Why, each in plain words the user can act on.
        problems: Vec<String>,
    },
    /// The installed agent whose page this is was removed from Leviath.
    Removed {
        /// The agent.
        agent: String,
    },
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_command_names_its_agent() {
        assert_eq!(AgentPageCommand::Load("tidy".to_string()).agent(), "tidy");
        let uninstall = AgentPageCommand::Uninstall {
            agent: "lint".to_string(),
            name: "lint".to_string(),
            digest: "d".to_string(),
        };
        assert_eq!(uninstall.agent(), "lint");
    }
}
