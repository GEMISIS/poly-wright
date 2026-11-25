//! Every shipped graph, resolved offline with what a launch sends, and the
//! offline machine's own answers.

use std::collections::BTreeMap;
use std::path::Path;

use leviath_runtime::resolve::{ResolveMode, resolve};
use leviath_runtime::spec::env::Caller;
use polywright_backend::{
    AgentCatalog, InputValue, SpecialistDefinition, TaskAttachment, place_listed_files,
};
use polywright_core::TaskId;
use serde_json::json;

use super::*;
use crate::WEB_TOOL_NAMES;

/// The inputs PolyWright gives a task beyond its brief, each only to a
/// graph that declares it: `declared::KNOWN` in polywright-project-agent,
/// copied here (this crate has no view of it).
const KNOWN: [&str; 9] = [
    "items",
    "panel",
    "live_view_protocol",
    "autonomy",
    "maintained",
    "media",
    "drawing",
    "focus",
    "project_map",
];

/// The context every dispatch of a specialist sends, declared or not: the
/// project manifest and the user's latest messages (`begin_call`).
const DISPATCHED: [&str; 2] = ["project", "request"];

/// The input every launch sends, declared or not (`give_inputs`), but the
/// panel builder's and the agent maker's: each is given exactly its own
/// regions, so what it reads first is the same for every run
/// ([`polywright_agents::panel_builder`], [`polywright_agents::agent_maker`]).
const ALWAYS: &str = "autonomy";

/// The names of the inputs `graph` declares as required, `task` aside: the
/// ones its own launch always fills (the bug filer's issue, the conflict
/// resolver's conflicts).
fn required(graph: &Value) -> Vec<String> {
    graph["inputs"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|input| input["required"] == true && input["name"] != "task")
        .filter_map(|input| input["name"].as_str().map(str::to_string))
        .collect()
}

/// A launch of `definition`, carrying every input PolyWright would send
/// it: its brief, each of the known inputs its graph declares and each its
/// graph requires, with [`DISPATCHED`] whether declared or not when
/// `dispatched` (a specialist the Project Agent dispatches) and [`ALWAYS`]
/// whatever the graph says.
fn launch(definition: &SpecialistDefinition, dispatched: bool, workdir: &Path) -> TaskRequest {
    let declared = polywright_core::graph_inputs::names(&definition.graph);
    let takes = |name: &str| declared.contains(name);
    let mut context: Vec<(String, String)> = KNOWN
        .iter()
        .chain(&DISPATCHED)
        .filter(|name| takes(name) || (dispatched && DISPATCHED.contains(name)))
        .map(|name| (name.to_string(), format!("the {name} context")))
        .collect();
    for name in required(&definition.graph) {
        if !context.iter().any(|(sent, _)| *sent == name) {
            context.push((name.clone(), format!("the {name} input")));
        }
    }
    // The agent maker is given exactly its own regions, as the builder is.
    let own = [
        polywright_agents::PANEL_BUILDER_ID,
        polywright_agents::AGENT_MAKER_ID,
    ];
    let builder = own.contains(&definition.id.as_str());
    if !builder && !context.iter().any(|(name, _)| name == ALWAYS) {
        context.push((ALWAYS.to_string(), "Decide most things.".to_string()));
    }
    let lines = |name: &str| match takes(name) {
        true => vec![format!("one {name} line")],
        false => Vec::new(),
    };
    TaskRequest {
        inputs: Vec::new(),
        task: TaskId("task_1".into()),
        specialist: definition.id.clone(),
        title: "Check the graph".into(),
        instructions: "Resolve every stage.".into(),
        constraints: lines("constraints"),
        acceptance: lines("acceptance"),
        workdir: workdir.to_path_buf(),
        graph: definition.graph.clone(),
        context,
        metadata: BTreeMap::from([("polywright.project".to_string(), "hop".to_string())]),
        unattended: !definition.read_only,
        run_without_asking: false,
        allow: Vec::new(),
        attachments: Vec::new(),
        blueprint: None,
    }
}

/// Every shipped graph, and whether the Project Agent dispatches it.
fn shipped(catalog: &AgentCatalog) -> Vec<(&SpecialistDefinition, bool)> {
    let mut graphs: Vec<(&SpecialistDefinition, bool)> =
        catalog.specialists.iter().map(|s| (s, true)).collect();
    graphs.extend(
        [
            &catalog.agent_creator,
            &catalog.provider_scout,
            &catalog.limit_scout,
            &catalog.bug_filer,
            &catalog.conflict_resolver,
            &catalog.project_explorer,
            &catalog.job_deriver,
            &catalog.model_designer,
            &catalog.panel_builder,
            &catalog.agent_maker,
        ]
        .map(|s| (s, false)),
    );
    graphs
}

/// `graph` with every MCP server its stages name a tool of (`server__tool`,
/// in their tools or as an output validator) listed, and a machine that
/// serves each with exactly those tools: a stand-in for what a dispatch
/// declares on the graph (PolyWright's own servers, whose tools the
/// project-agent crate describes) and for the web tools setting up
/// installs. The rig's tests check the dispatch itself.
fn with_servers(graph: &Value, workdir: &Path) -> (Value, OfflineEnv) {
    let mut named: BTreeMap<String, Vec<Value>> = BTreeMap::new();
    for stage in graph["stages"].as_array().into_iter().flatten() {
        let tools = stage["tools"].as_array().into_iter().flatten();
        let validator = stage["output"]["validator_tool"].get("tool");
        for tool in tools.chain(validator).filter_map(Value::as_str) {
            if let Some((server, tool)) = tool.split_once("__") {
                let tools = named.entry(server.to_string()).or_default();
                if !tools.iter().any(|known| known["name"] == tool) {
                    tools.push(spec(tool));
                }
            }
        }
    }
    let mut graph = graph.clone();
    let mut env = OfflineEnv::new(workdir)
        .with_installed_tools(&WEB_TOOL_NAMES)
        .unwrap();
    for (server, tools) in &named {
        env = env.with_mcp_server(server, tools).unwrap();
    }
    if !named.is_empty() {
        let listed: Vec<Value> = named
            .keys()
            .map(|server| json!({"name": server, "command": "polywright", "args": []}))
            .collect();
        graph["mcp_servers"] = Value::Array(listed);
    }
    (graph, env)
}

/// Every shipped graph starts, given what its launch sends: Leviath's own
/// resolver finds nothing wrong with its inputs, regions, tools or seeds.
#[test]
fn every_shipped_graph_resolves_with_what_its_launch_sends() {
    let workdir = tempfile::tempdir().unwrap();
    let catalog = polywright_agents::catalog();
    let mut refused = Vec::new();
    // The media editor never runs as it ships: what runs is it narrowed to
    // one file, its models named.
    let editor =
        polywright_agents::media_editor::media_editor(&["gpt-image-1".to_string()], "image/png");
    for (shipped, dispatched) in shipped(&catalog) {
        let definition = match shipped.models_per_task() {
            true => &editor,
            false => shipped,
        };
        let request = launch(definition, dispatched, workdir.path());
        let (graph, env) = with_servers(&definition.graph, workdir.path());
        if let Err(problem) = check_launch_now(&request, &graph, &env) {
            refused.push(format!("{}: {problem}", definition.id));
        }
    }
    assert!(refused.is_empty(), "{}", refused.join("\n\n"));
}

/// The agent creator starts as its launch sends it, with PolyWright's model
/// tools: its design and fix stages checked by `check_design`, and the
/// refusal regions the fix stage reads seeded by `design_refusal` as each
/// stage starts, with fixed arguments on its validators.
#[test]
fn the_agent_creator_resolves_with_its_model_tools_and_refusal_seeds() {
    use polywright_agents::model_tools::{MODEL_SERVER, tool_specs, with_model_tools};
    let workdir = tempfile::tempdir().unwrap();
    let catalog = polywright_agents::catalog();
    let request = launch(&catalog.agent_creator, false, workdir.path());
    let mut graph = catalog.agent_creator.graph.clone();
    with_model_tools(&mut graph, Path::new("polywright"), &[]);
    let env = OfflineEnv::new(workdir.path())
        .with_mcp_server(MODEL_SERVER, &tool_specs())
        .unwrap();
    check_launch_now(&request, &graph, &env).unwrap();
}

/// Every built-in's blueprint, as Leviath reads its manifest, starts by
/// name with what its launch sends: its `[blueprint]` table holds only what
/// Leviath's reads, and its `[graph]` resolves as the inline graph does.
#[test]
fn every_built_in_blueprint_resolves_as_leviath_reads_its_manifest() {
    let workdir = tempfile::tempdir().unwrap();
    let catalog = polywright_agents::catalog();
    let mut refused = Vec::new();
    for shipped in catalog.blueprints(polywright_backend::VERSION) {
        let file: toml::Table = toml::from_str(&shipped.manifest).expect("valid TOML");
        let head = file["blueprint"].as_table().expect("a [blueprint] table");
        let keys: Vec<&str> = head.keys().map(String::as_str).collect();
        assert_eq!(keys, ["description", "name", "version"], "{}", shipped.name);
        let graph = serde_json::to_value(&file["graph"]).expect("plain values");
        let definition = catalog
            .built_ins()
            .into_iter()
            .find(|definition| definition.id == shipped.specialist)
            .expect("a built-in");
        let dispatched = catalog.specialist(&definition.id).is_some();
        let mut request = launch(definition, dispatched, workdir.path());
        request.blueprint = Some(polywright_backend::BlueprintRef {
            name: shipped.name.clone(),
            digest: shipped.digest.clone(),
        });
        let (graph, env) = with_servers(&graph, workdir.path());
        if let Err(problem) = check_launch_now(&request, &graph, &env) {
            refused.push(format!("{}: {problem}", shipped.name));
        }
    }
    assert!(refused.is_empty(), "{}", refused.join("\n\n"));
}

/// One tool as an MCP server's `tools/list` describes it.
fn spec(name: &str) -> Value {
    json!({
        "name": name,
        "description": format!("The {name} tool"),
        "inputSchema": {"type": "object", "properties": {}, "additionalProperties": false}
    })
}

/// A launch that sends an input the graph does not declare is refused
/// before anything is resolved, naming the graph and the input: the model
/// designer without its `project` input, which every dispatch sends.
#[test]
fn a_launch_sending_an_undeclared_input_is_refused_naming_it() {
    let workdir = tempfile::tempdir().unwrap();
    let catalog = polywright_agents::catalog();
    let mut definition = catalog.model_designer.clone();
    let inputs = definition.graph["inputs"].as_array_mut().unwrap();
    inputs.retain(|input| input["name"] != "project");
    let mut request = launch(&definition, false, workdir.path());
    request
        .context
        .push(("project".to_string(), "name = \"hop\"".to_string()));
    let refusal = check_launch_now(
        &request,
        &definition.graph,
        &OfflineEnv::new(workdir.path()),
    )
    .unwrap_err();
    assert!(
        refusal.contains("declares no input named \"project\""),
        "{refusal}"
    );
    assert!(refusal.contains("PolyWright model designer"), "{refusal}");
}

/// A two-stage graph of its own: one stage with `tools`, an output stage,
/// a task input bound to its region, and the MCP server `server` listed.
fn graph_with(server: &str, tools: &[&str], required: &[&str]) -> Value {
    json!({
        "title": "own",
        "entry": "work",
        "mcp_servers": [{"name": server, "command": "polywright", "args": ["serve"]}],
        "inputs": [
            {"name": "task", "type": {"kind": "text", "multiline": true}, "required": true, "binds": [{"region": "task"}]},
            {"name": "autonomy", "type": {"kind": "text", "multiline": true}, "binds": [{"region": "autonomy"}]}
        ],
        "layout": {
            "total_budget_tokens": 0,
            "regions": [
                {"name": "task", "kind": "pinned", "budget": "5%", "volatility": "stable"},
                {"name": "autonomy", "kind": "pinned", "budget": "1%", "volatility": "stable"},
                {"name": "notes", "kind": "pinned", "budget": "5%", "volatility": "stable", "seed": {"literal": "none yet"}},
                {"name": "conversation", "kind": {"kind": "sliding_window", "max_items": 10, "eviction": {"bulk": 2}}, "budget": "20%"}
            ]
        },
        "stages": [
            {
                "name": "work",
                "model": {"models": [{"model": "muse-spark-1.3"}], "allow_user_default": false},
                "tools": tools,
                "required_tools": required,
                "max_iterations": 3,
                "system_prompt": "Work."
            },
            {
                "name": "report",
                "mode": "output",
                "model": {"models": [{"model": "muse-spark-1.3"}], "allow_user_default": false},
                "system_prompt": "Report."
            }
        ],
        "edges": [{"from": "work", "to": "report", "name": "done"}]
    })
}

/// A launch of `graph` with only a task.
fn own_launch(graph: &Value, workdir: &Path) -> TaskRequest {
    let definition = SpecialistDefinition {
        roles: Vec::new(),
        id: "own".to_string(),
        name: "Own".to_string(),
        description: String::new(),
        read_only: true,
        graph: graph.clone(),
    };
    launch(&definition, false, workdir)
}

/// A stage that requires an MCP server's tool gets it from the machine's
/// own description of the server, under the server's prefix.
#[tokio::test]
async fn a_stage_gets_the_tools_of_an_mcp_server_the_machine_has() {
    let workdir = tempfile::tempdir().unwrap();
    let env = OfflineEnv::new(workdir.path())
        .with_mcp_server("items", &[spec("find_items"), spec("read_item")])
        .unwrap();
    let graph = graph_with(
        "items",
        &["read_file", "items__find_items"],
        &["items__find_items"],
    );
    let request = own_launch(&graph, workdir.path());
    check_launch(&request, &graph, &env).await.unwrap();
}

/// Without the server, the tool a stage requires is not there, and the
/// resolver says so, in its own words.
#[tokio::test]
async fn a_required_mcp_tool_the_machine_lacks_is_refused() {
    let workdir = tempfile::tempdir().unwrap();
    let env = OfflineEnv::new(workdir.path());
    let graph = graph_with(
        "items",
        &["read_file", "items__find_items"],
        &["items__find_items"],
    );
    let request = own_launch(&graph, workdir.path());
    let refusal = check_launch(&request, &graph, &env).await.unwrap_err();
    assert!(
        refusal.contains("stages.work.required_tools[0]"),
        "{refusal}"
    );
    assert!(refusal.contains("items__find_items"), "{refusal}");
}

/// A tool spec no model could be offered (no name, a name that is not
/// text, or one Leviath refuses) is left out of the server's tools, as
/// Leviath's own catalog leaves it out; a server name Leviath refuses is
/// refused outright.
#[test]
fn tool_specs_no_model_could_be_offered_are_left_out() {
    let env = OfflineEnv::new("/work")
        .with_mcp_server(
            "items",
            &[
                json!({"description": "nameless"}),
                json!({"name": 7}),
                json!({"name": "has space"}),
                spec("fine"),
            ],
        )
        .unwrap();
    let names: Vec<String> = env.mcp[&McpServerName::new("items").unwrap()]
        .iter()
        .map(|tool| tool.name.to_string())
        .collect();
    assert_eq!(names, ["items__fine"]);
    let refused = OfflineEnv::new("/work")
        .with_mcp_server("no good", &[])
        .err()
        .unwrap();
    assert!(refused.contains("no good"), "{refused}");
    let refused = OfflineEnv::new("/work")
        .with_installed_tools(&["web search"])
        .err()
        .unwrap();
    assert!(refused.contains("web search"), "{refused}");
}

/// The machine's plain answers: no blueprint is installed, the workdir is
/// the request's or the machine's own, every path exists, every
/// dependency is met, nothing is fingerprinted, and summaries go where the
/// graph names.
#[tokio::test]
async fn the_machine_answers_for_what_the_daemon_would_know() {
    let env = OfflineEnv::new("/work");
    let refusal = env
        .blueprint(&BlueprintRef::parse("coder").unwrap())
        .await
        .unwrap_err();
    assert!(
        refusal.message.contains("no blueprint 'coder'"),
        "{refusal}"
    );
    assert_eq!(env.workdir(None).unwrap(), PathBuf::from("/work"));
    assert_eq!(
        env.workdir(Some(Path::new("/task"))).unwrap(),
        PathBuf::from("/task")
    );
    assert!(env.path_exists(
        Path::new("/work"),
        &WorkdirPath::new("missing.md").unwrap(),
        PathKind::File
    ));
    let dependency: DependencyDef =
        serde_json::from_value(json!({"name": "git", "needs": {"binary": "git"}})).unwrap();
    env.dependency(&dependency, None).await.unwrap();
    assert_eq!(
        env.provider_fingerprint(&ProviderName::new("meta").unwrap()),
        None
    );
    assert_eq!(
        env.mcp_fingerprint(&McpServerName::new("items").unwrap()),
        None
    );
    let named = vec![ModelRef::parse("muse-spark-1.3").unwrap()];
    assert_eq!(env.compaction_routes(&named).unwrap().routes, named);
    assert!(env.new_run_id("x").as_str().starts_with("check-"));
}

/// A dry run reads the seeds that only read: fixed text, and the workdir
/// files a seed names that are there (a glob matches nothing); it never
/// runs one with side effects, and asking for one is refused.
#[tokio::test]
async fn seeds_that_read_are_read_and_seeds_with_effects_never_run() {
    let workdir = tempfile::tempdir().unwrap();
    std::fs::write(workdir.path().join("NOTES.md"), "kept").unwrap();
    let env = OfflineEnv::new(workdir.path());
    let mut graph = graph_with("items", &["read_file"], &[]);
    let regions = graph["layout"]["regions"].as_array_mut().unwrap();
    let notes = regions.iter_mut().find(|r| r["name"] == "notes").unwrap();
    notes["seed"] = json!({"files": ["NOTES.md", "GONE.md"]});
    regions.push(
        json!({"name": "listed", "kind": "pinned", "budget": "5%", "seed": {"glob": "*.md"}}),
    );
    regions
        .push(json!({"name": "ran", "kind": "pinned", "budget": "5%", "seed": {"command": "ls"}}));
    let request = own_launch(&graph, workdir.path());
    let spawn = offline_request(&request, &graph, "offline", "check").unwrap();
    let checked = resolve(&spawn, &Caller::TopLevel, &env, ResolveMode::Check)
        .await
        .unwrap();
    let seeded = |name: &str| {
        checked
            .spec
            .seeded
            .get(name)
            .map(|region| region.text.clone())
    };
    assert_eq!(seeded("notes"), Some("kept".to_string()));
    // Nothing matched, so nothing is seeded.
    assert_eq!(seeded("listed"), None);
    // A real spawn runs the command seed, which this machine refuses: the
    // region is left empty, and the run's notes say why.
    let spawned = resolve(&spawn, &Caller::TopLevel, &env, ResolveMode::Spawn)
        .await
        .unwrap();
    let notes = spawned.spec.stages[0].notes.join("\n");
    assert!(
        notes.contains(
            "region 'ran': seed failed, left empty: a dry run never runs a seed with side effects"
        ),
        "{notes}"
    );
    assert_eq!(spawned.spec.seeded.get("ran"), None);
}

/// The offline request is the daemon's request, read back: every input
/// [`spawn_inputs`] sends under its name, the workdir, the launch policy
/// with the tools the task allows, every attachment's bytes (a file by
/// its path in the workdir), the metadata and the key.
#[test]
fn the_offline_request_is_the_daemon_s_request_read_back() {
    let workdir = tempfile::tempdir().unwrap();
    std::fs::write(workdir.path().join("sheet.png"), b"\x89PNG").unwrap();
    let graph = graph_with("items", &["read_file"], &[]);
    let mut request = own_launch(&graph, workdir.path());
    request.unattended = true;
    request.allow.push("shell".to_string());
    request.attachments = vec![
        TaskAttachment {
            name: "sheet.png".to_string(),
            content: AttachmentContent::Path("sheet.png".to_string()),
            mime: "image/png".to_string(),
            sha256: None,
            region: Some("notes".to_string()),
            caption: Some("the sheet".to_string()),
        },
        TaskAttachment {
            name: "brief.txt".to_string(),
            content: AttachmentContent::Bytes(b"brief".to_vec()),
            mime: "text/plain".to_string(),
            sha256: None,
            region: None,
            caption: None,
        },
    ];
    let spawn = offline_request(&request, &graph, "w1", "k1").unwrap();
    assert_eq!(
        spawn.inputs["task"],
        RawInput::Text("Check the graph\n\nResolve every stage.".to_string())
    );
    assert_eq!(spawn.workdir.as_deref(), Some(workdir.path()));
    assert_eq!(spawn.launch.unattended, Unattended::Off);
    let allowed: Vec<String> = spawn.launch.allow.iter().map(ToString::to_string).collect();
    assert_eq!(allowed, ["write_file", "edit_file", "shell"]);
    assert_eq!(spawn.attachments[0].data.0, b"\x89PNG");
    assert_eq!(
        spawn.attachments[0]
            .region
            .as_ref()
            .map(ToString::to_string),
        Some("notes".to_string())
    );
    assert_eq!(spawn.attachments[1].data.0, b"brief");
    assert_eq!(spawn.delivery.metadata["polywright.window"], "w1");
    assert_eq!(spawn.delivery.metadata["polywright.task"], "task_1");
    assert_eq!(
        spawn
            .delivery
            .idempotency_key
            .as_ref()
            .map(ToString::to_string),
        Some("k1".to_string())
    );
    request.run_without_asking = true;
    let spawn = offline_request(&request, &graph, "w1", "k1").unwrap();
    assert_eq!(spawn.launch.unattended, Unattended::All);
}

/// What the request is refused for before it is resolved: a graph
/// Leviath's reader does not take, a tool allowed under a name no tool
/// can have, and an attachment by a path that is not in the workdir.
#[test]
fn a_request_leviath_could_not_read_is_refused_first() {
    let workdir = tempfile::tempdir().unwrap();
    let graph = graph_with("items", &["read_file"], &[]);
    let mut request = own_launch(&graph, workdir.path());
    let mut unreadable = graph.clone();
    unreadable["stages"] = json!("none");
    let refusal = offline_request(&request, &unreadable, "w", "k").unwrap_err();
    assert!(
        refusal.starts_with("Leviath does not read this graph"),
        "{refusal}"
    );
    request.allow.push("no such tool".to_string());
    let refusal = offline_request(&request, &graph, "w", "k").unwrap_err();
    assert!(
        refusal.contains("\"no such tool\" cannot be allowed"),
        "{refusal}"
    );
    request.allow.clear();
    request.attachments.push(TaskAttachment {
        name: "gone.png".to_string(),
        content: AttachmentContent::Path("gone.png".to_string()),
        mime: "image/png".to_string(),
        sha256: None,
        region: None,
        caption: None,
    });
    let refusal = offline_request(&request, &graph, "w", "k").unwrap_err();
    assert!(
        refusal.contains("attachment \"gone.png\" cannot be read"),
        "{refusal}"
    );
    assert!(check_launch_now(&request, &graph, &OfflineEnv::new(workdir.path())).is_err());
}

/// Code a graph carries inline (a stage hook) is read and checked by
/// Leviath's own compilers, and an attachment's bytes are typed by its
/// registry: a sound hook and a text file pass, and a hook that does not
/// compile is refused at its place.
#[tokio::test]
async fn inline_code_is_checked_and_attachments_are_typed() {
    let workdir = tempfile::tempdir().unwrap();
    let env = OfflineEnv::new(workdir.path());
    let mut graph = graph_with("items", &["read_file"], &[]);
    graph["stages"][0]["hooks"] =
        json!({"on_stage_enter": {"inline": "fn on_stage_enter(ctx) {}"}});
    let mut request = own_launch(&graph, workdir.path());
    request.attachments.push(TaskAttachment {
        name: "brief.txt".to_string(),
        content: AttachmentContent::Bytes(b"the brief".to_vec()),
        mime: "text/plain".to_string(),
        sha256: None,
        region: Some("notes".to_string()),
        caption: None,
    });
    check_launch(&request, &graph, &env).await.unwrap();
    graph["stages"][0]["hooks"] = json!({"on_stage_enter": {"inline": "fn on_stage_enter( {"}});
    let refusal = check_launch(&request, &graph, &env).await.unwrap_err();
    assert!(
        refusal.contains("stages.work.hooks.on_stage_enter"),
        "{refusal}"
    );
}

/// A graph Leviath reads that declares an input of each type a hooked
/// agent is given, each bound to a region that takes it.
fn typed_graph() -> Value {
    let pinned = |name: &str, accepts: &[&str]| {
        json!({"name": name, "kind": "pinned", "budget": "5%", "volatility": "stable",
               "accepts": accepts})
    };
    let mut graph = graph_with("items", &["read_file"], &[]);
    graph["layout"]["regions"] = json!([
        pinned("task", &["text/*"]),
        pinned("brief", &["text/*"]),
        pinned("pose", &["image/*"]),
        pinned("references", &["image/*"]),
        {"name": "conversation", "kind": {"kind": "sliding_window", "max_items": 10, "eviction": {"bulk": 2}}, "budget": "20%"}
    ]);
    let brief = json!([{"region": "brief"}]);
    graph["inputs"] = json!([
        {"name": "task", "type": "text", "required": true, "binds": [{"region": "task"}]},
        {"name": "style", "type": {"kind": "choice", "options": ["flat", "ink"]}, "binds": brief},
        {"name": "spec", "type": {"kind": "record", "fields": [
            {"name": "width", "type": {"kind": "int", "min": 1}},
            {"name": "scale", "type": "float"},
            {"name": "tile", "type": "bool"}
        ]}, "binds": brief},
        {"name": "tags", "type": {"kind": "list", "item": "text"}, "binds": brief},
        {"name": "key_pose", "type": {"kind": "file", "accepts": ["image/*"]}, "binds": [{"region": "pose"}]},
        {"name": "references", "type": {"kind": "list", "item": {"kind": "file", "accepts": ["image/*"]}}, "binds": [{"region": "references"}]},
        {"name": "sheet", "type": {"kind": "path", "names": "file", "must_exist": true}, "binds": brief}
    ]);
    graph
}

/// A PNG, as far as its type goes.
const PNG: &[u8] = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR";

/// A launch of [`typed_graph`] in `workdir` with a value of every type,
/// its files in the workdir.
fn typed_launch(graph: &Value, workdir: &Path) -> TaskRequest {
    std::fs::create_dir_all(workdir.join("art")).unwrap();
    for name in ["key.png", "mira.png", "tor.png", "sheet.png"] {
        std::fs::write(workdir.join("art").join(name), PNG).unwrap();
    }
    let typed = crate::inputs::tests::typed_request();
    TaskRequest {
        context: Vec::new(),
        blueprint: None,
        attachments: typed.attachments,
        inputs: typed.inputs,
        ..own_launch(graph, workdir)
    }
}

/// Every typed value reaches Leviath's resolver as the daemon's GraphQL
/// door would read it, and the real resolver takes the whole launch: the
/// choice among its options, the record field by field, the files by
/// their attachments, the path in the workdir.
#[tokio::test]
async fn a_typed_launch_is_read_back_value_by_value_and_resolves() {
    let workdir = tempfile::tempdir().unwrap();
    let graph = typed_graph();
    let request = typed_launch(&graph, workdir.path());
    let spawn = offline_request(&request, &graph, "w1", "k1").unwrap();
    let text = |text: &str| RawInput::Text(text.to_string());
    let expected = BTreeMap::from([
        (
            "task".to_string(),
            text("Check the graph\n\nResolve every stage."),
        ),
        ("style".to_string(), text("ink")),
        (
            "spec".to_string(),
            RawInput::Record(BTreeMap::from([
                ("width".to_string(), RawInput::Int(1920)),
                ("scale".to_string(), RawInput::Float(0.5)),
                ("tile".to_string(), RawInput::Bool(false)),
            ])),
        ),
        (
            "tags".to_string(),
            RawInput::List(vec![text("night"), text("rain")]),
        ),
        ("key_pose".to_string(), text("key.png")),
        (
            "references".to_string(),
            RawInput::List(vec![text("mira.png"), text("tor.png")]),
        ),
        ("sheet".to_string(), text("art/sheet.png")),
    ]);
    assert_eq!(spawn.inputs, expected);
    let env = OfflineEnv::new(workdir.path());
    assert_eq!(check_launch(&request, &graph, &env).await, Ok(()));
    // Leviath holds each value to its declared type: an option the choice
    // does not list, and a path that leaves the workdir.
    let mut wrong = request.clone();
    wrong.inputs[0].value = InputValue::Choice("oil".to_string());
    let refusal = check_launch(&wrong, &graph, &env).await.unwrap_err();
    assert!(refusal.contains("inputs.style"), "{refusal}");
    let mut wrong = request.clone();
    wrong.inputs[5].value = InputValue::Path("../sheet.png".to_string());
    let refusal = check_launch(&wrong, &graph, &env).await.unwrap_err();
    assert!(refusal.contains("inputs.sheet"), "{refusal}");
}

/// Leviath places a file named in a list where the file's own attachment
/// says, not in the region its input binds: left to itself it lands in the
/// task region, which here takes no picture. Sent to its input's region
/// ([`place_listed_files`]), the launch resolves.
#[tokio::test]
async fn a_listed_file_needs_its_own_region_and_gets_its_input_s() {
    let workdir = tempfile::tempdir().unwrap();
    let graph = typed_graph();
    let env = OfflineEnv::new(workdir.path());
    let mut request = typed_launch(&graph, workdir.path());
    for attachment in &mut request.attachments {
        attachment.region = None;
    }
    let refusal = check_launch(&request, &graph, &env).await.unwrap_err();
    assert!(refusal.contains("attachments[1].region"), "{refusal}");
    assert!(refusal.contains("attachments[2].region"), "{refusal}");
    // The file that is an input's whole value is placed by its input.
    assert!(!refusal.contains("attachments[0]"), "{refusal}");
    let regions: BTreeMap<String, String> = polywright_core::graph_inputs::typed(&graph)
        .iter()
        .filter_map(|input| Some((input.name.clone(), input.region()?.to_string())))
        .collect();
    place_listed_files(&request.inputs, &regions, &mut request.attachments);
    let placed: Vec<Option<&str>> = request
        .attachments
        .iter()
        .map(|attachment| attachment.region.as_deref())
        .collect();
    assert_eq!(placed, [None, Some("references"), Some("references")]);
    assert_eq!(check_launch(&request, &graph, &env).await, Ok(()));
}

/// A machine every block renders on: a connected maker of pictures, of
/// music, of speech, of video and of sound effects, each of one provider.
fn studio_machine() -> polywright_core::capability::lookup::ModelSnapshot {
    use polywright_core::capability::lookup::ModelSnapshot;
    use polywright_core::capability::{ModelInfo, ProviderAuth, ProviderInfo};
    let maker = |model: &str, makes: &str| ModelInfo {
        provider: "meta".to_string(),
        model: model.to_string(),
        display_name: None,
        input_types: vec!["text/*".to_string(), "image/*".to_string()],
        output_types: vec![makes.to_string()],
        supports_tools: false,
        context_window: None,
        configured: true,
        pricing: None,
    };
    ModelSnapshot {
        models: vec![
            maker("muse-image-1.0", "image/*"),
            maker("lyria-3", "audio/*"),
            maker("gpt-6-mini-tts", "audio/*"),
            maker("sound-maker-1", "audio/*"),
            maker("veo-4", "video/*"),
        ],
        providers: vec![ProviderInfo {
            id: "meta".to_string(),
            name: "Meta".to_string(),
            auth: ProviderAuth::ApiKey,
            configured: true,
        }],
        order: vec!["meta".to_string()],
        unfit: Vec::new(),
        mime_rows: ModelSnapshot::rows_of(&MimeRegistry::builtin()),
    }
}

/// The block `id` as this machine installs it.
fn block(id: &str) -> ShippedBlueprint {
    let block = polywright_agents::blocks::block(id).expect("a block");
    block
        .shipped(&studio_machine(), VERSION)
        .expect("it renders")
}

/// A start of the block `shipped` by name, with its task and each text
/// input in `context` it declares.
fn block_start(shipped: &ShippedBlueprint, workdir: &Path) -> TaskRequest {
    let declared = polywright_core::graph_inputs::names(&shipped.graph);
    let context = [
        "instructions",
        "context",
        "spec",
        "note",
        "criteria",
        "format",
        "model",
    ]
    .into_iter()
    .filter(|name| declared.contains(*name))
    .map(|name| match name {
        "model" => (name.to_string(), "muse-image-1.0".to_string()),
        "format" => (name.to_string(), "markdown".to_string()),
        name => (name.to_string(), format!("the {name} input")),
    })
    .collect();
    TaskRequest {
        task: TaskId("task_1".into()),
        specialist: shipped.specialist.clone(),
        title: "Draw the frog".into(),
        instructions: "The frog hero, idle, facing right.".into(),
        constraints: Vec::new(),
        acceptance: Vec::new(),
        workdir: workdir.to_path_buf(),
        graph: shipped.graph.clone(),
        context,
        metadata: BTreeMap::new(),
        unattended: true,
        run_without_asking: false,
        allow: Vec::new(),
        attachments: Vec::new(),
        inputs: Vec::new(),
        blueprint: Some(polywright_backend::BlueprintRef {
            name: shipped.name.clone(),
            digest: shipped.digest.clone(),
        }),
    }
}

/// Every block, rendered for a machine and read back from its manifest as
/// Leviath reads it, starts with its task, its text inputs and the caller's
/// model: its inputs bind, its regions fit, its stages have their tools and
/// its artifacts are well declared.
#[test]
fn every_block_resolves_as_leviath_reads_its_manifest() {
    let workdir = tempfile::tempdir().unwrap();
    let env = OfflineEnv::new(workdir.path());
    let mut refused = Vec::new();
    for block in polywright_agents::blocks::all() {
        let shipped = block
            .shipped(&studio_machine(), VERSION)
            .expect("it renders");
        let file: toml::Table = toml::from_str(&shipped.manifest).expect("valid TOML");
        let head = file["blueprint"].as_table().expect("a [blueprint] table");
        let keys: Vec<&str> = head.keys().map(String::as_str).collect();
        assert_eq!(keys, ["description", "name", "version"], "{}", shipped.name);
        let graph = serde_json::to_value(&file["graph"]).expect("plain values");
        assert_eq!(graph, shipped.graph, "{}", shipped.name);
        let request = block_start(&shipped, workdir.path());
        if let Err(problem) = check_launch_now(&request, &graph, &env) {
            refused.push(format!("{}: {problem}", shipped.name));
        }
    }
    assert!(refused.is_empty(), "{}", refused.join("\n\n"));
}

/// The video block takes its frames as attachments, in order, and as
/// paths; PolyWright places each listed file in the region its input binds,
/// so the frames land in `frames` and a reference picture never does. Its
/// length is a whole number of seconds, at least one.
#[test]
fn the_video_block_starts_with_its_frames_placed_in_their_own_region() {
    use polywright_agents::blocks::MAKE_VIDEO_ID;
    use polywright_backend::{AttachmentContent, TaskInput};
    let workdir = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(workdir.path().join("art")).unwrap();
    for name in ["open.png", "close.png", "mira.png", "late.png"] {
        std::fs::write(workdir.path().join("art").join(name), PNG).unwrap();
    }
    let env = OfflineEnv::new(workdir.path());
    let video = block(MAKE_VIDEO_ID);
    let attached = |name: &str| TaskAttachment {
        name: name.to_string(),
        content: AttachmentContent::Path(format!("art/{name}")),
        mime: "image/png".to_string(),
        sha256: None,
        region: None,
        caption: None,
    };
    let mut request = block_start(&video, workdir.path());
    request.attachments = vec![
        attached("open.png"),
        attached("close.png"),
        attached("mira.png"),
    ];
    request.inputs = vec![
        TaskInput::new("frames", InputValue::files(&["open.png", "close.png"])),
        TaskInput::new("references", InputValue::files(&["mira.png"])),
        TaskInput::new(
            "frame_paths",
            InputValue::List(vec![InputValue::Path("art/late.png".to_string())]),
        ),
        TaskInput::new("seconds", InputValue::Int(6)),
    ];
    let regions: BTreeMap<String, String> = polywright_core::graph_inputs::typed(&video.graph)
        .iter()
        .filter_map(|input| Some((input.name.clone(), input.region()?.to_string())))
        .collect();
    place_listed_files(&request.inputs, &regions, &mut request.attachments);
    let placed: Vec<Option<&str>> = request
        .attachments
        .iter()
        .map(|attachment| attachment.region.as_deref())
        .collect();
    assert_eq!(placed, [Some("frames"), Some("frames"), Some("references")]);
    assert_eq!(check_launch_now(&request, &video.graph, &env), Ok(()));
    request.inputs[3].value = InputValue::Int(0);
    let refusal = check_launch_now(&request, &video.graph, &env).unwrap_err();
    assert!(refusal.contains("inputs.seconds"), "{refusal}");
}

/// A blueprint whose fan-out stage hands each item to an installed block.
fn parent_of(worker: &str) -> Value {
    let mut graph = graph_with("items", &[], &[]);
    graph["stages"][0] = json!({
        "name": "work",
        "model": {"models": [{"model": "muse-spark-1.3"}], "allow_user_default": false},
        "mode": {"fan_out": {
            "stage": "work",
            "workers_available": [
                {"name": "frame", "blueprint": worker, "use_for": "Drawing one frame"}
            ],
            "merge_stage": "report",
            "results_region": "notes",
            "max_items": 8,
            "split_prompt": "One item per frame."
        }}
    });
    graph
}

/// A parent that names a block as its fan-out worker resolves on a machine
/// that has the block, and is refused, at the worker, on one that has not.
#[tokio::test]
async fn a_parent_naming_a_block_resolves_where_the_block_is_installed() {
    use polywright_agents::blocks::MAKE_SPRITE_ID;
    let workdir = tempfile::tempdir().unwrap();
    let sprite = block(MAKE_SPRITE_ID);
    let graph = parent_of(&sprite.name);
    let request = own_launch(&graph, workdir.path());
    let with = OfflineEnv::new(workdir.path())
        .with_blueprint(&sprite)
        .unwrap();
    check_launch(&request, &graph, &with).await.unwrap();
    let refusal = check_launch(&request, &graph, &OfflineEnv::new(workdir.path()))
        .await
        .unwrap_err();
    assert!(
        refusal.contains("stages.work.mode.fan_out.workers_available[0]"),
        "{refusal}"
    );
    assert!(
        refusal.contains("no blueprint 'polywright-make-sprite' is installed here"),
        "{refusal}"
    );
}

/// An installed blueprint is loaded by its name, at any revision or the
/// one it is installed at; another revision is not it.
#[tokio::test]
async fn an_installed_blueprint_loads_by_name_and_only_at_its_own_revision() {
    use polywright_agents::blocks::CHECK_ID;
    let workdir = tempfile::tempdir().unwrap();
    let check = block(CHECK_ID);
    let env = OfflineEnv::new(workdir.path())
        .with_blueprint(&check)
        .unwrap();
    let named = BlueprintRef::parse(&check.name).unwrap();
    let loaded = env.blueprint(&named).await.unwrap();
    assert_eq!(loaded.version, VERSION);
    assert_eq!(loaded.base_dir, workdir.path());
    assert_eq!(
        loaded.reference.to_string(),
        format!("{}@{}", check.name, check.digest)
    );
    let pinned = BlueprintRef::parse(&format!("{}@{}", check.name, check.digest)).unwrap();
    assert_eq!(env.blueprint(&pinned).await.unwrap(), loaded);
    let other = Digest::of(b"another revision");
    let stale = BlueprintRef::parse(&format!("{}@{other}", check.name)).unwrap();
    let refusal = env.blueprint(&stale).await.unwrap_err().to_string();
    assert!(
        refusal.contains("is installed here at another revision"),
        "{refusal}"
    );
}

/// A blueprint Leviath would not take is refused as the machine is built:
/// its name, its digest and its graph are each Leviath's to read.
#[test]
fn a_blueprint_leviath_does_not_read_is_not_installed() {
    use polywright_agents::blocks::CHECK_ID;
    let check = block(CHECK_ID);
    let refused = |change: &dyn Fn(&mut ShippedBlueprint)| {
        let mut shipped = check.clone();
        change(&mut shipped);
        let built = OfflineEnv::new("/nowhere").with_blueprint(&shipped);
        built.err().expect("refused")
    };
    let name = refused(&|shipped| shipped.name = "x".repeat(129));
    assert!(name.contains("128"), "{name}");
    let digest = refused(&|shipped| shipped.digest = "abc".to_string());
    assert!(digest.contains("abc"), "{digest}");
    let graph = refused(&|shipped| shipped.graph = json!({"stages": "none"}));
    assert!(
        graph.starts_with("Leviath does not read polywright-check's graph: "),
        "{graph}"
    );
}
