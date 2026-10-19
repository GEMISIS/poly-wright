//! The panel recipes: each example parses, binds the files its guide names,
//! and renders with sample files and without them; the brief and the
//! authoring guide name every one.

use std::collections::{BTreeMap, BTreeSet};

use polywright_a2ui::{
    Node, authoring_guide, files, parse, recipe_brief, recipes, render, render_with_files,
};
use serde_json::Value;

/// What a recipe's files might hold, by recipe id.
fn samples(id: &str) -> BTreeMap<String, String> {
    let files: &[(&str, &str)] = match id {
        "pipeline" => &[(
            ".polywright/panels/pipeline/items.json",
            r#"{"summary": "2 due this week", "progress": 0.25,
                "stages": ["Footage", "Rough cut", "Final", "Published"], "counts": [2, 1, 0, 1],
                "items": [{"title": "Episode 12", "stage": "Rough cut", "owner": "Sam", "due": "Oct 24", "next": "Color grade"}]}"#,
        )],
        "calendar" => &[(
            ".polywright/panels/calendar/schedule.json",
            r#"{"next": "Episode 12 publishes Fri Oct 24",
                "upcoming": [{"date": "Fri Oct 24", "time": "9:00", "title": "Episode 12", "where": "YouTube", "status": "Scheduled"}],
                "done": [{"date": "Fri Oct 17", "title": "Episode 11", "where": "YouTube", "status": "Published"}]}"#,
        )],
        "assets" => &[(
            ".polywright/panels/assets/assets.json",
            r#"{"summary": "48 files, 6 to review", "types": ["Footage", "Music", "Thumbnails"], "counts": [30, 8, 10],
                "assets": [{"name": "ep12-a-roll.mov", "type": "Footage", "status": "To review", "where": "footage/ep12/", "updated": "Oct 18"}]}"#,
        )],
        "checklist" => &[(
            ".polywright/panels/checklist/checklist.json",
            r#"{"summary": "3 of 6 done", "progress": 0.5,
                "items": [{"step": "Export the master", "done": "Yes", "who": "Sam", "notes": "ProRes"}]}"#,
        )],
        "metrics" => &[(
            ".polywright/panels/metrics/metrics.json",
            r#"{"summary": "Views up 12% this week", "periods": ["Wk 40", "Wk 41"], "views": [1200, 1344],
                "subscribers": [20, 31], "latest": [{"metric": "Views", "value": "1,344", "change": "+12%"}]}"#,
        )],
        "architecture" => &[(
            "docs/architecture.md",
            "# Architecture\n\nThe web client calls the API.\n\n```mermaid\nflowchart LR\n  \
             web[Web client<br/>React] --> api[API<br/>Lambda]\n  click api \"src/api.ts\"\n```",
        )],
        "roadmap" => &[(
            ".polywright/panels/roadmap/roadmap.json",
            r#"{"status": "On track", "release": "0.4", "progress": 0.4,
                "milestones": [{"title": "Offline editing", "due": "May 2", "status": "Done", "progress": "100%"}]}"#,
        )],
        "test-health" => &[(
            ".polywright/panels/test-health/data.json",
            r##"{"summary": "212 of 220 passing", "runs": ["#40", "#41"], "pass_rate": [95.5, 96.4],
                "failing": [{"test": "sync::merges", "since": "#39", "why": "clock skew"}]}"##,
        )],
        "api-surface" => &[(
            ".polywright/panels/api-surface/api.json",
            r#"{"endpoints": [{"method": "GET", "path": "/plans", "summary": "List plans", "auth": "token"}]}"#,
        )],
        "dependencies" => &[
            (
                ".polywright/panels/dependencies/graph.mmd",
                "flowchart TD\n  ui --> core\n  core --> serde[(serde)]",
            ),
            (
                ".polywright/panels/dependencies/packages.json",
                r#"{"packages": [{"name": "serde", "version": "1", "why": "JSON"}]}"#,
            ),
        ],
        "decisions" => &[
            (
                ".polywright/panels/decisions/decisions.json",
                r#"{"decisions": [{"date": "2026-10-19", "decision": "SQLite", "why": "Local first", "status": "Accepted"}]}"#,
            ),
            (
                "docs/decisions.md",
                "# Decisions\n\n## SQLite\n\nLocal first.",
            ),
        ],
        "model-viewer" => &[(
            ".polywright/panels/model-viewer/notes.md",
            "# The arm\n\nA two-joint arm.\n\n## Base\n\nBolted down.",
        )],
        other => panic!("no samples for {other}"),
    };
    files
        .iter()
        .map(|(path, text)| ((*path).to_owned(), (*text).to_owned()))
        .collect()
}

/// Every node of `tree`, itself first.
fn nodes(tree: &Node) -> Vec<&Node> {
    let mut all = vec![tree];
    match tree {
        Node::Row(children) | Node::Column(children) | Node::List(children) => {
            all.extend(children.iter().flat_map(nodes));
        }
        Node::Card(child) => all.extend(nodes(child)),
        Node::Tabs { tabs, .. } => all.extend(tabs.iter().flat_map(|(_, child)| nodes(child))),
        _ => {}
    }
    all
}

#[test]
fn there_are_twelve_recipes_with_unique_panel_ids_any_project_s_first() {
    let ids: Vec<&str> = recipes().iter().map(|recipe| recipe.id).collect();
    assert_eq!(
        ids,
        [
            "pipeline",
            "calendar",
            "assets",
            "checklist",
            "metrics",
            "roadmap",
            "decisions",
            "model-viewer",
            "architecture",
            "test-health",
            "api-surface",
            "dependencies",
        ]
    );
    // Only these are for software: every other fits any kind of project.
    let software: Vec<&str> = recipes()
        .iter()
        .filter(|recipe| recipe.software)
        .map(|recipe| recipe.id)
        .collect();
    assert_eq!(
        software,
        ["architecture", "test-health", "api-surface", "dependencies"]
    );
    for recipe in recipes().iter().filter(|recipe| recipe.software) {
        assert!(
            recipe.use_when.starts_with("the project is software"),
            "{}",
            recipe.id
        );
    }
    let unique: BTreeSet<&str> = ids.iter().copied().collect();
    assert_eq!(unique.len(), ids.len());
    for id in ids {
        let valid = (1..=64).contains(&id.len())
            && id
                .chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-');
        assert!(valid, "{id} is a panel id");
    }
}

#[test]
fn every_example_binds_what_its_guide_names_and_renders_with_it() {
    for recipe in recipes() {
        let document: Value = serde_json::from_str(recipe.example).expect("JSON");
        let surface = parse(&document).unwrap_or_else(|error| panic!("{}: {error}", recipe.id));
        let sample = samples(recipe.id);
        let bound = files(&surface);
        assert_eq!(
            bound,
            sample.keys().cloned().collect::<BTreeSet<_>>(),
            "{}",
            recipe.id
        );
        for file in &bound {
            assert!(
                recipe.guide.contains(file.as_str()),
                "{}: {file}",
                recipe.id
            );
            assert!(
                file.starts_with("docs/")
                    || file.starts_with(&format!(".polywright/panels/{}/", recipe.id)),
                "{}: {file} is where panel designers write",
                recipe.id
            );
        }
        let filled = render_with_files(&surface, &sample).expect("renders");
        let waiting = |tree: &Node| {
            nodes(tree)
                .into_iter()
                .any(|node| matches!(node, Node::Waiting { .. }))
        };
        assert!(!waiting(&filled), "{}: {filled:?}", recipe.id);
        assert!(
            nodes(&filled).iter().any(|node| matches!(
                node,
                Node::Markdown { .. }
                    | Node::Diagram { .. }
                    | Node::Table { .. }
                    | Node::Chart { .. }
            )),
            "{} shows content",
            recipe.id
        );
        let empty = render(&surface).expect("renders");
        assert!(waiting(&empty), "{}: waits for its files", recipe.id);
    }
}

#[test]
fn the_brief_and_the_guide_name_every_recipe() {
    let brief = recipe_brief();
    assert!(brief.starts_with("Panel recipes: start from the one that fits what this project is"));
    assert!(brief.contains("never use them for any other kind"));
    for recipe in recipes() {
        let only = if recipe.software {
            ", software only"
        } else {
            ""
        };
        let line = format!(
            "- {} ({}{only}): when {}. Build: {}",
            recipe.id, recipe.title, recipe.use_when, recipe.guide
        );
        assert!(brief.contains(&line), "{line}");
        assert!(authoring_guide().contains(recipe.id), "{}", recipe.id);
        assert!(recipe.example.is_ascii() && recipe.guide.is_ascii());
    }
    assert_eq!(brief.lines().count(), recipes().len() + 1);
}

#[test]
fn the_roadmap_fills_its_table_progress_and_badges_from_its_file() {
    let recipe = recipes()
        .iter()
        .find(|recipe| recipe.id == "roadmap")
        .expect("a roadmap");
    let surface = parse(&serde_json::from_str(recipe.example).expect("JSON")).expect("valid");
    let tree = render_with_files(&surface, &samples("roadmap")).expect("renders");
    let all = nodes(&tree);
    assert!(all.contains(&&Node::Progress {
        value: 0.4,
        label: Some("Toward the release".to_owned()),
    }));
    assert!(
        all.iter()
            .any(|node| matches!(node, Node::Badge { text, .. } if text == "On track"))
    );
    assert!(all.iter().any(|node| matches!(
        node,
        Node::Table { rows, .. } if rows == &vec![vec![
            "Offline editing".to_owned(),
            "May 2".to_owned(),
            "Done".to_owned(),
            "100%".to_owned(),
        ]]
    )));
}

#[test]
fn a_pipeline_counts_its_items_by_stage_and_metrics_chart_each_metric() {
    let drawn = |id: &str| {
        let recipe = recipes()
            .iter()
            .find(|recipe| recipe.id == id)
            .expect("a recipe");
        let surface = parse(&serde_json::from_str(recipe.example).expect("JSON")).expect("valid");
        render_with_files(&surface, &samples(id)).expect("renders")
    };
    let pipeline = drawn("pipeline");
    let chart = nodes(&pipeline).into_iter().find_map(|node| match node {
        Node::Chart { labels, series, .. } => Some((labels.clone(), series.len())),
        _ => None,
    });
    assert_eq!(
        chart,
        Some((
            ["Footage", "Rough cut", "Final", "Published"]
                .map(str::to_owned)
                .to_vec(),
            1
        ))
    );
    assert!(nodes(&pipeline).iter().any(|node| matches!(
        node,
        Node::Table { rows, .. } if rows[0][0] == "Episode 12" && rows[0][1] == "Rough cut"
    )));
    let metrics = drawn("metrics");
    let series = nodes(&metrics).into_iter().find_map(|node| match node {
        Node::Chart { series, .. } => Some(series.len()),
        _ => None,
    });
    assert_eq!(series, Some(2));
}
