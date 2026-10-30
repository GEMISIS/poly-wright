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
    /// The Project Creator for a codebase that already exists: it reads the
    /// code first, and proposes PolyWright's configuration with no scaffold.
    pub existing_project_creator: AgentDefinition,
    /// The specialists the Project Agent can dispatch.
    pub specialists: Vec<SpecialistDefinition>,
    /// The agent creator: designs a specialist for one project, when no
    /// built-in one fits the work. Not dispatchable itself; the Project
    /// Agent reaches it through `create_specialist`.
    pub agent_creator: SpecialistDefinition,
    /// The provider scout: researches the web for a model that handles some
    /// content, once the user agrees. Not dispatchable itself.
    pub provider_scout: SpecialistDefinition,
    /// The bug filer: files a bug report the user confirmed on PolyWright's
    /// repository, through the task runner's GitHub tools. Not dispatchable
    /// itself; `Command::FileBugReport` starts it.
    pub bug_filer: SpecialistDefinition,
    /// The conflict resolver: settles the files a landing task and the
    /// project both changed in ways that did not merge. Not dispatchable
    /// itself; PolyWright starts it when a landing conflicts.
    pub conflict_resolver: SpecialistDefinition,
    /// The project explorer: reads a project that already has files, before
    /// it is set up, and hands back its map. Not dispatchable itself;
    /// PolyWright starts it before the Project Creator's interview. A
    /// catalog whose explorer has no graph (`null`) maps projects from
    /// PolyWright's scan alone.
    pub project_explorer: SpecialistDefinition,
    /// The slice planner: plans the smallest working version of a new
    /// project, end to end, before its panels are planned. Not dispatchable
    /// itself; setting a project up starts it. A catalog whose slice planner
    /// has no graph (`null`) sets new projects up without a slice.
    pub slice_planner: SpecialistDefinition,
    /// The job deriver: lists the jobs that recur in a project, from its
    /// slice or from the project as it is, which its panels are planned
    /// from. Not dispatchable itself. A catalog whose job deriver has no
    /// graph (`null`) plans panels from the proposal alone.
    pub job_deriver: SpecialistDefinition,
    /// The model designer: designs the project's kinds (each part's
    /// contract and spec) and reviews them against the request, before any
    /// agent, media or panel is made from them. Not dispatchable itself. A
    /// catalog whose model designer has no graph (`null`) keeps the kinds
    /// the Project Creator proposed.
    pub model_designer: SpecialistDefinition,
}

impl AgentCatalog {
    /// The specialist with `id`, if there is one.
    pub fn specialist(&self, id: &str) -> Option<&SpecialistDefinition> {
        self.specialists.iter().find(|s| s.id == id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn agent(id: &str) -> AgentDefinition {
        AgentDefinition {
            id: id.to_string(),
            name: id.to_string(),
            instructions: "Be helpful".to_string(),
            tools: vec![],
        }
    }

    fn specialist(id: &str, read_only: bool) -> SpecialistDefinition {
        SpecialistDefinition {
            id: id.to_string(),
            name: id.to_string(),
            description: format!("The {id}"),
            read_only,
            graph: serde_json::json!({"nodes": []}),
        }
    }

    fn catalog() -> AgentCatalog {
        AgentCatalog {
            project_agent: agent("project-agent"),
            project_creator: agent("project-creator"),
            existing_project_creator: agent("project-creator"),
            specialists: vec![specialist("coder", false), specialist("investigator", true)],
            agent_creator: specialist("agent-creator", true),
            provider_scout: specialist("provider-scout", true),
            bug_filer: specialist("bug-filer", true),
            conflict_resolver: specialist("conflict_resolver", false),
            project_explorer: specialist("project-explorer", true),
            slice_planner: specialist("slice-planner", true),
            job_deriver: specialist("job-deriver", true),
            model_designer: specialist("model-designer", true),
        }
    }

    #[test]
    fn a_specialist_is_found_by_id() {
        let catalog = catalog();
        assert_eq!(
            catalog.specialist("investigator"),
            Some(&specialist("investigator", true))
        );
        assert_eq!(
            catalog.specialist("coder"),
            Some(&specialist("coder", false))
        );
    }

    #[test]
    fn an_unknown_specialist_is_none() {
        assert_eq!(catalog().specialist("poet"), None);
        assert_eq!(catalog().specialist(""), None);
    }

    #[test]
    fn the_creator_and_the_scout_are_not_dispatchable() {
        let catalog = catalog();
        assert_eq!(catalog.agent_creator.id, "agent-creator");
        assert_eq!(catalog.specialist("agent-creator"), None);
        assert_eq!(catalog.specialist("provider-scout"), None);
        assert_eq!(catalog.specialist("bug-filer"), None);
        assert_eq!(catalog.conflict_resolver.id, "conflict_resolver");
        assert_eq!(catalog.specialist("conflict_resolver"), None);
        assert_eq!(catalog.specialist("slice-planner"), None);
        assert_eq!(catalog.job_deriver.id, "job-deriver");
    }
}
