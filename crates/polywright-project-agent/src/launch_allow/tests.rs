use std::collections::BTreeSet;
use std::path::Path;

use serde_json::{Value, json};

use super::{STORE_TOOLS, launch_allows};
use crate::context_mcp::{Access, ContextSite, every_tool_spec, with_context_tools};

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
fn the_store_s_tools_are_every_tool_it_describes() {
    let described: BTreeSet<String> = every_tool_spec()
        .iter()
        .filter_map(|spec| spec["name"].as_str().map(str::to_owned))
        .collect();
    let served: BTreeSet<String> = STORE_TOOLS.iter().map(|name| name.to_string()).collect();
    assert_eq!(served, described);
}

#[test]
fn a_launch_allows_the_store_s_reads_a_stage_is_given_and_keeps_what_it_was_asked() {
    let graph = served(json!({"stages": [
        {"tools": ["read_file", "items__find_items", "items__propose_create"]},
        {"tools": ["items__find_items", "items__read_item", 7]},
        {"mode": "output"},
    ]}));
    let allow = allows(&graph, vec!["write_file".into(), "items__read_item".into()]);
    // A proposal nothing marks goes with the reads: it lands with its task
    // and is undone with it.
    assert_eq!(
        allow,
        [
            "write_file",
            "items__read_item",
            "items__find_items",
            "items__propose_create"
        ]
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
            // A read goes as it always has, whatever a stage says of it.
            {"tools": ["items__find_items"], "tool_permissions": {"items__find_items": "ask"}},
        ],
    }));
    assert_eq!(
        allows(&graph, Vec::new()),
        [
            "items__write_panel_spec",
            "items__look_panel",
            "items__propose_link",
            "items__find_items"
        ]
    );
}

#[test]
fn a_stage_s_own_word_decides_over_the_graph_s_at_every_stage_that_reaches_the_tool() {
    // The graph asks; the one stage given it allows it.
    let graph = served(json!({
        "tool_permissions": {"items__propose_create": "ask"},
        "stages": [{"tools": ["items__propose_create"], "tool_permissions": {"items__propose_create": "allow"}}],
    }));
    assert_eq!(allows(&graph, Vec::new()), ["items__propose_create"]);
    // The graph allows it; one of the two stages given it asks: the launch's
    // allow is the whole run's, so it stays out.
    let graph = served(json!({
        "tool_permissions": {"items__propose_create": "allow"},
        "stages": [
            {"tools": ["items__propose_create"]},
            {"tools": ["items__propose_create"], "tool_permissions": {"items__propose_create": "ask"}},
        ],
    }));
    assert_eq!(allows(&graph, Vec::new()), Vec::<String>::new());
    // A stage that marks a tool it is not given has no say in it.
    let graph = served(json!({
        "tool_permissions": {"items__propose_create": "allow"},
        "stages": [
            {"tools": ["items__propose_create"]},
            {"tools": ["read_file"], "tool_permissions": {"items__propose_create": "deny"}},
        ],
    }));
    assert_eq!(allows(&graph, Vec::new()), ["items__propose_create"]);
}

#[test]
fn a_read_that_checks_a_stage_s_output_goes_even_where_it_is_marked_to_ask() {
    let graph = served(json!({
        "tool_permissions": {"items__check_model": "ask"},
        "stages": [{"tools": ["submit_output"],
                    "output": {"validator_tool": {"tool": "items__check_model"}}}],
    }));
    assert_eq!(allows(&graph, Vec::new()), ["items__check_model"]);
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
    // Marked, but reached nowhere: a mark alone lets nothing through.
    assert_eq!(
        allows(&graph, Vec::new()),
        [
            "polywright__find_models",
            "polywright__check_design",
            "polywright__design_refusal",
        ]
    );
    // A seed runs as each stage starts, so a stage that asks keeps it out,
    // and one with no stage to start in is never let through.
    let mut asking = graph.clone();
    asking["stages"][0]["tool_permissions"] = json!({"polywright__design_refusal": "ask"});
    assert!(!allows(&asking, Vec::new()).contains(&"polywright__design_refusal".to_owned()));
    let mut bare = graph;
    bare["stages"] = json!([]);
    assert_eq!(allows(&bare, Vec::new()), Vec::<String>::new());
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

#[test]
fn the_item_writer_s_launch_lets_its_own_proposals_through_without_asking() {
    // A live run at the default settings stalled on the item writer's
    // `items__propose_create` asking: nobody watches a task's run to answer
    // it, and what it proposes is held to its desk and placed with undo.
    let catalog = polywright_agents::catalog();
    let writer = catalog.specialist(polywright_agents::ITEM_WRITER_ID);
    let mut graph = writer.expect("the item writer ships").graph.clone();
    let site = ContextSite {
        project: "/p".into(),
        run: "r".to_owned(),
    };
    with_context_tools(&mut graph, Path::new(PROGRAM), &site, Access::Propose);
    crate::context_mcp::unmark(&mut graph);
    // As the service launches it at the default settings: nothing asked for
    // beyond what the graph itself lets go.
    assert!(!polywright_core::settings::UserSettings::default().run_without_asking);
    let allow = allows(&graph, Vec::new());
    let reached = super::reached(&graph);
    for propose in [
        "items__propose_copy",
        "items__propose_create",
        "items__propose_set_field",
        "items__propose_link",
        "items__propose_unlink",
    ] {
        let name = propose.to_owned();
        assert!(reached.contains(&name), "the writer is given {propose}");
        assert!(allow.contains(&name), "{propose} in {allow:?}");
    }
    // Nothing it is given of the store's is left to ask.
    let asks: Vec<&String> = reached
        .iter()
        .filter(|tool| tool.starts_with("items__") && !allow.contains(tool))
        .collect();
    assert!(asks.is_empty(), "{asks:?}");
    // What it must never touch stays denied, which no launch lifts.
    for denied in ["write_file", "edit_file", "shell", "bash"] {
        assert_eq!(graph["tool_permissions"][denied], "deny", "{denied}");
        assert!(!allow.contains(&denied.to_owned()), "{denied}");
    }
}

#[test]
fn the_panel_designer_s_marks_let_through_no_write_its_access_took_away() {
    let catalog = polywright_agents::catalog();
    let designer = catalog
        .specialists
        .into_iter()
        .find(|specialist| specialist.id == crate::panels::PANEL_DESIGNER)
        .expect("the panel designer ships");
    let mut graph = designer.graph;
    let site = ContextSite {
        project: "/p".into(),
        run: "r".to_owned(),
    };
    with_context_tools(&mut graph, Path::new(PROGRAM), &site, Access::Read);
    let allow = allows(&graph, Vec::new());
    for write in [
        "items__write_panel_spec",
        "items__look_panel",
        "items__no_plan",
    ] {
        assert_eq!(
            graph["tool_permissions"][write], "allow",
            "{write} still marked"
        );
        assert!(!allow.contains(&write.to_owned()), "{write} in {allow:?}");
    }
    // Its validator, a read, still goes.
    assert!(
        allow.contains(&"items__check_written".to_owned()),
        "{allow:?}"
    );
}
