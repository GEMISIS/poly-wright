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
