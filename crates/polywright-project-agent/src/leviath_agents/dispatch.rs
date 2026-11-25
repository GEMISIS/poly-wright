//! Dispatching an agent installed in Leviath: its inputs checked before
//! anything starts, and its run started by name.
//!
//! The Project Agent gives an installed agent text values for the inputs
//! it declares, by name ([`Service::inputs_problem`]). Everything wrong is
//! said as the tool's error, never left for Leviath to refuse at start: a
//! name it doesn't declare, one PolyWright sends itself (`task`,
//! `project`, `request`, `constraints`, `acceptance`), a required input
//! missing, an input that isn't text (PolyWright gives text alone), and
//! any argument an installed agent takes no part of (items, a target,
//! panels, a live view, a focus...).

use std::sync::Arc;

use polywright_backend::tools::DispatchArgs;
use polywright_backend::{BlueprintRef, TaskRequest};
use polywright_core::graph_inputs::{self, TASK};
use polywright_core::{ConversationId, TaskId, blueprints};
use serde_json::{Value, json};

use super::as_definition;
use crate::service::Service;
use crate::tasks::After;

/// Where an installed agent's dispatch is kept on the graph its task holds,
/// which is never sent: its name, the revision dispatched, and the inputs
/// given.
pub(crate) const INSTALLED_KEY: &str = "polywright_installed";

/// The inputs PolyWright sends every task itself, which an installed agent
/// receives when it declares them, and which `inputs` may not name.
pub(crate) const GIVEN: [&str; 5] = [TASK, "project", "request", "constraints", "acceptance"];

/// Why PolyWright can't start an agent whose graph is `graph`, if it can't:
/// it declares no inputs, so PolyWright has nowhere to put the work, or it
/// requires an input that isn't text.
pub(crate) fn unstartable(graph: &Value) -> Option<String> {
    let declared = graph_inputs::declared(graph);
    if declared.is_empty() {
        return Some("it declares no inputs to hand it work through".to_string());
    }
    let typed = declared
        .iter()
        .find(|input| input.required && !input.is_text())?;
    Some(format!(
        "it requires its {} input as {}, and PolyWright gives text alone",
        typed.name, typed.kind
    ))
}

/// The arguments of `args` an installed agent takes no part of, by name.
fn not_taken(args: &DispatchArgs) -> Vec<&'static str> {
    [
        ("items", !args.items.is_empty()),
        ("target", args.target.is_some()),
        ("slot", args.slot.is_some()),
        ("animation", args.animation.is_some()),
        ("new_panels", !args.new_panels.is_empty()),
        ("live_view", args.live_view),
        ("count", args.count.is_some()),
        ("missing", args.missing),
        ("focus", args.focus.is_some()),
        ("ambiguous", args.ambiguous),
    ]
    .into_iter()
    .filter_map(|(name, given)| given.then_some(name))
    .collect()
}

impl Service {
    /// Every agent a task can be dispatched to: the built-ins, the
    /// project's own, then those installed in Leviath, by id.
    pub(crate) fn known_agents(&self) -> Vec<String> {
        let built_in = self
            .catalog
            .specialists
            .iter()
            .map(|known| known.id.clone());
        let own = self.project_specialists().into_iter().map(|known| known.id);
        let hooked = self.hooked_agents().into_iter().map(|known| known.id);
        let installed = self.installed_agents().into_iter().map(|known| known.name);
        built_in.chain(own).chain(hooked).chain(installed).collect()
    }

    /// Whether `id` names an agent a task can be dispatched to.
    pub(crate) fn knows_agent(&self, id: &str) -> bool {
        self.catalog.specialist(id).is_some()
            || self.project_specialist(id).is_some()
            || self.hooked(id).is_some()
            || self.installed_agent(id).is_some()
    }

    /// Why `args` can't go to its agent as it is, if it can't: only an
    /// installed agent takes `inputs`, and an installed agent takes text
    /// values for the inputs it declares and nothing else
    /// ([`super::dispatch`]).
    pub(crate) fn inputs_problem(&self, args: &DispatchArgs) -> Option<String> {
        let id = &args.specialist;
        // A hooked-up agent's inputs are its hookup's to fill ([`crate::run`]).
        if let Some(hookup) = self.hooked(id) {
            return self.hooked_problem(&hookup, args);
        }
        let Some(agent) = self.installed_agent(id) else {
            return (!args.inputs.is_empty()).then(|| {
                format!(
                    "Only an agent installed in Leviath takes inputs; give \"{id}\" its work in \
                     task."
                )
            });
        };
        if let Some(why) = unstartable(&agent.graph) {
            return Some(format!("PolyWright can't start \"{id}\": {why}."));
        }
        let declared = graph_inputs::declared(&agent.graph);
        let names: Vec<&str> = declared.iter().map(|input| input.name.as_str()).collect();
        let not_taken = not_taken(args);
        if !not_taken.is_empty() {
            return Some(format!(
                "\"{id}\" is installed in Leviath, so it takes only the inputs it declares, not \
                 {}: hand it what it needs through its inputs.",
                not_taken.join(", ")
            ));
        }
        if let Some(name) = args
            .inputs
            .keys()
            .find(|name| GIVEN.contains(&name.as_str()))
        {
            return Some(format!(
                "Don't name \"{name}\" in inputs: PolyWright sends {} itself. Put the work in \
                 task, and the brief in constraints and acceptance.",
                GIVEN.join(", ")
            ));
        }
        let mut given = args.inputs.keys();
        if let Some(name) = given.find(|name| !names.contains(&name.as_str())) {
            return Some(format!(
                "\"{id}\" declares no input named \"{name}\". It takes: {}.",
                names.join(", ")
            ));
        }
        let typed = declared
            .iter()
            .find(|input| !input.is_text() && args.inputs.contains_key(&input.name));
        if let Some(typed) = typed {
            return Some(format!(
                "\"{id}\"'s {} input takes {} values, and PolyWright gives text alone: leave it \
                 out.",
                typed.name, typed.kind
            ));
        }
        let supplied = |name: &str| match name {
            "constraints" => !args.constraints.is_empty(),
            "acceptance" => !args.acceptance.is_empty(),
            name => GIVEN.contains(&name) || args.inputs.contains_key(name),
        };
        let missing: Vec<&str> = declared
            .iter()
            .filter(|input| input.required && !supplied(&input.name))
            .map(|input| input.name.as_str())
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
    ) -> Result<TaskId, String> {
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
        self.begin_call(id, call, args, after, definition)
    }

    /// Name the installed agent `request` starts, when it starts one: by
    /// its name, pinned to the revision dispatched, with the inputs given
    /// (in place of any context of the same name), and only the context it
    /// declares an input for. Its task records that it runs as installed.
    pub(crate) fn name_installed(&self, task: &TaskId, mut request: TaskRequest) -> TaskRequest {
        let installed = request
            .graph
            .as_object_mut()
            .and_then(|graph| graph.remove(INSTALLED_KEY));
        let Some(installed) = installed else {
            return request;
        };
        let text = |key: &str| installed[key].as_str().unwrap_or_default().to_string();
        let (name, digest) = (text("name"), text("digest"));
        let declared = graph_inputs::names(&request.graph);
        let inputs: Vec<(String, String)> = installed["inputs"]
            .as_object()
            .into_iter()
            .flatten()
            .map(|(name, value)| (name.clone(), value.as_str().unwrap_or_default().to_string()))
            .collect();
        request.context.retain(|(name, _)| {
            declared.contains(name) && !inputs.iter().any(|(given, _)| given == name)
        });
        request.context.extend(inputs);
        let brief = [
            ("constraints", &mut request.constraints),
            ("acceptance", &mut request.acceptance),
        ];
        for (name, items) in brief {
            items.retain(|_| declared.contains(name));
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
