//! The panel builder's graph: what its builders are told about their own
//! context, and how its check and repair round route what PolyWright
//! already decided.

use super::*;

/// A prompt with its line breaks read as spaces.
fn prompt(stage: &Value) -> String {
    let text = stage["system_prompt"].as_str().expect("a prompt");
    text.split_whitespace().collect::<Vec<_>>().join(" ")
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
