//! An installed agent's line in the Project Agent's `specialists` region,
//! and when PolyWright can't start one.

use polywright_backend::BlueprintAgent;
use serde_json::{Value, json};

use super::dispatch::unstartable;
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
fn an_agent_without_inputs_or_needing_a_typed_one_can_t_be_started() {
    assert!(
        unstartable(&json!({}))
            .unwrap()
            .contains("declares no inputs")
    );
    let typed = json!({ "inputs": [
        { "name": "task" },
        { "name": "depth", "required": true, "type": { "kind": "int" } },
    ] });
    assert!(unstartable(&typed).unwrap().contains("depth input as int"));
    let optional = json!({ "inputs": [{ "name": "depth", "type": { "kind": "int" } }] });
    assert_eq!(unstartable(&optional), None);
}

#[test]
fn its_line_says_where_it_comes_from_and_offers_only_text_inputs() {
    let reads = agent(json!({
        "stages": [{ "tools": ["read_file"] }],
        "inputs": [
            { "name": "task", "required": true },
            { "name": "project" },
            { "name": "topic", "required": true, "description": "What to lint for." },
            { "name": "strict", "type": { "kind": "bool" } },
            { "required": true },
        ],
    }));
    let writes = agent(json!({
        "stages": [{ "tools": ["write_file"] }],
        "inputs": [{ "name": "topic" }],
    }));
    let typed = agent(json!({
        "inputs": [{ "name": "depth", "required": true, "type": { "kind": "int" } }],
    }));
    assert_eq!(
        region_lines(&[reads, writes, typed]),
        [
            "- lint: Lints. (read-only) (installed in Leviath; give in inputs: topic \
             (required: What to lint for.))",
            "- lint: Lints. (installed in Leviath; give in inputs: topic (optional); it takes \
             no task input, so say the work through its inputs)",
            "- lint: Lints. (read-only) (installed in Leviath; PolyWright can't start it: it \
             requires its depth input as int, and PolyWright gives text alone)",
        ]
    );
    assert_eq!(
        region_lines(&[agent(json!({ "inputs": [{ "name": "task" }] }))]),
        ["- lint: Lints. (read-only) (installed in Leviath)"]
    );
}
