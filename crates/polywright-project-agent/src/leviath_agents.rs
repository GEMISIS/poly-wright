//! Agents installed in Leviath, listed in every project beside its own
//! agents and the built-ins ([`polywright_core::saved_agents`]).
//!
//! Every blueprint Leviath has is read when the agents are listed, the
//! Project Agent's turn is put together, or one is dispatched; reading is
//! never a change. PolyWright's own `polywright-*` built-ins are listed as
//! built in, so never twice, and one named as a built-in or as one of this
//! project's agents is that agent here.
//!
//! An installed agent is dispatched by its name, with the inputs it
//! declares ([`Service::inputs_problem`] checks them first), and its run
//! starts by name, pinned to the revision just read, exactly as installed:
//! PolyWright never sends its graph, so never changes its models or
//! providers. A start Leviath refuses fails its task rather than going
//! inline. Its page shows how it works, read-only ([`Service::installed_page`]).
//!
//! Saving a project agent there, and removing one saved, are the page's
//! ([`save`]).

pub(crate) mod save;

use std::sync::Arc;

use polywright_backend::tools::DispatchArgs;
use polywright_backend::{BlueprintAgent, BlueprintRef, SpecialistDefinition, TaskRequest};
use polywright_core::agent_page::AgentPage;
use polywright_core::blueprints;
use polywright_core::saved_agents::{self, LeviathCopy};
use polywright_core::specialist::{AgentSummary, ProjectSpecialist, SPECIALIST_SCHEMA};
use polywright_core::{ConversationId, TaskId};
use serde_json::{Value, json};

use crate::service::Service;
use crate::specialists::changes_things;
use crate::tasks::After;

/// Where an installed agent's dispatch is kept on the graph its task holds,
/// which is never sent: its name, the revision dispatched, and the inputs
/// given.
pub(crate) const INSTALLED_KEY: &str = "polywright_installed";

/// The inputs PolyWright gives every task itself, which an installed agent
/// receives when it declares them.
pub(crate) const GIVEN: [&str; 5] = ["task", "project", "request", "constraints", "acceptance"];

impl Service {
    /// Every blueprint installed in Leviath but PolyWright's own built-ins;
    /// none for a backend that keeps no blueprints, or when Leviath can't
    /// be read.
    pub(crate) fn leviath_agents(&self) -> Vec<BlueprintAgent> {
        if !self.backend.keeps_blueprints() {
            return Vec::new();
        }
        match self.runtime.block_on(self.backend.installed_agents()) {
            Ok(listed) => listed
                .into_iter()
                .filter(|agent| !saved_agents::is_built_in(&agent.name))
                .collect(),
            Err(error) => {
                tracing::warn!(%error, "the agents installed in Leviath could not be read");
                Vec::new()
            }
        }
    }

    /// The installed agents this project lists as installed: none named as
    /// a built-in or as one of its own.
    pub(crate) fn installed_agents(&self) -> Vec<BlueprintAgent> {
        let own: Vec<String> = self
            .project_specialists()
            .into_iter()
            .map(|a| a.id)
            .collect();
        let mut listed = self.leviath_agents();
        listed.retain(|agent| {
            self.catalog.specialist(&agent.name).is_none() && !own.contains(&agent.name)
        });
        listed
    }

    /// The installed agent `id`, as this project lists it.
    pub(crate) fn installed_agent(&self, id: &str) -> Option<BlueprintAgent> {
        if self.catalog.specialist(id).is_some() || self.project_specialist(id).is_some() {
            return None;
        }
        self.leviath_agents()
            .into_iter()
            .find(|agent| agent.name == id)
    }

    /// The copy `agent` is, with whether the user saved it from PolyWright.
    pub(crate) fn copy_of(&self, agent: &BlueprintAgent) -> LeviathCopy {
        LeviathCopy {
            name: agent.name.clone(),
            digest: agent.digest.clone(),
            version: agent.version.clone(),
            saved: self.user_settings().saved_agents.contains_key(&agent.name),
        }
    }

    /// The installed agents, as the Agents page lists them.
    pub(crate) fn installed_summaries(&self) -> Vec<AgentSummary> {
        self.installed_agents()
            .iter()
            .map(|agent| summary(agent, self.copy_of(agent)))
            .collect()
    }

    /// The page of the installed agent `id`: how it works, read-only.
    pub(crate) fn installed_page(&self, id: &str) -> Option<AgentPage> {
        let agent = self.installed_agent(id)?;
        let copy = self.copy_of(&agent);
        Some(AgentPage {
            summary: summary(&agent, copy.clone()),
            specialist: as_specialist(&agent),
            built_in: false,
            stages: Vec::new(),
            versions: Vec::new(),
            installed: Some(copy),
            can_save: false,
            saved_as: None,
        })
    }

    /// Every agent a task can be dispatched to: the built-ins, the
    /// project's own, then those installed in Leviath, by id.
    pub(crate) fn known_agents(&self) -> Vec<String> {
        let built_in = self
            .catalog
            .specialists
            .iter()
            .map(|known| known.id.clone());
        let own = self.project_specialists().into_iter().map(|known| known.id);
        let installed = self.installed_agents().into_iter().map(|known| known.name);
        built_in.chain(own).chain(installed).collect()
    }

    /// Whether `id` names an agent a task can be dispatched to.
    pub(crate) fn knows_agent(&self, id: &str) -> bool {
        self.catalog.specialist(id).is_some()
            || self.project_specialist(id).is_some()
            || self.installed_agent(id).is_some()
    }

    /// Why the inputs `args` names can't go to its agent, if they can't:
    /// only an installed agent takes them, each one it declares, and every
    /// input it requires must be given, here or by PolyWright. An installed
    /// agent takes nothing else, so items, targets and panels are refused.
    pub(crate) fn inputs_problem(&self, args: &DispatchArgs) -> Option<String> {
        let id = &args.specialist;
        let Some(agent) = self.installed_agent(id) else {
            return (!args.inputs.is_empty()).then(|| {
                format!(
                    "Only an agent installed in Leviath takes inputs; give \"{id}\" its work in \
                     task."
                )
            });
        };
        let declared = declared(&agent.graph);
        let names: Vec<&str> = declared.iter().map(|(name, _)| name.as_str()).collect();
        let extra = !args.items.is_empty()
            || args.target.is_some()
            || args.slot.is_some()
            || args.animation.is_some()
            || !args.new_panels.is_empty();
        if extra {
            return Some(format!(
                "\"{id}\" is installed in Leviath, so it takes only the inputs it declares ({}): \
                 hand it what it needs through them, not items, targets or panels.",
                names.join(", ")
            ));
        }
        if args.inputs.contains_key("task") {
            return Some("Put the work in task, not in inputs.".to_string());
        }
        if let Some(name) = args
            .inputs
            .keys()
            .find(|name| !names.contains(&name.as_str()))
        {
            return Some(format!(
                "\"{id}\" declares no input named \"{name}\". It takes: {}.",
                names.join(", ")
            ));
        }
        let given = |name: &str| match name {
            "constraints" => !args.constraints.is_empty(),
            "acceptance" => !args.acceptance.is_empty(),
            name => GIVEN.contains(&name) || args.inputs.contains_key(name),
        };
        let missing: Vec<&str> = declared
            .iter()
            .filter(|(name, required)| *required && !given(name))
            .map(|(name, _)| name.as_str())
            .collect();
        (!missing.is_empty()).then(|| {
            format!(
                "\"{id}\" needs its {} input{} given in inputs.",
                missing.join(", "),
                if missing.len() == 1 { "" } else { "s" }
            )
        })
    }

    /// Start the installed agent `args` names for `call`, as
    /// [`Service::begin_task`] starts the others, the revision just read
    /// and the inputs given kept on its graph for its start.
    pub(crate) fn begin_installed(
        self: &Arc<Self>,
        id: &ConversationId,
        call: &str,
        args: DispatchArgs,
        after: After,
    ) -> Result<Option<TaskId>, String> {
        let Some(agent) = self.installed_agent(&args.specialist) else {
            return Err(format!(
                "There is no specialist called \"{}\" any more.",
                args.specialist
            ));
        };
        let mut definition = as_definition(&agent);
        definition.graph[INSTALLED_KEY] = json!({
            "name": agent.name,
            "digest": agent.digest,
            "inputs": args.inputs,
        });
        self.begin_call(id, call, args, after, definition).map(Some)
    }

    /// Name the installed agent `request` starts, when it starts one: by
    /// its name, pinned to the revision dispatched, with the inputs given,
    /// and only the context it declares an input for. Its task records
    /// that it runs as installed.
    pub(crate) fn name_installed(&self, task: &TaskId, mut request: TaskRequest) -> TaskRequest {
        let installed = request
            .graph
            .as_object_mut()
            .and_then(|g| g.remove(INSTALLED_KEY));
        let Some(installed) = installed else {
            return request;
        };
        let text = |key: &str| installed[key].as_str().unwrap_or_default().to_string();
        let (name, digest) = (text("name"), text("digest"));
        let declared = declared(&request.graph);
        let declares = |name: &str| declared.iter().any(|(have, _)| have == name);
        request.context.retain(|(name, _)| declares(name));
        let inputs = installed["inputs"].as_object().into_iter().flatten();
        request.context.extend(
            inputs.map(|(name, value)| {
                (name.clone(), value.as_str().unwrap_or_default().to_string())
            }),
        );
        let brief = [
            ("constraints", &mut request.constraints),
            ("acceptance", &mut request.acceptance),
        ];
        for (name, items) in brief {
            items.retain(|_| declares(name));
        }
        let words = blueprints::by_name_words(&name, &digest);
        self.update_task(task, &mut |live| {
            live.record.runs_as = Some(words.clone());
            None
        });
        request.blueprint = Some(BlueprintRef { name, digest });
        request
    }
}

/// The inputs `graph` declares, each with whether a start must give it.
pub(crate) fn declared(graph: &Value) -> Vec<(String, bool)> {
    let inputs = graph.get("inputs").and_then(Value::as_array);
    inputs
        .into_iter()
        .flatten()
        .filter_map(|input| {
            let name = input.get("name").and_then(Value::as_str)?;
            let required = input.get("required").and_then(Value::as_bool);
            Some((name.to_string(), required.unwrap_or(false)))
        })
        .collect()
}

/// `agent` as the Agents page lists it.
fn summary(agent: &BlueprintAgent, copy: LeviathCopy) -> AgentSummary {
    AgentSummary {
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
    }
}

/// `agent` in the shape of a project agent's file, for its page: its name,
/// description and graph; nothing it was designed with.
fn as_specialist(agent: &BlueprintAgent) -> ProjectSpecialist {
    ProjectSpecialist {
        schema: SPECIALIST_SCHEMA,
        id: agent.name.clone(),
        name: saved_agents::display_name(&agent.name),
        description: agent.description.clone(),
        read_only: !changes_things(&agent.graph),
        focus: None,
        needs: Vec::new(),
        consumes: Vec::new(),
        produces: Vec::new(),
        regions: Vec::new(),
        route: None,
        model_reason: String::new(),
        graph: agent.graph.clone(),
        stages: Vec::new(),
        roles: Vec::new(),
        created_at: chrono::DateTime::<chrono::Utc>::UNIX_EPOCH,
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

/// The `specialists` region's lines for `agents`: each by its name, what
/// it does, and the inputs it declares beyond what PolyWright gives.
pub(crate) fn region_lines(agents: &[BlueprintAgent]) -> Vec<String> {
    agents
        .iter()
        .map(|agent| {
            let read_only = match changes_things(&agent.graph) {
                true => "",
                false => " (read-only)",
            };
            let inputs = agent.graph.get("inputs").and_then(Value::as_array);
            let own: Vec<String> = inputs
                .into_iter()
                .flatten()
                .filter_map(|input| {
                    let name = input.get("name").and_then(Value::as_str)?;
                    let required = input["required"].as_bool() == Some(true);
                    let about = input["description"].as_str().unwrap_or_default().trim();
                    let kind = input["type"]["kind"].as_str().unwrap_or("text");
                    let need = if required { "required" } else { "optional" };
                    let about = if about.is_empty() {
                        String::new()
                    } else {
                        format!(": {about}")
                    };
                    (!GIVEN.contains(&name)).then(|| format!("{name} ({kind}, {need}{about})"))
                })
                .collect();
            let takes = match own.is_empty() {
                true => String::new(),
                false => format!("; give in inputs: {}", own.join("; ")),
            };
            let task = match declared(&agent.graph)
                .iter()
                .any(|(name, _)| name == "task")
            {
                true => "",
                false => "; it takes no task input, so say the work through its inputs",
            };
            format!(
                "- {}: {}{read_only} (installed in Leviath{takes}{task})",
                agent.name, agent.description
            )
        })
        .collect()
}

#[cfg(test)]
mod tests;
