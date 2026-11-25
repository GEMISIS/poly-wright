//! Agents for every project, listed in every project beside its own agents
//! and the built-ins ([`polywright_core::saved_agents`]): those installed
//! in Leviath, and the presets the user saved from a project.
//!
//! What Leviath has installed is read once for each command, and kept for
//! the Project Agent's turns, which never wait on it ([`listing`]).
//! Reading is never a change. PolyWright's own `polywright-*` built-ins
//! are listed as built in, so never twice, and one named as a built-in or
//! as one of this project's agents is that agent here.
//!
//! An installed agent is dispatched by its name, with the text inputs it
//! declares, checked before anything starts ([`dispatch`]), and its run
//! starts by name, pinned to the revision just read, exactly as installed:
//! PolyWright never sends its graph, so never changes its models or
//! providers. A start Leviath refuses fails its task rather than going
//! inline. Its page shows how it works, read-only
//! ([`Service::installed_page`]), and how it can be hooked up to this
//! project's kinds ([`shared`]).
//!
//! Saving a project agent for every project, and removing one saved, are
//! the page's ([`save`]). PolyWright counts an installed agent as saved
//! from it only while Leviath has the very revision it saved
//! ([`Service::copy_of`]).

pub(crate) mod dispatch;
pub(crate) mod listing;
pub(crate) mod save;
pub(crate) mod shared;

use polywright_backend::{BlueprintAgent, SpecialistDefinition};
use polywright_core::agent_page::AgentPage;
use polywright_core::clock::Timestamp;
use polywright_core::graph_inputs::{self, DeclaredInput};
use polywright_core::saved_agents::{self, LeviathCopy};
use polywright_core::specialist::{AgentSummary, ProjectSpecialist, SPECIALIST_SCHEMA};

use crate::service::Service;
use crate::specialists::changes_things;

impl Service {
    /// The ids of this project's own agents: those saved whole, then the
    /// hooked-up ones.
    pub(crate) fn own_ids(&self) -> Vec<String> {
        let saved = self.project_specialists().into_iter().map(|a| a.id);
        let hooked = self.hooked_agents().into_iter().map(|hookup| hookup.id);
        saved.chain(hooked).collect()
    }

    /// Of `listed`, the installed agents this project lists as installed:
    /// none named as a built-in or as one of its own.
    pub(crate) fn installed_of(&self, listed: &[BlueprintAgent]) -> Vec<BlueprintAgent> {
        let own = self.own_ids();
        let mut listed = listed.to_vec();
        listed.retain(|agent| {
            self.catalog.specialist(&agent.name).is_none() && !own.contains(&agent.name)
        });
        listed
    }

    /// The installed agents a turn is told of, as this project lists them
    /// ([`Service::turn_leviath_agents`]).
    pub(crate) fn turn_installed(&self) -> listing::Installed {
        match self.turn_leviath_agents() {
            listing::Installed::Listed(listed) => {
                listing::Installed::Listed(self.installed_of(&listed))
            }
            other => other,
        }
    }

    /// The installed agents this project lists, read for this command.
    pub(crate) fn installed_agents(&self) -> Vec<BlueprintAgent> {
        self.installed_of(&self.leviath_agents())
    }

    /// The installed agent `id`, as this project lists it, read for this
    /// command.
    pub(crate) fn installed_agent(&self, id: &str) -> Option<BlueprintAgent> {
        let listed = self.installed_agents();
        listed.into_iter().find(|agent| agent.name == id)
    }

    /// The copy `agent` is: saved from PolyWright only while Leviath has
    /// the revision PolyWright recorded saving.
    pub(crate) fn copy_of(&self, agent: &BlueprintAgent) -> LeviathCopy {
        let saved = self.user_settings().saved_agents.get(&agent.name).cloned();
        LeviathCopy {
            name: agent.name.clone(),
            digest: agent.digest.clone(),
            version: agent.version.clone(),
            saved: saved.is_some_and(|saved| saved.digest == agent.digest),
            preset: false,
        }
    }

    /// Of `listed`, the agents for every project, as the Agents page lists
    /// them: those installed, then the presets saved from projects.
    pub(crate) fn installed_summaries(&self, listed: &[BlueprintAgent]) -> Vec<AgentSummary> {
        let installed = self.installed_of(listed);
        let mut list: Vec<AgentSummary> = installed
            .iter()
            .map(|agent| summary(agent, self.copy_of(agent)))
            .collect();
        list.extend(self.preset_summaries());
        list
    }

    /// The page of the agent for every project `id`, among `listed` or the
    /// presets: how it works, read-only, and how it can be hooked up to
    /// this project.
    pub(crate) fn installed_page(&self, id: &str, listed: &[BlueprintAgent]) -> Option<AgentPage> {
        let installed = self.installed_of(listed);
        let Some(agent) = installed.iter().find(|agent| agent.name == id) else {
            return self.preset_page(id);
        };
        let copy = self.copy_of(agent);
        Some(AgentPage {
            summary: summary(agent, copy.clone()),
            specialist: as_specialist(agent),
            built_in: false,
            fits: self.installed_fits(agent),
            installed: Some(copy),
            share: None,
        })
    }
}

/// `agent` as the Agents page lists it.
fn summary(agent: &BlueprintAgent, copy: LeviathCopy) -> AgentSummary {
    AgentSummary {
        models_note: None,
        id: agent.name.clone(),
        name: saved_agents::display_name(&agent.name),
        description: agent.description.clone(),
        built_in: false,
        read_only: !changes_things(&agent.graph),
        needs: Vec::new(),
        route: None,
        status: None,
        stages: Vec::new(),
        installed: Some(copy),
        update: None,
    }
}

/// `agent` in the shape of a project agent's file, for its page: its name,
/// description and graph; nothing it was designed with.
fn as_specialist(agent: &BlueprintAgent) -> ProjectSpecialist {
    let name = saved_agents::display_name(&agent.name);
    shown_as((&agent.name, &name), &agent.description, &agent.graph)
}

/// The agent `id` called `name`, described as `description`, running
/// `graph`, in the shape of a project agent's file, for its page.
fn shown_as(
    (id, name): (&str, &str),
    description: &str,
    graph: &serde_json::Value,
) -> ProjectSpecialist {
    ProjectSpecialist {
        schema: SPECIALIST_SCHEMA,
        id: id.to_owned(),
        name: name.to_owned(),
        description: description.to_owned(),
        read_only: !changes_things(graph),
        focus: None,
        needs: Vec::new(),
        consumes: Vec::new(),
        produces: Vec::new(),
        regions: Vec::new(),
        route: None,
        model_reason: String::new(),
        graph: graph.clone(),
        stages: Vec::new(),
        roles: Vec::new(),
        created_at: Timestamp::UNIX_EPOCH,
    }
}

/// `agent` as the task machinery runs it.
fn as_definition(agent: &BlueprintAgent) -> SpecialistDefinition {
    SpecialistDefinition {
        id: agent.name.clone(),
        name: saved_agents::display_name(&agent.name),
        description: agent.description.clone(),
        read_only: !changes_things(&agent.graph),
        graph: agent.graph.clone(),
        roles: Vec::new(),
    }
}

/// The inputs of `agent` the Project Agent may give, in words: each text
/// input PolyWright doesn't send itself.
fn input_words(input: &DeclaredInput) -> String {
    let need = if input.required {
        "required"
    } else {
        "optional"
    };
    match input.description.trim() {
        "" => format!("{} ({need})", input.name),
        about => format!("{} ({need}: {about})", input.name),
    }
}

/// The `specialists` region's line while what Leviath has installed hasn't
/// been read yet.
pub(crate) const NOT_LOADED: &str = "- (Agents installed in Leviath: not loaded yet. PolyWright \
    is still reading them, so more agents may be installed than this list shows. Never say there \
    are none or that this list is all of them: say the installed agents haven't loaded yet, and \
    that asking again in a moment lists them.)";

/// The `specialists` region's line when reading what Leviath has
/// installed failed.
pub(crate) const UNREADABLE: &str = "- (Agents installed in Leviath: they couldn't be read from \
    Leviath, so more agents may be installed than this list shows. Never say there are none or \
    that this list is all of them: say the installed agents couldn't be read from Leviath.)";

/// The `specialists` region's lines for what a turn knows is `installed`.
pub(crate) fn installed_lines(installed: &listing::Installed) -> Vec<String> {
    match installed {
        listing::Installed::Listed(agents) => region_lines(agents),
        listing::Installed::NotLoaded => vec![NOT_LOADED.to_string()],
        listing::Installed::Unreadable => vec![UNREADABLE.to_string()],
    }
}

/// The `specialists` region's lines for `agents`: each by its name, what
/// it does, and the text inputs to give it. One PolyWright can't start (it
/// declares no inputs, or requires one that isn't text) says so instead.
pub(crate) fn region_lines(agents: &[BlueprintAgent]) -> Vec<String> {
    agents
        .iter()
        .map(|agent| {
            let read_only = match changes_things(&agent.graph) {
                true => "",
                false => " (read-only)",
            };
            let head = format!("- {}: {}{read_only}", agent.name, agent.description);
            if let Some(why) = dispatch::unstartable(&agent.graph) {
                return format!("{head} (installed in Leviath; PolyWright can't start it: {why})");
            }
            let declared = graph_inputs::declared(&agent.graph);
            let own: Vec<String> = declared
                .iter()
                .filter(|input| input.is_text() && !dispatch::GIVEN.contains(&input.name.as_str()))
                .map(input_words)
                .collect();
            let takes = match own.is_empty() {
                true => String::new(),
                false => format!("; give in inputs: {}", own.join("; ")),
            };
            let task = match declared
                .iter()
                .any(|input| input.name == graph_inputs::TASK)
            {
                true => "",
                false => "; it takes no task input, so say the work through its inputs",
            };
            format!("{head} (installed in Leviath{takes}{task})")
        })
        .collect()
}

#[cfg(test)]
mod tests;
