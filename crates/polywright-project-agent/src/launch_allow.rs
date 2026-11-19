//! Which of PolyWright's own tools a spawn's launch lets through without
//! asking.
//!
//! PolyWright attaches two MCP servers of its own to the graphs it
//! launches: the item store's ([`crate::context_mcp`]) and the agent
//! creator's model tools ([`polywright_agents::model_tools`]). Leviath
//! asks before any MCP tool by default, and lets a graph's
//! `tool_permissions` only tighten that (`leviath-cli/src/tools.rs`,
//! `resolve_policy`: a graph may loosen only `web_search` and
//! `web_fetch`), so a graph's `"allow"` for one of them is not what lets
//! it through: the spawn's launch `allow` is the one way. A validator left
//! at ask refuses the whole spawn, and a region's seed left at ask fails
//! as each stage starts. Live run 7, the first at the default settings,
//! had Leviath refuse every agent creator of a fresh setup for its
//! validator, `polywright__check_design`, which only the graph had
//! allowed.
//!
//! Leviath does not, today, let a graph its caller wrote loosen even the
//! servers that graph declares itself, which is why PolyWright reads the
//! marks into the launch rather than leaving them to Leviath. So a graph
//! still says, in Leviath's own terms, which of these tools go
//! without asking, and [`launch_allows`] reads that once, for both
//! servers, into the launch, as Leviath would resolve it at each place the
//! graph reaches the tool.

use std::collections::BTreeSet;
use std::path::Path;
use std::sync::LazyLock;

use polywright_agents::model_tools::{MODEL_SERVER, MODEL_TOOLS};
use serde_json::Value;

use crate::context_mcp::{Access, SERVER, is_proposal_tool, is_read_tool, tool_names};
use crate::specialists::stages;

/// Every tool the store serves, under any access.
static STORE_TOOLS: LazyLock<BTreeSet<&'static str>> = LazyLock::new(|| {
    let every = [Access::Read, Access::Propose, Access::Slice, Access::Design];
    every.into_iter().flat_map(tool_names).collect()
});

/// `allow` with each tool of PolyWright's own servers that `graph` reaches
/// and lets go without asking, for a spawn's launch to allow.
///
/// A tool counts only when its server is one PolyWright attached (the
/// graph declares it by its name, started as `program`, PolyWright's own)
/// and the server serves it. The graph reaches it where a stage is given
/// it, a stage's output is checked by it (`output.validator_tool`), or a
/// region is seeded by it; a mark in `tool_permissions` alone reaches
/// nothing. Since the launch's allow holds for the whole run, the tool goes
/// in it only when every place that reaches it lets it go, each as Leviath
/// resolves it there: a stage that is given it or validates with it by its
/// own mark, else the graph's; a seed, which runs as each stage starts, by
/// every stage's own mark, else the graph's. One of them saying anything
/// but `"allow"` (or nothing) keeps it out. The store's reads are the
/// exception, as before: each one reached goes, whatever the marks say,
/// since it changes nothing; a deny still holds, as no launch lifts one.
pub(crate) fn launch_allows(graph: &Value, mut allow: Vec<String>, program: &Path) -> Vec<String> {
    let store = attached(graph, SERVER, program);
    let models = attached(graph, MODEL_SERVER, program);
    for tool in reached(graph) {
        let own = match tool.split_once("__") {
            Some((SERVER, name)) => store && STORE_TOOLS.contains(name),
            Some((MODEL_SERVER, name)) => models && MODEL_TOOLS.contains(&name),
            _ => false,
        };
        if own && goes_unasked(graph, &tool) && !allow.contains(&tool) {
            allow.push(tool);
        }
    }
    allow
}

/// Whether `graph` declares the server `server` started as `program`. One
/// of that name started as anything else is not PolyWright's: its tools are
/// never allowed here, so they ask, and the log says why.
fn attached(graph: &Value, server: &str, program: &Path) -> bool {
    let program = program.display().to_string();
    let servers = graph["mcp_servers"].as_array().into_iter().flatten();
    let mut ours = false;
    for declared in servers.filter(|declared| declared["name"] == server) {
        match declared["command"] == program.as_str() {
            true => ours = true,
            false => tracing::warn!(
                server,
                declared = %declared,
                "the graph declares a server named {server} that PolyWright did not start, \
                 so the launch allows none of its tools and Leviath will ask before each"
            ),
        }
    }
    ours
}

/// The tools `stage` is given or checks its output with.
fn stage_reaches(stage: &Value) -> impl Iterator<Item = &str> {
    let given = stage["tools"].as_array().into_iter().flatten();
    let validator = stage["output"]["validator_tool"]["tool"].as_str();
    given.filter_map(Value::as_str).chain(validator)
}

/// The tools the regions of `graph` are seeded by.
fn seeds(graph: &Value) -> impl Iterator<Item = &str> {
    let regions = graph["layout"]["regions"].as_array().into_iter().flatten();
    let calls = regions.flat_map(|r| r["seed"]["tools"]["calls"].as_array().into_iter().flatten());
    calls.filter_map(|call| call["tool"].as_str())
}

/// Every tool `graph` reaches, once each, in the order it first does: each
/// stage's tools and validator, then each region's seed calls.
pub(crate) fn reached(graph: &Value) -> Vec<String> {
    let all = stages(graph)
        .iter()
        .flat_map(stage_reaches)
        .chain(seeds(graph));
    let mut tools: Vec<String> = Vec::new();
    for tool in all {
        if !tools.iter().any(|known| known == tool) {
            tools.push(tool.to_owned());
        }
    }
    tools
}

/// Whether `tool`, which `graph` reaches, goes without asking at every
/// place it does ([`launch_allows`]).
fn goes_unasked(graph: &Value, tool: &str) -> bool {
    if is_read_tool(tool) {
        return true;
    }
    // A proposal no mark speaks of goes too: it is held to the scope of
    // the run's desk, placed only when the task lands, and undone with it
    // in History, and the task was started as the user's autonomy says.
    // Live, an item writer and a level's map maker each stopped a task
    // the user had just approved to ask about `items__propose_create` and
    // `items__propose_set_asset`, as doors "hard to undo". A graph that
    // marks one to ask is still asked.
    let unmarked_goes = is_proposal_tool(tool);
    let mark = |owner: &Value| match owner["tool_permissions"].get(tool) {
        Some(marked) => marked == "allow",
        None => unmarked_goes,
    };
    let seeded = seeds(graph).any(|seed| seed == tool);
    let mut deciding = stages(graph)
        .iter()
        .filter(|stage| seeded || stage_reaches(stage).any(|given| given == tool))
        .map(|stage| match stage["tool_permissions"].get(tool) {
            Some(_) => mark(stage),
            None => mark(graph),
        })
        .peekable();
    deciding.peek().is_some() && deciding.all(|allowed| allowed)
}

#[cfg(test)]
mod tests;
