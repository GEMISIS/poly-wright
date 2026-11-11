use std::path::Path;

use serde_json::{Value, json};

use super::launch_allows;

/// PolyWright's own program, as the tests start it.
const PROGRAM: &str = "/bin/pw";

/// `graph` with PolyWright's own servers declared, started as [`PROGRAM`].
fn served(mut graph: Value) -> Value {
    graph["mcp_servers"] = json!([
        {"name": "items", "command": PROGRAM, "args": []},
        {"name": "polywright", "command": PROGRAM, "args": []},
    ]);
    graph
}

fn allows(graph: &Value, allow: Vec<String>) -> Vec<String> {
    launch_allows(graph, allow, Path::new(PROGRAM))
}

#[test]
fn a_launch_allows_the_store_s_reads_a_stage_is_given_and_keeps_what_it_was_asked() {
    let graph = served(json!({"stages": [
        {"tools": ["read_file", "items__find_items", "items__propose_create"]},
        {"tools": ["items__find_items", "items__read_item", 7]},
        {"mode": "output"},
    ]}));
    let allow = allows(&graph, vec!["write_file".into(), "items__read_item".into()]);
    assert_eq!(
        allow,
        ["write_file", "items__read_item", "items__find_items"]
    );
    assert_eq!(allows(&json!({}), Vec::new()), Vec::<String>::new());
}

#[test]
fn a_store_write_or_the_look_goes_unasked_only_where_the_graph_allows_it() {
    let graph = served(json!({
        "tool_permissions": {
            "items__write_panel_spec": "allow",
            "items__look_panel": "allow",
            "items__propose_create": "ask",
            "read_file": "allow",
        },
        "stages": [
            // A fan-out worker that writes panels.
            {"tools": ["items__write_panel_spec", "items__look_panel", "items__propose_create", "read_file"]},
            // A stage may allow a tool the graph leaves unmarked.
            {"tools": ["items__propose_link", "items__write_panel_spec"],
             "tool_permissions": {"items__propose_link": "allow"}},
            {"tools": ["items__propose_set_field"], "tool_permissions": {"items__propose_set_field": "ask"}},
            // A read a stage asks about is asked about.
            {"tools": ["items__find_items"], "tool_permissions": {"items__find_items": "ask"}},
        ],
    }));
    assert_eq!(
        allows(&graph, Vec::new()),
        [
            "items__write_panel_spec",
            "items__look_panel",
            "items__propose_link"
        ]
    );
}

#[test]
fn the_model_tools_go_unasked_as_the_graph_marks_them_validator_and_seed_included() {
    let graph = served(json!({
        "tool_permissions": {
            "polywright__find_models": "allow",
            "polywright__check_design": "allow",
            "polywright__design_refusal": "allow",
            "polywright__register_mime_type": "allow",
        },
        "layout": {"regions": [
            {"name": "refused_design", "seed": {"tools": {"calls": [{"tool": "polywright__design_refusal"}]}}},
            {"name": "notes"},
        ]},
        "stages": [
            {"tools": ["polywright__find_models"]},
            {"tools": ["submit_output", "polywright__check_design"],
             "output": {"validator_tool": {"tool": "polywright__check_design"}}},
        ],
    }));
    assert_eq!(
        allows(&graph, Vec::new()),
        [
            "polywright__find_models",
            "polywright__check_design",
            "polywright__design_refusal",
            "polywright__register_mime_type",
        ]
    );
}

#[test]
fn nothing_goes_unasked_that_is_not_polywright_s_own_or_that_the_graph_does_not_allow() {
    let marks = json!({
        "polywright__find_models": "allow",
        "polywright__check_design": "allow",
        "polywright__not_a_tool": "allow",
        "items__propose_create": "allow",
        "github__create_issue": "allow",
    });
    let stages = json!([
        {"tools": ["polywright__find_models", "polywright__not_a_tool", "items__propose_create", "github__create_issue"]},
        {"tools": ["polywright__register_mime_type"],
         "output": {"validator_tool": {"tool": "polywright__check_design"}},
         "tool_permissions": {"polywright__check_design": "ask"}},
    ]);
    // Declared and PolyWright's: the marked ones, a stage's ask kept, and
    // an unmarked model tool asks.
    let graph = served(json!({"tool_permissions": marks, "stages": stages}));
    assert_eq!(
        allows(&graph, Vec::new()),
        ["polywright__find_models", "items__propose_create"]
    );
    // A server of the same name that another program serves, or none, is
    // not PolyWright's.
    let mut foreign = graph.clone();
    foreign["mcp_servers"] = json!([
        {"name": "items", "command": "/bin/other"},
        {"name": "polywright", "url": "https://example.com/mcp"},
        {"name": "github", "command": PROGRAM},
    ]);
    assert_eq!(allows(&foreign, Vec::new()), Vec::<String>::new());
    let mut undeclared = graph;
    undeclared.as_object_mut().unwrap().remove("mcp_servers");
    assert_eq!(allows(&undeclared, Vec::new()), Vec::<String>::new());
}
