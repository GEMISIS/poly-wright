//! The inputs an installed agent declares, and its line in the Project
//! Agent's `specialists` region.

use polywright_backend::BlueprintAgent;
use serde_json::json;

use super::*;

fn agent(graph: Value) -> BlueprintAgent {
    BlueprintAgent {
        name: "lint".to_string(),
        digest: "d".to_string(),
        version: "1".to_string(),
        description: "Lints.".to_string(),
        graph,
    }
}

#[test]
fn an_agent_s_inputs_are_read_with_whether_each_is_required() {
    let graph = json!({ "inputs": [
        { "name": "task", "required": true },
        { "name": "topic" },
        { "required": true },
    ] });
    assert_eq!(
        declared(&graph),
        [("task".to_string(), true), ("topic".to_string(), false)]
    );
    assert!(declared(&json!({})).is_empty());
}

#[test]
fn its_line_says_where_it_comes_from_and_what_to_give_it() {
    let reads = agent(json!({
        "stages": [{ "tools": ["read_file"] }],
        "inputs": [
            { "name": "task", "required": true },
            { "name": "topic", "required": true, "description": "What to lint for.",
              "type": { "kind": "text" } },
            { "name": "strict", "required": false, "type": { "kind": "bool" } },
            { "required": true },
        ],
    }));
    let writes = agent(json!({
        "stages": [{ "tools": ["write_file"] }],
        "inputs": [{ "name": "topic" }],
    }));
    assert_eq!(
        region_lines(&[reads, writes]),
        [
            "- lint: Lints. (read-only) (installed in Leviath; give in inputs: topic (text, \
             required: What to lint for.); strict (bool, optional))",
            "- lint: Lints. (installed in Leviath; give in inputs: topic (text, optional); it \
             takes no task input, so say the work through its inputs)",
        ]
    );
    assert_eq!(
        region_lines(&[agent(json!({ "inputs": [{ "name": "task" }] }))]),
        ["- lint: Lints. (read-only) (installed in Leviath)"]
    );
}
