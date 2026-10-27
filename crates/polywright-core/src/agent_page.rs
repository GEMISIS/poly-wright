//! One agent's page: what it is and how it works, so an agent is never a
//! black box, and for a project agent, the changes the user makes to it.
//! The Agents page opens it for any agent, built in or made for the
//! project.
//!
//! The worker answers [`AgentPageCommand::Load`] with an [`AgentPage`]: the
//! agent's definition, as a project agent's file holds it (a built-in one
//! shown the same way), where each of its stages stands, the models each
//! stage can run on, and its kept versions.
//!
//! A change ([`AgentPageCommand::Save`]) or a version put back
//! ([`AgentPageCommand::Restore`]) is checked as the agent creator's designs
//! are before anything is written: [`AgentPageEvent::Saved`] when it passed,
//! [`AgentPageEvent::Refused`] with what to fix when it didn't.

use crate::agent_versions::AgentVersion;
use crate::capability::ContentNeed;
use crate::capability::lookup::Candidate;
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
    /// The models each of its stages can run on, in its stages' order;
    /// empty for a built-in agent, or when the catalog can't be read.
    pub stages: Vec<StageChoices>,
    /// Its kept versions, newest first; empty for a built-in agent and
    /// before it was first changed on this machine.
    pub versions: Vec<AgentVersion>,
}

/// The models one stage can run on, for the page's model picker.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StageChoices {
    /// The stage's name.
    pub stage: String,
    /// What its model has to read and make beyond text.
    pub needs: Vec<ContentNeed>,
    /// The models that can run it, best first, each by its bare name with
    /// why ([`crate::capability::choices::stage_options`]).
    pub models: Vec<Candidate>,
}

/// What an agent's page asks of the worker.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AgentPageCommand {
    /// Read the agent with this id; answers with [`AgentPageEvent::Loaded`],
    /// or [`AgentPageEvent::Refused`] when there is no such agent or it
    /// can't be read.
    Load(String),
    /// Save a project agent as the user changed it, once the design check
    /// passes; answers with [`AgentPageEvent::Saved`] (and the agents'
    /// list), or [`AgentPageEvent::Refused`] with what to fix.
    Save {
        /// The agent, changed; its id says which.
        agent: Box<ProjectSpecialist>,
        /// What changed, in words, for its version and the ledger.
        summary: String,
    },
    /// Put one of a project agent's kept versions back, checked as a change
    /// is; answers as [`AgentPageCommand::Save`] does.
    Restore {
        /// The agent.
        agent: String,
        /// The version's number.
        seq: u64,
    },
}

impl AgentPageCommand {
    /// The agent the command is about.
    pub fn agent(&self) -> &str {
        match self {
            Self::Load(agent) | Self::Restore { agent, .. } => agent,
            Self::Save { agent, .. } => &agent.id,
        }
    }
}

/// What the worker tells an agent's page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AgentPageEvent {
    /// The agent as it stands.
    Loaded(Box<AgentPage>),
    /// A change passed the check and was saved: the agent as it is now.
    Saved(Box<AgentPage>),
    /// What the page asked could not be done.
    Refused {
        /// The agent.
        agent: String,
        /// Why, each in plain words the user can act on.
        problems: Vec<String>,
    },
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_command_names_its_agent() {
        assert_eq!(AgentPageCommand::Load("tidy".to_string()).agent(), "tidy");
        let restore = AgentPageCommand::Restore {
            agent: "tidy".to_string(),
            seq: 2,
        };
        assert_eq!(restore.agent(), "tidy");
        let mut agent: ProjectSpecialist =
            toml::from_str("schema = 1\nid = \"x\"\nname = \"X\"\ngraph = \"null\"\ncreated_at = \"2026-10-18T09:00:00Z\"\n")
                .unwrap();
        agent.id = "mesh".to_string();
        let save = AgentPageCommand::Save {
            agent: Box::new(agent),
            summary: String::new(),
        };
        assert_eq!(save.agent(), "mesh");
    }
}
