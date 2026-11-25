//! A hooked-up agent wherever the project's agents are listed: the Agents
//! page, its own page, and the card that proposes it.
//!
//! Those places were written for an agent saved with its graph
//! ([`polywright_core::specialist::ProjectSpecialist`]). A hooked-up agent
//! is shown in the same shape, with everything derived from its hookup
//! ([`shown`]): what it reads is the pieces its inputs are filled from,
//! what it makes is the piece its block's file lands on, and what its
//! models must handle follows from those pieces' types, as it does for any
//! agent. It names no model of its own, so where a model would be said its
//! block is ([`models_note`]).
//!
//! Its page shows it and changes nothing: a hookup has no stage or model
//! to edit there ([`HOOKED`]).

use leviath_core::mime::MimeRegistry;
use polywright_core::agent_page::AgentPage;
use polywright_core::capability::{CapabilityStatus, ContentNeed, Direction};
use polywright_core::hookup::Hookup;
use polywright_core::kind::KindCatalog;
use polywright_core::specialist::{AgentSummary, ProjectSpecialist};
use serde_json::Value;

use crate::capabilities::Snapshot;
use crate::run::as_specialist;
use crate::service::Service;

/// What a change made on a hooked-up agent's page is told.
pub(crate) const HOOKED: &str = "This agent is a hookup of a block PolyWright ships, so it has \
    no stages or models of its own to change here. Ask the Project Agent to set it up again, \
    saying what should be different.";

/// Where a hooked-up agent's model would be said: its block picks it.
pub(crate) fn models_note(hookup: &Hookup) -> String {
    format!(
        "Picked by its block, {}, from the models you have connected",
        hookup.blueprint
    )
}

/// `hookup`'s agent in the shape the lists and the proposal card read an
/// agent in: what it reads and makes ([`as_specialist`]), what its models
/// must handle for those pieces in `catalog`, and that its block picks
/// them. It has no graph.
pub(crate) fn shown(
    hookup: &Hookup,
    catalog: &KindCatalog,
    registry: &MimeRegistry,
) -> ProjectSpecialist {
    let mut shown = as_specialist(hookup, catalog);
    shown.needs = shown.content_needs(catalog, registry);
    shown.model_reason = format!("{}.", models_note(hookup));
    shown
}

impl Service {
    /// The project's hooked-up agents as the Agents page lists them, after
    /// the agents saved with a graph: each with what it works with, read
    /// from its hookup against `kinds`, and whether a connected model
    /// makes what it makes. None when the kinds can't be read.
    pub(crate) fn hooked_summaries(
        &self,
        kinds: Option<&(KindCatalog, MimeRegistry)>,
    ) -> Vec<AgentSummary> {
        let hooked = self.hooked_agents();
        let Some((catalog, registry)) = kinds.filter(|_| !hooked.is_empty()) else {
            return Vec::new();
        };
        let snapshot = self.snapshot().ok();
        hooked
            .iter()
            .map(|hookup| self.hooked_summary(hookup, (catalog, registry), snapshot.as_ref()))
            .collect()
    }

    /// `hookup`'s agent as the Agents page lists it.
    fn hooked_summary(
        &self,
        hookup: &Hookup,
        (catalog, registry): (&KindCatalog, &MimeRegistry),
        snapshot: Option<&Snapshot>,
    ) -> AgentSummary {
        let shown = shown(hookup, catalog, registry);
        let makes = |need: &&ContentNeed| need.direction == Direction::Write;
        let made: Vec<ContentNeed> = shown.needs.iter().filter(makes).cloned().collect();
        let status = snapshot
            .filter(|_| !made.is_empty())
            .map(|snapshot| self.status_for(&made, snapshot));
        let route = match &status {
            Some(CapabilityStatus::Available { route }) => Some(route.clone()),
            _ => None,
        };
        AgentSummary {
            models_note: Some(models_note(hookup)),
            id: shown.id,
            name: shown.name,
            description: shown.description,
            built_in: false,
            read_only: shown.read_only,
            needs: shown.needs,
            route,
            status,
            stages: Vec::new(),
            installed: None,
            update: None,
        }
    }

    /// The page of `hookup`'s agent, listed as `summary`: what it reads
    /// and makes, and the graph of the blueprint it runs when that can be
    /// read on this machine. Nothing on it can be changed ([`HOOKED`]).
    pub(crate) fn hooked_page(&self, hookup: &Hookup, summary: AgentSummary) -> Option<AgentPage> {
        let graph = self.hooked_start(hookup).map(|start| start.graph);
        let read = self.maker(&hookup.id);
        read.map(|read| AgentPage {
            specialist: ProjectSpecialist {
                needs: summary.needs.clone(),
                model_reason: format!("{}.", models_note(hookup)),
                graph: graph.unwrap_or(Value::Null),
                ..read
            },
            built_in: false,
            summary,
            stages: Vec::new(),
            versions: Vec::new(),
            installed: None,
            can_save: false,
            saved_as: None,
        })
    }
}

#[cfg(test)]
mod tests;
