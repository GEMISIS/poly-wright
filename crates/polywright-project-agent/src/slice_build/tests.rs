use std::collections::BTreeMap;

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

/// The parts each of `pieces` waits for.
fn afters(pieces: &[Piece]) -> Vec<Vec<&str>> {
    pieces
        .iter()
        .map(|piece| piece.after.iter().map(String::as_str).collect())
        .collect()
}

/// The parts `step` starts; none when it waits, or is done.
fn starts(step: Step) -> Vec<String> {
    match step {
        Step::Start(pieces) => pieces.into_iter().map(|piece| piece.part).collect(),
        Step::Wait | Step::Done => Vec::new(),
    }
}

#[test]
fn a_slice_is_built_in_small_pieces_each_after_what_it_reads() {
    let all = pieces(&plan(), true);
    // All of its code, with its wiring and smoke run, is one piece, after
    // the media it loads; the media, after the items.
    assert_eq!(parts(&all), ["slice_items", "slice_media_0", "slice_code"]);
    assert_eq!(
        afters(&all),
        [
            vec![],
            vec!["slice_items"],
            vec!["slice_items", "slice_media_0"]
        ]
    );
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
    // The wiring after the media, the smoke run after the wiring.
    assert_eq!(
        afters(&all)[2..],
        [vec!["slice_items", "slice_media_0"], vec!["slice_wire"]]
    );
    assert_eq!(all[3].work, Work::Smoke);
    // With nothing to wire either, the smoke run follows the media.
    let unwired = SlicePlanned {
        wire: String::new(),
        ..media_only
    };
    let smoke_only = pieces(&unwired, true);
    assert_eq!(
        parts(&smoke_only),
        ["slice_items", "slice_media_0", "slice_smoke"]
    );
    assert_eq!(afters(&smoke_only)[2], ["slice_items", "slice_media_0"]);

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
    // A piece that never ran for want of its input is counted apart.
    record
        .slice_done
        .insert("slice_smoke".to_string(), format!("{BLOCKED}no wire"));
    assert_eq!(
        built_words(&all, &record),
        "4 pieces, 1 didn't finish (1 blocked)"
    );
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
        attached: Vec::new(),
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
    let priced = |usd: &str, unit: &str| {
        Some(ModelPricing {
            input_per_mtok: "0".to_string(),
            output_per_mtok: "0".to_string(),
            unit: Some(UnitPrice {
                usd: usd.to_string(),
                unit: unit.to_string(),
                label: String::new(),
            }),
        })
    };
    let models = vec![
        model("openrouter", "meta/muse-spark-1.3", false, tokens("9", "9")),
        model("meta", "muse-spark-1.3", true, tokens("1.25", "4.25")),
        model("acme", "brush-1", true, priced("0.04", "IMAGE")),
        model("acme", "tune-1", true, tokens("1", "1")),
        model("acme", "reel-1", true, priced("0.5", "VIDEO_SECOND")),
        model("acme", "band-1", true, priced("36", "AUDIO_HOUR")),
        model("acme", "clip-1", true, priced("2", "CLIP")),
    ];
    // Four frames, as the sprite's spec says, never a count of the plan's.
    let frames = Takes {
        pictures: 4,
        seconds: None,
    };
    let media = [
        (&art, frames, route("brush-1")),
        (&song, Takes::default(), route("tune-1")),
    ];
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
    // A length is priced by the spec's seconds, by the second or the hour,
    // and a clip as one; a spec with no length prices no time.
    let long = Takes {
        pictures: 1,
        seconds: Some(60.0),
    };
    let timed = [
        (&song, long, route("reel-1")),
        (&song, long, route("band-1")),
        (&song, long, route("clip-1")),
    ];
    assert!((cost(0, &timed, &models).dollars - (30.0 + 0.6 + 2.0)).abs() < 1e-9);
    let unsaid = [(&song, Takes::default(), route("reel-1"))];
    assert_eq!(
        cost(0, &unsaid, &models).unknown,
        ["track/loop by composer"]
    );
    // A unit price that doesn't read as one is not a price.
    let unpriced = vec![model("acme", "brush-1", true, priced("free", "IMAGE"))];
    let drawn = [(&art, frames, route("brush-1"))];
    assert_eq!(
        cost(0, &drawn, &unpriced).unknown,
        ["enemy/slime by artist"]
    );
    // Nothing priced: said as such.
    let unknown = cost(1, &[(&art, Takes::default(), None)], &[]);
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

#[test]
fn a_media_piece_whose_item_links_to_another_slice_media_item_waits_for_it_alone() {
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
    assert_eq!(
        afters(&all),
        [
            vec![],
            vec!["slice_items", "slice_media_1"],
            vec!["slice_items"],
            vec!["slice_items", "slice_media_0", "slice_media_1"]
        ]
    );
    assert_eq!(waited_for(&plan), [vec![1], vec![]]);
    // A chain waits link by link; a link to an item no media piece makes,
    // or to its own item, waits for nothing.
    let chain = linked(&[
        ("scene/a", &["level/b", "scene/a", "tile-set/none"]),
        ("level/b", &["tile-set/c"]),
        ("tile-set/c", &[]),
    ]);
    assert_eq!(media_depths(&chain), [2, 1, 0]);
    assert_eq!(
        afters(&pieces(&chain, false))[1..4],
        [
            vec!["slice_items", "slice_media_1"],
            vec!["slice_items", "slice_media_2"],
            vec!["slice_items"]
        ]
    );
    // A cycle is broken where it closes: the first piece met waits for the
    // other, never the other way round, and neither waits forever.
    let cycle = linked(&[("level/a", &["level/b"]), ("level/b", &["level/a"])]);
    assert_eq!(media_depths(&cycle), [1, 0]);
    assert_eq!(waited_for(&cycle), [vec![1], vec![]]);
    // With no code, the wiring waits for every media piece, and the smoke
    // run for the wiring.
    let wired = SlicePlanned {
        code: Vec::new(),
        wire: "Join.".to_string(),
        ..plan
    };
    let all = pieces(&wired, true);
    assert_eq!(parts(&all)[3..], ["slice_wire", "slice_smoke"]);
    assert_eq!(
        afters(&all)[3..],
        [
            vec!["slice_items", "slice_media_0", "slice_media_1"],
            vec!["slice_wire"]
        ]
    );
}

/// Live run 18's slice (the magic demo, 2026-10-31): six media pieces that
/// read nothing but their items, a level map that links its tile set, and
/// one code task.
fn demo() -> SlicePlanned {
    linked(&[
        ("character/lyra", &[]),
        ("character/lyra-portrait", &[]),
        ("character/slime", &[]),
        ("spell/ember-icon", &[]),
        ("spell/ember-effect", &[]),
        ("tileset/forest", &[]),
        ("level/shrine", &["tileset/forest"]),
    ])
}

/// A record whose items are saved.
fn items_saved() -> CreationRecord {
    let mut record = CreationRecord::default();
    record
        .slice_done
        .insert(ITEMS_PIECE.to_string(), "made 7 of 7 items".to_string());
    record
}

#[test]
fn each_piece_waits_only_for_what_it_reads() {
    let all = pieces(&demo(), false);
    let mut record = items_saved();
    let none = |_: &Piece| false;
    // Every piece whose inputs are in starts at once: the six that read
    // nothing but the items.
    let six: Vec<String> = (0..6).map(media_part).collect();
    assert_eq!(starts(step(&all, &record, &none)), six);
    for at in 0..6 {
        record
            .tasks
            .insert(media_part(at), TaskId(format!("t{at}")));
    }
    assert_eq!(step(&all, &record, &none), Step::Wait);
    // The tile set lands: the level starts while the other five still run.
    record.slice_done.insert(media_part(5), DONE.to_string());
    assert_eq!(starts(step(&all, &record, &none)), [media_part(6)]);
    record.tasks.insert(media_part(6), TaskId("t6".to_string()));
    // The code loads everything: it waits for the last of them.
    for at in 0..5 {
        record.slice_done.insert(media_part(at), DONE.to_string());
    }
    assert_eq!(step(&all, &record, &none), Step::Wait);
    record.slice_done.insert(media_part(6), DONE.to_string());
    assert_eq!(starts(step(&all, &record, &none)), ["slice_code"]);
    record
        .slice_done
        .insert("slice_code".to_string(), DONE.to_string());
    assert_eq!(step(&all, &record, &none), Step::Done);
    // A held piece holds up only what reads it: with the tile set held,
    // the level waits and the five others start.
    let tiles_held = |piece: &Piece| piece.work == Work::Media(5);
    let five: Vec<String> = (0..5).map(media_part).collect();
    assert_eq!(starts(step(&all, &items_saved(), &tiles_held)), five);
}

#[test]
fn a_media_piece_whose_input_was_not_made_is_blocked_with_the_reason() {
    let plan = demo();
    let mut record = items_saved();
    // Nothing over yet, or the tile set made: the level is not blocked.
    assert_eq!(blocked_by(&plan, &record, 6), None);
    record.slice_done.insert(media_part(5), DONE.to_string());
    assert_eq!(blocked_by(&plan, &record, 6), None);
    // The tile set failed: the level is blocked, and says by what. A piece
    // that reads nothing never is.
    record
        .slice_done
        .insert(media_part(5), "failed: no model".to_string());
    assert_eq!(
        blocked_by(&plan, &record, 6).as_deref(),
        Some("blocked: tileset/forest wasn't made: failed: no model")
    );
    assert_eq!(blocked_by(&plan, &record, 0), None);
    // A slot is named, and every input unmade is said.
    let mut two = linked(&[
        ("level/a", &["tile-set/t", "character/c"]),
        ("tile-set/t", &[]),
        ("character/c", &[]),
    ]);
    two.media[1].slot = "tiles".to_string();
    let mut record = CreationRecord::default();
    record
        .slice_done
        .insert(media_part(1), "failed: x".to_string());
    record
        .slice_done
        .insert(media_part(2), "waiting for a model".to_string());
    assert_eq!(
        blocked_by(&two, &record, 0).as_deref(),
        Some(
            "blocked: tile-set/t's tiles wasn't made: failed: x; character/c wasn't made: \
             waiting for a model"
        )
    );
}

/// When each of `pieces` ends, by `took` (a part's minutes), each starting
/// the moment every piece it waits for is over: the slice as it is built
/// now.
fn ends(pieces: &[Piece], took: &dyn Fn(&str) -> f64) -> BTreeMap<String, f64> {
    fn end(
        part: &str,
        pieces: &[Piece],
        took: &dyn Fn(&str) -> f64,
        ends: &mut BTreeMap<String, f64>,
    ) -> f64 {
        if let Some(end) = ends.get(part) {
            return *end;
        }
        let piece = pieces.iter().find(|piece| piece.part == part).unwrap();
        let start = piece
            .after
            .iter()
            .map(|input| end(input, pieces, took, ends))
            .fold(0.0, f64::max);
        let end = start + took(part);
        ends.insert(part.to_string(), end);
        end
    }
    let mut ends = BTreeMap::new();
    for piece in pieces {
        end(&piece.part, pieces, took, &mut ends);
    }
    ends
}

/// When each piece of `plan` (with code) ends, by `took`, as the slice was
/// built before: in waves, the items first, each media piece in the wave
/// after the deepest it links to, the code after the last, every piece of
/// a wave waiting for every piece of the waves before it.
fn wave_ends(plan: &SlicePlanned, took: &dyn Fn(&str) -> f64) -> BTreeMap<String, f64> {
    let depths = media_depths(plan);
    let deepest = depths.iter().max().copied().unwrap_or_default();
    let mut waves = vec![(ITEMS_PIECE.to_string(), 0)];
    waves.extend(
        depths
            .iter()
            .enumerate()
            .map(|(at, depth)| (media_part(at), 1 + depth)),
    );
    waves.push((format!("{SLICE_PART}code"), 2 + deepest));
    let mut ends = BTreeMap::new();
    let mut before = 0.0_f64;
    for wave in 0..=2 + deepest {
        let mut latest = before;
        for (part, _) in waves.iter().filter(|(_, in_wave)| *in_wave == wave) {
            let end = before + took(part);
            latest = latest.max(end);
            ends.insert(part.clone(), end);
        }
        before = latest;
    }
    ends
}

/// How long each part of the demo takes: `media` minutes for its seven
/// media pieces, 26.29 for its code, nothing for its items.
fn minutes(media: [f64; 7]) -> impl Fn(&str) -> f64 {
    move |part: &str| match part {
        "slice_code" => 26.29,
        part => (0..7)
            .find(|at| media_part(*at) == part)
            .map_or(0.0, |at| media[at]),
    }
}

/// `minutes`, to two places.
fn rounded(minutes: f64) -> f64 {
    (minutes * 100.0).round() / 100.0
}

#[test]
fn the_demo_s_slice_ends_with_its_chain_whether_in_waves_or_by_what_each_piece_reads() {
    // Live run 18's pieces, in minutes, from its task records and landing
    // log: the tile set took 7.17, longest of the six that read nothing;
    // its level map 3.11; the code 26.29.
    let all = pieces(&demo(), false);
    let recorded = minutes([4.35, 1.04, 4.67, 1.24, 4.48, 7.17, 3.11]);
    let total = |ends: &BTreeMap<String, f64>| rounded(ends["slice_code"]);
    // The tile set was the slowest of its wave, so the level started the
    // moment it could either way: 36.6 min, as the run took.
    let (waves, graph) = (wave_ends(&demo(), &recorded), ends(&all, &recorded));
    assert_eq!((total(&waves), total(&graph)), (36.57, 36.57));
    assert_eq!(rounded(graph[&media_part(6)]), 10.28);
    // Had a character taken the tile set's 7.17 and the tile set the
    // character's 4.35 (a what-if, not a run): in waves the level waits
    // for the character; by what it reads it starts 2.8 min sooner, and so
    // does the code.
    let swapped = minutes([7.17, 1.04, 4.67, 1.24, 4.48, 4.35, 3.11]);
    let (waves, graph) = (wave_ends(&demo(), &swapped), ends(&all, &swapped));
    assert_eq!((total(&waves), total(&graph)), (36.57, 33.75));
    assert_eq!(rounded(graph[&media_part(6)]), 7.46);
    assert_eq!(rounded(waves[&media_part(6)]), 10.28);
}
