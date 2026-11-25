//! One agent's page: what it is and how it works, so an agent is never a
//! black box. The Agents page opens it for any agent, built in, made for
//! the project or for every project.
//!
//! The worker answers [`AgentPageCommand::Load`] with an [`AgentPage`]: the
//! agent's definition, as a project agent's file holds it (a built-in one
//! shown the same way), and where it stands. Nothing on the page changes
//! how the agent works: a hookup of a block has no stage or model of its
//! own to change, and one saved in the old format is updated or recreated
//! instead.
//!
//! What the page does is the user's, each from a button: save a project
//! agent for every project ([`AgentPageCommand::Save`]), hook an agent for
//! every project up to this project's kinds ([`AgentPageCommand::Use`]),
//! and remove one the user saved ([`AgentPageCommand::Uninstall`]).

use crate::saved_agents::{LeviathCopy, NameTaken};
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
    /// For an agent for every project, the copy kept for them: it can be
    /// seen here but not changed.
    pub installed: Option<LeviathCopy>,
    /// For a project agent, whether it can be saved for every project, and
    /// where it stands if it was.
    pub share: Option<Share>,
    /// For an agent for every project, each way it can be hooked up to
    /// this project: one for each of its kinds, or one for the project as a
    /// whole, each with what it would lack.
    pub fits: Vec<Fit>,
}

/// Where a project agent stands for every project.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Share {
    /// Not saved yet: saving it keeps it as `name`.
    Unsaved {
        /// The name it is saved under.
        name: String,
    },
    /// Saved as `copy`; `current` is false once the agent changed since,
    /// so saving it again brings every project the change.
    Saved {
        /// What was saved.
        copy: LeviathCopy,
        /// Whether what was saved is the agent as it is now.
        current: bool,
    },
    /// It can't be saved for every project: why, in a sentence.
    Cannot(String),
}

/// One way an agent for every project can be hooked up to this project.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fit {
    /// The kind its items are picked from; `None` for an agent that works
    /// on the project as a whole.
    pub kind: Option<String>,
    /// What it would lack there, each in a sentence; empty when it fits.
    pub problems: Vec<String>,
}

/// What an agent's page asks of the worker.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AgentPageCommand {
    /// Read the agent with this id; answers with [`AgentPageEvent::Loaded`],
    /// or [`AgentPageEvent::Refused`] when there is no such agent or it
    /// can't be read.
    Load(String),
    /// Save the project agent `agent` for every project. Something else
    /// under its name is replaced only when `replace` names the revision
    /// the user saw and chose to replace. Answers with the page again,
    /// [`AgentPageEvent::NameTaken`], or [`AgentPageEvent::Refused`].
    Save {
        /// The project agent.
        agent: String,
        /// The revision of what holds its name that the user chose to
        /// replace.
        replace: Option<String>,
    },
    /// Hook the agent for every project `agent` up to this project, for
    /// items of `kind` (`None` for the project as a whole). Answers with
    /// the page of the agent it becomes here, or
    /// [`AgentPageEvent::Refused`] with what it lacks.
    Use {
        /// The agent for every project.
        agent: String,
        /// The kind its items are picked from.
        kind: Option<String>,
    },
    /// Remove `name`, at the revision `digest` the user saw, which the
    /// user saved from PolyWright, asked from the page of `agent`. Answers
    /// with [`AgentPageEvent::Removed`] (or the page again, when it was
    /// asked from the agent it was saved from), or
    /// [`AgentPageEvent::Refused`] with why not.
    Uninstall {
        /// The agent whose page asked.
        agent: String,
        /// The name it is saved under.
        name: String,
        /// The revision the user saw.
        digest: String,
    },
}

impl AgentPageCommand {
    /// The agent the command is about.
    pub fn agent(&self) -> &str {
        match self {
            Self::Load(agent)
            | Self::Save { agent, .. }
            | Self::Use { agent, .. }
            | Self::Uninstall { agent, .. } => agent,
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
    /// Something else holds the name the agent is saved under: ask
    /// whether to replace it.
    NameTaken {
        /// The agent.
        agent: String,
        /// What holds the name.
        taken: NameTaken,
    },
    /// The agent for every project whose page this is was removed.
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
        let save = AgentPageCommand::Save {
            agent: "artist".to_string(),
            replace: None,
        };
        assert_eq!(save.agent(), "artist");
        let used = AgentPageCommand::Use {
            agent: "checker".to_string(),
            kind: None,
        };
        assert_eq!(used.agent(), "checker");
    }
}
