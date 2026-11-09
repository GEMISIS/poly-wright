//! The agent creator's model tools: which models handle a type, and adding
//! a type Leviath doesn't know.
//!
//! Leviath runs a run's tools itself, so the tools reach the agent creator
//! as an MCP server its graph declares: PolyWright's own program, started
//! by Leviath with the arguments the service gives it
//! (`models-mcp --desk <dir>`), speaking MCP over stdio. [`with_model_tools`] declares it and
//! gives its tools to the stages that plan the models ([`MODEL_STAGES`]),
//! and makes [`CHECK_DESIGN`] the validator of the stage that hands the
//! design back ([`DESIGN_STAGE`]): PolyWright's whole design check runs on
//! every submission, and one it can't use is refused with what to fix, so
//! the creator fixes it in the same run instead of in a new one.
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

/// The argument [`CHECK_DESIGN`] takes the submission in.
pub const SUBMISSION: &str = "submission";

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
                    "user_confirmed": {"type": "boolean", "description": "Only when the user's autonomy setting asks first and the user said yes."}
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
                "properties": {SUBMISSION: {"type": "string", "description": "The submission, as JSON text."}},
                "required": [SUBMISSION]
            }
        }),
    ]
}

/// `graph`, the agent creator's, with the model tools: their server,
/// started as `program` with `args`, beside any it declares, every tool
/// allowed without asking (PolyWright decides a registration under the
/// user's autonomy setting itself), the model tools given to each of
/// [`MODEL_STAGES`], and [`CHECK_DESIGN`] the validator of
/// [`DESIGN_STAGE`]'s output: its refusal reaches the creator as the
/// submission's.
pub fn with_model_tools(graph: &mut Value, program: &Path, args: &[String]) {
    let server = json!({
        "name": MODEL_SERVER,
        "command": program.display().to_string(),
        "args": args,
    });
    match graph.get_mut("mcp_servers").and_then(Value::as_array_mut) {
        Some(servers) => servers.push(server),
        None => graph["mcp_servers"] = json!([server]),
    }
    let names = [
        model_tool_name(FIND_MODELS),
        model_tool_name(REGISTER_MIME_TYPE),
    ];
    let validator = model_tool_name(CHECK_DESIGN);
    for name in names.iter().chain([&validator]) {
        graph["tool_permissions"][name] = json!("allow");
    }
    let stages = graph["stages"].as_array_mut().into_iter().flatten();
    for stage in stages {
        let planning = MODEL_STAGES.iter().any(|name| stage["name"] == *name);
        let designing = stage["name"] == DESIGN_STAGE;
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
            });
        }
    }
}
