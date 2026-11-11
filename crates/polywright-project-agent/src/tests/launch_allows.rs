//! What a launch lets through of PolyWright's own tools, held to what
//! Leviath would otherwise ask about: every built-in graph, with all that
//! PolyWright attaches to it, launched at the default settings.

use std::collections::BTreeMap;

use polywright_agents::model_tools::{
    CHECK_DESIGN, DESIGN_REFUSAL, FIND_MODELS, REGISTER_MIME_TYPE, model_tool_name,
    with_model_tools,
};
use polywright_backend::{McpServer, SpecialistDefinition, TaskRequest};
use polywright_core::TaskId;
use serde_json::Value;

use crate::context_mcp::{Access, ContextSite, own_program, with_context_tools};

/// The MCP tools of `graph` that Leviath would leave at ask under
/// `launch`, the spawn's `launch` as `polywright_leviath::spawn_launch`
/// makes it, where nobody can be asked or PolyWright meant them to go
/// through: each tool of a server the graph declares that is a stage's
/// `output.validator_tool`, that seeds a region, or that the graph or a
/// stage marks `"allow"`, and that the launch does not allow.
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
    let strings = |value: &Value| -> Vec<String> {
        let all = value.as_array().into_iter().flatten();
        all.filter_map(Value::as_str).map(str::to_owned).collect()
    };
    let allowed = strings(&launch["allow"]);
    let servers = graph["mcp_servers"].as_array().into_iter().flatten();
    let declared: Vec<&str> = servers.filter_map(|s| s["name"].as_str()).collect();
    let stages: Vec<&Value> = graph["stages"].as_array().into_iter().flatten().collect();
    let mut needed: Vec<String> = Vec::new();
    for owner in std::iter::once(graph).chain(stages.iter().copied()) {
        let marks = owner["tool_permissions"].as_object().into_iter().flatten();
        let marked = marks.filter(|(_, level)| *level == "allow");
        needed.extend(marked.map(|(tool, _)| tool.clone()));
    }
    for stage in &stages {
        let validator = stage["output"]["validator_tool"]["tool"].as_str();
        needed.extend(validator.map(str::to_owned));
    }
    for region in graph["layout"]["regions"].as_array().into_iter().flatten() {
        let calls = region["seed"]["tools"]["calls"].as_array();
        let tools = calls
            .into_iter()
            .flatten()
            .filter_map(|c| c["tool"].as_str());
        needed.extend(tools.map(str::to_owned));
    }
    let own = |tool: &String| {
        let server = tool.split_once("__").map(|(server, _)| server);
        server.is_some_and(|server| declared.contains(&server))
    };
    let mut left: Vec<String> = Vec::new();
    for tool in needed.into_iter().filter(own) {
        if !allowed.contains(&tool) && !left.contains(&tool) {
            left.push(tool);
        }
    }
    left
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
    if definition.id == catalog.agent_creator.id {
        with_model_tools(&mut graph, &program, &["models-mcp".to_owned()]);
    } else if definition.id == crate::panels::PANEL_DESIGNER {
        with_context_tools(&mut graph, &program, &site, Access::Design);
    } else if definition.id == catalog.model_designer.id {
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
        catalog.agent_creator,
        catalog.provider_scout,
        catalog.limit_scout,
        catalog.bug_filer,
        catalog.conflict_resolver,
        catalog.project_explorer,
        catalog.job_deriver,
        catalog.model_designer,
    ]);
    all
}

/// Live run 7 started every agent creator of a fresh setup at the default
/// settings, and Leviath refused each: its validator, PolyWright's
/// `check_design`, was left at ask.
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
fn a_model_tool_left_out_of_the_launch_is_one_leviath_would_ask_about() {
    let creator = polywright_agents::catalog().agent_creator;
    let (graph, allow) = attached(&creator);
    let request = launched(&creator, graph, allow);
    let names = [
        FIND_MODELS,
        REGISTER_MIME_TYPE,
        CHECK_DESIGN,
        DESIGN_REFUSAL,
    ]
    .map(model_tool_name);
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
