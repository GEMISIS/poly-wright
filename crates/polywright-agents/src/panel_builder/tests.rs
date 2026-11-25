//! The panel builder's graph: one stage that reads regions and answers.

use panel_spec::arrange::{BUILDER_GROUPS, components_text, context::format_text, schema};
use serde_json::{Value, json};

use super::*;

/// The names of the graph's regions, in the order they are sent.
fn regions(graph: &Value) -> Vec<&str> {
    let regions = graph["layout"]["regions"].as_array().unwrap();
    regions
        .iter()
        .filter_map(|region| region["name"].as_str())
        .collect()
}

#[test]
fn the_builder_is_one_output_stage_with_no_tool_but_its_answer() {
    let builder = panel_builder();
    assert_eq!(builder.id, PANEL_BUILDER_ID);
    assert!(builder.read_only);
    let graph = &builder.graph;
    assert_eq!(graph["entry"], "arrange");
    let stages = graph["stages"].as_array().unwrap();
    assert_eq!(stages.len(), 1);
    let stage = &stages[0];
    assert_eq!(stage["name"], "arrange");
    assert_eq!(stage["mode"], "output");
    assert_eq!(stage["tools"], json!(["submit_output"]));
    assert_eq!(stage["require_output"], true);
    assert_eq!(stage["output"]["format"], "json");
    // Leviath holds the answer to the arrangement's own schema.
    assert_eq!(stage["output"]["schema"], schema());
    // No file access, no shell, no server of tools, and no edge to take.
    for tool in [
        "read_file",
        "read_files",
        "list_dir",
        "write_file",
        "edit_file",
        "shell",
        "bash",
    ] {
        assert_eq!(graph["tool_permissions"][tool], "deny", "{tool}");
    }
    assert_eq!(graph.get("mcp_servers"), None);
    assert_eq!(graph.get("edges"), None);
    // It runs on the `defined` role's models, by bare name.
    let table = polywright_core::capability::roles::table();
    let defined = table.entries(polywright_core::capability::roles::Role::Defined);
    assert_eq!(stage["model"]["models"], json!(defined));
    assert_eq!(stage["model"]["allow_user_default"], false);
    assert_eq!(stage.get("model_role"), None);
}

#[test]
fn what_never_changes_is_sent_first_then_the_project_then_the_run() {
    let builder = panel_builder();
    let graph = &builder.graph;
    let mut given: Vec<&str> = FIXED.to_vec();
    given.extend(OF_PROJECT);
    given.extend(OF_RUN);
    assert_eq!(
        given,
        [
            "role",
            "format",
            "components",
            "project",
            "kinds",
            "agents",
            "panels",
            "current",
            "request",
            "problems"
        ]
    );
    let sent = regions(graph);
    assert_eq!(sent[..given.len()], given[..]);
    // What the runtime keeps for itself comes after everything given.
    assert_eq!(sent[given.len()..], ["error_report", "conversation"]);
    // Every given region is pinned and declared stable, so the head is
    // read from the cache.
    for region in &graph["layout"]["regions"].as_array().unwrap()[..given.len()] {
        assert_eq!(region["kind"], "pinned", "{region}");
        assert_eq!(region["volatility"], "stable", "{region}");
    }
    // The fixed regions are seeded, the same text for every project.
    assert_eq!(seeded(graph, "role"), ROLE);
    assert_eq!(seeded(graph, "format"), format_text());
    assert_eq!(
        seeded(graph, "components"),
        components_text(&BUILDER_GROUPS)
    );
    assert_eq!(panel_builder(), builder);
    // The rest are inputs, each bound to the region of its name, and
    // only the request must be given.
    let inputs = graph["inputs"].as_array().unwrap();
    let named: Vec<&str> = inputs
        .iter()
        .filter_map(|input| input["name"].as_str())
        .collect();
    assert_eq!(named, given[FIXED.len()..]);
    for input in inputs {
        assert_eq!(input["binds"], json!([{"region": input["name"]}]));
        assert_eq!(input["required"] == true, input["name"] == REQUEST);
        assert_eq!(seeded(graph, input["name"].as_str().unwrap()), "");
    }
    assert_eq!(seeded(graph, "nowhere"), "");
    assert_eq!(seeded(&json!({}), "role"), "");
}

#[test]
fn the_role_says_what_is_already_decided_and_what_is_asked() {
    for said in [
        "Every piece already has the component that draws it",
        "buttons for the agents that make a shown piece are added for you",
        "Prefer few areas",
        "Never invent one",
        "keep its id",
    ] {
        assert!(ROLE.contains(said), "{said}");
    }
    // Its prompt points at the regions, and ends the turn after one answer.
    let builder = panel_builder();
    let prompt = builder.graph["stages"][0]["system_prompt"]
        .as_str()
        .unwrap();
    for region in FIXED.iter().chain(&OF_PROJECT[1..]).chain(&OF_RUN) {
        assert!(prompt.contains(&format!("`{region}`")), "{region}");
    }
    assert!(prompt.contains("Call submit_output once."));
}
