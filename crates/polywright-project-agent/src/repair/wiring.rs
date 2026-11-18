//! Repairing how a design's graph is put together, in code, before Leviath
//! reads it: the mistakes a model makes in its inputs, edges and stages
//! that have one right answer, each fixed the same way every time, so a
//! design never goes back to the agent creator (a whole new run) for them.
//!
//! - **Nulls** ([`nulls`]): a field written `null` is left out, which is
//!   what the model meant; Leviath refuses a `null` where it wants a list.
//! - **Inputs** ([`inputs`]): one with no `binds` binds the region of its
//!   name. Every input's `name` and `type`, and every edge's `when` (one of
//!   Leviath's conditions), are held by the draft's schema, so none is
//!   guessed from words.
//! - **Edge names** ([`edge_names`]): every edge has a name, unique among
//!   the edges leaving its stage.
//! - **The output stage** ([`output_stage`]): a graph with none has the
//!   stages that can hand back made into output stages, else the report
//!   stage the agent creator's prompt describes added and wired in.
//! - **Unreachable stages** ([`reachable`]): one no edge leads to is wired
//!   from the stages left with no way on (else the stage before it); one
//!   that also leads nowhere is dropped, a leftover such as a second check.
//! - **Checking made media** ([`check_made`]): a stage declared to check,
//!   reached from one declared to make media, is given the context tool
//!   that measures what the run made and holds it to its part's contract;
//!   without it the stage sees stand-ins alone and can check nothing.
//! - **Checking data parts** ([`check_part`]): a stage declared to work or
//!   check, of a specialist that makes a kind with a data part (a JSON
//!   contract), is given the context tool that holds a file the run wrote
//!   to its part's contract, the check landing makes.
//!
//! Both are read tools of the store, which a stage that calls tools gets
//! at launch unless it lists some of the store's tools itself, and then
//! only those it lists. So the tool is added only to a stage that lists
//! some and not it ([`give_tool`]): adding it to one that lists none would
//! narrow that stage to it alone.

use std::collections::{HashSet, VecDeque};

use polywright_core::kind::{KindCatalog, KindRef, PartSlot};
use polywright_core::specialist::stages::{StageDecl, StageRole};
use serde_json::{Map, Value, json};

use crate::context_mcp::{OWN_TOOLS, tool_name};

/// The conditions that follow a stage's failure or limit, not its work.
const FAILURES: [&str; 4] = ["error", "dead_end", "max_iterations", "stuck"];

/// The report stage added to a graph with no output stage.
const REPORT: &str = "report";

/// What the added report stage hands back.
const REPORT_INSTRUCTIONS: &str = "Sections, in order: Done; Files; Not done. At most about \
    300 words.";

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

/// Bind each input that binds nothing to the region of its name, as
/// [`wiring`] says.
pub(crate) fn inputs(graph: &mut Value) -> Vec<String> {
    let regions = names(graph, &["layout", "regions"]);
    let mut notes = Vec::new();
    for input in objects(graph, &["inputs"]) {
        let name = input
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        if !input.contains_key("binds") && regions.contains(&name) {
            input.insert("binds".to_string(), json!([{"region": name}]));
            notes.push(format!("Bound the input {name} to its region."));
        }
    }
    notes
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
    // The report runs on what the last stage runs on: its models, or the
    // role it names, which is filled after the repairs. A review's report
    // judges what the review judged, or the review itself when it names
    // nothing.
    let last = graph["stages"].as_array().and_then(|stages| stages.last());
    let model = last.and_then(|last| last.get("model")).cloned();
    let role = last.and_then(|last| {
        let role = last.get("model_role")?.clone();
        let reviews = (role == "review").then(|| {
            last.get("reviews")
                .cloned()
                .unwrap_or_else(|| last["name"].clone())
        });
        Some((role, reviews))
    });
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
    if let Some((role, reviews)) = role {
        report["model_role"] = role;
        if let Some(reviews) = reviews {
            report["reviews"] = reviews;
        }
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

/// The tool a check stage measures the run's made media with, as a stage
/// lists it.
pub(crate) fn check_made_tool() -> String {
    tool_name("check_made")
}

/// The stages `declared` to check that an edge leads to, however many
/// stages on, from one declared to make media (its `outputs` say so): by
/// name, each with the maker it follows. Nothing is read from words: the
/// roles and outputs are the declarations', the edges the graph's.
pub(crate) fn checks_after_makers(graph: &Value, declared: &[StageDecl]) -> Vec<(String, String)> {
    let makers = declared
        .iter()
        .filter(|decl| decl.role == StageRole::Make && !decl.outputs.is_empty());
    let mut found = Vec::new();
    for maker in makers {
        let reached = walk(graph, [maker.name.clone()], "from", "to");
        for check in declared.iter().filter(|decl| decl.role == StageRole::Check) {
            let after = reached.contains(&check.name);
            if after && !found.iter().any(|(name, _)| *name == check.name) {
                found.push((check.name.clone(), maker.name.clone()));
            }
        }
    }
    found
}

/// Give each stage `declared` to check that follows one declared to make
/// media ([`checks_after_makers`]) the tool that measures what was made
/// ([`check_made_tool`]) when it lists some of the store's tools but not
/// that one ([`give_tool`]); a note for each given.
pub(crate) fn check_made(graph: &mut Value, declared: &[StageDecl]) -> Vec<String> {
    let tool = check_made_tool();
    let mut notes = Vec::new();
    for (check, maker) in checks_after_makers(graph, declared) {
        if give_tool(graph, &check, &tool) {
            notes.push(format!(
                "Gave the stage {check}, which checks what {maker} makes, {tool}: it measures \
                 a made file and holds it to its part's contract."
            ));
        }
    }
    notes
}

/// The tool a stage holds a file the run wrote to its part's contract
/// with, as a stage lists it.
pub(crate) fn check_part_tool() -> String {
    tool_name("check_part")
}

/// The kinds of `produces` that keep a data part: a part of theirs whose
/// contract is written as JSON (a map, a table, a values file), by
/// `catalog`.
pub(crate) fn data_kinds<'a>(produces: &'a [KindRef], catalog: &KindCatalog) -> Vec<&'a KindRef> {
    let data = |slot: &&PartSlot| slot.contract.is_some_and(|held| held.contract.is_json());
    produces
        .iter()
        .filter(|kind| kind.slots(catalog).iter().any(data))
        .collect()
}

/// The stages `declared` to work or to check, of a specialist that makes
/// the data parts of `data` ([`data_kinds`]): each that is not an output
/// stage and makes no other kind, by name. None when `data` is empty.
pub(crate) fn data_stages(graph: &Value, declared: &[StageDecl], data: &[&KindRef]) -> Vec<String> {
    let output = |name: &str| {
        let stages = graph["stages"].as_array().into_iter().flatten();
        stages
            .filter(|stage| stage["name"] == name)
            .any(|stage| stage["mode"] == "output")
    };
    let of_data = |decl: &&StageDecl| {
        let kind = decl.kind.as_ref();
        !data.is_empty() && kind.is_none_or(|kind| data.iter().any(|made| made.kind == kind.kind))
    };
    declared
        .iter()
        .filter(|decl| matches!(decl.role, StageRole::Work | StageRole::Check))
        .filter(of_data)
        .filter(|decl| !output(&decl.name))
        .map(|decl| decl.name.clone())
        .collect()
}

/// Give each stage of [`data_stages`] the tool that holds a file the run
/// wrote to its part's contract ([`check_part_tool`]) when it lists some of
/// the store's tools but not that one ([`give_tool`]); a note for each
/// given. Landing still makes its own check.
pub(crate) fn check_part(
    graph: &mut Value,
    declared: &[StageDecl],
    data: &[&KindRef],
) -> Vec<String> {
    let tool = check_part_tool();
    let mut notes = Vec::new();
    for stage in data_stages(graph, declared, data) {
        if give_tool(graph, &stage, &tool) {
            notes.push(format!(
                "Gave the stage {stage}, which writes or checks a data part, {tool}: it holds a \
                 file the run wrote to its part's contract, as landing will."
            ));
        }
    }
    notes
}

/// Whether `tools`, a stage's, lists some of the store's tools itself: it
/// is then given only those at launch
/// ([`crate::context_mcp::with_context_tools`]).
fn narrows(tools: &[Value]) -> bool {
    let prefix = tool_name("");
    let store = |named: &Value| named.as_str().is_some_and(|name| name.starts_with(&prefix));
    tools.iter().any(store)
}

/// Whether `stage` has the store's tool `tool` when it launches, as
/// [`crate::context_mcp::with_context_tools`] gives the store's tools: it
/// calls tools, is no output stage and keeps no tools of its own
/// ([`OWN_TOOLS`]), and lists `tool` or none of the store's (then it gets
/// them all).
pub(crate) fn has_at_launch(stage: &Value, tool: &str) -> bool {
    let open = stage["mode"] != "output" && stage[OWN_TOOLS] != true;
    let tools = stage["tools"].as_array().filter(|tools| !tools.is_empty());
    let listed = |tools: &Vec<Value>| tools.iter().any(|named| named == tool) || !narrows(tools);
    open && tools.is_some_and(listed)
}

/// Give `graph`'s stage `name` the store's tool `tool` when it lists some
/// of the store's tools but not that one: whether it was given. A stage
/// that lists none gets every one at launch, `tool` among them; one with
/// no tools, or marked to keep its own ([`OWN_TOOLS`]), stays as it is.
fn give_tool(graph: &mut Value, name: &str, tool: &str) -> bool {
    let mut given = false;
    let named = |stage: &&mut Map<String, Value>| {
        stage.get("name").and_then(Value::as_str) == Some(name)
            && stage.get(OWN_TOOLS) != Some(&Value::Bool(true))
    };
    for stage in objects(graph, &["stages"]).filter(named) {
        let tools = stage.get_mut("tools").and_then(Value::as_array_mut);
        let Some(tools) = tools.filter(|tools| narrows(tools)) else {
            continue;
        };
        if !tools.iter().any(|listed| listed == tool) {
            tools.push(json!(tool));
            given = true;
        }
    }
    given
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
