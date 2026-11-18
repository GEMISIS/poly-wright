//! An agent's run graph as a flow the user can read: each stage with the
//! model it runs on and what it may do, and each way from one stage to the
//! next in plain words ("once the brief is written").
//!
//! [`stages`] and [`steps`] read the graph as Leviath runs it; [`diagram`]
//! lays them out as a flowchart, which the page draws as a panel's graph
//! looks ([`crate::views::graph`]).

use pipeui_graph::{Arrows, Direction, Edge, Flowchart, Node, Shape, Stroke};
use polywright_core::specialist::{picked_per_task, stage_models};
use serde_json::{Value, json};

use super::words;

/// What a stage that uses no tools may do.
const NO_TOOLS: &str = "Uses no tools";

/// The tool a stage hands the run's answer back with.
const SUBMIT: &str = "submit_output";

/// What a stage whose only tool hands its answer back does.
pub(crate) const HANDS_BACK: &str = "Hands back its result";

/// One stage, as the page shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Stage {
    /// Its name in the graph, such as `plan_shots`.
    pub(crate) name: String,
    /// Its name to show: `Plan shots`.
    pub(crate) title: String,
    /// What it does, in the graph's words; empty when it says nothing.
    pub(crate) description: String,
    /// The models it runs on, the first tried first.
    pub(crate) models: Vec<String>,
    /// How hard its model thinks: `low`, `medium` or `high`, when it says.
    pub(crate) effort: Option<String>,
    /// Its tools, as the graph names them.
    pub(crate) tools: Vec<String>,
    /// What its tools let it do, in plain words.
    pub(crate) abilities: String,
    /// The most turns it takes, when it caps them.
    pub(crate) turns: Option<u64>,
    /// How many times the run may come back to it, when it caps that.
    pub(crate) revisits: Option<u64>,
    /// Its instructions to its model.
    pub(crate) instructions: String,
    /// Whether the run starts here.
    pub(crate) entry: bool,
    /// Whether it hands the run's answer back.
    pub(crate) output: bool,
}

/// One way from a stage to the next.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Step {
    /// The stage it leaves, by name.
    pub(crate) from: String,
    /// The stage it goes to, by name.
    pub(crate) to: String,
    /// When it is taken, in plain words.
    pub(crate) words: String,
    /// Whether it is a way out when something goes wrong, rather than the
    /// way the work normally goes.
    pub(crate) fallback: bool,
}

/// A stage's name to show: `Plan shots` for `plan_shots`.
pub(crate) fn title(name: &str) -> String {
    words::sentence(name.replace(['_', '-'], " ").trim())
}

/// The array under `key` in `value`, or nothing.
fn array<'a>(value: &'a Value, key: &str) -> &'a [Value] {
    value
        .get(key)
        .and_then(Value::as_array)
        .map_or(&[], Vec::as_slice)
}

/// The text under `key` in `value`, or nothing.
fn text(value: &Value, key: &str) -> String {
    value
        .get(key)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

/// Every stage of `graph`, in its order.
pub(crate) fn stages(graph: &Value) -> Vec<Stage> {
    let entry = graph.get("entry").and_then(Value::as_str);
    let named = stage_models(graph);
    array(graph, "stages")
        .iter()
        .zip(named)
        .map(|(stage, named)| {
            let tools: Vec<String> = array(stage, "tools")
                .iter()
                .filter_map(Value::as_str)
                .map(str::to_string)
                .collect();
            // Its own tools under the graph's permissions say what it may do.
            let alone = json!({
                "tool_permissions": graph.get("tool_permissions").cloned().unwrap_or(Value::Null),
                "stages": [stage],
            });
            let output = stage.get("mode").and_then(Value::as_str) == Some("output")
                || stage.get("require_output").and_then(Value::as_bool) == Some(true);
            // A stage whose only tool hands its answer back says so.
            let abilities = match words::abilities(&alone).as_str() {
                NO_TOOLS if tools.iter().any(|tool| tool == SUBMIT) => HANDS_BACK.to_string(),
                said => said.to_string(),
            };
            Stage {
                title: title(&named.stage),
                entry: entry == Some(named.stage.as_str()),
                name: named.stage,
                description: text(stage, "description"),
                // Picked for each task, it says so where its model is.
                models: match picked_per_task(stage) {
                    true => vec![words::PICKED.to_owned()],
                    false => named.models,
                },
                effort: stage["model"]
                    .get("effort")
                    .and_then(Value::as_str)
                    .map(str::to_string),
                abilities,
                tools,
                turns: stage.get("max_iterations").and_then(Value::as_u64),
                revisits: stage.get("max_revisits").and_then(Value::as_u64),
                instructions: text(stage, "system_prompt"),
                output,
            }
        })
        .collect()
}

/// Every way from one stage to another in `graph`, in its order.
pub(crate) fn steps(graph: &Value) -> Vec<Step> {
    array(graph, "edges")
        .iter()
        .map(|edge| {
            let (words, fallback) = step_words(edge);
            Step {
                from: text(edge, "from"),
                to: text(edge, "to"),
                words,
                fallback,
            }
        })
        .collect()
}

/// When `edge` is taken, in plain words, and whether it is a way out when
/// something goes wrong: "once the brief is written" for a gate on the
/// `brief` region, "if it fails" for an error.
pub(crate) fn step_words(edge: &Value) -> (String, bool) {
    let when = edge.get("when").and_then(Value::as_str).unwrap_or("always");
    let fallback = match when {
        "error" => Some("if it fails"),
        "max_iterations" => Some("if it runs out of turns"),
        "stuck" => Some("if it gets stuck"),
        "dead_end" => Some("if nothing else fits"),
        _ => None,
    };
    if let Some(words) = fallback {
        return (words.to_string(), true);
    }
    let written: Vec<String> = array(&edge["gate"], "require_regions")
        .iter()
        .filter_map(Value::as_str)
        .map(|region| region.replace(['_', '-'], " "))
        .collect();
    let words = match (written.as_slice(), when) {
        ([one], _) => format!("once the {one} is written"),
        ([first @ .., last], _) if !first.is_empty() => {
            format!("once the {} and {last} are written", first.join(", "))
        }
        (_, "llm_choice") => "when it chooses to".to_string(),
        _ => "when it's done".to_string(),
    };
    (words, false)
}

/// What a stage's box says under its name: its first model, with how many
/// fall back after it, and how hard it thinks; then what it may do.
fn box_text(stage: &Stage) -> String {
    let model = match stage.models.as_slice() {
        [] => "Your default model".to_string(),
        [one] => one.clone(),
        [first, rest @ ..] => format!("{first} (+{} fallback)", rest.len()),
    };
    let model = match &stage.effort {
        Some(effort) => format!("{model} · {effort}"),
        None => model,
    };
    format!("{model}\n{}", stage.abilities)
}

/// `graph` as a flowchart, left to right: a rounded box per stage (its
/// title over what it runs on and may do), and an arrow per way on between
/// stages, labeled in plain words, dotted when it is a way out.
pub(crate) fn diagram(graph: &Value) -> Flowchart {
    let stages = stages(graph);
    let nodes: Vec<Node> = stages
        .iter()
        .map(|stage| Node {
            id: stage.name.clone(),
            label: format!("{}\n{}", stage.title, box_text(stage)),
            shape: Shape::Rounded,
            tone: None,
            subgraph: None,
            link: None,
        })
        .collect();
    let at = |name: &str| stages.iter().position(|stage| stage.name == name);
    let edges = steps(graph)
        .into_iter()
        .filter_map(|step| {
            Some(Edge {
                from: at(&step.from)?,
                to: at(&step.to)?,
                label: Some(step.words),
                stroke: match step.fallback {
                    true => Stroke::Dotted,
                    false => Stroke::Solid,
                },
                arrows: Arrows::End,
                length: 1,
            })
        })
        .collect();
    Flowchart {
        direction: Direction::LeftRight,
        nodes,
        edges,
        subgraphs: Vec::new(),
    }
}

#[cfg(test)]
mod tests;
