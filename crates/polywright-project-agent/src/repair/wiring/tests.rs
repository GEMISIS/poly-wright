//! The graph repairs, on the mistakes real agent creator runs made: each
//! one cost a whole new design run before it was fixed here.

use polywright_core::specialist::stages::StageRole;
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

/// The level designer's draft bound no region for its `project` input. Its
/// name and type, and every edge's condition, the draft's schema holds, so
/// nothing here guesses them from words.
#[test]
fn an_input_that_binds_nothing_binds_the_region_of_its_name() {
    let mut graph = json!({
        "inputs": [
            text_input("task"),
            {"name": "project", "type": {"kind": "text"}},
            {"name": "elsewhere", "type": {"kind": "text"}},
            {"type": {"kind": "text"}},
        ],
        "layout": {"regions": input_regions()},
    });
    let notes = inputs(&mut graph);
    assert_eq!(
        graph["inputs"][1],
        json!({"name": "project", "type": {"kind": "text"}, "binds": [{"region": "project"}]})
    );
    assert_eq!(
        graph["inputs"][2].get("binds"),
        None,
        "no region of its name"
    );
    assert_eq!(
        graph["inputs"][3].get("name"),
        None,
        "never named from words"
    );
    assert_eq!(notes, ["Bound the input project to its region."]);
    // Nothing left to fix, nothing said.
    assert_eq!(inputs(&mut graph), Vec::<String>::new());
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
fn the_added_report_stage_runs_on_the_last_stage_s_role() {
    // Roles are filled after the repairs, so the report takes the role the
    // last stage names; a review's report judges what the review judges,
    // or the review when it names nothing.
    let cases = [
        (json!({"model_role": "defined"}), json!("defined"), None),
        (
            json!({"model_role": "review", "reviews": "plan"}),
            json!("review"),
            Some(json!("plan")),
        ),
        (
            json!({"model_role": "review"}),
            json!("review"),
            Some(json!("design")),
        ),
    ];
    for (keys, role, reviews) in cases {
        let mut work = stage("design");
        work["model"] = json!({"effort": "low"});
        for (key, value) in keys.as_object().unwrap() {
            work[key] = value.clone();
        }
        let mut graph = json!({"entry": "design", "stages": [work]});
        wiring(&mut graph);
        let report = &graph["stages"][1];
        assert_eq!(report["model_role"], role);
        assert_eq!(report.get("reviews").cloned(), reviews);
        assert_eq!(report["model"], json!({"effort": "low"}));
    }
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

/// The composer a live run designed, as saved: brief, compose (which makes
/// audio), verify (which checks) and deliver.
fn composer() -> polywright_core::specialist::ProjectSpecialist {
    let (_, text) = &crate::tests::agent_fixtures::designs()[0];
    toml::from_str(text).unwrap()
}

/// The tools of the stage `name` of `graph`.
fn tools_of(graph: &Value, name: &str) -> Vec<String> {
    graph["stages"]
        .as_array()
        .unwrap()
        .iter()
        .find(|stage| stage["name"] == name)
        .and_then(|stage| stage["tools"].as_array())
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .map(str::to_owned)
        .collect()
}

/// `graph` as a run with every grant of a proposing run launches it: the
/// store's tools given as [`with_context_tools`] gives them.
fn launched(graph: &Value) -> Value {
    use crate::context_mcp::{Access, ContextSite, with_context_tools};
    let mut graph = graph.clone();
    let site = ContextSite {
        project: "/p".into(),
        run: "r".to_owned(),
    };
    with_context_tools(
        &mut graph,
        std::path::Path::new("/bin/pw"),
        &site,
        Access::Propose,
    );
    graph
}

/// The store's tools the stage `name` of `graph` has.
fn store_tools(graph: &Value, name: &str) -> Vec<String> {
    let prefix = tool_name("");
    let tools = tools_of(graph, name);
    tools
        .into_iter()
        .filter(|tool| tool.starts_with(&prefix))
        .collect()
}

/// Every store tool a proposing run is granted.
fn every_store_tool() -> Vec<String> {
    let names = crate::context_mcp::tool_names(crate::context_mcp::Access::Propose);
    names.into_iter().map(tool_name).collect()
}

#[test]
fn a_check_stage_after_a_media_stage_has_the_tool_that_measures_what_was_made() {
    // Live run 15's composer verified its tracks from stand-ins: it could
    // measure nothing. The roles and outputs are the declarations', the
    // edges the graph's; nothing is read from the stages' words.
    let composer = composer();
    let mut graph = composer.graph.clone();
    assert_eq!(
        checks_after_makers(&graph, &composer.stages),
        [("verify".to_owned(), "compose".to_owned())]
    );
    // Its verify stage lists none of the store's tools, so it has them all
    // at launch, check_made among them: adding it would narrow the stage
    // to it alone.
    assert!(check_made(&mut graph, &composer.stages).is_empty());
    assert_eq!(graph, composer.graph);
    let stage = |graph: &Value, name: &str| {
        let stages = graph["stages"].as_array().unwrap();
        stages
            .iter()
            .find(|stage| stage["name"] == name)
            .unwrap()
            .clone()
    };
    assert!(has_at_launch(&stage(&graph, "verify"), &check_made_tool()));
    assert_eq!(store_tools(&launched(&graph), "verify"), every_store_tool());
    // One that lists some of them and not it is given it, once.
    let mut bare = json!({
        "stages": [{"name": "plan"}, {"name": "make"},
                   {"name": "check", "tools": ["read_file", "items__read_item"]},
                   {"name": "report"}],
        "edges": [edge("made", "make", "check"), edge("checked", "check", "report")],
    });
    let mut declared = composer.stages.clone();
    for (decl, name) in declared.iter_mut().zip(["plan", "make", "check", "report"]) {
        decl.name = name.to_owned();
    }
    assert_eq!(
        check_made(&mut bare, &declared),
        [
            "Gave the stage check, which checks what make makes, items__check_made: it measures \
             a made file and holds it to its part's contract."
        ]
    );
    assert!(check_made(&mut bare, &declared).is_empty());
    assert_eq!(
        store_tools(&launched(&bare), "check"),
        ["items__read_item", "items__check_made"]
    );
    // One with no tools, or marked to keep its own, stays as it is.
    for kept in [
        json!({"name": "check"}),
        json!({"name": "check", "tools": []}),
        json!({"name": "check", "tools": ["items__read_item"], OWN_TOOLS: true}),
    ] {
        let mut graph = bare.clone();
        graph["stages"][2] = kept.clone();
        assert!(check_made(&mut graph, &declared).is_empty(), "{kept}");
        assert_eq!(graph["stages"][2], kept);
        assert!(!has_at_launch(&kept, &check_made_tool()), "{kept}");
    }
    // A check reached only through a stage that makes nothing gets none.
    declared[1].outputs.clear();
    let mut text_only = bare.clone();
    text_only["stages"][2]["tools"] = json!(["items__read_item"]);
    let before = text_only.clone();
    assert!(check_made(&mut text_only, &declared).is_empty());
    assert_eq!(text_only, before);
    assert!(checks_after_makers(&json!({}), &[]).is_empty());
    // A check two makers lead to is given the tool once, for the first.
    declared[1].outputs = vec!["audio/*".to_owned()];
    declared[0].role = StageRole::Make;
    declared[0].outputs = vec!["image/*".to_owned()];
    let mut two = json!({
        "stages": [{"name": "plan"}, {"name": "make"},
                   {"name": "check", "tools": ["items__read_item"]}, {"name": "report"}],
        "edges": [edge("drawn", "plan", "check"), edge("made", "make", "check")],
    });
    assert_eq!(
        checks_after_makers(&two, &declared),
        [("check".to_owned(), "plan".to_owned())]
    );
    assert_eq!(check_made(&mut two, &declared).len(), 1);
    // An output stage never has the store's tools.
    assert!(!has_at_launch(
        &json!({"name": "report", "mode": "output", "tools": ["read_file"]}),
        &check_made_tool()
    ));
}

/// A live run's level designer, as saved: inspect and design (work),
/// validate (check) and report, making the level's map, a data part.
fn level_designer() -> polywright_core::specialist::ProjectSpecialist {
    let (_, text) = &crate::tests::agent_fixtures::designs()[2];
    toml::from_str(text).unwrap()
}

/// The hop game's kinds, as a catalog.
fn hop_catalog() -> KindCatalog {
    KindCatalog::with_project(crate::tests::wrong_files::hop_kinds()).0
}

#[test]
fn a_stage_that_writes_or_checks_a_data_part_has_the_tool_that_holds_it_and_keeps_the_rest() {
    // A stage that wrote a map had no way to hold it to its part's
    // contract, so "no parser was run on it" became a finding. Its stages
    // list none of the store's tools: each keeps every one at launch,
    // check_part among them, and the wiring changes nothing.
    let designer = level_designer();
    let catalog = hop_catalog();
    let data = data_kinds(&designer.produces, &catalog);
    assert_eq!(data.len(), 1);
    let tool = check_part_tool();
    assert_eq!(tool, "items__check_part");
    let mut graph = designer.graph.clone();
    assert!(check_part(&mut graph, &designer.stages, &data).is_empty());
    assert_eq!(graph, designer.graph);
    let run = launched(&graph);
    for stage in ["inspect", "design", "validate"] {
        assert_eq!(store_tools(&run, stage), every_store_tool(), "{stage}");
    }
    assert!(every_store_tool().contains(&tool));
    assert_eq!(tools_of(&run, "report"), ["submit_output"]);
    // A stage that lists two of the store's tools gets check_part beside
    // them, once; one with no tools, or marked to keep its own, stays as it
    // is.
    let stages = graph["stages"].as_array_mut().unwrap();
    stages[0]["tools"] = json!(["read_file", "items__read_item", "items__describe_part"]);
    stages[1]["tools"] = json!([]);
    stages[2]["tools"] = json!(["read_file", "items__read_item"]);
    stages[2][OWN_TOOLS] = json!(true);
    let before = graph.clone();
    let notes = check_part(&mut graph, &designer.stages, &data);
    assert_eq!(
        notes,
        [
            "Gave the stage inspect, which writes or checks a data part, items__check_part: it \
             holds a file the run wrote to its part's contract, as landing will."
        ]
    );
    assert!(check_part(&mut graph, &designer.stages, &data).is_empty());
    assert_eq!(graph["stages"][1], before["stages"][1]);
    assert_eq!(graph["stages"][2], before["stages"][2]);
    let run = launched(&graph);
    assert_eq!(
        store_tools(&run, "inspect"),
        [
            "items__read_item",
            "items__describe_part",
            "items__check_part"
        ]
    );
    assert!(tools_of(&run, "design").is_empty());
    assert_eq!(
        tools_of(&run, "validate"),
        ["read_file", "items__read_item"]
    );
}

#[test]
fn only_a_maker_of_data_parts_has_its_stages_given_the_check() {
    let catalog = hop_catalog();
    // The composer makes the level's music, not its map: no data part.
    let composer = composer();
    assert!(data_kinds(&composer.produces, &catalog).is_empty());
    let mut graph = composer.graph.clone();
    assert!(check_part(&mut graph, &composer.stages, &[]).is_empty());
    assert_eq!(graph, composer.graph);
    // A stage declared for another kind, or to plan, is left alone.
    let designer = level_designer();
    let data = data_kinds(&designer.produces, &catalog);
    let mut declared = designer.stages.clone();
    declared[0].kind = Some(composer.produces[0].clone());
    declared[0].kind.as_mut().unwrap().kind = polywright_core::kind::KindId::new("hero").unwrap();
    declared[1].role = StageRole::Plan;
    declared[2].kind = Some(designer.produces[0].clone());
    let narrowed = json!(["items__read_item"]);
    let mut bare = json!({"stages": [
        {"name": "inspect", "tools": narrowed}, {"name": "design", "tools": narrowed},
        {"name": "validate", "tools": narrowed}, {"name": "report", "mode": "output"}
    ]});
    assert_eq!(data_stages(&bare, &declared, &data), ["validate"]);
    assert_eq!(check_part(&mut bare, &declared, &data).len(), 1);
    assert_eq!(
        tools_of(&bare, "validate"),
        ["items__read_item", "items__check_part"]
    );
    assert_eq!(tools_of(&bare, "inspect"), ["items__read_item"]);
}
