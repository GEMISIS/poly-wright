//! The agent maker's graph: one stage that reads regions and answers with
//! a hookup.

use serde_json::{Value, json};

use super::*;
use crate::panel_builder::seeded;

/// The names of the graph's regions, in the order they are sent.
fn regions(graph: &Value) -> Vec<&str> {
    let regions = graph["layout"]["regions"].as_array().unwrap();
    regions
        .iter()
        .filter_map(|region| region["name"].as_str())
        .collect()
}

#[test]
fn the_maker_is_one_output_stage_with_no_tool_but_its_answer() {
    let maker = agent_maker();
    assert_eq!(maker.id, AGENT_MAKER_ID);
    assert!(maker.read_only);
    let graph = &maker.graph;
    assert_eq!(graph["entry"], "wire");
    let stages = graph["stages"].as_array().unwrap();
    assert_eq!(stages.len(), 1);
    let stage = &stages[0];
    assert_eq!(stage["name"], "wire");
    assert_eq!(stage["mode"], "output");
    assert_eq!(stage["tools"], json!(["submit_output"]));
    assert_eq!(stage["require_output"], true);
    assert_eq!(stage["output"]["format"], "json");
    // Leviath holds the answer to the hookup's schema.
    assert_eq!(stage["output"]["schema"], hookup_schema());
    // No file access, no shell, no server of tools, and no edge to take: a
    // continued run goes back to its one stage.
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
    assert_eq!(graph.get("continue_at"), None);
    // It runs on the `defined` role's models, by bare name.
    let table = polywright_core::capability::roles::table();
    let defined = table.entries(polywright_core::capability::roles::Role::Defined);
    assert_eq!(stage["model"]["models"], json!(defined));
    assert_eq!(stage["model"]["allow_user_default"], false);
    assert_eq!(stage.get("model_role"), None);
}

#[test]
fn what_never_changes_is_sent_first_then_the_project_then_the_run() {
    let maker = agent_maker();
    let graph = &maker.graph;
    let mut given: Vec<&str> = FIXED.to_vec();
    given.extend(OF_PROJECT);
    given.extend(OF_RUN);
    assert_eq!(
        given,
        [
            "role", "blocks", "own", "project", "kinds", "agents", "prefix", "request", "refused"
        ]
    );
    let sent = regions(graph);
    assert_eq!(sent[..given.len()], given[..]);
    assert_eq!(sent[given.len()..], ["error_report", "conversation"]);
    // Every given region is pinned; only what a refusal adds changes
    // within a run, so the head is read from the cache.
    for region in &graph["layout"]["regions"].as_array().unwrap()[..given.len()] {
        assert_eq!(region["kind"], "pinned", "{region}");
        let grows = region["name"] == REFUSED;
        assert_eq!(region["volatility"] == "grows", grows, "{region}");
    }
    // The fixed regions are seeded, the same text for every project.
    assert_eq!(seeded(graph, "role"), ROLE);
    assert_eq!(seeded(graph, BLOCKS), blocks_text());
    assert_eq!(seeded(graph, OWN), own_text());
    assert_eq!(agent_maker(), maker);
    // The rest are inputs, each bound to the region of its name, and only
    // the request must be given.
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
}

/// The blocks an agent can be are the ones that hand back a file or whose
/// answer is the piece, each as it describes itself, word for word: a
/// change to a block's description or inputs shows here.
#[test]
fn the_blocks_region_lists_each_block_that_makes_a_piece() {
    let text = blocks_text();
    assert_eq!(text, include_str!("blocks.txt"));
    let named: Vec<&str> = text
        .lines()
        .filter_map(|line| line.strip_prefix("## "))
        .collect();
    assert_eq!(
        named,
        [
            "polywright-make-image",
            "polywright-make-sprite",
            "polywright-make-text",
            "polywright-make-data",
            "polywright-make-video",
            "polywright-make-music",
            "polywright-make-speech",
            "polywright-make-sound",
            "polywright-make-frames",
            "polywright-make-pieces",
            "polywright-make-long-music",
            "polywright-make-long-speech",
            "polywright-make-long-sound",
            "polywright-make-long-video",
        ]
    );
    // Each is a section of the whole list, and the schema takes no other.
    for section in text.split("\n## ") {
        let section = section.trim_start_matches("## ").trim_end();
        assert!(crate::blocks::describe().contains(section), "{section}");
    }
    // The schema names every block in words; PolyWright checks the name.
    let blueprint = hookup_schema()["properties"]["blueprint"].clone();
    let said = blueprint["description"].as_str().unwrap().to_owned();
    assert!(said.contains(&named.join(", ")), "{said}");
    assert_eq!(blueprint["type"], "string");
}

#[test]
fn the_answer_is_a_hookup_with_its_instructions() {
    let schema = hookup_schema();
    assert_eq!(schema["additionalProperties"], false);
    assert_eq!(
        schema["required"],
        json!([
            "id",
            "name",
            "description",
            "for",
            "blueprint",
            "inputs",
            "with",
            "outputs",
            "manifest"
        ])
    );
    // An output lands on one piece; an input is always a list of pieces,
    // one or more, in one form a strict mode takes.
    let outputs = &schema["properties"]["outputs"];
    assert_eq!(outputs["additionalProperties"], json!({"type": "string"}));
    let inputs = &schema["properties"]["inputs"];
    assert_eq!(
        inputs["additionalProperties"],
        json!({"type": "array", "items": {"type": "string"}})
    );
    // Nothing a strict structured-output mode commonly refuses.
    let written = schema.to_string();
    for refused in [
        "anyOf",
        "oneOf",
        "allOf",
        "minItems",
        "patternProperties",
        "pattern",
    ] {
        assert!(!written.contains(&format!("\"{refused}\"")), "{refused}");
    }
    let with = &schema["properties"]["with"];
    // A hookup of one block always has them; PolyWright says so when one
    // doesn't, and an agent's own blueprint may have none.
    assert_eq!(with.get("required"), None);
    assert_eq!(
        schema["properties"]["manifest"]["type"],
        json!(["string", "null"])
    );
    // Any other fixed input may be set beside the instructions.
    assert_eq!(with.get("additionalProperties"), None);
}

#[test]
fn the_role_says_how_a_hookup_is_written_and_what_is_not_the_makers() {
    for said in [
        "It is a hookup of one block",
        "never name a model, a tool or a stage",
        "`kind.piece`",
        "`kind.link.piece`",
        "`kind<other.piece`",
        "Nothing else lands",
        "never invent one",
        "Each input is a list of piece references, one or more",
        "one that takes a list may name several, put together in the order given",
        "Only a list input takes several pieces.",
        "Always `instructions`",
        "`spec` and `note` are PolyWright's own",
    ] {
        assert!(ROLE.contains(said), "{said}");
    }
    // Its prompt points at the regions, and ends the turn after one answer.
    let maker = agent_maker();
    let prompt = maker.graph["stages"][0]["system_prompt"].as_str().unwrap();
    for region in FIXED.iter().chain(&OF_PROJECT[1..]).chain(&OF_RUN) {
        assert!(prompt.contains(&format!("`{region}`")), "{region}");
    }
    assert!(prompt.contains("Call submit_output once."));
}

#[test]
fn the_own_region_says_how_a_blueprint_of_an_agent_s_own_is_written() {
    let text = own_text();
    assert!(text.starts_with(OWN_ROLE), "{text}");
    for said in [
        "`prefix` followed by the agent's id",
        "At most 5 stages",
        "`model_role`",
        "`max_items` and `max_attempts`",
        "`requires_children = true`",
        "`spawn_raw_graph = \"deny\"`",
        "No shell",
        "`mode = \"output\"`",
        "`<item id>/<artifact>`",
        "Prefer a hookup of one block",
    ] {
        assert!(OWN_ROLE.contains(said), "{said}");
    }
    // The whole example, and the blocks `blocks` doesn't list that a stage
    // may still hand work to; never the coder's.
    assert!(text.contains(EXAMPLE), "{text}");
    assert!(EXAMPLE.contains(&format!("name = \"{EXAMPLE_PREFIX}frame-checker\"")));
    let more: Vec<&str> = text
        .split("may hand work to these:")
        .nth(1)
        .unwrap()
        .lines()
        .filter_map(|line| line.strip_prefix("## "))
        .collect();
    assert_eq!(more, ["polywright-check"]);
    let workers: Vec<&str> = workers().iter().map(|block| block.id).collect();
    assert_eq!(
        workers,
        [
            "make-image",
            "make-sprite",
            "check",
            "make-text",
            "make-data",
            "make-video",
            "make-music",
            "make-speech",
            "make-sound",
        ]
    );
    // The role says a hookup may carry one.
    assert!(ROLE.contains("- `manifest`: null, for a hookup of one block."));
}

/// Writes the snapshot the test above reads.
#[test]
#[ignore = "writes the snapshot; set POLYWRIGHT_BLOCKS_OUT"]
fn write_the_blocks_region() {
    let out = std::path::PathBuf::from(std::env::var("POLYWRIGHT_BLOCKS_OUT").unwrap());
    std::fs::write(out.join("blocks.txt"), blocks_text()).unwrap();
}
