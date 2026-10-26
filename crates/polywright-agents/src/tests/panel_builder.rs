//! The panel builder's graph: what its builders are told about their own
//! context, and how its check and repair round route what PolyWright
//! already decided.

use super::*;

/// A prompt with its line breaks read as spaces.
fn prompt(stage: &Value) -> String {
    let text = stage["system_prompt"].as_str().expect("a prompt");
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The check stage only routes what PolyWright's refused.md says, so it is
/// Spark at low effort, in a few replies, and can't edit or re-judge.
#[test]
fn the_check_stage_routes_what_polywright_decided_on_spark() {
    let catalog = catalog();
    let graph = &catalog.panel_builder.graph;
    let check = stages(graph)
        .iter()
        .find(|stage| stage["name"] == "check")
        .expect("a check stage");
    assert_eq!(
        check["model"],
        json!({"models": [{"model": "muse-spark-1.3"}], "allow_user_default": false, "effort": "low"})
    );
    assert_eq!(check["max_iterations"].as_u64(), Some(6));
    assert_eq!(
        tools_of(check),
        ["read_file", "read_files", "context_append", "context_read"]
    );
    let words = prompt(check);
    for phrase in [
        "You don't judge panels; you route what PolyWright decided",
        "Read .polywright/local/panel-check/refused.md first",
        "A panel refused.md doesn't list was added: never send it back",
        "For each panel refused.md lists, and no other",
        "from the files its builder left",
    ] {
        assert!(words.contains(phrase), "the check says {phrase:?}: {words}");
    }
}

/// The repair round builds again only what PolyWright refused or no
/// builder finished, each from the files its builder left.
#[test]
fn the_repair_round_resumes_only_refused_or_unfinished_panels() {
    let catalog = catalog();
    let graph = &catalog.panel_builder.graph;
    let stage = |name: &str| {
        stages(graph)
            .iter()
            .find(|stage| stage["name"] == name)
            .expect("a stage")
            .clone()
    };
    let check = prompt(&stage("check"));
    assert!(
        check.contains("under \"Lines for `repairs`\": append them as they are"),
        "{check}"
    );
    let repair = stage("repair");
    let split = repair["mode"]["fan_out"]["split_prompt"]
        .as_str()
        .expect("a split prompt");
    let split = split.split_whitespace().collect::<Vec<_>>().join(" ");
    for phrase in [
        "one item per panel `repairs` names and no other",
        "each one PolyWright refused or no builder finished; never a panel that was added",
        "Your earlier files are in the workspace",
        ".polywright/local/panel-check/refusals/<id>.md",
        "Start from them",
    ] {
        assert!(split.contains(phrase), "the repair round says {phrase:?}");
    }
    // Its builders start at the finisher, from the panel's file.
    assert_eq!(
        repair["mode"]["fan_out"]["workers_available"][0]["stage"],
        PANEL_BUILDER_STAGE
    );
}

/// Builders called context_read with a section named `context`, which no
/// stage has: Leviath's pointer to a routed answer says it "is in your
/// context under the 'reading' heading". Every builder that may call it
/// names its real headings, and says there is no `context`.
#[test]
fn every_builder_that_reads_its_context_names_its_real_headings() {
    let catalog = catalog();
    let graph = &catalog.panel_builder.graph;
    let regions: Vec<&str> = graph["layout"]["regions"]
        .as_array()
        .expect("regions")
        .iter()
        .filter_map(|region| region["name"].as_str())
        .collect();
    assert!(!regions.contains(&"context"), "no region is called context");
    let readers: Vec<&Value> = stages(graph)
        .iter()
        .filter(|stage| tools_of(stage).contains(&"context_read"))
        .filter(|stage| stage["tool_routing"]["tool_regions"]["read_file"] == "reading")
        .collect();
    let names: Vec<&str> = readers
        .iter()
        .filter_map(|stage| stage["name"].as_str())
        .collect();
    assert_eq!(
        names,
        ["plan_panel", "build_section", PANEL_BUILDER_STAGE, "check"]
    );
    for stage in readers {
        let words = prompt(stage).to_lowercase();
        for phrase in [
            "`reading`",
            "never call context_read to see",
            "there is no section called `context`",
        ] {
            assert!(
                words.contains(phrase),
                "{} says {phrase:?}: {words}",
                stage["name"]
            );
        }
    }
}

/// The stage `name` of the panel builder's graph.
fn builder_stage(name: &str) -> Value {
    let catalog = catalog();
    stages(&catalog.panel_builder.graph)
        .iter()
        .find(|stage| stage["name"] == name)
        .expect("a stage")
        .clone()
}

/// In the last live run a planner cut off at its cap was asked where to go,
/// picked `sections` with no plan, and the gate gave up and let it through:
/// five section builders were started for a panel with no sections. A
/// planner at its cap now goes straight to the finisher, the gate can't be
/// spent before the cap, and the stage that fans sections out sees only
/// the plan's answer, so it has nothing to make items up from.
#[test]
fn a_panel_with_no_sections_never_fans_out_section_builders() {
    let catalog = catalog();
    let edges = catalog.panel_builder.graph["edges"]
        .as_array()
        .expect("edges")
        .clone();
    let capped: Vec<&Value> = edges
        .iter()
        .filter(|edge| edge["from"] == "plan_panel" && edge["when"] == "max_iterations")
        .collect();
    assert_eq!(capped.len(), 1, "one way out at the cap");
    assert_eq!(capped[0]["to"], PANEL_BUILDER_STAGE);
    assert!(capped[0].get("gate").is_none());
    let into_sections = edges
        .iter()
        .find(|edge| edge["to"] == "build_sections")
        .expect("the sections edge");
    let attempts = into_sections["gate"]["max_attempts"].as_u64();
    let turns = builder_stage("plan_panel")["max_iterations"].as_u64();
    assert!(
        attempts >= turns,
        "the gate outlasts the planner's turns: {attempts:?} < {turns:?}"
    );
    let fan = builder_stage("build_sections");
    assert_eq!(fan["reset"], json!(["conversation"]));
    let hidden = fan["hide"].as_array().expect("hidden regions");
    for region in ["guide", "reading", "guides_read", "recipes_read", "checks"] {
        assert!(
            hidden.contains(&json!(region)),
            "build_sections hides {region}"
        );
    }
    assert_eq!(fan["mode"]["fan_out"]["max_attempts"], 1);
    let split = fan["mode"]["fan_out"]["split_prompt"]
        .as_str()
        .expect("a split prompt");
    let split = split.split_whitespace().collect::<Vec<_>>().join(" ");
    for phrase in [
        "never make an item up",
        "holds only a refusal), call no fan_out",
    ] {
        assert!(split.contains(phrase), "the split says {phrase:?}");
    }
}

/// Builders were refused for badges nothing fed, and for other wiring they
/// made by hand, and never ran the check that says so: they are shown the
/// blocks that come wired (a badge among them, with an example), that each
/// answer lists what is left, and the finisher checks at once.
#[test]
fn the_builders_are_shown_the_blocks_that_come_wired_and_check_early() {
    for name in ["build_section", PANEL_BUILDER_STAGE] {
        let stage = builder_stage(name);
        let words = prompt(&stage);
        for phrase in [
            "Every badge and progress bar is fed, or the check refuses it as static",
            "polywright__panel_block {\"block\": \"agent_status\"",
            "\"agent\": \"<agent>\"",
            "a command's button and badge is the command block",
            "panel_block for a common part",
            "A label that never changes is a text, not a badge",
            "ends with what is left before you submit",
        ] {
            assert!(words.contains(phrase), "{name} says {phrase:?}: {words}");
        }
        assert_eq!(stage["max_iterations"].as_u64(), Some(24), "{name}");
    }
    let words = prompt(&builder_stage(PANEL_BUILDER_STAGE));
    for phrase in [
        "then polywright__check_panel, in the same reply",
        "never remove it to build it again by hand",
    ] {
        assert!(words.contains(phrase), "the finisher says {phrase:?}");
    }
    let words = prompt(&builder_stage("build_section"));
    assert!(words.contains("a use you read is piped from that port to one of your own"));
    let words = prompt(&builder_stage("plan_panel"));
    assert!(words.contains("never inspect what a recipe or item editor made with panel_node"));
}

/// In the last live run three of six skeletons hand-built panels that
/// edit two kinds, read as outside an item editor's "one kind", and every
/// skeleton that split its panel described each section's parts in words,
/// which its builder then wired by hand. The skeleton is told an item
/// editor per kind, how two of them share tabs, and to name each section's
/// parts as their tools take them; a builder that a static badge refuses
/// is told the call that replaces it.
#[test]
fn the_skeleton_names_parts_for_code_to_build_and_a_static_badge_its_call() {
    let words = prompt(&builder_stage("plan_panel"));
    for phrase in [
        "polywright__panel_item_editor, one call per kind",
        "A panel of two kinds is two item editors",
        "each column's id the item editor's section",
        "Most panels are their item editors and blocks, and need no sections",
        "`parts` are what PolyWright builds in it at once, wired",
        "{\"block\": \"item_editor\", \"kind\", \"editors\", \"agent\"}",
        "The purpose says only what its parts don't cover, never a part in words",
    ] {
        assert!(
            words.contains(phrase),
            "the skeleton says {phrase:?}: {words}"
        );
    }
    assert!(!words.contains("The panel edits one kind"), "{words}");
    for name in ["build_section", PANEL_BUILDER_STAGE] {
        let words = prompt(&builder_stage(name));
        assert!(
            words.contains("\"replace\": \"<its id>\", \"agent\": \"<agent>\"}, which puts the block in its place"),
            "{name}: {words}"
        );
    }
    let words = prompt(&builder_stage("build_section"));
    assert!(words.contains("the parts PolyWright built in it already (keep them"));
}
