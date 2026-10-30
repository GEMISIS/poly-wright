//! The region rules, on small graphs and on the magic game's drafts.

use polywright_core::kind::{KindCatalog, KindDef, KindId};
use polywright_core::specialist::Continuation;

use super::*;
use crate::repair::tests::{game_kinds, gameplay_builder, sprite_artist};

fn kind_ref(id: &str) -> KindRef {
    KindRef {
        kind: KindId::new(id).unwrap(),
        slot: None,
    }
}

fn region<'a>(graph: &'a Value, name: &str) -> &'a Value {
    graph["layout"]["regions"]
        .as_array()
        .unwrap()
        .iter()
        .find(|region| region["name"] == name)
        .unwrap_or_else(|| unreachable!("no region {name}"))
}

fn has_region(graph: &Value, name: &str) -> bool {
    graph["layout"]["regions"]
        .as_array()
        .unwrap()
        .iter()
        .any(|region| region["name"] == name)
}

fn why<'a>(reasons: &'a Reasons, name: &str) -> Vec<&'a str> {
    reasons
        .iter()
        .filter(|(region, _)| region == name)
        .map(|(_, why)| why.as_str())
        .collect()
}

fn facts() -> Facts {
    Facts {
        read_only: true,
        drawing: false,
    }
}

#[test]
fn an_agent_with_image_rules_is_told_how_to_draw() {
    let catalog = KindCatalog::with_project(vec![
        toml::from_str::<KindDef>(
            r#"
id = "icon"
name = "Icon"
description = "An icon"
[[parts]]
name = "art"
accepts = ["image/png"]
contract = "image@1"
spec = { width = 64, height = 64 }
"#,
        )
        .unwrap(),
    ])
    .0;
    assert!(drawing(&[kind_ref("icon")], &catalog));
    assert!(!drawing(&[kind_ref("icon")], &game_kinds()));
    assert!(!drawing(&[kind_ref("sprite")], &game_kinds()));
    assert!(!drawing(&[], &catalog));
}

#[test]
fn media_regions_the_task_and_the_brief_are_pinned() {
    let mut graph = json!({"layout": {"regions": [
        {"name": "task", "kind": "compacting", "budget": "2%"},
        {"name": "brief", "kind": {"kind": "sliding_window", "max_items": 4}, "budget": "2%"},
        {"name": "sheet", "kind": "compacting", "budget": "2%", "accepts": ["image/*"]},
        {"name": "refs", "kind": "temporary", "budget": "2%", "accepts": ["video/mp4", "text/plain"]},
        {"name": "ok", "kind": "pinned", "budget": "2%", "accepts": ["image/*"]},
        {"name": "findings", "kind": "temporary", "budget": "2%", "accepts": ["text/plain"]},
        {"name": "files", "kind": "compacting", "budget": "2%"},
        {"name": "anything", "kind": "clearable", "budget": "2%", "accepts": ["*/*"]},
    ]}});
    let reasons = enforce(&mut graph, &facts());
    for name in ["task", "brief", "sheet", "refs", "ok"] {
        assert_eq!(region(&graph, name)["kind"], "pinned", "{name}");
    }
    assert_eq!(region(&graph, "findings")["kind"], "temporary");
    assert_eq!(region(&graph, "files")["kind"], "compacting");
    assert_eq!(region(&graph, "anything")["kind"], "clearable");
    assert!(why(&reasons, "sheet")[0].contains("see whole"));
    assert!(why(&reasons, "task")[0].contains("never compacted"));
    assert!(why(&reasons, "ok").is_empty());
}

fn staged(stage: Value) -> Value {
    json!({
        "layout": {"regions": [{"name": "conversation", "kind": "pinned", "budget": "10%"}]},
        "stages": [stage],
    })
}

#[test]
fn every_tool_routes_out_of_the_conversation() {
    let mut graph = staged(json!({"name": "build", "tools": [
        "read_file", "list_dir", "write_file", "shell", "context_append", "ask_user_text",
        "submit_output", "todo_add", "@mcp_tool", "which_command"
    ], "tool_routing": {
        "default_region": "conversation", "keep_results": true,
        "tool_regions": {"write_file": "conversation", "which_command": "notes"}
    }}));
    let reasons = enforce(&mut graph, &facts());
    let routes = &graph["stages"][0]["tool_routing"]["tool_regions"];
    assert_eq!(routes["read_file"], "files");
    assert_eq!(routes["list_dir"], "files");
    assert_eq!(routes["shell"], "run_output");
    assert_eq!(routes["@mcp_tool"], "run_output");
    // On purpose: mapped to the conversation, or to a region of its own.
    assert_eq!(routes["write_file"], "conversation");
    assert_eq!(routes["which_command"], "notes");
    for exempt in [
        "context_append",
        "ask_user_text",
        "submit_output",
        "todo_add",
    ] {
        assert_eq!(routes.get(exempt), None, "{exempt}");
    }
    assert_eq!(region(&graph, "files")["kind"]["kind"], "sliding_window");
    assert_eq!(region(&graph, "run_output")["kind"], "temporary");
    assert!(why(&reasons, "files")[0].contains("added"));
    assert!(why(&reasons, "files")[1].contains("read_file"));
    assert!(
        why(&reasons, "run_output")
            .iter()
            .any(|why| why.contains("shell"))
    );
    // Routing a second time changes nothing.
    let once = graph.clone();
    assert!(
        enforce(&mut graph, &facts())
            .iter()
            .all(|(name, _)| name != "files")
    );
    assert_eq!(graph, once);
}

#[test]
fn a_stage_without_routing_gets_one_and_an_existing_region_is_reused() {
    let mut graph = staged(json!({"name": "build", "tools": ["read_files", "shell"]}));
    graph["layout"]["regions"]
        .as_array_mut()
        .unwrap()
        .push(json!({"name": "files", "kind": "compacting", "budget": "20%"}));
    let reasons = enforce(&mut graph, &facts());
    let routing = &graph["stages"][0]["tool_routing"];
    assert_eq!(routing["default_region"], "conversation");
    assert_eq!(routing["tool_regions"]["read_files"], "files");
    assert_eq!(region(&graph, "files")["kind"], "compacting");
    // Routed into, and capped: one reason each.
    assert_eq!(why(&reasons, "files").len(), 2);
}

#[test]
fn a_region_that_evicts_is_capped_so_it_evicts_on_a_large_window() {
    let mut graph = json!({"layout": {"regions": [
        {"name": "log", "kind": "temporary", "budget": "10%"},
        {"name": "chat", "kind": {"kind": "sliding_window", "max_items": 9}, "budget": {"percent": "20%"}},
        {"name": "kept", "kind": "sliding_window", "budget": {"percent": "5%", "max": 9000}},
        {"name": "brief", "kind": "pinned", "budget": "5%"},
        {"name": "tokens", "kind": "temporary", "budget": 4000},
    ]}});
    let reasons = enforce(&mut graph, &facts());
    let capped = |percent: &str| json!({"percent": percent, "max": REGION_CAP});
    assert_eq!(region(&graph, "log")["budget"], capped("10%"));
    assert_eq!(region(&graph, "chat")["budget"], capped("20%"));
    // A cap already there, a region that never evicts, and a budget in
    // tokens are left as they are.
    assert_eq!(
        region(&graph, "kept")["budget"],
        json!({"percent": "5%", "max": 9000})
    );
    assert_eq!(region(&graph, "brief")["budget"], "5%");
    assert_eq!(region(&graph, "tokens")["budget"], 4000);
    assert!(why(&reasons, "log")[0].contains("capped it at 24000 tokens"));
    assert!(why(&reasons, "brief").is_empty());
}

#[test]
fn a_default_region_outside_the_conversation_is_left_alone() {
    let mut graph = staged(json!({"name": "build", "tools": ["shell"],
        "tool_routing": {"default_region": "files"}}));
    enforce(&mut graph, &facts());
    assert_eq!(
        graph["stages"][0]["tool_routing"],
        json!({"default_region": "files"})
    );
    assert!(!has_region(&graph, "run_output"));
}

#[test]
fn a_stage_with_its_own_layout_is_routed_into_it_and_without_one_is_skipped() {
    let mut own = json!({"stages": [{
        "name": "build", "tools": ["shell"],
        "layout": {"regions": [{"name": "conversation", "kind": "pinned", "budget": "50%"}]},
    }]});
    enforce(&mut own, &facts());
    assert_eq!(
        own["stages"][0]["layout"]["regions"][1]["name"],
        "run_output"
    );
    assert_eq!(
        own["stages"][0]["tool_routing"]["tool_regions"]["shell"],
        "run_output"
    );
    let mut bare = json!({"stages": [{"name": "build", "tools": ["shell"]}, "odd"]});
    let reasons = enforce(&mut bare, &facts());
    assert_eq!(bare["stages"][0].get("tool_routing"), None);
    assert!(reasons.iter().all(|(name, _)| !name.contains("run_output")));
    let mut none = Value::Null;
    assert!(
        enforce(&mut none, &facts())
            .iter()
            .all(|(name, _)| name != "files")
    );
}

#[test]
fn what_polywright_sends_is_declared_once() {
    let mut graph = json!({"inputs": [{"name": "task"}], "layout": {"regions": [
        {"name": "task", "kind": "pinned", "budget": "2%"},
        {"name": "panel", "kind": "pinned", "budget": "2%"},
    ]}});
    let reasons = declare_inputs(&mut graph, &facts());
    let names: Vec<&str> = graph["inputs"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|input| input["name"].as_str())
        .collect();
    // `panel` is a region already, so it is the creator's own.
    assert_eq!(
        names,
        [
            "task",
            "items",
            "media",
            "autonomy",
            "maintained",
            "focus",
            "project_map"
        ]
    );
    assert_eq!(reasons.len(), 6);
    assert!(reasons[0].1.contains("refuses context"));
    assert!(declare_inputs(&mut graph, &facts()).is_empty());

    let mut maker = json!({"layout": {"regions": []}});
    let reasons = declare_inputs(
        &mut maker,
        &Facts {
            read_only: false,
            drawing: true,
        },
    );
    let declared: Vec<&str> = reasons.iter().map(|(name, _)| name.as_str()).collect();
    assert_eq!(
        declared,
        [
            "items",
            "media",
            "panel",
            "autonomy",
            "maintained",
            "focus",
            "project_map",
            "drawing",
            "live_view_protocol"
        ]
    );
    assert_eq!(region(&maker, "live_view_protocol")["budget"], "4%");
    assert_eq!(region(&maker, "focus")["budget"], "1%");
    assert_eq!(region(&maker, "project_map")["budget"], "4%");
    // No layout, nothing to bind to.
    assert!(declare_inputs(&mut json!({}), &facts()).is_empty());
}

fn budget(graph: &Value, name: &str) -> Value {
    region(graph, name)["budget"].clone()
}

#[test]
fn budgets_are_raised_to_the_minimum_and_cut_to_fit() {
    let mut graph = json!({"layout": {"regions": [
        {"name": "a", "kind": "pinned", "budget": "0.5%"},
        {"name": "b", "kind": "pinned", "budget": {"percent": "70%", "max": 9000}},
        {"name": "c", "kind": "pinned", "budget": "50%"},
        {"name": "d", "kind": "pinned", "budget": 4000},
        {"name": "e", "kind": "pinned", "budget": "lots"},
    ]}});
    let reasons = enforce(&mut graph, &facts());
    // 1 + 70 + 50 + the 12% of declared inputs = 133, scaled by 100/133 and floored.
    assert_eq!(budget(&graph, "a"), "1%");
    assert_eq!(budget(&graph, "b"), json!({"percent": "52%", "max": 9000}));
    assert_eq!(budget(&graph, "c"), "37%");
    assert_eq!(budget(&graph, "d"), 4000);
    assert_eq!(budget(&graph, "e"), "lots");
    assert!(why(&reasons, "a")[0].contains("minimum"));
    assert!(why(&reasons, "b")[0].contains("cut its budget from 70% to 52%"));
}

#[test]
fn a_layout_that_fits_is_untouched_and_the_largest_gives_up_the_rounding() {
    let mut fits =
        json!({"layout": {"regions": [{"name": "a", "kind": "pinned", "budget": "60%"}]}});
    enforce(&mut fits, &facts());
    assert_eq!(budget(&fits, "a"), "60%");
    // 33.4 x 3 and the declared inputs overflow: every share is cut and floored.
    let mut thirds = json!({"layout": {"regions": [
        {"name": "a", "kind": "pinned", "budget": "33.4%"},
        {"name": "b", "kind": "pinned", "budget": "33.4%"},
        {"name": "c", "kind": "pinned", "budget": "33.4%"},
    ]}});
    enforce(&mut thirds, &facts());
    assert!(share(&budget(&thirds, "a")).unwrap() <= 33.0);
    // So many regions that the minimums alone overflow: they stay at the
    // minimum rather than looping.
    let many: Vec<Value> = (0..120)
        .map(|index| json!({"name": format!("r{index}"), "kind": "pinned", "budget": "1%"}))
        .collect();
    let mut crowded = json!({"layout": {"regions": many}});
    enforce(&mut crowded, &facts());
    assert_eq!(budget(&crowded, "r0"), "1%");
    // A mix where the floor of the minimum overshoots and the largest pays.
    let mut mixed_regions = vec![json!({"name": "big", "kind": "pinned", "budget": "50%"})];
    mixed_regions.extend(
        (0..60)
            .map(|index| json!({"name": format!("s{index}"), "kind": "pinned", "budget": "1.2%"})),
    );
    let mut mixed = json!({"layout": {"regions": mixed_regions}});
    enforce(&mut mixed, &facts());
    let total: f64 = mixed["layout"]["regions"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|region| share(&region["budget"]))
        .sum();
    assert!(total <= 100.0, "{total}");
}

#[test]
fn a_regionless_graph_and_a_stage_layout_budget_are_handled() {
    let mut graph = json!({"layout": {}, "stages": [{"layout": {"regions": [
        {"name": "a", "kind": "pinned", "budget": "80%"},
        {"name": "b", "kind": "pinned", "budget": "80%"},
    ]}}]});
    enforce(&mut graph, &facts());
    assert_eq!(graph["stages"][0]["layout"]["regions"][0]["budget"], "50%");
}

#[test]
fn the_record_says_what_each_region_is_and_why() {
    let graph = json!({"layout": {"regions": [
        {"name": "brief", "kind": "pinned", "budget": "5%"},
        {"name": "shots", "kind": {"kind": "keyed", "max_entries": 10}, "budget": {"percent": "7%"}},
        {"name": "log", "kind": "temporary", "budget": 500},
        {"name": "odd", "kind": "temporary", "budget": true},
        {"kind": "temporary"},
    ]}});
    let chosen = vec![
        RegionChoice {
            name: "brief".to_string(),
            reason: " The brief is what the run is for. ".to_string(),
            on_continue: Some(Continuation::Keep),
            ..RegionChoice::default()
        },
        RegionChoice {
            name: "gone".to_string(),
            reason: "not in the graph".to_string(),
            ..RegionChoice::default()
        },
    ];
    let repairs: Reasons = vec![("brief".to_string(), "PolyWright pinned it.".to_string())];
    let record = choices(&graph, &chosen, &repairs);
    assert_eq!(record.len(), 5);
    assert_eq!(
        record[0],
        RegionChoice {
            name: "brief".to_string(),
            kind: "pinned".to_string(),
            budget: "5%".to_string(),
            reason: "The brief is what the run is for. PolyWright pinned it.".to_string(),
            on_continue: Some(Continuation::Keep),
        }
    );
    assert_eq!(
        (record[1].kind.as_str(), record[1].budget.as_str()),
        ("keyed", "7%")
    );
    assert_eq!(record[1].reason, "");
    assert_eq!(record[2].budget, "500 tokens");
    assert_eq!(record[3].budget, "");
    assert_eq!(record[4].name, "");
    assert!(choices(&json!({}), &chosen, &repairs).is_empty());
}

#[test]
fn a_region_an_input_binds_is_explained_by_the_input() {
    let graph = json!({
        "inputs": [
            {"name": "task", "description": "The sprite to draw", "binds": [{"region": "task"}]},
            {"name": "constraints", "description": "  ", "binds": [{"region": "limits"}]},
            {"name": "request", "description": "What they said!", "binds": [{"region": "request"}]},
            {"name": "items", "binds": [{"region": "items"}]},
            {"binds": [{"region": "nameless"}]},
            {"name": "stray"},
        ],
        "layout": {"regions": [
            {"name": "task", "kind": "pinned", "budget": "4%"},
            {"name": "limits", "kind": "pinned", "budget": "2%"},
            {"name": "request", "kind": "pinned", "budget": "2%"},
            {"name": "items", "kind": "pinned", "budget": "3%"},
            {"name": "nameless", "kind": "pinned", "budget": "1%"},
            {"name": "notes", "kind": "pinned", "budget": "1%"},
        ]},
    });
    let chosen = vec![RegionChoice {
        name: "request".to_string(),
        reason: "The user's words, for intent.".to_string(),
        ..RegionChoice::default()
    }];
    let repairs: Reasons = vec![
        ("task".to_string(), "PolyWright cut its budget.".to_string()),
        (
            "items".to_string(),
            format!("{DECLARED}items input: it sends that to every agent."),
        ),
    ];
    let record = choices(&graph, &chosen, &repairs);
    let reason = |name: &str| {
        record
            .iter()
            .find(|choice| choice.name == name)
            .map(|choice| choice.reason.clone())
            .unwrap()
    };
    assert_eq!(
        reason("task"),
        "It holds the task input, which PolyWright fills on each task: The sprite to draw. \
         PolyWright cut its budget."
    );
    assert_eq!(
        reason("limits"),
        "It holds the constraints input, which PolyWright fills on each task."
    );
    // The creator's own reason, and a declaration's, are not repeated.
    assert_eq!(reason("request"), "The user's words, for intent.");
    assert_eq!(
        reason("items"),
        format!("{DECLARED}items input: it sends that to every agent.")
    );
    assert_eq!(
        reason("nameless"),
        "It holds the nameless input, which PolyWright fills on each task."
    );
    assert_eq!(reason("notes"), "");
}

#[test]
fn the_sprite_artist_and_gameplay_builder_meet_the_rules() {
    let mut artist = sprite_artist()["graph"].clone();
    crate::repair::region_shapes(&mut artist);
    let reasons = enforce(&mut artist, &facts());
    // Its picture regions were pinned already; its plan stage's shell and
    // writes now have a region instead of the conversation.
    assert_eq!(region(&artist, "sprite")["kind"], "pinned");
    let routes = &artist["stages"][0]["tool_routing"]["tool_regions"];
    assert_eq!(routes["shell"], "run_output");
    assert_eq!(routes["write_file"], "run_output");
    assert_eq!(routes["read_file"], "sprite");
    assert!(has_region(&artist, "run_output"));
    for name in ["items", "media", "panel"] {
        assert_eq!(region(&artist, name)["kind"], "pinned");
        assert!(!why(&reasons, name).is_empty(), "{name}");
    }

    let mut builder = gameplay_builder().graph;
    let builder_facts = Facts {
        read_only: false,
        drawing: false,
    };
    enforce(&mut builder, &builder_facts);
    assert!(has_region(&builder, "live_view_protocol"));
    assert_eq!(
        builder["stages"][0]["tool_routing"]["tool_regions"]["write_file"],
        "run_output"
    );
    assert_eq!(
        builder["stages"][1]["tool_routing"]["tool_regions"]["shell"],
        "run_output"
    );
    // The report stage has only submit_output, which is exempt.
    assert_eq!(builder["stages"][2].get("tool_routing"), None);
    let total: f64 = builder["layout"]["regions"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|region| share(&region["budget"]))
        .sum();
    assert!(total <= 100.0, "{total}");
}

#[test]
fn the_conversation_becomes_a_sliding_window_and_says_why() {
    let mut graph = json!({
        "layout": {"regions": [{"name": "conversation", "kind": "compacting"}]},
        "stages": [{"name": "plan", "layout": {"regions": [
            {"name": "conversation", "kind": {"kind": "pinned"}},
            {"name": "notes", "kind": "compacting"}
        ]}}]
    });
    let reasons = enforce(&mut graph, &facts());
    let window = json!({"kind": "sliding_window", "max_items": 40, "eviction": {"bulk": 20}});
    assert_eq!(region(&graph, "conversation")["kind"], window);
    let own = &graph["stages"][0]["layout"]["regions"];
    assert_eq!(own[0]["kind"], window);
    // Only the conversation is a dialogue.
    assert_eq!(own[1]["kind"], "compacting");
    let said = why(&reasons, "conversation");
    assert_eq!(said.len(), 2);
    assert!(
        said[0].starts_with("PolyWright made it a sliding_window"),
        "{}",
        said[0]
    );
    assert!(said[0].contains("declared compacting"), "{}", said[0]);
    assert!(said[1].contains("declared pinned"), "{}", said[1]);
}

#[test]
fn a_sliding_window_conversation_is_left_alone() {
    let kind = json!({"kind": "sliding_window", "max_items": 12, "eviction": {"bulk": 4}});
    let mut graph = json!({"layout": {"regions": [
        {"name": "conversation", "kind": kind.clone()}
    ]}});
    let reasons = enforce(&mut graph, &facts());
    assert_eq!(region(&graph, "conversation")["kind"], kind);
    assert!(why(&reasons, "conversation").is_empty());
}

#[test]
fn a_saved_agent_s_conversation_is_kept_a_dialogue_at_launch() {
    let mut graph = json!({"layout": {"regions": [
        {"name": "conversation", "kind": "compacting"}
    ]}});
    keep_dialogue(&mut graph);
    assert_eq!(
        region(&graph, "conversation")["kind"]["kind"],
        "sliding_window"
    );
}
