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
    assert_eq!(
        parts(&all),
        [
            "slice_items",
            "slice_code_0",
            "slice_code_1",
            "slice_media_0",
            "slice_wire",
            "slice_smoke"
        ]
    );
    let waves: Vec<u8> = all.iter().map(|piece| piece.wave).collect();
    assert_eq!(waves, [0, 1, 1, 1, 2, 3]);
    assert_eq!(all[3].work, Work::Media(0));
    assert_eq!(all[5].work, Work::Smoke);
    let bare = pieces(&SlicePlanned::default(), false);
    assert!(bare.is_empty());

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
    assert_eq!(
        parts(&second),
        ["slice_code_0", "slice_code_1", "slice_media_0"]
    );
    // Started, not over: the wave waits.
    for part in parts(&second) {
        record
            .tasks
            .insert(part.to_string(), TaskId(part.to_string()));
    }
    assert_eq!(step(&all, &record, &|_: &Piece| false), Step::Wait);
    assert_eq!(left_words(&all, &record), "1 of 6 pieces done");
    for part in [
        "slice_code_0",
        "slice_code_1",
        "slice_media_0",
        "slice_wire",
    ] {
        record.slice_done.insert(part.to_string(), DONE.to_string());
    }
    record
        .slice_done
        .insert("slice_smoke".to_string(), "failed: no".to_string());
    assert_eq!(step(&all, &record, &|_: &Piece| false), Step::Done);
    assert_eq!(built_words(&all, &record), "6 pieces, 1 didn't finish");
    record
        .slice_done
        .insert("slice_smoke".to_string(), DONE.to_string());
    assert_eq!(built_words(&all, &record), "6 pieces");
    assert!(done_lines(&record).starts_with("- slice_code_0: done\n"));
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
    let coder = (1.25 * 400_000.0 + 4.25 * 40_000.0) / 1_000_000.0;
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
