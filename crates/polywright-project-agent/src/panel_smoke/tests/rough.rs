//! The smoke test on the rough panels a live run built (a game's Sprites
//! and Build & Play, a film's Storyboard and Cut): each defect the eye
//! saw there is one the rules refuse.

use pipeui_core::compile;
use polywright_core::kind::KindDef;
use polywright_core::pipe_catalog::catalog;
use polywright_core::pipe_status::AgentState;

use super::super::world::samples;
use super::super::*;
use super::runner;
use crate::panel_assets::FolderAssets;

/// The rough panels' directory.
fn rough() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/panel_smoke/fixtures/rough")
}

/// A world of samples of the rough project's kinds, `agents` ready.
fn world(agents: &[&str]) -> World {
    let items = ["character", "cut", "level", "shot", "sprite"]
        .iter()
        .map(|id| {
            let text = std::fs::read_to_string(rough().join(format!("kinds/{id}.toml"))).unwrap();
            let kind: KindDef = toml::from_str(&text).unwrap();
            (id.to_string(), samples(&kind))
        })
        .collect();
    let agents = agents
        .iter()
        .map(|agent| ((*agent).to_owned(), AgentState::Ready))
        .collect();
    World::new(items, Some(agents), Arc::new(|_| None))
}

/// The smoke test's report on the rough panel `id`, as its error lines.
fn found(id: &str, agents: &[&str]) -> Vec<String> {
    let text = std::fs::read_to_string(rough().join(format!("panels/{id}.json"))).unwrap();
    let doc: Value = serde_json::from_str(&text).unwrap();
    let assets = FolderAssets {
        dir: rough().join(format!("panels/{id}")),
    };
    let compiled = compile(&doc, &catalog(), &assets).unwrap();
    let smoke = smoke(&compiled, &assets, runner(), &world(agents));
    smoke
        .report
        .errors
        .iter()
        .map(|error| format!("{} {}", error.pointer, error.message))
        .collect()
}

/// The lines of `lines` that say `rule`.
fn said(lines: &[String], rule: Rule) -> Vec<&String> {
    lines
        .iter()
        .filter(|line| line.contains(rule.word()))
        .collect()
}

#[test]
fn sprites_shows_its_picture_twice_and_a_bar_that_never_moves() {
    let lines = found("sprites", &["sprite-artist"]);
    let twice = said(&lines, Rule::TwicePictured);
    assert_eq!(twice.len(), 1, "{lines:?}");
    assert!(
        twice[0].contains("target-for-remake.src feeds 2 pictures"),
        "{twice:?}"
    );
    let bars = said(&lines, Rule::StaticBadge);
    assert_eq!(bars.len(), 1, "{lines:?}");
    assert!(bars[0].contains("sits at 0% forever"), "{bars:?}");
}

#[test]
fn build_shows_whole_records_in_both_its_tables() {
    let lines = found("build", &["game-coder"]);
    let raw = said(&lines, Rule::RawCells);
    assert_eq!(raw.len(), 2, "{lines:?}");
    assert!(
        raw[0].contains("sprites-table shows whole records"),
        "{raw:?}"
    );
    assert!(
        raw[1].contains("levels-table shows whole records"),
        "{raw:?}"
    );
}

#[test]
fn storyboard_hides_its_beat_card_in_a_scroll_of_fixed_height() {
    let lines = found("storyboard", &["storyboard-artist"]);
    let cut = said(&lines, Rule::CutOff);
    assert_eq!(cut.len(), 1, "{lines:?}");
    assert!(cut[0].contains("holds a card"), "{cut:?}");
}

#[test]
fn cut_feeds_its_bar_a_run_the_renderer_draws_nothing_for_while_idle() {
    // A progress fed a command's state is how PolyWright's own recipes
    // show a run, so it is not refused: the renderer draws no bar until
    // the run starts. What is refused is another defect the run showed.
    let lines = found("cut", &[]);
    assert!(said(&lines, Rule::StaticBadge).is_empty(), "{lines:?}");
    assert_eq!(said(&lines, Rule::IllFormed).len(), 1, "{lines:?}");
}

#[test]
fn a_fixed_scroll_of_plain_reading_and_one_picture_per_source_are_fine() {
    let doc = serde_json::json!({
        "pipeui": 1, "id": "ok", "title": "Ok",
        "ui": {"kind": "column", "children": [
            {"kind": "scroll", "max_height": 100, "children": [{"kind": "text", "text": "Words"}]},
            {"kind": "scroll", "children": [{"kind": "card", "title": "Whole page"}]},
            {"kind": "image"},
            {"kind": "image", "id": "one"},
            {"kind": "raster", "id": "two"}
        ]},
        "sources": {
            "a": {"kind": "file", "path": "a.png", "mime": "image/png"},
            "b": {"kind": "file", "path": "b.png", "mime": "image/png"}
        },
        "pipes": [{"from": "a.value", "to": "one.src"}, {"from": "b.value", "to": "two.src"}]
    });
    let assets = pipeui_core::test_support::FakeAssets::new();
    let compiled = compile(&doc, &catalog(), &assets).unwrap();
    let smoke = smoke(&compiled, &assets, runner(), &world(&[]));
    let rules = [Rule::CutOff, Rule::TwicePictured];
    for rule in rules {
        let said = smoke
            .report
            .errors
            .iter()
            .filter(|e| e.message.starts_with(rule.word()));
        assert_eq!(said.count(), 0, "{}", smoke.report);
    }
}
