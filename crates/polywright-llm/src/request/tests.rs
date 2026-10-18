//! The exact request bodies, as golden JSON.

use polywright_backend::CancelToken;

use super::*;

fn request() -> TurnRequest {
    TurnRequest {
        instructions: "You are the Project Agent.".to_string(),
        context: vec![
            ContextBlock {
                label: "project".to_string(),
                text: "name = \"todo\"".to_string(),
            },
            ContextBlock {
                label: "files".to_string(),
                text: "src/\nREADME.md".to_string(),
            },
        ],
        history: vec![
            TurnItem::User {
                text: "Read the readme".to_string(),
            },
            TurnItem::Opaque {
                item: json!({
                    "id": "rs_1",
                    "type": "reasoning",
                    "encrypted_content": "sealed",
                    "summary": [{ "type": "summary_text", "text": "Reading it" }],
                }),
            },
            TurnItem::Agent {
                text: "Reading it now.".to_string(),
            },
            TurnItem::ToolCall {
                id: "call_1".to_string(),
                name: "read_file".to_string(),
                arguments: json!({ "path": "README.md" }),
            },
            TurnItem::ToolResult {
                id: "call_1".to_string(),
                output: "1: # Todo".to_string(),
                is_error: false,
            },
            TurnItem::ToolCall {
                id: "call_2".to_string(),
                name: "read_file".to_string(),
                arguments: json!({ "path": "../secret" }),
            },
            TurnItem::ToolResult {
                id: "call_2".to_string(),
                output: "paths may not leave the project".to_string(),
                is_error: true,
            },
        ],
        tools: vec![ToolSpec {
            name: "read_file".to_string(),
            description: "Read a file in the project.".to_string(),
            parameters: json!({
                "type": "object",
                "properties": { "path": { "type": "string" } },
                "required": ["path"],
            }),
        }],
        model: "muse-spark-1.3".to_string(),
        effort: Some(" low ".to_string()),
        max_output_tokens: Some(8192),
        cancel: CancelToken::new(),
    }
}

#[test]
fn a_full_turn_becomes_this_exact_body() {
    assert_eq!(
        body(&request()),
        json!({
            "model": "muse-spark-1.3",
            "store": false,
            "stream": true,
            "instructions": "You are the Project Agent.",
            "include": ["reasoning.encrypted_content"],
            "reasoning": { "effort": "low", "summary": "auto" },
            "max_output_tokens": 8192,
            "tool_choice": "auto",
            "parallel_tool_calls": true,
            "tools": [{
                "type": "function",
                "name": "read_file",
                "description": "Read a file in the project.",
                "parameters": {
                    "type": "object",
                    "properties": { "path": { "type": "string" } },
                    "required": ["path"],
                },
                "strict": false,
            }],
            "input": [
                {
                    "type": "message",
                    "role": "developer",
                    "content": [{ "type": "input_text", "text": "## project\n\nname = \"todo\"" }],
                },
                {
                    "type": "message",
                    "role": "developer",
                    "content": [{ "type": "input_text", "text": "## files\n\nsrc/\nREADME.md" }],
                },
                {
                    "type": "message",
                    "role": "user",
                    "content": [{ "type": "input_text", "text": "Read the readme" }],
                },
                {
                    "id": "rs_1",
                    "type": "reasoning",
                    "encrypted_content": "sealed",
                    "summary": [{ "type": "summary_text", "text": "Reading it" }],
                },
                {
                    "type": "message",
                    "role": "assistant",
                    "content": [{ "type": "output_text", "text": "Reading it now." }],
                },
                {
                    "type": "function_call",
                    "call_id": "call_1",
                    "name": "read_file",
                    "arguments": "{\"path\":\"README.md\"}",
                },
                {
                    "type": "function_call_output",
                    "call_id": "call_1",
                    "output": "1: # Todo",
                },
                {
                    "type": "function_call",
                    "call_id": "call_2",
                    "name": "read_file",
                    "arguments": "{\"path\":\"../secret\"}",
                },
                {
                    "type": "function_call_output",
                    "call_id": "call_2",
                    "output": "[error] paths may not leave the project",
                },
            ],
        })
    );
}

#[test]
fn a_bare_turn_sends_no_tools_no_cap_and_no_effort() {
    let request = TurnRequest {
        instructions: String::new(),
        context: Vec::new(),
        history: vec![TurnItem::User {
            text: "hi".to_string(),
        }],
        tools: Vec::new(),
        model: "muse-spark-1.3".to_string(),
        effort: None,
        max_output_tokens: None,
        cancel: CancelToken::new(),
    };
    assert_eq!(
        body(&request),
        json!({
            "model": "muse-spark-1.3",
            "store": false,
            "stream": true,
            "instructions": "",
            "include": ["reasoning.encrypted_content"],
            "reasoning": { "summary": "auto" },
            "input": [{
                "type": "message",
                "role": "user",
                "content": [{ "type": "input_text", "text": "hi" }],
            }],
        })
    );
}

#[test]
fn an_effort_meta_refuses_is_never_sent() {
    for effort in ["none", " none ", "", "   "] {
        assert_eq!(
            reasoning(Some(effort)),
            json!({ "summary": "auto" }),
            "{effort:?}"
        );
    }
    assert_eq!(
        reasoning(Some("xhigh")),
        json!({ "effort": "xhigh", "summary": "auto" })
    );
}

#[test]
fn the_output_cap_is_raised_to_metas_minimum() {
    let mut request = request();
    request.max_output_tokens = Some(1);
    assert_eq!(body(&request)["max_output_tokens"], json!(16));
}
