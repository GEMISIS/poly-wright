//! Changes to an agent's draft, as its page makes them: each a small edit
//! of its graph, the way Leviath reads it, and what changed in words.
//!
//! Turning on a tool that changes files or runs commands also lets the
//! agent ask for it, where the graph denied it; turning off the last stage
//! that used one denies it again. Every change still goes through the
//! design check before it is saved ([`polywright_core::agent_page`]).

use polywright_core::specialist::ProjectSpecialist;
use serde_json::{Map, Value, json};

use crate::views::agents::flow::title;

/// The tools that change files or run commands: turned on, they ask the
/// user first unless the graph already says otherwise.
pub(crate) const CHANGING: [&str; 4] = ["write_file", "edit_file", "shell", "bash"];

/// The stage `stage` of `graph`, if it has one.
fn stage_mut<'a>(graph: &'a mut Value, stage: &str) -> Option<&'a mut Map<String, Value>> {
    graph
        .get_mut("stages")?
        .as_array_mut()?
        .iter_mut()
        .filter_map(Value::as_object_mut)
        .find(|found| found.get("name").and_then(Value::as_str) == Some(stage))
}

/// The stage's `model` table, made when it has none.
fn model_mut(stage: &mut Map<String, Value>) -> &mut Map<String, Value> {
    let model = stage.entry("model").or_insert_with(|| json!({}));
    if !model.is_object() {
        *model = json!({});
    }
    model.as_object_mut().expect("made an object above")
}

/// Give `stage` the instructions `text`.
pub(crate) fn set_instructions(graph: &mut Value, stage: &str, text: &str) {
    if let Some(stage) = stage_mut(graph, stage) {
        stage.insert("system_prompt".to_string(), json!(text));
    }
}

/// Run `stage` on `models`, the first tried first, each by its bare name.
pub(crate) fn set_models(graph: &mut Value, stage: &str, models: &[String]) {
    if let Some(stage) = stage_mut(graph, stage) {
        let listed: Vec<Value> = models.iter().map(|model| json!({"model": model})).collect();
        model_mut(stage).insert("models".to_string(), Value::Array(listed));
    }
}

/// Have `stage`'s model think as hard as `effort`: `low`, `medium` or
/// `high`.
pub(crate) fn set_effort(graph: &mut Value, stage: &str, effort: &str) {
    if let Some(stage) = stage_mut(graph, stage) {
        model_mut(stage).insert("effort".to_string(), json!(effort));
    }
}

/// Cap `stage` at `turns`, or take its cap off.
pub(crate) fn set_turns(graph: &mut Value, stage: &str, turns: Option<u64>) {
    if let Some(stage) = stage_mut(graph, stage) {
        match turns {
            Some(turns) => stage.insert("max_iterations".to_string(), json!(turns)),
            None => stage.remove("max_iterations"),
        };
    }
}

/// Give `stage` the tool `tool`, or take it away. A tool that changes
/// files or runs commands, turned on where the graph denies it, asks the
/// user first; turned off in the last stage that has it, it is denied.
pub(crate) fn set_tool(graph: &mut Value, stage: &str, tool: &str, on: bool) {
    let Some(found) = stage_mut(graph, stage) else {
        return;
    };
    let tools = found.entry("tools").or_insert_with(|| json!([]));
    if !tools.is_array() {
        *tools = json!([]);
    }
    let tools = tools.as_array_mut().expect("made an array above");
    tools.retain(|named| named != tool);
    if on {
        tools.push(json!(tool));
    }
    if !CHANGING.contains(&tool) {
        return;
    }
    let used = graph["stages"]
        .as_array()
        .into_iter()
        .flatten()
        .any(|stage| {
            stage["tools"]
                .as_array()
                .is_some_and(|t| t.iter().any(|t| t == tool))
        });
    let Some(permissions) = graph
        .get_mut("tool_permissions")
        .and_then(Value::as_object_mut)
    else {
        return;
    };
    let level = permissions.get(tool).and_then(Value::as_str);
    match (used, level) {
        (true, Some("deny")) => permissions.insert(tool.to_string(), json!("ask")),
        (false, Some(_)) => permissions.insert(tool.to_string(), json!("deny")),
        _ => None,
    };
}

/// What changed from `before` to `after`, a phrase each: "Renamed it",
/// "Changed the brief stage's instructions".
pub(crate) fn changes(before: &ProjectSpecialist, after: &ProjectSpecialist) -> Vec<String> {
    let mut said = Vec::new();
    let fields = [
        (before.name != after.name, "Renamed it"),
        (
            before.description != after.description,
            "Changed what it does",
        ),
        (before.focus != after.focus, "Changed its focus"),
        (
            before.model_reason != after.model_reason,
            "Changed why it uses its models",
        ),
    ];
    said.extend(
        fields
            .iter()
            .filter(|(changed, _)| *changed)
            .map(|(_, words)| words.to_string()),
    );
    let stages = |graph: &Value| graph["stages"].as_array().cloned().unwrap_or_default();
    let (old, new) = (stages(&before.graph), stages(&after.graph));
    for stage in &new {
        let name = stage["name"].as_str().unwrap_or_default();
        let Some(was) = old.iter().find(|old| old["name"] == stage["name"]) else {
            continue;
        };
        let parts = [
            (
                was["system_prompt"] != stage["system_prompt"],
                "instructions",
            ),
            (was["model"]["models"] != stage["model"]["models"], "models"),
            (was["model"]["effort"] != stage["model"]["effort"], "effort"),
            (was["tools"] != stage["tools"], "tools"),
            (
                was["max_iterations"] != stage["max_iterations"],
                "turn limit",
            ),
        ];
        let changed: Vec<&str> = parts
            .iter()
            .filter(|(c, _)| *c)
            .map(|(_, part)| *part)
            .collect();
        if !changed.is_empty() {
            let stage = title(name).to_lowercase();
            said.push(format!(
                "Changed the {stage} stage's {}",
                and_list(&changed)
            ));
        }
    }
    let rest = |graph: &Value| {
        let mut graph = graph.clone();
        if let Some(table) = graph.as_object_mut() {
            table.remove("stages");
            table.remove("tool_permissions");
        }
        graph
    };
    let structure = rest(&before.graph) != rest(&after.graph)
        || old.len() != new.len()
        || old.iter().zip(&new).any(|(a, b)| a["name"] != b["name"]);
    if structure {
        said.push("Changed how its stages connect".to_string());
    }
    said
}

/// `parts` joined as a list in words: `a`, `a and b`, `a, b and c`.
fn and_list(parts: &[&str]) -> String {
    match parts {
        [] => String::new(),
        [one] => one.to_string(),
        [first @ .., last] => format!("{} and {last}", first.join(", ")),
    }
}

/// What a change from `before` to `after` says, for its version and the
/// ledger; "Changed it" when no part of it has words of its own.
pub(crate) fn summary(before: &ProjectSpecialist, after: &ProjectSpecialist) -> String {
    let said = changes(before, after);
    match said.is_empty() {
        true => "Changed it".to_string(),
        false => said.join("; "),
    }
}

#[cfg(test)]
mod tests;
