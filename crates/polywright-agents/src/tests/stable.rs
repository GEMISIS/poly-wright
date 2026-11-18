//! A region a graph writes once and then leaves alone is declared stable, so
//! Leviath sends it ahead of what grows and a fresh prompt reads it from the
//! cache instead of writing it again.

use super::*;

/// Each region a shipped graph writes once, as (graph file, region, the stage
/// that writes it). No later stage of that graph writes it again, bar a
/// rewrite of the whole plan after a failed review (coder `plan`), which costs
/// one cache miss when it happens.
const WRITTEN_ONCE: &[(&str, &str, &str)] = &[
    ("coder.toml", "discovery", "discover"),
    ("coder.toml", "workflow", "discover"),
    ("coder.toml", "plan", "plan"),
    ("coder.toml", "baseline", "implement"),
    ("panel_designer.toml", "plan", "plan"),
    ("scaffolder.toml", "plan", "plan"),
];

/// A graph file's region declarations by name.
fn layout_regions(file: &str) -> Vec<Value> {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("src/graphs")
        .join(file);
    let source = std::fs::read_to_string(path).expect("a graph");
    let parsed: Value = toml::from_str(&source).expect("valid TOML");
    parsed["graph"]["layout"]["regions"]
        .as_array()
        .expect("regions")
        .clone()
}

#[test]
fn every_region_a_graph_writes_once_is_declared_stable() {
    for (file, name, stage) in WRITTEN_ONCE {
        let regions = layout_regions(file);
        let region = regions
            .iter()
            .find(|region| region["name"] == *name)
            .unwrap_or_else(|| panic!("{file} has no region {name}"));
        assert_eq!(
            region["volatility"], "stable",
            "{file}: `{name}` is written once, by {stage}, so it is declared stable"
        );
    }
}

#[test]
fn a_region_that_is_rewritten_every_visit_is_not_declared_stable() {
    let regions = layout_regions("coder.toml");
    for name in [
        "verify_build",
        "verify_tests",
        "verify_run",
        "verify_exercise",
    ] {
        let region = regions
            .iter()
            .find(|region| region["name"] == name)
            .expect("a verify region");
        assert!(
            region.get("volatility").is_none(),
            "`{name}` is cleared and written again by every implement visit"
        );
    }
}

#[test]
fn the_coders_stable_regions_follow_the_order_their_stages_write_them() {
    let regions = layout_regions("coder.toml");
    let position = |name: &str| {
        regions
            .iter()
            .position(|region| region["name"] == name)
            .unwrap_or_else(|| panic!("no region {name}"))
    };
    let written: Vec<_> = WRITTEN_ONCE
        .iter()
        .filter(|(file, _, _)| *file == "coder.toml")
        .collect();
    for pair in written.windows(2) {
        assert!(
            position(pair[0].1) < position(pair[1].1),
            "`{}` (written by {}) sits ahead of `{}` (written by {}): a prefix cache reads \
             only up to the first block that changed, so a region written later must not \
             sit ahead of one written earlier",
            pair[1].1,
            pair[1].2,
            pair[0].1,
            pair[0].2,
        );
    }
}
