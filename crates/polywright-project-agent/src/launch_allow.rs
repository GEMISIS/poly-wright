//! Which of PolyWright's own tools a spawn's launch lets through without
//! asking.
//!
//! PolyWright attaches two MCP servers of its own to the graphs it
//! launches: the item store's ([`crate::context_mcp`]) and the agent
//! creator's model tools ([`polywright_agents::model_tools`]). Leviath
//! asks before any MCP tool by default, and lets a graph's
//! `tool_permissions` only tighten that, so a graph's `"allow"` for one of
//! them is not what lets it through: the spawn's launch `allow` is the one
//! way. A validator left at ask refuses the whole spawn, and a region's
//! seed left at ask fails as each stage starts. Live run 7, the first at
//! the default settings, had Leviath refuse every agent creator of a fresh
//! setup for its validator, `polywright__check_design`, which only the
//! graph had allowed.
//!
//! So a graph still says which of these tools go without asking, and
//! [`launch_allows`] reads that once, for both servers, into the launch.

use std::path::Path;

use polywright_agents::model_tools::{MODEL_SERVER, MODEL_TOOLS};
use serde_json::Value;

use crate::context_mcp::{SERVER, every_tool_spec, is_read_tool};

/// `allow` with each tool of PolyWright's own servers that `graph` reaches
/// and lets go without asking, for a spawn's launch to allow.
///
/// A tool counts only when it is one its server declares and the server is
/// one PolyWright attached: the graph declares it by its name, started as
/// `program`, PolyWright's own. The graph reaches it when a stage is given
/// it, a stage's output is checked by it (`output.validator_tool`), a
/// region is seeded by it, or the graph or a stage marks it in
/// `tool_permissions`. It goes without asking when the graph or a stage
/// marks it `"allow"` and none marks it anything else, or, unmarked, when
/// it is one of the store's tools that only reads ([`is_read_tool`]). So
/// never anything the graph does not allow: the store's writes, the look
/// and the model tools only as the graph marks them.
pub(crate) fn launch_allows(graph: &Value, mut allow: Vec<String>, program: &Path) -> Vec<String> {
    for tool in own_tools(graph, program) {
        if goes_unasked(graph, &tool) && !allow.contains(&tool) {
            allow.push(tool);
        }
    }
    allow
}

/// Every tool of PolyWright's own servers attached to `graph` that it
/// names anywhere, once each, in the order it first names them.
fn own_tools(graph: &Value, program: &Path) -> Vec<String> {
    let store: Vec<Value> = every_tool_spec();
    let declares = |server: &str, tool: &str| match server {
        SERVER => store.iter().any(|spec| spec["name"] == tool),
        _ => MODEL_TOOLS.contains(&tool),
    };
    let own = |name: &String| {
        let Some((server, tool)) = name.split_once("__") else {
            return false;
        };
        [SERVER, MODEL_SERVER].contains(&server)
            && attached(graph, server, program)
            && declares(server, tool)
    };
    let mut tools: Vec<String> = Vec::new();
    for name in named(graph).into_iter().filter(own) {
        if !tools.contains(&name) {
            tools.push(name);
        }
    }
    tools
}

/// Whether `graph` declares the server `server`, started as `program`.
fn attached(graph: &Value, server: &str, program: &Path) -> bool {
    let program = program.display().to_string();
    let servers = graph["mcp_servers"].as_array().into_iter().flatten();
    servers
        .filter(|declared| declared["name"] == server)
        .any(|declared| declared["command"] == program.as_str())
}

/// Every tool `graph` names: each stage's tools and validator, each
/// region's seed calls, and each tool the graph or a stage marks.
fn named(graph: &Value) -> Vec<String> {
    let text = |value: &Value| value.as_str().map(str::to_owned);
    let stages: Vec<&Value> = graph["stages"].as_array().into_iter().flatten().collect();
    let mut names: Vec<String> = Vec::new();
    for stage in &stages {
        let tools = stage["tools"].as_array().into_iter().flatten();
        names.extend(tools.filter_map(text));
        names.extend(text(&stage["output"]["validator_tool"]["tool"]));
    }
    for region in graph["layout"]["regions"].as_array().into_iter().flatten() {
        let calls = region["seed"]["tools"]["calls"].as_array();
        names.extend(calls.into_iter().flatten().filter_map(|c| text(&c["tool"])));
    }
    for owner in std::iter::once(graph).chain(stages) {
        let marks = owner["tool_permissions"].as_object().into_iter().flatten();
        names.extend(marks.map(|(tool, _)| tool.clone()));
    }
    names
}

/// Whether `tool` goes without asking in `graph`: marked `"allow"` by the
/// graph or a stage and nothing else by any, or unmarked and only reading.
fn goes_unasked(graph: &Value, tool: &str) -> bool {
    let stages = graph["stages"].as_array().into_iter().flatten();
    let marks: Vec<&Value> = std::iter::once(graph)
        .chain(stages)
        .map(|owner| &owner["tool_permissions"][tool])
        .filter(|mark| !mark.is_null())
        .collect();
    match marks.is_empty() {
        true => is_read_tool(tool),
        false => marks.iter().all(|mark| *mark == "allow"),
    }
}

#[cfg(test)]
mod tests;
