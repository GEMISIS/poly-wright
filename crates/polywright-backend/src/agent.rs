//! The built-in agents: who PolyWright's agents are and what they can do.

use crate::reasoner::ToolSpec;

/// A conversational agent that runs on a [`crate::Reasoner`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentDefinition {
    /// A stable id, such as `project-agent`.
    pub id: String,
    /// The display name.
    pub name: String,
    /// Its instructions (system prompt).
    pub instructions: String,
    /// The tools it may call; see [`crate::tools`] for their arguments.
    pub tools: Vec<ToolSpec>,
}

/// A specialist that runs one bounded task on a [`crate::Backend`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SpecialistDefinition {
    /// A stable id the Project Agent dispatches by, such as `coder`.
    pub id: String,
    /// The display name.
    pub name: String,
    /// What it is for, shown to the Project Agent so it can choose.
    pub description: String,
    /// Whether it only reads (an investigator) rather than changing files.
    pub read_only: bool,
    /// Its Leviath run graph, sent inline with the spawn request: the JSON form
    /// of a blueprint's `[graph]` table.
    pub graph: serde_json::Value,
}

/// Every built-in agent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentCatalog {
    /// The Project Agent: the judgment layer of every project.
    pub project_agent: AgentDefinition,
    /// The Project Creator: the interview that sets up a new project.
    pub project_creator: AgentDefinition,
    /// The specialists the Project Agent can dispatch.
    pub specialists: Vec<SpecialistDefinition>,
}

impl AgentCatalog {
    /// The specialist with `id`, if there is one.
    pub fn specialist(&self, id: &str) -> Option<&SpecialistDefinition> {
        self.specialists.iter().find(|s| s.id == id)
    }
}
