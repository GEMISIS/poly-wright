//! The agent creator's model tools: which models handle a type, and adding
//! a type Leviath doesn't know.
//!
//! Leviath runs a run's tools itself, so the tools reach the agent creator
//! as an MCP server its graph declares: PolyWright's own program, started
//! by Leviath with the arguments the service gives it
//! (`models-mcp --desk <dir>`), speaking MCP over stdio. [`with_model_tools`] declares it and
//! gives its tools to the stages that plan the models ([`MODEL_STAGES`]);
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
                fit, best first: each with whether it is connected, whether it is made for \
                the purpose, and why. Never declare a model it marks unfit. Providers made \
                for the purpose that are not connected come last, to connect before use.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "mime": {"type": "string", "description": "The type, type/subtype, or a family such as audio/*."},
                    "direction": {"type": "string", "enum": ["read", "write"], "description": "Whether the stage's model reads it or makes it."},
                    "purpose": {"type": "string", "description": "What the media is for when the stage makes it: one or two lowercase words joined by _, such as music, sound_effect, speech, sprite."},
                    "needs_tools": {"type": "boolean", "description": "Whether the stage calls tools beyond handing its output back."}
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
    ]
}

/// `graph`, the agent creator's, with the model tools: their server,
/// started as `program` with `args`, beside any it declares, both tools
/// allowed without asking (PolyWright decides a registration under the
/// user's autonomy setting itself) and given to each of [`MODEL_STAGES`].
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
    for name in &names {
        graph["tool_permissions"][name] = json!("allow");
    }
    let stages = graph["stages"].as_array_mut().into_iter().flatten();
    for stage in stages.filter(|stage| MODEL_STAGES.iter().any(|name| stage["name"] == *name)) {
        if let Some(tools) = stage.get_mut("tools").and_then(Value::as_array_mut) {
            tools.extend(names.iter().map(|name| json!(name)));
        }
    }
}
