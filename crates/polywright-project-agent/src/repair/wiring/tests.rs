//! The graph repairs, on the mistakes real agent creator runs made: each
//! one cost a whole new design run before it was fixed here.

use serde_json::{Value, json};

use super::*;
use crate::repair::{kind_fields, workflow_problems};

/// The regions every project agent's inputs bind.
fn input_regions() -> Value {
    let names = [
        "task",
        "constraints",
        "acceptance",
        "project",
        "request",
        "autonomy",
    ];
    names
        .iter()
        .map(|name| json!({"name": name, "kind": "pinned", "budget": "1%"}))
        .collect()
}

fn text_input(name: &str) -> Value {
    json!({
        "name": name,
        "type": {"kind": "text", "multiline": true},
        "binds": [{"region": name}],
    })
}

fn stage(name: &str) -> Value {
    json!({"name": name, "description": format!("The {name} stage"), "tools": ["read_file"]})
}

fn report_stage(name: &str) -> Value {
    json!({
        "name": name,
        "mode": "output",
        "tools": ["submit_output"],
        "allow_complete": true,
        "require_output": true,
        "output": {"format": "markdown"},
    })
}

fn edge(name: &str, from: &str, to: &str) -> Value {
    json!({"name": name, "from": from, "to": to})
}

fn when(name: &str, from: &str, to: &str, when: &str) -> Value {
    json!({"name": name, "from": from, "to": to, "when": when})
}

fn edges_of(graph: &Value) -> Vec<(String, String, String)> {
    graph["edges"]
        .as_array()
        .unwrap()
        .iter()
        .map(|edge| {
            let field = |key: &str| edge[key].as_str().unwrap_or_default().to_string();
            (field("name"), field("from"), field("to"))
        })
        .collect()
}

/// The level designer's draft: `inputs[3]` had no name, so Leviath
/// refused the graph with "inputs[3]: missing field `name`".
#[test]
fn an_unnamed_input_takes_the_region_it_binds() {
    let mut graph = json!({
        "inputs": [
            text_input("task"),
            text_input("constraints"),
            text_input("acceptance"),
            {
                "binds": [{"region": "project"}],
                "description": "The PolyWright project manifest with kind, tools and preferences.",
            },
            text_input("request"),
        ],
        "layout": {"regions": input_regions()},
    });
    let notes = inputs(&mut graph);
    assert_eq!(
        graph["inputs"][3],
        json!({
            "name": "project",
            "binds": [{"region": "project"}],
            "description": "The PolyWright project manifest with kind, tools and preferences.",
            "type": {"kind": "text", "multiline": true},
        })
    );
    assert_eq!(
        notes,
        vec![
            "Named inputs[3] \"project\".".to_string(),
            "Gave the input project the text type.".to_string(),
        ]
    );
    // Nothing left to fix, nothing said.
    assert_eq!(inputs(&mut graph), Vec::<String>::new());
}

#[test]
fn an_unnamed_input_with_no_binds_takes_the_input_its_description_names() {
    let mut graph = json!({
        "inputs": [
            text_input("task"),
            {"description": "How much the user wants to be consulted: their autonomy level.", "type": {"kind": "text"}},
            // Its words name only an input that is taken, so it stays
            // unnamed for Leviath to report.
            {"description": "The task, again."},
            // No words name any input.
            {"type": {"kind": "text"}},
        ],
        "layout": {"regions": input_regions()},
    });
    let notes = inputs(&mut graph);
    assert_eq!(
        graph["inputs"][1],
        json!({
            "name": "autonomy",
            "description": "How much the user wants to be consulted: their autonomy level.",
            "type": {"kind": "text"},
            "binds": [{"region": "autonomy"}],
        })
    );
    assert_eq!(
        graph["inputs"][2],
        json!({"description": "The task, again."})
    );
    assert_eq!(graph["inputs"][3], json!({"type": {"kind": "text"}}));
    assert_eq!(
        notes,
        vec![
            "Named inputs[1] \"autonomy\".".to_string(),
            "Bound the input autonomy to its region.".to_string(),
        ]
    );
}

/// "edges[2].when (relayout): unknown variant `structural flaw`", and the
/// `rework` and `retry` of other runs: each a loop back the model chooses.
#[test]
fn an_edge_condition_leviath_does_not_know_becomes_the_one_it_means() {
    let mut graph = json!({"edges": [
        {"name": "relayout", "from": "validate", "to": "design", "when": "structural flaw",
         "hint": "Validation found a structural flaw."},
        {"name": "regenerate", "from": "check", "to": "make", "when": "retry"},
        {"name": "failed", "from": "make", "to": "report", "when": "Failure"},
        {"name": "stranded", "from": "make", "to": "report", "when": "dead-end"},
        {"name": "on", "from": "plan", "to": "make", "when": "success"},
        {"name": "fine", "from": "plan", "to": "report", "when": "error"},
        {"name": "plain", "from": "plan", "to": "report"},
    ]});
    let notes = conditions(&mut graph);
    let edges = graph["edges"].as_array().unwrap();
    assert_eq!(
        edges[0],
        json!({"name": "relayout", "from": "validate", "to": "design", "when": "llm_choice",
               "hint": "Validation found a structural flaw. Take it when: structural flaw"})
    );
    assert_eq!(edges[1]["when"], "llm_choice");
    assert_eq!(edges[1]["hint"], "Take this edge when: retry");
    assert_eq!(edges[2]["when"], "error");
    assert_eq!(edges[2].get("hint"), None);
    assert_eq!(edges[3]["when"], "dead_end");
    assert_eq!(edges[4]["when"], "always");
    assert_eq!(edges[5]["when"], "error");
    assert_eq!(edges[6].get("when"), None);
    assert_eq!(notes.len(), 5);
    assert_eq!(
        notes[0],
        "Made edges[0]'s when \"structural flaw\" llm_choice."
    );
    for known in CONDITIONS {
        assert_eq!(condition(known), known);
    }
    assert_eq!(condition("  MAX ITERATIONS "), "max_iterations");
    assert_eq!(condition("blocked"), "dead_end");
}

#[test]
fn edge_names_are_given_and_made_unique_per_stage() {
    let mut graph = json!({"edges": [
        {"from": "check", "to": "check", "name": "check"},
        {"from": "check", "to": "check", "name": "check"},
        {"from": "other", "to": "check", "name": "check"},
        {"from": "plan", "to": "make"},
        {"from": "plan"},
    ]});
    let notes = edge_names(&mut graph);
    assert_eq!(
        edges_of(&graph)
            .into_iter()
            .map(|(name, ..)| name)
            .collect::<Vec<_>>(),
        ["check", "check_2", "check", "to_make", "to_next"]
    );
    assert_eq!(notes.len(), 3);
}

/// The illustrator's draft: the check stage's own edges were written from
/// it, to it, so nothing reached it ("stage 'check' is not reachable from
/// graph.entry", and "stage \"check\" has two edges named \"check\"").
#[test]
fn an_unreachable_stage_is_wired_from_the_stages_left_with_no_way_on() {
    let mut graph = json!({
        "entry": "brief",
        "stages": [stage("brief"), stage("illustrate"), stage("paint"), stage("check"), report_stage("report")],
        "edges": [
            edge("illustrate", "brief", "illustrate"),
            edge("paint", "brief", "paint"),
            when("report_error", "brief", "report", "error"),
            edge("check", "check", "check"),
            when("report_error", "illustrate", "report", "error"),
            edge("check", "check", "check"),
            when("report_error", "paint", "report", "error"),
            edge("redo", "check", "illustrate"),
            edge("report", "check", "report"),
        ],
    });
    let notes = wiring(&mut graph);
    let edges = edges_of(&graph);
    let into_check: Vec<&str> = edges
        .iter()
        .filter(|(_, from, to)| to == "check" && from != "check")
        .map(|(_, from, _)| from.as_str())
        .collect();
    assert_eq!(into_check, ["illustrate", "paint"]);
    assert!(edges.contains(&(
        "check_2".to_string(),
        "check".to_string(),
        "check".to_string()
    )));
    assert!(notes.contains(&"Led the stage paint on to check, which nothing reached.".to_string()));
    assert_eq!(graph["edges"][9]["hint"], "The check stage");
    assert_eq!(workflow_problems(&graph), Vec::<String>::new());
}

#[test]
fn an_unreachable_stage_after_working_stages_is_led_from_the_one_before_it() {
    let mut graph = json!({
        "entry": "plan",
        "stages": [stage("plan"), stage("draft"), json!({"name": "check"}), report_stage("report")],
        "edges": [
            edge("draft", "plan", "draft"),
            edge("report", "draft", "report"),
            edge("report", "check", "report"),
        ],
    });
    reachable(&mut graph);
    let edges = edges_of(&graph);
    assert_eq!(
        edges[3],
        (
            "to_check".to_string(),
            "draft".to_string(),
            "check".to_string()
        )
    );
    assert_eq!(graph["edges"][3]["hint"], "Go on to check");
    assert_eq!(workflow_problems(&graph), Vec::<String>::new());
}

#[test]
fn a_stage_nothing_reaches_that_leads_nowhere_is_dropped() {
    let mut graph = json!({
        "stages": [stage("plan"), stage("check"), stage("check_again"), report_stage("report")],
        "edges": [
            edge("check", "plan", "check"),
            edge("report", "check", "report"),
            edge("loop", "check_again", "check_again"),
        ],
    });
    let notes = reachable(&mut graph);
    assert_eq!(graph["entry"], "plan");
    assert_eq!(graph["stages"].as_array().unwrap().len(), 3);
    assert_eq!(edges_of(&graph).len(), 2);
    assert_eq!(
        notes,
        vec![
            "Started the graph at its first stage, plan.".to_string(),
            "Dropped the stage check_again: no edge led to it and it led to no output stage."
                .to_string(),
        ]
    );
    assert_eq!(workflow_problems(&graph), Vec::<String>::new());
    // A graph with no stages is left alone.
    assert_eq!(reachable(&mut json!({"stages": []})), Vec::<String>::new());
}

/// "graph must have at least one output stage; found 0", with "graph.stages
/// has 1 stages": the creator's standard report stage is added.
#[test]
fn a_graph_with_no_output_stage_gets_the_report_stage() {
    let model = json!({"models": [{"model": "muse-spark-1.3"}], "effort": "low"});
    let mut work = stage("design");
    work["model"] = model.clone();
    let mut graph = json!({"entry": "design", "stages": [work]});
    let notes = wiring(&mut graph);
    let report = &graph["stages"][1];
    assert_eq!(report["name"], "report");
    assert_eq!(report["mode"], "output");
    assert_eq!(report["tools"], json!(["submit_output"]));
    assert_eq!(report["model"], model);
    assert_eq!(report["output"]["format"], "markdown");
    assert_eq!(
        edges_of(&graph),
        [
            (
                "report".to_string(),
                "design".to_string(),
                "report".to_string()
            ),
            (
                "report_error".to_string(),
                "design".to_string(),
                "report".to_string()
            ),
        ]
    );
    assert_eq!(graph["edges"][1]["when"], "error");
    assert_eq!(
        notes,
        vec!["Added the output stage report, which reports, and led the stages to it.".to_string()]
    );
    assert_eq!(workflow_problems(&graph), Vec::<String>::new());
}

#[test]
fn the_added_report_stage_takes_a_free_name_and_skips_wired_stages() {
    let mut graph = json!({
        "entry": "plan",
        "stages": [stage("plan"), stage("report")],
        "edges": [edge("go", "plan", "report"), when("oops", "plan", "report", "error")],
    });
    output_stage(&mut graph);
    let added = &graph["stages"][2];
    assert_eq!(added["name"], "final_report");
    assert_eq!(added.get("model"), None);
    // Only the stage with no way on leads to it; the one with an error
    // edge already gets none.
    let into: Vec<(String, String, String)> = edges_of(&graph)
        .into_iter()
        .filter(|(_, _, to)| to == "final_report")
        .collect();
    assert_eq!(
        into,
        [
            (
                "final_report".to_string(),
                "report".to_string(),
                "final_report".to_string()
            ),
            (
                "final_report_error".to_string(),
                "report".to_string(),
                "final_report".to_string()
            ),
        ]
    );
}

#[test]
fn a_stage_that_hands_back_becomes_the_output_stage() {
    let mut submits = stage("write");
    submits["tools"] = json!(["read_file", "submit_output"]);
    let mut declares = stage("make");
    declares["output"] = json!({"artifacts": [{"name": "sprite", "mime_type": "image/*"}]});
    declares.as_object_mut().unwrap().remove("tools");
    let mut graph = json!({
        "entry": "plan",
        "stages": [stage("plan"), submits, declares],
        "edges": [edge("write", "plan", "write"), edge("make", "write", "make")],
    });
    let notes = output_stage(&mut graph);
    for at in [1, 2] {
        let stage = &graph["stages"][at];
        assert_eq!(stage["mode"], "output");
        assert_eq!(stage["require_output"], true);
        assert_eq!(stage["allow_complete"], true);
    }
    assert_eq!(
        graph["stages"][1]["tools"],
        json!(["read_file", "submit_output"])
    );
    assert_eq!(graph["stages"][2]["tools"], json!(["submit_output"]));
    assert_eq!(graph["stages"].as_array().unwrap().len(), 3);
    assert_eq!(notes.len(), 2);
    // One already there needs nothing.
    assert_eq!(output_stage(&mut graph), Vec::<String>::new());
    let mut other = stage("x");
    other["tools"] = json!("read_file");
    let mut odd = json!({"stages": [other]});
    output_stage(&mut odd);
    assert_eq!(odd["stages"][0]["tools"], json!("read_file"));
}

/// "layout.regions[9].kind (conversation): a sliding_window region needs
/// `max_items`".
#[test]
fn a_sliding_window_without_max_items_gets_the_default() {
    let mut graph = json!({"layout": {"regions": [
        {"name": "conversation", "kind": {"kind": "sliding_window", "eviction": {"bulk": 20}}},
    ]}});
    let notes = kind_fields(&mut graph);
    assert_eq!(
        graph["layout"]["regions"][0]["kind"],
        json!({"kind": "sliding_window", "max_items": 40, "eviction": {"bulk": 20}})
    );
    assert_eq!(notes.len(), 1);
}

#[test]
fn fields_written_null_are_left_out() {
    let mut graph = json!({
        "title": "T",
        "mcp_servers": null,
        "inputs": [{"name": "task", "binds": null}],
        "layout": {"regions": [{"name": "files", "seed": null}], "total_budget_tokens": null},
        "stages": [{"name": "plan", "tools": null}],
        "edges": [{"name": "e", "gate": null}],
    });
    let notes = nulls(&mut graph);
    assert_eq!(
        graph,
        json!({
            "title": "T",
            "inputs": [{"name": "task"}],
            "layout": {"regions": [{"name": "files"}]},
            "stages": [{"name": "plan"}],
            "edges": [{"name": "e"}],
        })
    );
    assert_eq!(notes.len(), 6);
    assert_eq!(notes[0], "Left out `mcp_servers`, written null.");
    // What is not a graph is left alone.
    assert_eq!(wiring(&mut Value::Null), Vec::<String>::new());
}

#[test]
fn the_small_repairs_leave_what_isnt_there_alone() {
    // No stages: no output stage to add.
    assert!(output_stage(&mut json!({})).is_empty());
    // A stage made the output keeps its tools and gains submit_output once.
    let mut stage = json!({"name": "make", "tools": ["write_file"]});
    make_output(&mut stage);
    assert_eq!(stage["tools"], json!(["write_file", "submit_output"]));
    make_output(&mut stage);
    assert_eq!(stage["tools"], json!(["write_file", "submit_output"]));
    let mut bare = json!({"name": "bare"});
    make_output(&mut bare);
    assert_eq!(bare["tools"], json!(["submit_output"]));
    // Dropping a stage from a graph with no stages or edges changes nothing.
    let mut empty = json!({});
    drop_stage(&mut empty, "gone");
    assert_eq!(empty, json!({}));
}
