//! Declaring what a task sends.
//!
//! Every piece of context a specialist gets is a named input bound to a
//! region of its own, never text folded into the task. A built-in graph
//! declares its inputs in its own file, and a launch that sends one it does
//! not is refused. A project agent's graph is the model's design, which
//! can't know every input PolyWright may send later (the items a panel
//! dispatches, the live view protocol, how much to consult the user), so
//! the inputs a task actually sends are declared on its copy of the graph
//! first, each with a pinned region.
//!
//! This is the safety net behind the design-time declarations of
//! [`crate::regions`]: an agent saved before a rule existed, or one the user
//! edited by hand, still launches. It stays because a saved agent is a file
//! the user may change, and the cost is one check of the graph per launch.

use serde_json::{Value, json};

/// What each input PolyWright sends is, and the share of the window its
/// region gets; any other gets [`OTHER`].
const KNOWN: [(&str, &str, &str); 9] = [
    (
        "items",
        "3%",
        "The project's items this task works on, one per line. Their files are attached, or listed to read when they don't fit.",
    ),
    (
        "panel",
        "1%",
        "The title of the panel the user started this task from.",
    ),
    (
        "live_view_protocol",
        "4%",
        "How to check and build a live app view's client: the protocol text.",
    ),
    (
        "autonomy",
        "1%",
        "How much the user wants to be consulted: their autonomy level and rules, in words.",
    ),
    (
        "maintained",
        "1%",
        "The files the project's panels show, and the panel each feeds.",
    ),
    (
        "media",
        "2%",
        "Which models make and read the project's media, and which agents.",
    ),
    (
        "drawing",
        "2%",
        "How to draw the pictures the project's kinds set rules for.",
    ),
    (
        "focus",
        "1%",
        "What this work centres on, in words (the agent's focus and this task's), and how to \
         treat it: where the work centres, never a limit on what to change.",
    ),
    (
        "project_map",
        "4%",
        "Where things live in the project, as orientation: what each top-level area holds, its \
         workflows and conventions. Not a limit on what to change.",
    ),
];

/// The share and the description of an input not in [`KNOWN`].
const OTHER: (&str, &str) = ("2%", "Context PolyWright gives this agent.");

/// The share and the description of the input `name`: what PolyWright says
/// it is, or the generic words. One table serves both the design-time
/// declarations ([`crate::regions::declare_inputs`]) and this launch-time
/// safety net, so a design and a launch never disagree.
pub(crate) fn known(name: &str) -> (&'static str, &'static str) {
    KNOWN
        .iter()
        .find(|(known, ..)| *known == name)
        .map_or(OTHER, |(_, share, about)| (share, about))
}

/// Declare, on `graph`, each input of `context` with text that it does not
/// declare yet: a text input bound to a pinned region of the same name,
/// unless that region exists. `task` is never declared here. A graph with
/// no layout is left as it is, and the launch says what it lacks.
pub(crate) fn declare_context(graph: &mut Value, context: &[(String, String)]) {
    for (name, text) in context {
        if name == "task" || text.trim().is_empty() || declares(&graph["inputs"], name) {
            continue;
        }
        let (share, about) = known(name);
        let Some(regions) = graph
            .get_mut("layout")
            .and_then(|layout| layout.get_mut("regions"))
            .and_then(Value::as_array_mut)
        else {
            continue;
        };
        if !regions.iter().any(|region| region["name"] == name.as_str()) {
            regions.push(json!({
                "name": name, "kind": "pinned", "budget": share, "volatility": "stable",
            }));
        }
        let input = json!({
            "name": name,
            "type": {"kind": "text", "multiline": true},
            "description": about,
            "binds": [{"region": name}],
        });
        match graph.get_mut("inputs").and_then(Value::as_array_mut) {
            Some(inputs) => inputs.push(input),
            None => graph["inputs"] = json!([input]),
        }
    }
}

/// Whether `inputs`, a graph's input list, has one named `name`.
fn declares(inputs: &Value, name: &str) -> bool {
    inputs
        .as_array()
        .is_some_and(|inputs| inputs.iter().any(|input| input["name"] == name))
}

#[cfg(test)]
mod tests;
