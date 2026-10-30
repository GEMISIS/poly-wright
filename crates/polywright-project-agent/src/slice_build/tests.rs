use polywright_backend::tools::{SaveItemArgs, SliceCode};
use polywright_core::TaskId;
use polywright_core::capability::{ModelPricing, UnitPrice};

use super::*;

/// A plan with an item, two pieces of code, one of media, and wiring.
fn plan() -> SlicePlanned {
    SlicePlanned {
        summary: "One level.".to_string(),
        items: vec![SaveItemArgs::default()],
        code: vec![SliceCode::default(), SliceCode::default()],
        media: vec![SliceMedia::default()],
        wire: "Join them.".to_string(),
        ..SlicePlanned::default()
    }
}

/// `pieces`' parts.
fn parts(pieces: &[Piece]) -> Vec<&str> {
    pieces.iter().map(|piece| piece.part.as_str()).collect()
}

#[test]
fn a_slice_is_built_in_waves_of_small_pieces() {
    let all = pieces(&plan(), true);
    // All of its code, with its wiring and smoke run, is one piece, after
    // the media it loads.
    assert_eq!(parts(&all), ["slice_items", "slice_media_0", "slice_code"]);
    let waves: Vec<usize> = all.iter().map(|piece| piece.wave).collect();
    assert_eq!(waves, [0, 1, 2]);
    assert_eq!(all[1].work, Work::Media(0));
    assert_eq!(all[2].work, Work::Code);
    let bare = pieces(&SlicePlanned::default(), false);
    assert!(bare.is_empty());
    // With no code, the wiring and the smoke run are pieces of their own.
    let media_only = SlicePlanned {
        code: Vec::new(),
        ..plan()
    };
    let all = pieces(&media_only, true);
    assert_eq!(
        parts(&all),
        ["slice_items", "slice_media_0", "slice_wire", "slice_smoke"]
    );
    let waves: Vec<usize> = all.iter().map(|piece| piece.wave).collect();
    assert_eq!(waves, [0, 1, 2, 3]);
    assert_eq!(all[3].work, Work::Smoke);

    let mut record = CreationRecord::default();
    let Step::Start(first) = step(&all, &record, &|_: &Piece| false) else {
        unreachable!()
    };
    assert_eq!(parts(&first), ["slice_items"]);
    record
        .slice_done
        .insert("slice_items".to_string(), "made 1 of 1 items".to_string());
    let Step::Start(second) = step(&all, &record, &|_: &Piece| false) else {
        unreachable!()
    };
    assert_eq!(parts(&second), ["slice_media_0"]);
    // Started, not over: the wave waits.
    record
        .tasks
        .insert("slice_media_0".to_string(), TaskId("m".to_string()));
    assert_eq!(step(&all, &record, &|_: &Piece| false), Step::Wait);
    assert_eq!(left_words(&all, &record), "1 of 4 pieces done");
    for part in ["slice_media_0", "slice_wire"] {
        record.slice_done.insert(part.to_string(), DONE.to_string());
    }
    record
        .slice_done
        .insert("slice_smoke".to_string(), "failed: no".to_string());
    assert_eq!(step(&all, &record, &|_: &Piece| false), Step::Done);
    assert_eq!(built_words(&all, &record), "4 pieces, 1 didn't finish");
    record
        .slice_done
        .insert("slice_smoke".to_string(), DONE.to_string());
    assert_eq!(built_words(&all, &record), "4 pieces");
    assert!(done_lines(&record).starts_with("- slice_items: made 1 of 1 items\n"));
}

#[test]
fn all_of_a_slice_s_code_is_one_task_with_a_goal_for_each_piece() {
    let code = |what: &str, files: &[&str]| SliceCode {
        what: what.to_string(),
        files: files.iter().map(|file| file.to_string()).collect(),
    };
    let three = SlicePlanned {
        code: vec![
            code("The level.", &["src/level.js"]),
            code(" The player. ", &["src/player.js", "src/input.js"]),
            code("The score.", &[]),
        ],
        media: vec![
            SliceMedia {
                item: "enemy/slime".to_string(),
                slot: "sprite".to_string(),
                what: "A slime.".to_string(),
                ..SliceMedia::default()
            },
            SliceMedia {
                item: "track/loop".to_string(),
                what: "A loop.".to_string(),
                ..SliceMedia::default()
            },
        ],
        ..plan()
    };
    let all = pieces(&three, true);
    assert_eq!(
        parts(&all),
        [
            "slice_items",
            "slice_media_0",
            "slice_media_1",
            "slice_code"
        ]
    );
    let commands = vec!["npm test".to_string(), "node src/level.js".to_string()];
    let landed = crate::slice_landed::Landed {
        parts: vec!["- enemy/slime's sprite: art/slime.png (image/png, 64x32)".to_string()],
        missing: vec!["- track/loop: failed: no model".to_string()],
        values: vec!["- enemy/slime, in .polywright/items/enemy/slime.yaml: hp = 3".to_string()],
    };
    let (task, acceptance) = code_brief(&three, &commands, &[], &landed);
    assert!(task.starts_with(CODE_TASK), "{task}");
    for part in [
        "Goal 1: The level.\nThe files it makes: src/level.js.",
        "Goal 2: The player.\nThe files it makes: src/player.js, src/input.js.",
        "Goal 3: The score.\n\nThen wire them together: Join them.",
        "- enemy/slime's sprite: art/slime.png (image/png, 64x32)",
        "- track/loop: failed: no model",
        "- enemy/slime, in .polywright/items/enemy/slime.yaml: hp = 3",
        "fix that gets it running:\nnpm test\nnode src/level.js",
    ] {
        assert!(task.contains(part), "{part}\n{task}");
    }
    assert_eq!(
        acceptance,
        [
            "Goal 1 is done: The level. (in src/level.js)",
            "Goal 2 is done: The player. (in src/player.js, src/input.js)",
            "Goal 3 is done: The score.",
            "The goals are wired together: Join them.",
            LOADS_LANDED,
            READS_VALUES,
            KEEPS_DOCS,
            "This runs and passes: npm test",
            "This runs and passes: node src/level.js",
        ]
    );
    // Nothing to wire, no media and no commands: only the goals.
    let alone = SlicePlanned {
        code: vec![code("The level.", &[])],
        ..SlicePlanned::default()
    };
    let none = crate::slice_landed::Landed::default();
    let (task, acceptance) = code_brief(&alone, &[], &[], &none);
    assert_eq!(task, format!("{CODE_TASK}\n\nGoal 1: The level."));
    assert_eq!(acceptance, ["Goal 1 is done: The level.", KEEPS_DOCS]);
}

#[test]
fn the_smoke_run_runs_the_map_s_build_run_and_test_commands_then_the_checks_once() {
    let map = vec![
        ("build".to_string(), "npm run build".to_string()),
        ("lint".to_string(), "npm run lint".to_string()),
        ("test".to_string(), " npm test ".to_string()),
    ];
    let checks = vec![
        "npm test".to_string(),
        String::new(),
        "node x.js".to_string(),
    ];
    assert_eq!(
        smoke_commands(&map, &checks),
        ["npm run build", "npm test", "node x.js"]
    );
    assert!(smoke_commands(&[], &[]).is_empty());
}

/// A model on `provider` called `model`, `configured` or not, priced
/// `pricing`.
fn model(
    provider: &str,
    model: &str,
    configured: bool,
    pricing: Option<ModelPricing>,
) -> ModelInfo {
    ModelInfo {
        provider: provider.to_string(),
        model: model.to_string(),
        display_name: None,
        input_types: Vec::new(),
        output_types: Vec::new(),
        supports_tools: true,
        context_window: None,
        configured,
        pricing,
    }
}

/// A price per million tokens.
fn tokens(input: &str, output: &str) -> Option<ModelPricing> {
    Some(ModelPricing {
        input_per_mtok: input.to_string(),
        output_per_mtok: output.to_string(),
        unit: None,
    })
}

#[test]
fn the_cost_is_worked_out_from_the_catalog_s_prices() {
    let art = SliceMedia {
        item: "enemy/slime".to_string(),
        agent: "artist".to_string(),
        units: 4,
        ..SliceMedia::default()
    };
    let song = SliceMedia {
        item: "track/loop".to_string(),
        agent: "composer".to_string(),
        ..SliceMedia::default()
    };
    let route = |model: &str| {
        Some(ModelRoute {
            provider: "acme".to_string(),
            model: model.to_string(),
        })
    };
    let models = vec![
        model("openrouter", "meta/muse-spark-1.3", false, tokens("9", "9")),
        model("meta", "muse-spark-1.3", true, tokens("1.25", "4.25")),
        model(
            "acme",
            "brush-1",
            true,
            Some(ModelPricing {
                input_per_mtok: "0".to_string(),
                output_per_mtok: "0".to_string(),
                unit: Some(UnitPrice {
                    usd: "0.04".to_string(),
                    unit: "IMAGE".to_string(),
                    label: "img".to_string(),
                }),
            }),
        ),
        model("acme", "tune-1", true, tokens("1", "1")),
    ];
    let media = [(&art, route("brush-1")), (&song, route("tune-1"))];
    let worked = cost(2, &media, &models);
    // Two coder tasks at Muse Spark's price, the configured one, and four
    // pictures; the song's model is priced by tokens, not by the clip.
    let coder = (1.25 * 600_000.0 + 4.25 * 60_000.0) / 1_000_000.0;
    assert!((worked.dollars - (2.0 * coder + 0.16)).abs() < 1e-9);
    assert_eq!(worked.unknown, ["track/loop by composer"]);
    assert_eq!(
        worked.words(),
        format!(
            "about ${:.2}, plus what isn't priced yet: track/loop by composer",
            2.0 * coder + 0.16
        )
    );
    // Nothing priced: said as such.
    let unknown = cost(1, &[(&art, None)], &[]);
    assert_eq!(unknown.dollars, 0.0);
    assert_eq!(unknown.unknown, ["1 coder tasks", "enemy/slime by artist"]);
    assert_eq!(cost(0, &[], &[]).words(), "about $0.00");
    // A price that doesn't read as one is not a price.
    let odd = vec![model("meta", "muse-spark-1.3", true, tokens("free", "1"))];
    assert_eq!(cost(1, &[], &odd).unknown, ["1 coder tasks"]);
    let odd = vec![model("meta", "muse-spark-1.3", true, tokens("1", "free"))];
    assert_eq!(cost(1, &[], &odd).unknown, ["1 coder tasks"]);
}

/// An artist's graph: a brief, then one picture drawn from it, with the
/// edges and stages `edit` adds.
pub(crate) fn one_picture(edit: impl FnOnce(&mut serde_json::Value)) -> serde_json::Value {
    use crate::tests::support::{layout, pinned, taking, task_input};
    let mut graph = serde_json::json!({
        "entry": "brief",
        "edges": [{"name": "briefed", "from": "brief", "to": "sprite"}],
        "inputs": [task_input()],
        "layout": layout(vec![pinned("task"), taking("sprites", "image/*")]),
        "stages": [
            // The brief sees the task alone: it reads no pictures.
            {"name": "brief", "tools": ["context_write"], "layout": layout(vec![pinned("task")])},
            {"name": "sprite", "mode": "output", "tools": ["submit_output"],
             "require_output": true, "allow_complete": true,
             "model": {"models": [{"model": "brush-1"}]},
             "output": {"artifacts": [{"name": "sprite", "mime_type": "image/*", "required": true}]},
             "output_routing": {"image/*": "sprites"}}
        ]
    });
    edit(&mut graph);
    graph
}

#[test]
fn an_agent_that_draws_one_picture_a_run_is_told_apart() {
    assert!(draws_one_picture(&one_picture(|_| {})));
    // A stage after the drawing (keeping, redrawing) draws more.
    assert!(!draws_one_picture(&one_picture(|graph| {
        graph["edges"]
            .as_array_mut()
            .unwrap()
            .push(serde_json::json!({"from": "sprite", "to": "brief"}));
    })));
    // A fan-out draws as many as it is given.
    assert!(!draws_one_picture(&one_picture(|graph| {
        graph["stages"][0]["mode"] = serde_json::json!({"fan_out": {"stage": "sprite"}});
    })));
    // Two pictures declared, or two stages drawing, or none.
    assert!(!draws_one_picture(&one_picture(|graph| {
        let artifact = graph["stages"][1]["output"]["artifacts"][0].clone();
        graph["stages"][1]["output"]["artifacts"]
            .as_array_mut()
            .unwrap()
            .push(artifact);
    })));
    assert!(!draws_one_picture(&one_picture(|graph| {
        let mut again = graph["stages"][1].clone();
        again["name"] = serde_json::json!("again");
        graph["stages"].as_array_mut().unwrap().push(again);
    })));
    assert!(!draws_one_picture(&serde_json::json!({"stages": []})));
}

#[test]
fn a_media_piece_made_one_file_a_run_is_that_many_pieces() {
    let mut two = plan();
    two.media.push(SliceMedia::default());
    let all = fanned(pieces(&two, false), &|at| (at == 1).then_some(3));
    assert_eq!(
        parts(&all),
        [
            "slice_items",
            "slice_media_0",
            "slice_media_1_1",
            "slice_media_1_2",
            "slice_media_1_3",
            "slice_code"
        ]
    );
    assert_eq!(all[3].work, Work::MediaPiece(1, 2, 3));
    assert!(all[1..5].iter().all(|piece| piece.wave == 1));
    let told = one_of("tiles", 2, 3);
    assert!(told.contains("piece 2 of 3, and only it"), "{told}");
}

/// A plan making `media` (each its item's key and the keys its item
/// links to), every item saved by the plan with those links.
fn linked(media: &[(&str, &[&str])]) -> SlicePlanned {
    let items = media
        .iter()
        .map(|(key, links)| {
            let (kind, item) = key.split_once('/').unwrap();
            serde_json::from_value(serde_json::json!({
                "kind": kind, "item": item,
                "links": [{"name": "uses", "items": links}]
            }))
            .unwrap()
        })
        .collect();
    let media = media
        .iter()
        .map(|(key, _)| SliceMedia {
            item: key.to_string(),
            ..SliceMedia::default()
        })
        .collect();
    SlicePlanned {
        items,
        media,
        code: vec![SliceCode::default()],
        ..SlicePlanned::default()
    }
}

/// `pieces`' waves.
fn waves(pieces: &[Piece]) -> Vec<usize> {
    pieces.iter().map(|piece| piece.wave).collect()
}

#[test]
fn a_media_piece_whose_item_links_to_another_slice_media_item_waits_for_it() {
    // A level map drawn by its own agent links the tile set the slice also
    // draws: it waits for the tiles, and the code waits for both.
    let plan = linked(&[("level/one", &["tile-set/pond"]), ("tile-set/pond", &[])]);
    let all = pieces(&plan, false);
    assert_eq!(
        parts(&all),
        [
            "slice_items",
            "slice_media_0",
            "slice_media_1",
            "slice_code"
        ]
    );
    assert_eq!(waves(&all), [0, 2, 1, 3]);
    assert_eq!(waited_for(&plan), [vec![1], vec![]]);
    // Fanned pieces keep their piece's wave.
    let fan = fanned(all, &|at| (at == 1).then_some(2));
    assert_eq!(waves(&fan), [0, 2, 1, 1, 3]);
    // A chain waits link by link; a link to an item no media piece makes,
    // or to its own item, waits for nothing.
    let chain = linked(&[
        ("scene/a", &["level/b", "scene/a", "tile-set/none"]),
        ("level/b", &["tile-set/c"]),
        ("tile-set/c", &[]),
    ]);
    assert_eq!(waves(&pieces(&chain, false)), [0, 3, 2, 1, 4]);
    // A cycle is broken where it closes: the first piece met waits for the
    // other, never the other way round, and neither waits forever.
    let cycle = linked(&[("level/a", &["level/b"]), ("level/b", &["level/a"])]);
    assert_eq!(waves(&pieces(&cycle, false)), [0, 2, 1, 3]);
    assert_eq!(waited_for(&cycle), [vec![1], vec![]]);
    // With no code, the wiring and smoke run come after the last wave.
    let wired = SlicePlanned {
        code: Vec::new(),
        wire: "Join.".to_string(),
        ..plan
    };
    assert_eq!(waves(&pieces(&wired, true)), [0, 2, 1, 3, 4]);
}
