//! The panel recipes: each example parses, binds the files its guide names,
//! and renders with sample files and without them; the brief and the
//! authoring guide name every one.

use std::collections::{BTreeMap, BTreeSet};

use polywright_a2ui::{
    ImageFit, Node, authoring_guide, files, parse, recipe_brief, recipes, render, render_with_files,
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
                "images": [{"name": "Episode 12", "where": "thumbnails/ep12.png"}, {"name": "Odd", "where": "notes.txt"}],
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
        "overview" => &[(
            "docs/overview.md",
            "# How it fits together\n\nShot, edited, published.\n\n```mermaid\nflowchart LR\n  \
             shoot[Shoot] --> edit[Edit<br/>Resolve]\n  click edit \"episodes/\"\n```",
        )],
        "roadmap" => &[(
            ".polywright/panels/roadmap/roadmap.json",
            r#"{"status": "On track", "release": "0.4", "progress": 0.4,
                "milestones": [{"title": "Offline editing", "due": "May 2", "status": "Done", "progress": "100%"}]}"#,
        )],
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
        "media-editor" => &[(
            ".polywright/panels/media-editor/state.json",
            r#"{"time": 3.5, "in": 1, "out": 9, "duration": 12}"#,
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
fn there_are_ten_general_recipes_with_unique_panel_ids() {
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
            "overview",
            "media-editor",
        ]
    );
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
        let content = nodes(&filled).iter().any(|node| {
            matches!(
                node,
                Node::Markdown { .. }
                    | Node::Diagram { .. }
                    | Node::Table { .. }
                    | Node::Chart { .. }
            )
        });
        let video = nodes(&filled)
            .iter()
            .any(|node| matches!(node, Node::Video { .. }));
        assert!(content || video, "{} shows content", recipe.id);
        let empty = render(&surface).expect("renders");
        // Content waits for its files; a video's controls start from nothing.
        assert_eq!(
            waiting(&empty),
            content,
            "{}: waits for its files",
            recipe.id
        );
    }
}

#[test]
fn the_brief_and_the_guide_name_every_recipe() {
    let brief = recipe_brief();
    assert!(brief.starts_with("Panel recipes: start from the one that fits what this project is"));
    assert!(brief.contains("every recipe fits any kind"));
    for recipe in recipes() {
        let line = format!(
            "- {} ({}): when {}. Build: {}",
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

#[test]
fn no_recipe_presumes_code() {
    // General-purpose only: nothing about tests, APIs or dependencies.
    let words = [
        "test",
        "api",
        "endpoint",
        "dependenc",
        "package",
        "software",
        "code",
        "architecture",
    ];
    for recipe in recipes() {
        let all = format!(
            "{} {} {} {} {}",
            recipe.id, recipe.title, recipe.use_when, recipe.guide, recipe.example
        )
        .to_lowercase();
        for token in all.split(|c: char| !c.is_ascii_alphanumeric()) {
            for word in words {
                assert!(!token.starts_with(word), "{} mentions {token}", recipe.id);
            }
        }
    }
    let brief = recipe_brief().to_lowercase();
    for word in [
        "software only",
        "test-health",
        "api-surface",
        "dependencies",
    ] {
        assert!(!brief.contains(word), "the brief mentions {word}");
    }
}

#[test]
fn assets_previews_its_images_from_its_file_and_skips_what_is_not_one() {
    let recipe = recipes()
        .iter()
        .find(|recipe| recipe.id == "assets")
        .expect("assets");
    let surface = parse(&serde_json::from_str(recipe.example).expect("JSON")).expect("valid");
    let tree = render_with_files(&surface, &samples("assets")).expect("renders");
    let images: Vec<(Option<String>, Option<String>)> = nodes(&tree)
        .into_iter()
        .filter_map(|node| match node {
            Node::Image {
                src,
                caption,
                fit,
                height,
                ..
            } => {
                assert_eq!((*fit, *height), (ImageFit::Cover, Some(120)));
                Some((src.clone(), caption.clone()))
            }
            _ => None,
        })
        .collect();
    assert_eq!(
        images,
        [
            (
                Some("thumbnails/ep12.png".to_owned()),
                Some("Episode 12".to_owned())
            ),
            (None, Some("Odd".to_owned())),
        ]
    );
    // Without its file there is nothing to preview.
    let empty = render(&surface).expect("renders");
    assert!(
        !nodes(&empty)
            .iter()
            .any(|node| matches!(node, Node::Image { .. }))
    );
}

#[test]
fn the_overview_links_only_files() {
    let recipe = recipes()
        .iter()
        .find(|recipe| recipe.id == "overview")
        .expect("overview");
    assert_eq!(recipe.title, "How it fits together");
    assert!(
        recipe
            .guide
            .contains("Only when a part is a file or folder in the project")
    );
    assert!(recipe.example.contains("docs/overview.md"));
}

#[test]
fn the_media_editor_keeps_its_trim_in_its_state_file() {
    let recipe = recipes()
        .iter()
        .find(|recipe| recipe.id == "media-editor")
        .expect("media-editor");
    let surface = parse(&serde_json::from_str(recipe.example).expect("JSON")).expect("valid");
    let tree = render_with_files(&surface, &samples("media-editor")).expect("renders");
    let state = ".polywright/panels/media-editor/state.json";
    let file = |pointer: &str| polywright_a2ui::Target::File {
        file: state.to_owned(),
        pointer: pointer.to_owned(),
    };
    let all = nodes(&tree);
    let video = all.iter().find_map(|node| match node {
        Node::Video { trim, bind, .. } => Some((*trim, bind.clone())),
        _ => None,
    });
    let (trim, bind) = video.expect("a video");
    assert!(trim);
    assert_eq!(bind["time"].target, file("/time"));
    assert_eq!(bind["time"].value, serde_json::json!(3.5));
    assert_eq!(
        bind["playing"].target,
        polywright_a2ui::Target::Data("/playing".to_owned())
    );
    assert!(all.iter().any(|node| matches!(
        node,
        Node::Slider { value, max, target: Some(target), .. }
            if *value == 3.5 && *max == 12.0 && *target == file("/time")
    )));
    let set = |label: &str| {
        all.iter().find_map(|node| match node {
            Node::Button {
                label: shown,
                local,
                ..
            } if shown == label => local.clone(),
            _ => None,
        })
    };
    let set_in = set("Set in").expect("set in");
    assert_eq!(
        (set_in.target, set_in.value),
        (file("/in"), serde_json::json!(3.5))
    );
    let jump = set("Jump to in").expect("jump");
    assert_eq!(
        (jump.target, jump.value),
        (file("/time"), serde_json::json!(1))
    );
    let play = set("Play / Pause").expect("play");
    assert_eq!(play.value, serde_json::json!(true));
}
