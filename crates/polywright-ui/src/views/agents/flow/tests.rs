//! An agent's graph as a flow: its stages, the ways between them in plain
//! words, and the flowchart the page draws.

use serde_json::json;

use super::*;
use crate::tests::fixtures::VIDEO_GRAPH;

fn video() -> Value {
    VIDEO_GRAPH.parse().unwrap()
}

#[test]
fn each_stage_says_what_it_runs_on_and_may_do() {
    let stages = stages(&video());
    assert_eq!(stages.len(), 2);
    let brief = &stages[0];
    assert_eq!(brief.name, "brief");
    assert_eq!(brief.title, "Brief");
    assert_eq!(
        brief.description,
        "Read the post and write the video brief."
    );
    assert_eq!(brief.models, ["muse-spark-1.3"]);
    assert_eq!(brief.effort.as_deref(), Some("medium"));
    assert_eq!(brief.tools, ["read_file", "read_files", "context_write"]);
    assert_eq!(brief.abilities, "Reads files");
    assert_eq!((brief.turns, brief.revisits), (Some(30), Some(2)));
    assert_eq!(
        brief.instructions,
        "You work for PolyWright. Write the brief."
    );
    assert!(brief.entry && !brief.output);
    let generate = &stages[1];
    assert_eq!(generate.models, ["sora-2", "sora-2-pro"]);
    assert_eq!(generate.abilities, HANDS_BACK);
    assert_eq!(generate.revisits, None);
    assert!(!generate.entry && generate.output);
}

#[test]
fn a_bare_stage_has_nothing_to_say() {
    let read = stages(&json!({"stages": [{"name": "plan_shots", "require_output": true}]}));
    let plan = &read[0];
    assert_eq!(plan.title, "Plan shots");
    assert_eq!(plan.description, "");
    assert_eq!(plan.models, Vec::<String>::new());
    assert_eq!(plan.effort, None);
    assert_eq!(plan.turns, None);
    assert!(!plan.entry && plan.output);
    assert_eq!(stages(&Value::Null), vec![]);
}

#[test]
fn each_way_on_says_when_it_is_taken() {
    let steps = steps(&video());
    assert_eq!(
        steps,
        [
            Step {
                from: "brief".to_string(),
                to: "generate".to_string(),
                words: "once the brief is written".to_string(),
                fallback: false,
            },
            Step {
                from: "brief".to_string(),
                to: "generate".to_string(),
                words: "if it runs out of turns".to_string(),
                fallback: true,
            },
        ]
    );
}

#[test]
fn every_condition_has_plain_words() {
    let said = |edge: Value| step_words(&edge);
    let way_out = |words: &str| (words.to_string(), true);
    let way_on = |words: &str| (words.to_string(), false);
    assert_eq!(said(json!({"when": "error"})), way_out("if it fails"));
    assert_eq!(said(json!({"when": "stuck"})), way_out("if it gets stuck"));
    assert_eq!(
        said(json!({"when": "dead_end"})),
        way_out("if nothing else fits")
    );
    assert_eq!(said(json!({})), way_on("when it's done"));
    assert_eq!(said(json!({"when": "always"})), way_on("when it's done"));
    assert_eq!(
        said(json!({"when": "llm_choice"})),
        way_on("when it chooses to")
    );
    let gate = |regions: Value| json!({"gate": {"require_regions": regions}});
    assert_eq!(
        said(gate(json!(["shot_list"]))),
        way_on("once the shot list is written")
    );
    assert_eq!(
        said(gate(json!(["plan", "cast", "shot-list"]))),
        way_on("once the plan, cast and shot list are written")
    );
    assert_eq!(said(gate(json!([]))), way_on("when it's done"));
}

#[test]
fn the_diagram_is_a_fixed_left_to_right_flow() {
    let diagram = diagram(&video());
    assert_eq!(diagram.direction, Direction::LeftRight);
    let nodes = &diagram.nodes;
    assert_eq!(nodes[0].id, "brief");
    assert_eq!(nodes[0].title(), "Brief");
    assert_eq!(
        nodes[0].subtitle(),
        Some("muse-spark-1.3 · medium\nReads files")
    );
    assert_eq!(
        nodes[1].subtitle(),
        Some("sora-2 (+1 fallback) · low\nHands back its result")
    );
    assert!(nodes.iter().all(|node| node.shape == Shape::Rounded));
    let edges = &diagram.edges;
    assert_eq!(edges[0].label.as_deref(), Some("once the brief is written"));
    assert_eq!(edges[0].stroke, Stroke::Solid);
    assert_eq!(edges[1].stroke, Stroke::Dotted);
}

#[test]
fn a_way_to_a_stage_the_graph_lacks_is_left_out() {
    let graph = json!({
        "stages": [{"name": "check"}],
        "edges": [{"from": "check", "to": "nowhere"}, {"from": "nowhere", "to": "check"}]
    });
    let diagram = diagram(&graph);
    assert_eq!(diagram.nodes.len(), 1);
    assert!(diagram.edges.is_empty(), "{:?}", diagram.edges);
}

#[test]
fn a_stage_whose_models_are_picked_for_each_task_says_so() {
    let graph = json!({"stages": [
        {"name": "edit", "model": {"models": [], "allow_user_default": false}}
    ]});
    assert_eq!(
        diagram(&graph).nodes[0].subtitle(),
        Some("Picked for each task\nUses no tools")
    );
}

#[test]
fn a_stage_without_models_or_effort_says_its_default() {
    let graph = json!({"stages": [{"name": "check"}]});
    assert_eq!(
        diagram(&graph).nodes[0].subtitle(),
        Some("Your default model\nUses no tools")
    );
}
