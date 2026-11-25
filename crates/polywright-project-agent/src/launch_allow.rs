//! Which of PolyWright's own tools a spawn's launch lets through without
//! asking.
//!
//! PolyWright attaches an MCP server of its own to the item writer's and
//! the model designer's graphs: the item store's ([`crate::context_mcp`]).
//! Leviath asks before any MCP tool by default, and lets a graph's
//! `tool_permissions` only tighten that (`leviath-cli/src/tools.rs`,
//! `resolve_policy`: a graph may loosen only `web_search` and
//! `web_fetch`), so a graph's `"allow"` for one of them is not what lets
//! it through: the spawn's launch `allow` is the one way. A validator left
//! at ask refuses the whole spawn.
//!
//! Leviath does not, today, let a graph its caller wrote loosen even the
//! servers that graph declares itself, which is why PolyWright reads the
//! marks into the launch rather than leaving them to Leviath. So a graph
//! still says, in Leviath's own terms, which of these tools go without
//! asking, and [`launch_allows`] reads that once into the launch, as
//! Leviath would resolve it at each place the graph reaches the tool.

use std::collections::BTreeSet;
use std::path::Path;
use std::sync::LazyLock;

use serde_json::Value;

use crate::context_mcp::{Access, SERVER, is_read_tool, tool_names};
use crate::specialists::stages;

/// Every tool the store serves, under any access.
static STORE_TOOLS: LazyLock<BTreeSet<&'static str>> = LazyLock::new(|| {
    let every = [Access::Read, Access::Propose];
    every.into_iter().flat_map(tool_names).collect()
});

/// `allow` with each tool of PolyWright's own server that `graph` reaches
/// and lets go without asking, for a spawn's launch to allow.
///
/// A tool counts only when its server is the one PolyWright attached (the
/// graph declares it by its name, started as `program`, PolyWright's own)
/// and the server serves it. The graph reaches it where a stage is given
/// it or a stage's output is checked by it (`output.validator_tool`); a
/// mark in `tool_permissions` alone reaches nothing. Since the launch's
/// allow holds for the whole run, the tool goes in it only when every
/// stage that reaches it lets it go, by the stage's own mark, else the
/// graph's. One of them saying anything but `"allow"` keeps it out. The
/// store's reads are the exception: each one reached goes, whatever the
/// marks say, since it changes nothing; a deny still holds, as no launch
/// lifts one.
pub(crate) fn launch_allows(graph: &Value, mut allow: Vec<String>, program: &Path) -> Vec<String> {
    let store = attached(graph, SERVER, program);
    for tool in reached(graph) {
        let own = match tool.split_once("__") {
            Some((SERVER, name)) => store && STORE_TOOLS.contains(name),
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

/// Every tool `graph` reaches, once each, in the order it first does: each
/// stage's tools and validator.
pub(crate) fn reached(graph: &Value) -> Vec<String> {
    let mut tools: Vec<String> = Vec::new();
    for tool in stages(graph).iter().flat_map(stage_reaches) {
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
    let mark = |owner: &Value| owner["tool_permissions"].get(tool) == Some(&Value::from("allow"));
    stages(graph)
        .iter()
        .filter(|stage| stage_reaches(stage).any(|given| given == tool))
        .all(|stage| match stage["tool_permissions"].get(tool) {
            Some(_) => mark(stage),
            None => mark(graph),
        })
}

#[cfg(test)]
mod tests;
