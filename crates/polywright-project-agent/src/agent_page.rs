//! An agent's page, as the service answers it: the agent's definition,
//! where it stands, and its versions ([`polywright_core::agent_page`]).
//!
//! A project agent is read from its file; a built-in one from the catalog,
//! and one installed in Leviath from there ([`crate::leviath_agents`]), in
//! the same shape, so the page reads them alike. Where it stands is the
//! Agents page's own summary of it.
//!
//! **Changes.** A change from the page, or going back to a kept version,
//! is refused, saying why, and nothing is written: a built-in comes with
//! PolyWright, a hookup of a block has no stage or model of its own, and
//! an agent saved in the old format no longer runs, so its page offers to
//! update or recreate it ([`crate::agent_convert`]).

use std::sync::Arc;

use polywright_backend::SpecialistDefinition;
use polywright_core::agent_page::{AgentPage, AgentPageCommand, AgentPageEvent};
use polywright_core::agent_versions::{self};
use polywright_core::clock::Timestamp;
use polywright_core::specialist::{ProjectSpecialist, SPECIALIST_SCHEMA};
use polywright_core::worker::Event;

use crate::service::Service;

/// Why a built-in agent's page can't change it.
pub(crate) const BUILT_IN: &str =
    "Built-in agents come with PolyWright, so they can't be changed here.";

impl Service {
    /// A request from an agent's page, on its own task.
    pub(crate) fn agent_page(self: &Arc<Self>, command: AgentPageCommand) {
        self.spawn(Box::new(move |service| match command {
            AgentPageCommand::Load(agent) => service.emit_page(&agent),
            AgentPageCommand::Save { agent, .. } => service.refuse_change(&agent.id),
            AgentPageCommand::Restore { agent, .. } => service.refuse_change(&agent),
            AgentPageCommand::Install { agent, .. } => service.install_agent(&agent),
            AgentPageCommand::Uninstall {
                agent,
                name,
                digest,
            } => service.uninstall_agent(&agent, &name, &digest),
        }));
    }

    /// Show the agent `id`'s page, or say why it can't be shown.
    pub(crate) fn emit_page(&self, id: &str) {
        let event = match self.agent_page_now(id) {
            Ok(page) => AgentPageEvent::Loaded(Box::new(page)),
            Err(problems) => AgentPageEvent::Refused {
                agent: id.to_string(),
                problems,
            },
        };
        self.emit(Event::AgentPage(event));
    }

    /// Tell the page of the agent `id` why its change wasn't made
    /// ([`Service::change_agent`]): nothing is written.
    fn refuse_change(&self, id: &str) {
        let problems = self.change_agent(id);
        let event = AgentPageEvent::Refused {
            agent: id.to_string(),
            problems,
        };
        self.emit(Event::AgentPage(event));
    }

    /// The agent `id`'s page: a built-in agent's, else the project's own,
    /// else one installed in Leviath; that there is no such agent
    /// otherwise.
    pub(crate) fn agent_page_now(&self, id: &str) -> Result<AgentPage, Vec<String>> {
        let missing = || vec![gone(id)];
        // What Leviath has installed, read once for the whole page.
        let listed = self.leviath_agents();
        let summary = self
            .agent_summaries_with(&listed)
            .into_iter()
            .find(|summary| summary.id == id);
        let page = match (self.catalog.specialist(id), self.project_specialist(id)) {
            (Some(definition), _) => summary.map(|summary| AgentPage {
                specialist: built_in(definition),
                built_in: true,
                summary,
                stages: Vec::new(),
                versions: Vec::new(),
                installed: None,
                can_save: false,
                saved_as: None,
            }),
            (None, Some(specialist)) => summary.map(|summary| AgentPage {
                stages: Vec::new(),
                versions: agent_versions::list(&self.project.root, id),
                specialist,
                built_in: false,
                summary,
                installed: None,
                can_save: false,
                saved_as: self.saved_as(id, &listed),
            }),
            (None, None) => match self.hooked(id) {
                // One hooked up to a block: what its hookup reads and makes.
                Some(hookup) => summary.and_then(|listed| self.hooked_page(&hookup, listed)),
                None => self.installed_page(id, &listed),
            },
        };
        page.ok_or_else(missing)
    }

    /// A change to the agent `id` from its page, or going back to one of
    /// its versions: refused, saying why. A built-in comes with PolyWright,
    /// a hookup of a block has no stage or model of its own to change, and
    /// one saved in the old format no longer runs, so its page offers to
    /// update or recreate it instead ([`Service::old_agent_problem`]).
    fn change_agent(&self, id: &str) -> Vec<String> {
        if self.catalog.specialist(id).is_some() {
            return vec![BUILT_IN.to_string()];
        }
        if self.hooked(id).is_some() {
            return vec![crate::agent_design::listed::HOOKED.to_string()];
        }
        vec![self.old_agent_problem(id).unwrap_or_else(|| gone(id))]
    }
}

/// What a page is told of the agent `id` once there is none.
fn gone(id: &str) -> String {
    format!("There's no agent called \"{id}\" in this project any more.")
}

/// A built-in agent in the shape of a project one's file: its name,
/// description and graph; nothing it was designed with.
fn built_in(definition: &SpecialistDefinition) -> ProjectSpecialist {
    ProjectSpecialist {
        schema: SPECIALIST_SCHEMA,
        id: definition.id.clone(),
        name: definition.name.clone(),
        description: definition.description.clone(),
        read_only: definition.read_only,
        focus: None,
        needs: Vec::new(),
        consumes: Vec::new(),
        produces: Vec::new(),
        regions: Vec::new(),
        route: None,
        model_reason: crate::specialists::models_note(definition).unwrap_or_default(),
        graph: definition.graph.clone(),
        stages: Vec::new(),
        roles: definition.roles.clone(),
        created_at: Timestamp::UNIX_EPOCH,
    }
}
