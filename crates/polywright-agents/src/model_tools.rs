//! The agent creator's model tools: which models handle a type, and adding
//! a type Leviath doesn't know.
//!
//! Leviath runs a run's tools itself, so the tools reach the agent creator
//! as an MCP server its graph declares: PolyWright's own program, started
//! by Leviath with the arguments the service gives it
//! (`models-mcp --desk <dir>`), speaking MCP over stdio. [`with_model_tools`] declares it and
//! gives its tools to the stages that plan the models ([`MODEL_STAGES`]),
//! and makes [`CHECK_DESIGN`] the validator of the stages that hand the
//! design back ([`DESIGN_STAGES`]): PolyWright's whole design check runs on
//! every submission, and one it can't use is refused with what to fix, so
//! the creator fixes it in the same run instead of in a new one.
//!
//! A live setup run (magic-demo, 2026-11-10) showed one design stage
//! submitting the same refused design until its run ended. So the design
//! stage gets [`DESIGN_REFUSALS`] submissions, and the run goes on to
//! [`FIX_STAGE`], which repairs exactly what the design stage's last refusal
//! listed. It reads that refusal in [`REFUSAL_REGIONS`], which
//! [`DESIGN_REFUSAL`] fills from the run's desk as the stage starts; its own
//! refusals are in its conversation.
//! [`tool_specs`] are the tools as its `tools/list` describes them.

use std::path::Path;

use serde_json::{Value, json};

/// The server's name, which Leviath puts before its tools'.
pub const MODEL_SERVER: &str = "polywright";

/// The tool that says which models handle a type.
pub const FIND_MODELS: &str = "find_models";

/// The tool that adds a type to Leviath's mime registry.
pub const REGISTER_MIME_TYPE: &str = "register_mime_type";

/// The agent creator's stages that pick models and are given the tools.
pub const MODEL_STAGES: [&str; 3] = ["study", "plan", "review"];

/// The validator Leviath runs on each design the agent creator submits.
pub const CHECK_DESIGN: &str = "check_design";

/// The agent creator's stage that hands the design back.
pub const DESIGN_STAGE: &str = "design";

/// The agent creator's stage that repairs a design PolyWright refused at
/// [`DESIGN_STAGE`], and hands it back.
pub const FIX_STAGE: &str = "fix_design";

/// The stages whose submissions [`CHECK_DESIGN`] checks.
pub const DESIGN_STAGES: [&str; 2] = [DESIGN_STAGE, FIX_STAGE];

/// How many submissions [`DESIGN_STAGE`] makes before the run goes on to
/// [`FIX_STAGE`]: its one reply (`max_iterations = 1`) and the one more,
/// able only to submit, that Leviath gives an output stage still owing its
/// answer at its cap. A validator can only pass or refuse, so the stage's
/// replies are what bound it; PolyWright counts them too, into the most
/// refusals it lets a run have whatever stage says it submitted.
pub const DESIGN_REFUSALS: u32 = 2;

/// The fixed argument [`CHECK_DESIGN`] is told the submitting stage in.
pub const STAGE_ARG: &str = "stage";

/// The tool that reads the last refused design and its problems from the
/// run's desk, which fills [`REFUSAL_REGIONS`]: never the model's.
pub const DESIGN_REFUSAL: &str = "design_refusal";

/// The argument [`DESIGN_REFUSAL`] takes the region it fills in.
pub const PART_ARG: &str = "part";

/// The regions the last refusal is read into: the design as it was
/// submitted, and every problem it was refused for.
pub const REFUSAL_REGIONS: [&str; 2] = ["refused_design", "design_problems"];

/// The argument [`CHECK_DESIGN`] takes the submission in.
pub const SUBMISSION: &str = "submission";

/// Every tool the server serves, the one list of them: what
/// [`with_model_tools`] marks `"allow"`, and what a launch may let through
/// of the server.
pub const MODEL_TOOLS: [&str; 4] = [
    FIND_MODELS,
    REGISTER_MIME_TYPE,
    CHECK_DESIGN,
    DESIGN_REFUSAL,
];

/// `tool` as a stage lists it: `<server>__<tool>`.
pub fn model_tool_name(tool: &str) -> String {
    format!("{MODEL_SERVER}__{tool}")
}

/// Both tools as `tools/list` describes them.
pub fn tool_specs() -> Vec<Value> {
    vec![
        json!({
            "name": FIND_MODELS,
            "description": "Which models can handle one content type, for one stage. Answers \
                that the type is text (any text model handles it: declare no model), that it \
                is unknown (work out what it is and register it), or the models whose types \
                fit, best first, the best few of each family: each with whether it is \
                connected, whether it is made for the purpose, and why. Never declare a \
                model it marks unfit. Providers made \
                for the purpose that are not connected come last, to connect before use.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "mime": {"type": "string", "description": "The type, type/subtype, or a family such as audio/*."},
                    "direction": {"type": "string", "enum": ["read", "write"], "description": "Whether the stage's model reads it or makes it."},
                    "purpose": {"type": "string", "description": "What the media is for when the stage makes it: one or two lowercase words joined by _, such as music, sound_effect, speech, sprite."},
                    "needs_tools": {"type": "boolean", "description": "Whether the stage calls tools beyond handing its output back."},
                    "family": {"type": "string", "description": "One family of models to list whole, by the first word of their names (such as gemini or gpt). Without it the answer lists the best few of each family, role lists first, and counts the rest."}
                },
                "required": ["mime", "direction"]
            }
        }),
        json!({
            "name": REGISTER_MIME_TYPE,
            "description": "Add a type find_models called unknown to Leviath's mime registry, \
                once you have worked out what it is. PolyWright records it as a project \
                decision under the user's autonomy setting, and answers with what it \
                registered, or why it did not.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "mime": {"type": "string", "description": "The type, type/subtype, lowercase."},
                    "family": {"type": "string", "description": "What providers key their encoders on: text, image, audio, video, model, document or binary."},
                    "is_text": {"type": "boolean", "description": "Whether its files are UTF-8 text a text model reads directly."},
                    "extensions": {"type": "array", "items": {"type": "string"}, "description": "Its file extensions, lowercase, without the dot."},
                    "why": {"type": "string", "description": "What the type is and how you know, in a sentence."},
                    "user_confirmed": {"type": "boolean", "description": "Once you asked the user with ask_user_confirm, naming the type: under a setting that asks first, PolyWright registers it only on a yes it saw itself."}
                },
                "required": ["mime", "family", "is_text", "extensions", "why"]
            }
        }),
        json!({
            "name": CHECK_DESIGN,
            "description": "PolyWright's whole check of a submitted agent design, which Leviath \
                runs on each submission before it is recorded: never call it yourself.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    SUBMISSION: {"type": "string", "description": "The submission, as JSON text."},
                    STAGE_ARG: {"type": "string", "description": "The stage that submitted it."}
                },
                "required": [SUBMISSION]
            }
        }),
        json!({
            "name": DESIGN_REFUSAL,
            "description": "The design PolyWright refused last in this run, or every problem it \
                was refused for, which Leviath reads into a region as a stage starts: never \
                call it yourself.",
            "inputSchema": {
                "type": "object",
                "properties": {PART_ARG: {"type": "string", "enum": REFUSAL_REGIONS, "description": "Which: the refused design or its problems."}},
                "required": [PART_ARG]
            }
        }),
    ]
}

/// `graph`, the agent creator's, with the model tools: their server,
/// started as `program` with `args`, in place of any of its name the graph
/// declares ([`attach_server`]), each of
/// [`MODEL_TOOLS`] marked `"allow"` in the graph's `tool_permissions`, the
/// model tools given to each of [`MODEL_STAGES`], [`CHECK_DESIGN`] the
/// validator of each of [`DESIGN_STAGES`]' output, told which stage
/// submitted (its refusal reaches the creator as the submission's), and
/// each of [`REFUSAL_REGIONS`] seeded by [`DESIGN_REFUSAL`] as each stage
/// starts.
///
/// The marks alone let nothing through: Leviath asks before any MCP tool
/// and lets a graph only tighten that, so a validator at ask refuses the
/// spawn (live run 7, the first at the default settings, had every agent
/// creator refused so). PolyWright's launch reads the marks into the
/// spawn's `allow`, which is what lets them go without asking.
///
/// Three of the four only read or check. [`REGISTER_MIME_TYPE`] writes: a
/// registration adds a row to Leviath's mime registry, which is the whole
/// machine's, not the project's. What stands between the model's call and
/// that row is PolyWright's own decision, not Leviath's ask: under an
/// autonomy setting that lets a low-impact two-way decision go ahead
/// ("Balanced", "Autonomous") it is written and recorded as an assumption;
/// under one that asks ("Guide me") it is written only when PolyWright saw
/// the user answer yes to the agent's question naming the type, never on
/// the call's own `user_confirmed`, and is refused otherwise with what to do.
pub fn with_model_tools(graph: &mut Value, program: &Path, args: &[String]) {
    attach_server(
        graph,
        json!({
            "name": MODEL_SERVER,
            "command": program.display().to_string(),
            "args": args,
        }),
    );
    let [find, register, validator, refusal] = MODEL_TOOLS.map(model_tool_name);
    for tool in [&find, &register, &validator, &refusal] {
        graph["tool_permissions"][tool] = json!("allow");
    }
    let names = [find, register];
    seed_refusal_regions(graph, &refusal);
    let stages = graph["stages"].as_array_mut().into_iter().flatten();
    for stage in stages {
        let planning = MODEL_STAGES.iter().any(|name| stage["name"] == *name);
        let designing = DESIGN_STAGES.iter().any(|name| stage["name"] == *name);
        let given: Vec<&String> = match (planning, designing) {
            (true, _) => names.iter().collect(),
            // Leviath calls only a validator the stage is given.
            (false, true) => vec![&validator],
            (false, false) => continue,
        };
        if let Some(tools) = stage.get_mut("tools").and_then(Value::as_array_mut) {
            tools.extend(given.into_iter().map(|name| json!(name)));
        }
        if designing {
            stage["output"]["validator_tool"] = json!({
                "tool": validator,
                "content_arg": SUBMISSION,
                "args": {STAGE_ARG: stage["name"]},
            });
        }
    }
}

/// `graph` declaring `server` in its `mcp_servers`, in place of any server
/// of the same name it declared already: a graph saved or built before
/// may name one started as another program, whose tools PolyWright's
/// launch would never let through.
pub fn attach_server(graph: &mut Value, server: Value) {
    match graph.get_mut("mcp_servers").and_then(Value::as_array_mut) {
        Some(servers) => {
            servers.retain(|declared| declared["name"] != server["name"]);
            servers.push(server);
        }
        None => graph["mcp_servers"] = json!([server]),
    }
}

/// Seed each of [`REFUSAL_REGIONS`] `graph` declares with a call to
/// `tool` ([`DESIGN_REFUSAL`]), run again as each stage starts. Leviath
/// keeps a region as it was when the call answers nothing, so they stay
/// empty until a submission is refused, and the stage after one reads it.
fn seed_refusal_regions(graph: &mut Value, tool: &str) {
    let regions = graph
        .pointer_mut("/layout/regions")
        .and_then(Value::as_array_mut);
    for region in regions.into_iter().flatten() {
        let Some(part) = REFUSAL_REGIONS.iter().find(|name| region["name"] == **name) else {
            continue;
        };
        region["seed"] = json!({"tools": {
            "calls": [{"tool": tool, "args": {PART_ARG: part}}],
            "refresh": "each_stage",
        }});
    }
}
