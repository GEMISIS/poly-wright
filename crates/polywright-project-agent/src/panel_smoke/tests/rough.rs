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
            let text = std::fs::read_to_string(rough().join(format!("kinds/{id}.yaml"))).unwrap();
            let kind: KindDef = panel_spec::yaml::from_yaml(&text).unwrap();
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
    // Its lanes-to-refs fires on the open cut's key as well as on an edit,
    // so picking a cut (or a refresh of the cuts) would update one: the
    // engine stops it, and the panel is told it acts on its own.
    let alone = said(&lines, Rule::OnItsOwn);
    assert_eq!(alone.len(), 1, "{lines:?}");
    assert!(alone[0].contains("from lanes-to-refs.update"), "{alone:?}");
    assert!(said(&lines, Rule::IllFormed).is_empty(), "{lines:?}");
}

#[test]
fn play_restarts_the_game_on_stop_and_runs_it_unbuilt_when_opened() {
    // A magic game's Build panel: its Stop both ran and cancelled the game,
    // and opening it started build/mage-tale before anything built it.
    let lines = found("play", &[]);
    let both = said(&lines, Rule::StartAndStop);
    assert_eq!(both.len(), 1, "{lines:?}");
    assert!(
        both[0].contains("stop-btn.click both starts run-game and stops it"),
        "{both:?}"
    );
    let unbuilt = said(&lines, Rule::StartedUnbuilt);
    assert_eq!(unbuilt.len(), 1, "{lines:?}");
    assert!(
        unbuilt[0].contains("panel-open.open starts run-game on its own")
            && unbuilt[0].contains("build/mage-tale isn't in the project yet"),
        "{unbuilt:?}"
    );
}

#[test]
fn check_builds_before_it_configures_and_shows_exits_as_json() {
    // A magic game's Build panel: one click ran configure and build side by
    // side, so the build failed for want of a configured folder, and each
    // command's exit record showed as raw JSON in a caption.
    let lines = found("check", &[]);
    let at_once = said(&lines, Rule::AtOnce);
    assert_eq!(at_once.len(), 1, "{lines:?}");
    assert!(
        at_once[0].contains("build.click starts cmd-build and cmd-configure at once"),
        "{at_once:?}"
    );
    let raw = said(&lines, Rule::RawText);
    assert_eq!(raw.len(), 2, "{lines:?}");
    assert!(
        raw.iter()
            .all(|line| line.contains("is a JSON record, and error-text shows it as raw JSON")),
        "{raw:?}"
    );
}

#[test]
fn a_run_started_on_its_own_is_fine_once_its_program_is_there() {
    let doc = serde_json::json!({
        "pipeui": 1, "id": "ok", "title": "Ok",
        "ui": {"kind": "column", "children": [
            {"kind": "button", "id": "go", "label": "Go"},
            {"kind": "button", "id": "halt", "label": "Halt"},
            {"kind": "log", "id": "log"}
        ]},
        "sources": {"open": {"kind": "panel"}, "src": {"kind": "files", "globs": ["src/*"]}},
        "commands": {
            "game": {"argv": ["./bin/game"], "cwd": "out", "category": "run",
                     "triggers": [{"from": "open.open"}]},
            "tool": {"argv": ["tools/gen"], "category": "make",
                     "triggers": [{"from": "src.changed"}]},
            "tests": {"argv": ["cargo", "test"], "category": "check",
                      "triggers": [{"from": "src.changed"}]},
            "home": {"argv": ["/usr/bin/true"], "category": "check",
                     "triggers": [{"from": "open.open"}]}
        },
        "pipes": [
            {"from": "go.click", "to": "tool.run"},
            {"from": "halt.click", "to": "tool.cancel"},
            {"from": "game.stdout", "to": "log.append"}
        ]
    });
    let assets = pipeui_core::test_support::FakeAssets::new();
    let compiled = compile(&doc, &catalog(), &assets).unwrap();
    let built = World::new(
        std::collections::BTreeMap::new(),
        None,
        Arc::new(|path: &str| {
            ["out/bin/game", "tools/gen"]
                .contains(&path)
                .then(|| Arc::from(&b"\x7fELF"[..]))
        }),
    );
    let fine = smoke(&compiled, &assets, runner(), &built);
    // A Halt piped only to a cancel never has to fire: nothing runs in a smoke run.
    for rule in [
        Rule::StartAndStop,
        Rule::StartedUnbuilt,
        Rule::Unfired,
        Rule::AtOnce,
    ] {
        let said = fine
            .report
            .errors
            .iter()
            .filter(|e| e.message.starts_with(rule.word()));
        assert_eq!(said.count(), 0, "{}", fine.report);
    }
    // Before they are built, both are refused, where each is started.
    let unbuilt = smoke(&compiled, &assets, runner(), &world(&[]));
    let lines: Vec<String> = unbuilt
        .report
        .errors
        .iter()
        .map(|error| format!("{} {}", error.pointer, error.message))
        .collect();
    let refused = said(&lines, Rule::StartedUnbuilt);
    assert_eq!(refused.len(), 2, "{lines:?}");
    assert!(
        refused[0].starts_with("/commands/game/triggers/0"),
        "{refused:?}"
    );
    assert!(
        refused[1].starts_with("/commands/tool/triggers/0"),
        "{refused:?}"
    );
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
