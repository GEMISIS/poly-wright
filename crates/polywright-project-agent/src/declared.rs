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
const KNOWN: [(&str, &str, &str); 13] = [
    (
        crate::copied::COPIED,
        "3%",
        "The items copied for this task, one per line: what to place where the task says, \
         with propose_copy, never what to change. Their files are attached, or listed to read \
         when they don't fit.",
    ),
    (
        "constraints",
        "1%",
        "What the task must not do, one per line.",
    ),
    (
        "acceptance",
        "1%",
        "How to tell the task is done, one criterion per line.",
    ),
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
        crate::pass_over::LEFT_OUT,
        "1%",
        "Which models this run left out of a stage, and which model the stage starts on.",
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
        if name == "task" || text.trim().is_empty() {
            continue;
        }
        declare(graph, name);
        if NOT_FOR_MAKERS.contains(&name.as_str()) {
            hide_from_makers(graph, name);
        }
    }
}

/// Inputs declared at launch that a stage making media never sees: notes
/// for the stages that brief and report on it, which a media model would
/// only take into what it makes.
const NOT_FOR_MAKERS: [&str; 2] = [crate::pass_over::LEFT_OUT, crate::copied::COPIED];

/// Hide `name` from every stage of `graph` that makes media: those that
/// hide the `items` input PolyWright declares on every agent
/// ([`crate::repair::media_stages`]).
fn hide_from_makers(graph: &mut Value, name: &str) {
    let stages = graph.get_mut("stages").and_then(Value::as_array_mut);
    for stage in stages.into_iter().flatten() {
        let Some(hide) = stage.get_mut("hide").and_then(Value::as_array_mut) else {
            continue;
        };
        let hides = |input: &str| hide.iter().any(|known| known == input);
        if hides(crate::items::ITEMS) && !hides(name) {
            hide.push(json!(name));
        }
    }
}

/// Declare, on `graph`, the brief's `constraints` and `acceptance` when
/// the task has any and the graph does not declare them: the launch sends
/// each as the input of its name, and a design that left them out (or an
/// agent saved before they were declared) still launches.
pub(crate) fn declare_brief(graph: &mut Value, constraints: &[String], acceptance: &[String]) {
    for (name, lines) in [("constraints", constraints), ("acceptance", acceptance)] {
        if lines.iter().any(|line| !line.trim().is_empty()) {
            declare(graph, name);
        }
    }
}

/// Declare the text input `name` on `graph`, bound to a pinned region of
/// the same name, unless the graph declares it already.
fn declare(graph: &mut Value, name: &str) {
    if polywright_core::graph_inputs::names(graph).contains(name) {
        return;
    }
    let (share, about) = known(name);
    let Some(regions) = graph
        .get_mut("layout")
        .and_then(|layout| layout.get_mut("regions"))
        .and_then(Value::as_array_mut)
    else {
        return;
    };
    if !regions.iter().any(|region| region["name"] == name) {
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

#[cfg(test)]
mod tests;
