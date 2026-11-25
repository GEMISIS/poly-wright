//! The built-in agents: who PolyWright's agents are and what they can do.

use polywright_core::blueprints::{self, StageSummary};

use crate::reasoner::ToolSpec;

/// PolyWright's version, which each built-in blueprint carries.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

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
    /// Its Leviath run graph: the JSON form of a blueprint's `[graph]` table.
    /// A built-in's is installed as a blueprint ([`SpecialistDefinition::blueprint`])
    /// and started by name when a task runs it unchanged; otherwise it is sent
    /// inline with the spawn request.
    pub graph: serde_json::Value,
    /// The role each stage's models were filled from, for the stages that
    /// declared one; empty for a graph that names its own models.
    pub roles: Vec<polywright_core::capability::roles::StageRole>,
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
    /// The Panel Proposer: says what a panel would be and drafts it, in a
    /// conversation of its own with the user, before anything is built
    /// ([`polywright_core::panel_proposal`]).
    pub panel_proposer: AgentDefinition,
    /// The specialists the Project Agent can dispatch.
    pub specialists: Vec<SpecialistDefinition>,
    /// The agent creator: designs a specialist for one project, when no
    /// built-in one fits the work. Not dispatchable itself; the Project
    /// Agent reaches it through `create_specialist`.
    pub agent_creator: SpecialistDefinition,
    /// The provider scout: researches the web for a model that handles some
    /// content, once the user agrees. Not dispatchable itself.
    pub provider_scout: SpecialistDefinition,
    /// The limit scout: looks up, with the user's consent to web research,
    /// the most audio or video a media model makes per request, in its
    /// documentation. Not dispatchable itself; a project's design starts
    /// it in the background.
    pub limit_scout: SpecialistDefinition,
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
    /// The job deriver: lists the jobs that recur in a project, from the
    /// project as it is, which its panels are planned from. Not
    /// dispatchable itself. A catalog whose job deriver has no graph
    /// (`null`) plans panels from the proposal alone.
    pub job_deriver: SpecialistDefinition,
    /// The model designer: designs the project's kinds (each part's
    /// contract and spec) and reviews them against the request, before any
    /// agent, media or panel is made from them. Not dispatchable itself. A
    /// catalog whose model designer has no graph (`null`) keeps the kinds
    /// the Project Creator proposed.
    pub model_designer: SpecialistDefinition,
    /// The panel builder: arranges one panel over the project's kinds for
    /// a request, and answers with the arrangement. Not dispatchable
    /// itself: the Project Agent's `set_panel` with a `request` starts it,
    /// and so does a person asking for a panel.
    pub panel_builder: SpecialistDefinition,
    /// The agent maker: sets one project agent up as a hookup of a block
    /// PolyWright ships, and answers with the hookup. Not dispatchable
    /// itself: `create_specialist` and an accepted structure start it for
    /// each agent one block can serve; the agent creator designs the rest.
    /// A catalog whose agent maker has no graph (`null`) has the agent
    /// creator design every agent.
    pub agent_maker: SpecialistDefinition,
    /// Whether the retired way of making panels still runs: the proposal
    /// window and its Panel Proposer, the panel designer (dispatched, or
    /// started by setting a project up through its jobs and the gap
    /// review, or by an offer to update the panels). No catalog PolyWright
    /// ships sets it: panels are arrangements, made by `set_panel`, the
    /// panel builder and each kind's own panel. It is here only so the
    /// retired code keeps its tests until that code is deleted, and goes
    /// with it.
    pub legacy_panels: bool,
}

impl AgentCatalog {
    /// The specialist with `id`, if there is one.
    pub fn specialist(&self, id: &str) -> Option<&SpecialistDefinition> {
        self.specialists.iter().find(|s| s.id == id)
    }

    /// The built-in specialists that run on a backend, each once: the
    /// dispatchable ones, then the agent creator, the provider scout, the
    /// limit scout, the bug filer, the conflict resolver, the job deriver, the model
    /// designer, the panel builder and the agent maker. A specialist with no graph (`null`) is left out, so is one
    /// whose models are named for each task
    /// ([`SpecialistDefinition::models_per_task`]), and so is
    /// the project explorer, whose graph is sized to each project as it
    /// starts, so it always runs inline.
    pub fn built_ins(&self) -> Vec<&SpecialistDefinition> {
        let mut all: Vec<&SpecialistDefinition> = self.specialists.iter().collect();
        all.extend([
            &self.agent_creator,
            &self.provider_scout,
            &self.limit_scout,
            &self.bug_filer,
            &self.conflict_resolver,
            &self.job_deriver,
            &self.model_designer,
            &self.panel_builder,
            &self.agent_maker,
        ]);
        all.retain(|definition| !definition.graph.is_null() && !definition.models_per_task());
        all
    }

    /// The blueprint each of [`AgentCatalog::built_ins`] ships as, at
    /// `version`. One whose graph TOML cannot hold is left out, and runs
    /// inline; PolyWright's own tests hold every shipped graph to it.
    pub fn blueprints(&self, version: &str) -> Vec<ShippedBlueprint> {
        self.built_ins()
            .into_iter()
            .filter_map(|definition| definition.blueprint(version).ok())
            .collect()
    }

    /// The blueprint the built-in specialist `id` ships as, at `version`.
    pub fn shipped(&self, id: &str, version: &str) -> Option<ShippedBlueprint> {
        self.blueprints(version)
            .into_iter()
            .find(|shipped| shipped.specialist == id)
    }
}

/// A built-in specialist as the blueprint PolyWright installs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShippedBlueprint {
    /// The specialist's id, such as `coder`.
    pub specialist: String,
    /// Its display name, such as `Coder`.
    pub agent: String,
    /// The name it is installed under, such as `polywright-coder`.
    pub name: String,
    /// The manifest's text ([`blueprints::manifest`]).
    pub manifest: String,
    /// The manifest's digest, which Leviath reports once it is installed.
    pub digest: String,
    /// Its graph's digest alone ([`blueprints::graph_digest`]): what tells
    /// a newer version of the agent from a newer version of PolyWright.
    pub graph_digest: String,
    /// Its stages, summarized, for saying what a newer one changes.
    pub stages: Vec<StageSummary>,
    /// The graph it runs: a task whose graph is exactly this can start it
    /// by name.
    pub graph: serde_json::Value,
}

impl SpecialistDefinition {
    /// Whether its models are named for each task rather than in its graph:
    /// a stage of its graph has its models picked for each task
    /// ([`polywright_core::specialist::picked_per_task`]). Such a definition
    /// never runs as it ships, so it is no blueprint
    /// ([`AgentCatalog::built_ins`]), and only a start that names its
    /// models runs it.
    pub fn models_per_task(&self) -> bool {
        let stages = self.graph["stages"].as_array().into_iter().flatten();
        stages
            .into_iter()
            .any(polywright_core::specialist::picked_per_task)
    }

    /// The blueprint it ships as, at `version`.
    ///
    /// # Errors
    ///
    /// A graph that TOML cannot hold, saying where.
    pub fn blueprint(&self, version: &str) -> Result<ShippedBlueprint, String> {
        let name = blueprints::blueprint_name(&self.id);
        let (manifest, graph_digest) =
            blueprints::written(&name, version, &self.description, &self.graph)?;
        Ok(ShippedBlueprint {
            graph_digest,
            specialist: self.id.clone(),
            agent: self.name.clone(),
            digest: blueprints::digest(&manifest),
            stages: blueprints::stage_summaries(&self.graph),
            name,
            manifest,
            graph: self.graph.clone(),
        })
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
            roles: Vec::new(),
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
            panel_proposer: agent("panel-proposer"),
            specialists: vec![specialist("coder", false), specialist("investigator", true)],
            agent_creator: specialist("agent-creator", true),
            provider_scout: specialist("provider-scout", true),
            limit_scout: specialist("limit-scout", true),
            bug_filer: specialist("bug-filer", true),
            conflict_resolver: specialist("conflict_resolver", false),
            project_explorer: specialist("project-explorer", true),
            job_deriver: specialist("job-deriver", true),
            model_designer: specialist("model-designer", true),
            panel_builder: specialist("panel-builder", true),
            agent_maker: specialist("agent-maker", true),
            legacy_panels: false,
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
        assert_eq!(catalog.job_deriver.id, "job-deriver");
    }

    #[test]
    fn the_built_ins_are_every_backend_specialist_but_the_explorer() {
        let mut catalog = catalog();
        catalog.model_designer.graph = serde_json::Value::Null;
        // One whose models are named for each task never ships.
        let mut editor = specialist("media-editor", false);
        editor.graph = serde_json::json!({"stages": [
            {"name": "edit", "model": {"models": [], "allow_user_default": false}},
        ]});
        assert!(editor.models_per_task());
        assert!(!catalog.specialists[0].models_per_task());
        // Models named, or none named with the user's own to fall back on.
        let named = serde_json::json!({"stages": [
            {"name": "edit", "model": {"models": [{"model": "m"}]}}, "bare",
            {"name": "own", "model": {"models": []}},
        ]});
        assert!(
            !SpecialistDefinition {
                graph: named,
                ..editor.clone()
            }
            .models_per_task()
        );
        catalog.specialists.push(editor);
        let ids: Vec<&str> = catalog
            .built_ins()
            .into_iter()
            .map(|s| s.id.as_str())
            .collect();
        assert_eq!(
            ids,
            [
                "coder",
                "investigator",
                "agent-creator",
                "provider-scout",
                "limit-scout",
                "bug-filer",
                "conflict_resolver",
                "job-deriver",
                "panel-builder",
                "agent-maker",
            ]
        );
    }

    #[test]
    fn each_built_in_ships_as_a_blueprint_unless_toml_cannot_hold_it() {
        let mut catalog = catalog();
        catalog.specialists[1].graph = serde_json::json!({"nodes": [null]});
        let shipped = catalog.blueprints("1.2.3");
        assert_eq!(shipped.len(), 10);
        let coder = catalog.shipped("coder", "1.2.3").expect("the coder ships");
        assert_eq!(coder.name, "polywright-coder");
        assert_eq!(coder.agent, "coder");
        assert_eq!(coder.digest, blueprints::digest(&coder.manifest));
        let graph = blueprints::graph_digest(&catalog.specialists[0].graph);
        assert_eq!(Ok(coder.graph_digest.clone()), graph);
        let newer = catalog.shipped("coder", "9.9.9").expect("the coder ships");
        assert_eq!(newer.graph_digest, coder.graph_digest, "the graph alone");
        assert_ne!(newer.digest, coder.digest);
        assert!(
            coder.manifest.contains("version = \"1.2.3\""),
            "{}",
            coder.manifest
        );
        assert_eq!(coder.graph, catalog.specialists[0].graph);
        assert!(coder.stages.is_empty());
        assert_eq!(catalog.shipped("investigator", "1.2.3"), None);
        assert!(!VERSION.is_empty());
    }
}
