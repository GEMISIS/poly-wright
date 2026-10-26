//! An agent's page, as the service answers it: the agent's definition and
//! where it stands ([`polywright_core::agent_page`]).
//!
//! A project agent is read from its file; a built-in one from the catalog,
//! in the same shape, so the page reads them alike. Where each stage stands
//! is the Agents page's own summary of it.

use std::sync::Arc;

use chrono::{DateTime, Utc};
use polywright_backend::SpecialistDefinition;
use polywright_core::agent_page::{AgentPage, AgentPageCommand, AgentPageEvent};
use polywright_core::specialist::{ProjectSpecialist, SPECIALIST_SCHEMA};
use polywright_core::worker::Event;

use crate::service::Service;

impl Service {
    /// A request from an agent's page, on its own task.
    pub(crate) fn agent_page(self: &Arc<Self>, command: AgentPageCommand) {
        self.spawn(Box::new(move |service| match command {
            AgentPageCommand::Load(agent) => service.emit_page(&agent),
        }));
    }

    /// Show the agent `id`'s page, or say why it can't be shown.
    pub(crate) fn emit_page(&self, id: &str) {
        let event = match self.page(id) {
            Some(page) => AgentPageEvent::Loaded(Box::new(page)),
            None => AgentPageEvent::Refused {
                agent: id.to_string(),
                problems: vec![format!(
                    "There's no agent called \"{id}\" in this project any more."
                )],
            },
        };
        self.emit(Event::AgentPage(event));
    }

    /// The agent `id`'s page: a built-in agent's, else the project's own;
    /// `None` when there is no such agent.
    fn page(&self, id: &str) -> Option<AgentPage> {
        let summary = self
            .agent_summaries()
            .into_iter()
            .find(|summary| summary.id == id)?;
        let (specialist, built_in) = match self.catalog.specialist(id) {
            Some(definition) => (built_in(definition), true),
            None => (self.project_specialist(id)?, false),
        };
        Some(AgentPage {
            specialist,
            built_in,
            summary,
        })
    }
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
        model_reason: String::new(),
        graph: definition.graph.clone(),
        created_at: DateTime::<Utc>::UNIX_EPOCH,
    }
}
