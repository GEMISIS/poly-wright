//! What a launch lets through of PolyWright's own tools, held to what
//! Leviath would otherwise ask about: every built-in graph, with all that
//! PolyWright attaches to it, launched at the default settings.

use std::collections::BTreeMap;

use polywright_backend::{McpServer, SpecialistDefinition, TaskRequest};
use polywright_core::TaskId;
use serde_json::Value;

use crate::context_mcp::{Access, ContextSite, own_program, with_context_tools};

/// The `tool_permissions` of `graph` and of each of its stages, the
/// graph's first: every table a tool's level is said in.
fn permission_tables_mut(graph: &mut Value) -> Vec<&mut serde_json::Map<String, Value>> {
    let mut tables = Vec::new();
    for (key, value) in graph.as_object_mut().into_iter().flatten() {
        match key.as_str() {
            "tool_permissions" => tables.extend(value.as_object_mut()),
            "stages" => {
                let stages = value.as_array_mut().into_iter().flatten();
                let own = stages.filter_map(|stage| stage.get_mut("tool_permissions"));
                tables.extend(own.filter_map(Value::as_object_mut));
            }
            _ => {}
        }
    }
    tables
}

/// The MCP tools of `graph` that Leviath would leave at ask under
/// `launch`, the spawn's `launch` as `polywright_leviath::spawn_launch`
/// makes it, where nobody can be asked or PolyWright meant them to go
/// through. Of each tool of a server the graph declares that the graph
/// reaches (a stage's tools, a stage's `output.validator_tool`, a region's
/// seed call): each that is a validator, each that seeds a region, and each
/// that the graph or a stage marks `"allow"` and none marks otherwise, that
/// the launch does not allow.
///
/// Leviath's rule, at the pinned revision: an MCP tool's default is ask,
/// and a graph's `tool_permissions` may only tighten a tool's default,
/// loosening one only for `web_search` and `web_fetch`, so a graph's
/// `"allow"` for an MCP tool leaves it at ask; only the spawn's launch
/// (`allow`, or `unattended: all`) turns an ask into an allow
/// (`leviath-cli/src/tools.rs`: `resolve_policy`, `BLUEPRINT_LOOSENABLE`).
/// A validator left at ask refuses the spawn
/// (`leviath-cli/src/daemon/resolve_env/bind.rs`: `validator_tool_refusals`),
/// and a seed left at ask fails as the stage starts
/// (`leviath-cli/src/daemon/seed_tool.rs`: `seed_policy_refusal`).
pub(crate) fn unasked(graph: &Value, launch: Option<&Value>) -> Vec<String> {
    let launch = launch.cloned().unwrap_or_default();
    if launch["unattended"]["all"] == true {
        return Vec::new();
    }
    let allowed = launch["allow"].as_array().cloned().unwrap_or_default();
    let servers = graph["mcp_servers"].as_array().into_iter().flatten();
    let declared: Vec<&str> = servers.filter_map(|s| s["name"].as_str()).collect();
    let stages = crate::specialists::stages(graph);
    let validators = stages
        .iter()
        .filter_map(|s| s["output"]["validator_tool"]["tool"].as_str());
    let regions = graph["layout"]["regions"].as_array().into_iter().flatten();
    let calls = regions.flat_map(|r| r["seed"]["tools"]["calls"].as_array().into_iter().flatten());
    let must: Vec<&str> = validators
        .chain(calls.filter_map(|c| c["tool"].as_str()))
        .collect();
    // Every level the graph or a stage says of each tool.
    let mut copy = graph.clone();
    let mut said: BTreeMap<String, Vec<Value>> = BTreeMap::new();
    for table in permission_tables_mut(&mut copy) {
        for (tool, level) in table.iter() {
            said.entry(tool.clone()).or_default().push(level.clone());
        }
    }
    let wanted = |tool: &str| {
        let allowed = said
            .get(tool)
            .is_some_and(|levels| levels.iter().all(|level| *level == "allow"));
        must.contains(&tool) || allowed
    };
    let own = |tool: &str| {
        let server = tool.split_once("__").map(|(server, _)| server);
        server.is_some_and(|server| declared.contains(&server))
    };
    let reached = crate::launch_allow::reached(graph).into_iter();
    let left = reached.filter(|tool| own(tool) && wanted(tool));
    left.filter(|tool| !allowed.iter().any(|allowed| allowed == tool.as_str()))
        .collect()
}

/// The GitHub server the bug filer is given tools of.
fn github() -> McpServer {
    McpServer {
        name: "github".to_owned(),
        command: Some("github-mcp-server".to_owned()),
        args: Vec::new(),
        url: None,
    }
}

/// `definition`'s graph with what PolyWright attaches to it before every
/// launch, by the same calls the service makes, and the tools its launch
/// is asked to allow before PolyWright adds its own.
fn attached(definition: &SpecialistDefinition) -> (Value, Vec<String>) {
    let catalog = polywright_agents::catalog();
    let program = own_program();
    let site = ContextSite {
        project: "/p".into(),
        run: "r".to_owned(),
    };
    let mut graph = definition.graph.clone();
    let mut allow = Vec::new();
    if definition.id == catalog.model_designer.id {
        with_context_tools(&mut graph, &program, &site, Access::Read);
    } else if definition.id == catalog.bug_filer.id {
        graph = crate::bugs::filer_graph(&graph, &github());
        allow = crate::bugs::filer_tools(&github());
    }
    crate::context_mcp::unmark(&mut graph);
    (graph, allow)
}

/// `definition`'s launch at the default settings ("Balanced", commands
/// asking first), as the service builds it, of `graph` with `allow` asked.
fn launched(definition: &SpecialistDefinition, graph: Value, allow: Vec<String>) -> TaskRequest {
    let allow = crate::launch_allow::launch_allows(&graph, allow, &own_program());
    TaskRequest {
        inputs: Vec::new(),
        task: TaskId("t".into()),
        specialist: definition.id.clone(),
        title: "Check the launch".into(),
        instructions: "Run.".into(),
        constraints: Vec::new(),
        acceptance: Vec::new(),
        workdir: "/w".into(),
        graph,
        context: Vec::new(),
        metadata: BTreeMap::new(),
        unattended: !definition.read_only,
        run_without_asking: polywright_core::settings::UserSettings::default().run_without_asking,
        allow,
        attachments: Vec::new(),
        blueprint: None,
    }
}

/// Every built-in agent, the ones the Project Agent dispatches first.
fn built_ins() -> Vec<SpecialistDefinition> {
    let catalog = polywright_agents::catalog();
    let mut all = catalog.specialists.clone();
    all.extend([
        catalog.provider_scout,
        catalog.limit_scout,
        catalog.bug_filer,
        catalog.conflict_resolver,
        catalog.project_explorer,
        catalog.model_designer,
    ]);
    all
}

/// Live run 7 started every agent creator of a fresh setup at the default
/// settings, and Leviath refused each: its validator was left at ask.
#[test]
fn every_built_in_graph_launched_at_the_default_settings_lets_its_own_tools_through() {
    assert!(!polywright_core::settings::UserSettings::default().run_without_asking);
    let mut asked = Vec::new();
    for definition in built_ins() {
        let (graph, allow) = attached(&definition);
        let request = launched(&definition, graph, allow);
        let launch = polywright_leviath::spawn_launch(&request);
        let left = unasked(&request.graph, launch.as_ref());
        if !left.is_empty() {
            asked.push(format!("{}: {left:?}", definition.id));
        }
    }
    assert!(asked.is_empty(), "{}", asked.join("\n"));
}

#[test]
fn a_store_tool_left_out_of_the_launch_is_one_leviath_would_ask_about() {
    let designer = polywright_agents::catalog().model_designer;
    let (graph, allow) = attached(&designer);
    let request = launched(&designer, graph, allow);
    let names = request.allow.clone();
    assert!(!names.is_empty());
    for name in &names {
        assert!(
            request.allow.contains(name),
            "{name} in {:?}",
            request.allow
        );
        let mut without = request.clone();
        without.allow.retain(|allowed| allowed != name);
        let launch = polywright_leviath::spawn_launch(&without);
        assert_eq!(
            unasked(&without.graph, launch.as_ref()),
            std::slice::from_ref(name)
        );
    }
    // Run without asking waives every prompt, and a tool of a server the
    // graph does not declare is none of its own.
    let all = serde_json::json!({"unattended": {"all": true}});
    assert_eq!(unasked(&request.graph, Some(&all)), Vec::<String>::new());
    let mut bare = request.graph.clone();
    bare.as_object_mut().unwrap().remove("mcp_servers");
    assert_eq!(unasked(&bare, None), Vec::<String>::new());
}
