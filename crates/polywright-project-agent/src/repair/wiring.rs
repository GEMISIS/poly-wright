//! Repairing how a design's graph is put together, in code, before Leviath
//! reads it: the mistakes a model makes in its inputs, edges and stages
//! that have one right answer, each fixed the same way every time, so a
//! design never goes back to the agent creator (a whole new run) for them.
//!
//! - **Nulls** ([`nulls`]): a field written `null` is left out, which is
//!   what the model meant; Leviath refuses a `null` where it wants a list.
//! - **Inputs** ([`inputs`]): an input with no `name` takes the region it
//!   binds, or the declared input its description names; one with no
//!   `type` is text, and one with no `binds` binds the region of its name.
//! - **Edge conditions** ([`conditions`]): a `when` Leviath doesn't know
//!   becomes the one it means (`"failure"` is `error`), else `llm_choice`,
//!   its words kept in the edge's hint for the model to choose by.
//! - **Edge names** ([`edge_names`]): every edge has a name, unique among
//!   the edges leaving its stage.
//! - **The output stage** ([`output_stage`]): a graph with none has the
//!   stages that can hand back made into output stages, else the report
//!   stage the agent creator's prompt describes added and wired in.
//! - **Unreachable stages** ([`reachable`]): one no edge leads to is wired
//!   from the stages left with no way on (else the stage before it); one
//!   that also leads nowhere is dropped, a leftover such as a second check.

use std::collections::{HashSet, VecDeque};

use serde_json::{Map, Value, json};

/// The conditions Leviath takes an edge on.
pub(crate) const CONDITIONS: [&str; 6] = [
    "always",
    "error",
    "max_iterations",
    "llm_choice",
    "dead_end",
    "stuck",
];

/// The conditions that follow a stage's failure or limit, not its work.
const FAILURES: [&str; 4] = ["error", "dead_end", "max_iterations", "stuck"];

/// Other words a model writes for a condition, by the condition.
const CONDITION_WORDS: [(&str, &[&str]); 4] = [
    (
        "error",
        &[
            "failure",
            "fail",
            "failed",
            "fails",
            "errored",
            "on_error",
            "exception",
        ],
    ),
    ("dead_end", &["deadend", "blocked", "no_route", "nowhere"]),
    (
        "max_iterations",
        &[
            "max_iteration",
            "max_iters",
            "iteration_limit",
            "iterations",
            "limit",
        ],
    ),
    (
        "always",
        &[
            "default",
            "next",
            "done",
            "success",
            "succeeded",
            "complete",
            "completed",
            "normal",
            "ok",
        ],
    ),
];

/// The inputs every project agent takes, which an unnamed input's
/// description may name.
const KNOWN_INPUTS: [&str; 6] = [
    "task",
    "constraints",
    "acceptance",
    "project",
    "request",
    "autonomy",
];

/// The report stage added to a graph with no output stage.
const REPORT: &str = "report";

/// What the added report stage hands back.
const REPORT_INSTRUCTIONS: &str = "Sections, in order: Done; Files; Beyond the focus (what it \
    changed outside its focus, and why, or \"Nothing.\"); Not done. At most about 300 words.";

/// The added report stage's prompt.
const REPORT_PROMPT: &str = "You work for PolyWright. Report what this run did, from the \
    regions you see: what was done, the files it made or changed, anything beyond its focus and \
    why, and what is not done. If an error report is there, say first what failed. Never claim \
    work the regions do not show. Call submit_output once.";

/// Every repair, in the order they build on each other. Says what each
/// changed, one note per change.
pub(crate) fn wiring(graph: &mut Value) -> Vec<String> {
    if !graph.is_object() {
        return Vec::new();
    }
    let mut notes = nulls(graph);
    notes.extend(inputs(graph));
    notes.extend(conditions(graph));
    notes.extend(edge_names(graph));
    notes.extend(output_stage(graph));
    notes.extend(reachable(graph));
    notes
}

/// Leave out every field of the graph, its inputs, regions, stages and
/// edges written `null`.
pub(crate) fn nulls(graph: &mut Value) -> Vec<String> {
    let mut notes = Vec::new();
    let mut clear = |at: &str, table: &mut Map<String, Value>| {
        let empty: Vec<String> = table
            .iter()
            .filter(|(_, value)| value.is_null())
            .map(|(key, _)| key.clone())
            .collect();
        for key in empty {
            table.remove(&key);
            notes.push(format!("Left out {at}`{key}`, written null."));
        }
    };
    graph
        .as_object_mut()
        .into_iter()
        .for_each(|table| clear("", table));
    for list in ["inputs", "stages", "edges"] {
        for (index, item) in objects(graph, &[list]).enumerate() {
            clear(&format!("{list}[{index}]."), item);
        }
    }
    if let Some(layout) = graph.get_mut("layout").and_then(Value::as_object_mut) {
        clear("layout.", layout);
    }
    for (index, region) in objects(graph, &["layout", "regions"]).enumerate() {
        clear(&format!("layout.regions[{index}]."), region);
    }
    notes
}

/// Name, type and bind each input that lacks one, as [`wiring`] says.
pub(crate) fn inputs(graph: &mut Value) -> Vec<String> {
    let regions = names(graph, &["layout", "regions"]);
    let mut taken = names(graph, &["inputs"]);
    let mut notes = Vec::new();
    for (index, input) in objects(graph, &["inputs"]).enumerate() {
        let named = input.get("name").and_then(Value::as_str);
        if named.is_none_or(str::is_empty) {
            let Some(name) = input_name(input, &regions, &taken) else {
                continue;
            };
            notes.push(format!("Named inputs[{index}] \"{name}\"."));
            taken.push(name.clone());
            input.insert("name".to_string(), json!(name));
        }
        let name = input["name"].as_str().unwrap_or_default().to_string();
        if !input.contains_key("type") {
            input.insert(
                "type".to_string(),
                json!({"kind": "text", "multiline": true}),
            );
            notes.push(format!("Gave the input {name} the text type."));
        }
        if !input.contains_key("binds") && regions.contains(&name) {
            input.insert("binds".to_string(), json!([{"region": name}]));
            notes.push(format!("Bound the input {name} to its region."));
        }
    }
    notes
}

/// The name an unnamed `input` takes: the region it binds, else the first
/// known input its description names that has a region, never one `taken`.
fn input_name(input: &Map<String, Value>, regions: &[String], taken: &[String]) -> Option<String> {
    let free = |name: &String| !taken.contains(name);
    let bound = input
        .get("binds")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|slot| slot["region"].as_str())
        .map(str::to_string)
        .find(free);
    let said = || {
        let description = input
            .get("description")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_ascii_lowercase();
        let words: Vec<&str> = description
            .split(|c: char| !c.is_ascii_alphanumeric())
            .collect();
        words
            .iter()
            .find(|word| KNOWN_INPUTS.contains(word) && regions.iter().any(|r| r == *word))
            .map(|word| word.to_string())
            .filter(free)
    };
    bound.or_else(said)
}

/// Make each edge's `when` one Leviath takes, as [`wiring`] says.
pub(crate) fn conditions(graph: &mut Value) -> Vec<String> {
    let mut notes = Vec::new();
    for (index, edge) in objects(graph, &["edges"]).enumerate() {
        let Some(when) = edge.get("when").and_then(Value::as_str).map(str::to_string) else {
            continue;
        };
        if CONDITIONS.contains(&when.as_str()) {
            continue;
        }
        let meant = condition(&when);
        if meant == "llm_choice" {
            let hint = edge.get("hint").and_then(Value::as_str).unwrap_or_default();
            let hint = match hint.trim().is_empty() {
                true => format!("Take this edge when: {when}"),
                false => format!("{} Take it when: {when}", hint.trim()),
            };
            edge.insert("hint".to_string(), json!(hint));
        }
        edge.insert("when".to_string(), json!(meant));
        notes.push(format!("Made edges[{index}]'s when \"{when}\" {meant}."));
    }
    notes
}

/// The condition `when` means: itself spelled as Leviath spells it, a
/// condition it is another word for, else `llm_choice`.
pub(crate) fn condition(when: &str) -> &'static str {
    let spelled: String = when
        .trim()
        .to_ascii_lowercase()
        .chars()
        .map(|c| match c.is_ascii_alphanumeric() {
            true => c,
            false => '_',
        })
        .collect();
    let spelled = spelled.trim_matches('_');
    let exact = CONDITIONS.iter().find(|known| **known == spelled);
    let other = || {
        CONDITION_WORDS
            .iter()
            .find(|(_, words)| words.contains(&spelled))
            .map(|(known, _)| known)
    };
    exact.or_else(other).copied().unwrap_or("llm_choice")
}

/// Name each unnamed edge after where it goes, and rename each edge whose
/// name another edge leaving the same stage already has.
pub(crate) fn edge_names(graph: &mut Value) -> Vec<String> {
    let mut seen: Vec<(String, String)> = Vec::new();
    let mut notes = Vec::new();
    for (index, edge) in objects(graph, &["edges"]).enumerate() {
        let field = |key: &str| edge.get(key).and_then(Value::as_str);
        let from = field("from").unwrap_or_default().to_string();
        let given = field("name").unwrap_or_default();
        let base = match given.is_empty() {
            true => format!("to_{}", field("to").unwrap_or("next")),
            false => given.to_string(),
        };
        let mut name = base.clone();
        let mut count = 1;
        while seen.contains(&(from.clone(), name.clone())) {
            count += 1;
            name = format!("{base}_{count}");
        }
        if name != given {
            notes.push(format!("Named edges[{index}] \"{name}\"."));
            edge.insert("name".to_string(), json!(name));
        }
        seen.push((from, name));
    }
    notes
}

/// Whether `stage` hands the run's answer back.
fn is_output(stage: &Value) -> bool {
    stage["mode"] == "output" || stage["require_output"] == true
}

/// Whether `stage` can hand something back: it calls submit_output, or
/// declares an output.
fn hands_back(stage: &Value) -> bool {
    let submits = stage["tools"]
        .as_array()
        .is_some_and(|tools| tools.iter().any(|tool| tool == "submit_output"));
    submits || stage["output"].is_object()
}

/// Give a graph with no output stage one, as [`wiring`] says.
pub(crate) fn output_stage(graph: &mut Value) -> Vec<String> {
    let Some(stages) = graph.get_mut("stages").and_then(Value::as_array_mut) else {
        return Vec::new();
    };
    if stages.is_empty() || stages.iter().any(is_output) {
        return Vec::new();
    }
    let mut notes = Vec::new();
    for stage in stages.iter_mut().filter(|stage| hands_back(stage)) {
        make_output(stage);
        let name = stage["name"].as_str().unwrap_or_default();
        notes.push(format!("Made the stage {name} an output stage."));
    }
    if !notes.is_empty() {
        return notes;
    }
    let taken = names(graph, &["stages"]);
    let name = [REPORT, "final_report", "run_report"]
        .into_iter()
        .find(|name| !taken.iter().any(|known| known == name))
        .unwrap_or("report_output");
    let model = graph["stages"]
        .as_array()
        .and_then(|stages| stages.last())
        .and_then(|last| last.get("model"))
        .cloned();
    let mut report = json!({
        "name": name,
        "description": "Report what the run did",
        "mode": "output",
        "tools": ["submit_output"],
        "max_iterations": 8,
        "allow_complete": true,
        "require_output": true,
        "output": {"format": "markdown", "instructions": REPORT_INSTRUCTIONS},
        "system_prompt": REPORT_PROMPT,
    });
    if let Some(model) = model {
        report["model"] = model;
    }
    let ends: Vec<String> = taken
        .iter()
        .filter(|stage| !leads_on(graph, stage))
        .cloned()
        .collect();
    let failing: Vec<String> = taken
        .iter()
        .filter(|stage| !has_edge(graph, stage, "error"))
        .cloned()
        .collect();
    graph["stages"]
        .as_array_mut()
        .into_iter()
        .for_each(|stages| stages.push(report.clone()));
    for stage in &ends {
        let edge =
            json!({"name": name, "from": stage, "to": name, "hint": "The work is done: report it"});
        push_edge(graph, edge);
    }
    for stage in &failing {
        let edge =
            json!({"name": format!("{name}_error"), "from": stage, "to": name, "when": "error"});
        push_edge(graph, edge);
    }
    notes.push(format!(
        "Added the output stage {name}, which reports, and led the stages to it."
    ));
    notes
}

/// Make `stage` an output stage that hands back with submit_output.
fn make_output(stage: &mut Value) {
    stage["mode"] = json!("output");
    stage["require_output"] = json!(true);
    stage["allow_complete"] = json!(true);
    match stage.get_mut("tools").and_then(Value::as_array_mut) {
        Some(tools) if tools.iter().any(|tool| tool == "submit_output") => {}
        Some(tools) => tools.push(json!("submit_output")),
        None => stage["tools"] = json!(["submit_output"]),
    }
}

/// Whether `stage` has an edge on to another stage that its work takes
/// (not one taken on a failure or a limit).
fn leads_on(graph: &Value, stage: &str) -> bool {
    edges(graph).any(|edge| {
        edge["from"] == stage
            && edge["to"] != stage
            && !edge["when"]
                .as_str()
                .is_some_and(|when| FAILURES.contains(&when))
    })
}

/// Whether `stage` has an edge out taken `when`.
fn has_edge(graph: &Value, stage: &str, when: &str) -> bool {
    edges(graph).any(|edge| edge["from"] == stage && edge["when"] == when)
}

/// Add `edge` to the graph's edges.
fn push_edge(graph: &mut Value, edge: Value) {
    match graph.get_mut("edges").and_then(Value::as_array_mut) {
        Some(edges) => edges.push(edge),
        None => graph["edges"] = json!([edge]),
    }
}

/// Wire in, or drop, each stage the entry doesn't reach, as [`wiring`]
/// says; a graph with no entry starts at its first stage.
pub(crate) fn reachable(graph: &mut Value) -> Vec<String> {
    let stages = names(graph, &["stages"]);
    let Some(first) = stages.first().cloned() else {
        return Vec::new();
    };
    let mut notes = Vec::new();
    let entry = graph["entry"].as_str().unwrap_or_default().to_string();
    if !stages.contains(&entry) {
        graph["entry"] = json!(first);
        notes.push(format!("Started the graph at its first stage, {first}."));
    }
    for (at, stage) in stages.iter().enumerate() {
        if forward(graph).contains(stage) {
            continue;
        }
        if !backward(graph).contains(stage) {
            drop_stage(graph, stage);
            notes.push(format!(
                "Dropped the stage {stage}: no edge led to it and it led to no output stage."
            ));
            continue;
        }
        let reached = forward(graph);
        let outputs = output_names(graph);
        let working = |name: &&String| reached.contains(*name) && !outputs.contains(*name);
        let mut from: Vec<String> = stages
            .iter()
            .filter(working)
            .filter(|name| !leads_on(graph, name))
            .cloned()
            .collect();
        if from.is_empty() {
            from.extend(stages.iter().take(at).rev().find(working).cloned());
        }
        let described = graph["stages"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|found| found["name"] == stage.as_str())
            .and_then(|found| found["description"].as_str());
        let hint = described.map_or_else(|| format!("Go on to {stage}"), str::to_string);
        for source in &from {
            let name = format!("to_{stage}");
            let edge = json!({"name": name, "from": source, "to": stage, "hint": hint});
            push_edge(graph, edge);
            notes.push(format!(
                "Led the stage {source} on to {stage}, which nothing reached."
            ));
        }
    }
    if !notes.is_empty() {
        notes.extend(edge_names(graph));
    }
    notes
}

/// Take `stage` and every edge to or from it out of the graph.
fn drop_stage(graph: &mut Value, stage: &str) {
    if let Some(stages) = graph.get_mut("stages").and_then(Value::as_array_mut) {
        stages.retain(|kept| kept["name"] != stage);
    }
    if let Some(edges) = graph.get_mut("edges").and_then(Value::as_array_mut) {
        edges.retain(|edge| edge["from"] != stage && edge["to"] != stage);
    }
}

/// The names of the graph's output stages.
fn output_names(graph: &Value) -> HashSet<String> {
    let stages = graph["stages"].as_array().into_iter().flatten();
    stages
        .filter(|stage| is_output(stage))
        .filter_map(|stage| stage["name"].as_str().map(str::to_string))
        .collect()
}

/// The stages the entry reaches.
fn forward(graph: &Value) -> HashSet<String> {
    let entry = graph["entry"].as_str().unwrap_or_default().to_string();
    walk(graph, [entry], "from", "to")
}

/// The stages that reach an output stage.
fn backward(graph: &Value) -> HashSet<String> {
    walk(graph, output_names(graph), "to", "from")
}

/// The stages reached from `start`, following edges from their `along`
/// end to their `onto` end.
fn walk(
    graph: &Value,
    start: impl IntoIterator<Item = String>,
    along: &str,
    onto: &str,
) -> HashSet<String> {
    let mut seen: HashSet<String> = start.into_iter().collect();
    let mut queue: VecDeque<String> = seen.iter().cloned().collect();
    while let Some(at) = queue.pop_front() {
        let next = edges(graph)
            .filter(|edge| edge[along] == at.as_str())
            .filter_map(|edge| edge[onto].as_str());
        for name in next {
            if seen.insert(name.to_string()) {
                queue.push_back(name.to_string());
            }
        }
    }
    seen
}

/// The graph's edges.
fn edges(graph: &Value) -> impl Iterator<Item = &Value> {
    graph["edges"].as_array().into_iter().flatten()
}

/// The `name`s of the objects in the list at `path`.
fn names(graph: &Value, path: &[&str]) -> Vec<String> {
    let list = path.iter().fold(graph, |at, key| &at[*key]);
    let items = list.as_array().into_iter().flatten();
    items
        .filter_map(|item| item["name"].as_str())
        .map(str::to_string)
        .collect()
}

/// The objects in the list at `path`, to change.
fn objects<'a>(
    graph: &'a mut Value,
    path: &[&str],
) -> impl Iterator<Item = &'a mut Map<String, Value>> {
    let list = path
        .iter()
        .try_fold(graph, |at, key| at.get_mut(*key))
        .and_then(Value::as_array_mut);
    list.into_iter().flatten().filter_map(Value::as_object_mut)
}

#[cfg(test)]
mod tests;
