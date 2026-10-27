//! The smoke test on real panels: the ones a test project's setup built
//! (its Levels panel's wiring defects, its Sprites panel's missing agent),
//! and PolyWright's own item recipes, which it must pass.

use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};

use pipeui_core::compile;
use pipeui_core::host::AssetReader;
use pipeui_core::recipes::Recipe;
use polywright_core::kind::{KindCatalog, KindDef};
use polywright_core::pipe_catalog::catalog;
use polywright_core::pipe_recipes::{CODE_RECIPES, ITEM_RECIPES};
use polywright_core::pipe_status::AgentState;
use serde_json::json;

use super::statics::fixed_index;
use super::world::samples;
use super::*;
use crate::panel_assets::FolderAssets;

/// The fixtures: a test project's kinds and the panels its setup built.
fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("src/panel_smoke/fixtures")
}

/// The JS sandbox, shared: making it compiles the engine once.
pub(crate) fn runner() -> &'static pipeui_wasm::WasmRunner {
    static RUNNER: OnceLock<pipeui_wasm::WasmRunner> = OnceLock::new();
    RUNNER.get_or_init(|| pipeui_wasm::WasmRunner::new(pipeui_wasm::RunnerOptions::default()))
}

/// The fixture project's kinds.
fn kinds() -> Vec<KindDef> {
    ["level", "spell", "sprite"]
        .iter()
        .map(|id| {
            let text = std::fs::read_to_string(fixtures().join(format!("kinds/{id}.yaml")));
            panel_spec::yaml::from_yaml(&text.unwrap()).unwrap()
        })
        .collect()
}

/// A world of `kinds`' samples, `agents` ready, and no files.
fn world(kinds: &[KindDef], agents: &[(&str, AgentState)]) -> World {
    let items = kinds
        .iter()
        .map(|kind| (kind.id.as_str().to_owned(), samples(kind)))
        .collect();
    let agents = agents
        .iter()
        .map(|(agent, state)| ((*agent).to_owned(), *state))
        .collect();
    World::new(items, Some(agents), Arc::new(|_| None))
}

/// The fixture panel `id`, compiled.
fn panel(id: &str) -> (Compiled, FolderAssets) {
    let text = std::fs::read_to_string(fixtures().join(format!("panels/{id}.json"))).unwrap();
    let doc: Value = serde_json::from_str(&text).unwrap();
    let assets = FolderAssets {
        dir: fixtures().join(format!("panels/{id}")),
    };
    let compiled = compile(&doc, &catalog(), &assets).unwrap();
    (compiled, assets)
}

/// The errors of `smoke` that `rule` names.
fn broken(smoke: &Smoke, rule: Rule) -> Vec<String> {
    smoke
        .report
        .errors
        .iter()
        .filter(|error| error.message.starts_with(rule.word()))
        .map(|error| format!("{} {}", error.pointer, error.message))
        .collect()
}

#[test]
fn the_levels_panel_s_wiring_defects_are_all_found() {
    let (compiled, assets) = panel("levels");
    let world = world(&kinds(), &[("gameplay-builder", AgentState::Ready)]);
    let smoke = smoke(&compiled, &assets, runner(), &world);
    // The form and the refs line always show the first level.
    let fixed = broken(&smoke, Rule::FixedPick);
    assert!(
        fixed.iter().any(|e| e.contains("/transforms/picked/")),
        "{fixed:?}"
    );
    assert!(
        fixed.iter().any(|e| e.contains("/transforms/refs/")),
        "{fixed:?}"
    );
    // A table's select reaches to-open, which wants a path, not a row.
    let engine = broken(&smoke, Rule::Engine);
    assert!(engine.iter().any(|e| e.contains("open-req")), "{engine:?}");
    // New level both creates a record and starts the agent.
    let fan = broken(&smoke, Rule::FanOut);
    assert!(fan.iter().any(|e| e.contains("New level")), "{fan:?}");
    // Build again asks for what New level asks: nothing picked is sent.
    let same = broken(&smoke, Rule::Duplicate);
    assert!(
        same.iter()
            .any(|e| e.contains("New level") && e.contains("Build again")),
        "{same:?}"
    );
    // Its badge says "Being set up" forever.
    assert_eq!(broken(&smoke, Rule::StaticBadge).len(), 1);
    assert!(broken(&smoke, Rule::MissingAgent).is_empty());
    // Both states were drawn.
    assert!(!smoke.empty.is_empty());
    assert!(smoke.populated.len() >= smoke.empty.len());
}

#[test]
fn the_sprites_panel_names_an_agent_that_was_never_made() {
    let (compiled, assets) = panel("sprites");
    let world = world(&kinds(), &[("gameplay-builder", AgentState::Ready)]);
    let smoke = smoke(&compiled, &assets, runner(), &world);
    let missing = broken(&smoke, Rule::MissingAgent);
    assert_eq!(missing.len(), 2, "{missing:?}");
    assert!(missing[0].contains("\"sprite-artist\""));
    let hint = smoke.report.errors[0].hint.clone().unwrap_or_default();
    assert!(
        hint.contains("gameplay-builder"),
        "the known ones are named: {hint}"
    );
    // Its JS transforms ran: picking a sprite shows it, with no errors.
    assert!(
        broken(&smoke, Rule::Engine).is_empty(),
        "{:?}",
        smoke.report
    );
    // While the agent is being set up, it is no error.
    let setting_up = world_with_artist(AgentState::BeingSetUp);
    let smoke = super::smoke(&compiled, &assets, runner(), &setting_up);
    assert!(broken(&smoke, Rule::MissingAgent).is_empty());
    // A failed one is.
    let failed = world_with_artist(AgentState::Failed);
    let smoke = super::smoke(&compiled, &assets, runner(), &failed);
    assert_eq!(broken(&smoke, Rule::MissingAgent).len(), 2);
}

fn world_with_artist(state: AgentState) -> World {
    world(
        &kinds(),
        &[
            ("gameplay-builder", AgentState::Ready),
            ("sprite-artist", state),
        ],
    )
}

#[test]
fn panels_that_edit_no_items_pass() {
    for id in ["build-play", "overview"] {
        let (compiled, assets) = panel(id);
        let world = world(&kinds(), &[]);
        let smoke = smoke(&compiled, &assets, runner(), &world);
        let errors: Vec<&str> = smoke
            .report
            .errors
            .iter()
            .map(|error| error.message.as_str())
            .filter(|message| !message.starts_with(Rule::StaticBadge.word()))
            .collect();
        assert!(errors.is_empty(), "{id}: {errors:?}");
    }
}

/// The kind every item recipe edits.
fn entry() -> KindDef {
    toml::from_str(
        r#"
id = "entry"
name = "Entry"
[fields]
type = "object"
[fields.properties.name]
type = "string"
[fields.properties.order]
type = "number"
[[parts]]
name = "picture"
accepts = ["image/*"]
[[parts]]
name = "clip"
accepts = ["video/*"]
[[parts]]
name = "map"
accepts = ["application/json"]
[[parts]]
name = "edit"
accepts = ["application/json"]
[[refs]]
name = "tileset"
kind = "asset"
"#,
    )
    .unwrap()
}

/// The kind the item editors take their tilesets and media from.
fn asset() -> KindDef {
    toml::from_str(
        r#"
id = "asset"
name = "Asset"
[fields]
type = "object"
[fields.properties.name]
type = "string"
[[parts]]
name = "picture"
accepts = ["image/*"]
[[parts]]
name = "clip"
accepts = ["video/*"]
[[parts]]
name = "sound"
accepts = ["audio/*"]
"#,
    )
    .unwrap()
}

/// `recipe`'s panel, compiled, with its assets.
fn recipe_panel(recipe: &Recipe) -> (Compiled, impl AssetReader) {
    let reader = recipe.reader();
    let compiled = compile(&recipe.document(), &catalog(), &reader).unwrap();
    (compiled, reader)
}

#[test]
fn every_item_recipe_passes_the_smoke_test() {
    let world = world(&[entry(), asset()], &[("entry-maker", AgentState::Ready)]);
    for recipe in ITEM_RECIPES {
        let (compiled, assets) = recipe_panel(recipe);
        let smoke = smoke(&compiled, &assets, runner(), &world);
        assert!(smoke.report.is_ok(), "{}:\n{}", recipe.name, smoke.report);
        // Their scripts' own tests pass in the real sandbox.
        let checked = pipeui_core::check(&recipe.document(), &catalog(), &assets, Some(runner()));
        assert!(checked.is_ok(), "{}:\n{checked}", recipe.name);
    }
}

#[test]
fn every_task_recipe_passes_the_smoke_test_in_a_project_with_no_kinds() {
    let world = world(&[], &[("coder", AgentState::Ready)]);
    for recipe in CODE_RECIPES {
        let (compiled, assets) = recipe_panel(recipe);
        let smoke = smoke(&compiled, &assets, runner(), &world);
        assert!(smoke.report.is_ok(), "{}:\n{}", recipe.name, smoke.report);
        let checked = pipeui_core::check(&recipe.document(), &catalog(), &assets, Some(runner()));
        assert!(checked.is_ok(), "{}:\n{checked}", recipe.name);
    }
}

/// A sprite item of the kind the map editor takes its tiles from.
fn sprite(id: &str, created: &str) -> serde_json::Value {
    json!({"key": format!("asset/{id}"), "kind": "asset", "id": id, "fields": {},
           "created": created,
           "parts": [{"path": format!("art/{id}.png"), "mime": "image/png", "size": 3,
                      "slot": "picture", "sha256": id, "status": "present"}],
           "refs": []})
}

#[test]
fn reordering_the_sprite_items_does_not_change_a_saved_map() {
    let recipe = polywright_core::pipe_recipes::get("item-map-editor").unwrap();
    let assets = recipe.reader();
    let palette = |map: serde_json::Value, items: Vec<serde_json::Value>| {
        json!({"inputs": {"map": {"json": map}, "sheets": {"json": {"kind": "asset", "items": items}},
                          "sheet": {"json": ""}}})
    };
    // The map was painted when red, green and blue were the oldest, in
    // that order; then they were made again in the opposite order and a
    // fourth sprite was added.
    let saved = json!({"width": 1, "tile_items": ["asset/red", "asset/green", "asset/blue"]});
    let reordered = vec![
        sprite("blue", "2026-01-01T00:00:00Z"),
        sprite("green", "2026-01-02T00:00:00Z"),
        sprite("red", "2026-01-03T00:00:00Z"),
        sprite("new", "2026-01-04T00:00:00Z"),
    ];
    let mut shuffled = reordered.clone();
    shuffled.reverse();
    let tiles = json!({"files": [{"path": "art/red.png"}, {"path": "art/green.png"},
                                 {"path": "art/blue.png"}, {"path": "art/new.png"}]});
    let kept = json!({"order": {"json": ["asset/red", "asset/green", "asset/blue", "asset/new"]},
                      "tiles": {"json": tiles}});
    let mut doc = recipe.document();
    let cases = [
        (saved.clone(), reordered.clone(), kept.clone()),
        (saved.clone(), shuffled, kept.clone()),
        // One deleted: its number stays, marked, and nothing shifts.
        (
            saved,
            reordered
                .iter()
                .filter(|item| item["id"] != "red")
                .cloned()
                .collect(),
            json!({"order": {"json": ["asset/red", "asset/green", "asset/blue", "asset/new"]},
                   "tiles": {"json": {"files": [{"path": "missing/asset/red"},
                       {"path": "art/green.png"}, {"path": "art/blue.png"}, {"path": "art/new.png"}]}}}),
        ),
    ];
    let tests: Vec<_> = cases
        .into_iter()
        .map(|(map, items, expect)| {
            let mut test = palette(map, items);
            test["expect"] = expect;
            test["name"] = json!("a saved map's tiles");
            test
        })
        .collect();
    doc["transforms"]["palette"]["tests"] = json!(tests);
    let checked = pipeui_core::check(&doc, &catalog(), &assets, Some(runner()));
    assert!(checked.is_ok(), "{checked}");
    // The same reorder does move the tiles of a map that never said which
    // they were: why a map is sealed with its list when it is saved.
    doc["transforms"]["palette"]["tests"] = json!([{
        "name": "an unsealed map follows the order",
        "inputs": {"map": {"json": {}}, "sheets": {"json": {"kind": "asset", "items": reordered}}},
        "expect": {"order": {"json": ["asset/blue", "asset/green", "asset/red", "asset/new"]}}
    }]);
    let checked = pipeui_core::check(&doc, &catalog(), &assets, Some(runner()));
    assert!(checked.is_ok(), "{checked}");
}

#[test]
fn a_panel_with_nothing_to_do_when_empty_says_so() {
    let doc = json!({
        "pipeui": 1, "id": "picky", "title": "Picky", "edits": ["entry"],
        "ui": {"kind": "column", "children": [
            {"kind": "table", "id": "list"},
            {"kind": "button", "id": "again", "label": "Again"}
        ]},
        "sources": {"entries": {"kind": "items", "of": "entry"}},
        "transforms": {
            "rows": {"kind": "builtin", "name": "pick",
                     "in": {"in": "application/json"}, "out": {"out": "application/json"},
                     "config": {"pointer": "/items", "default": []}},
            "first": {"kind": "builtin", "name": "pick",
                      "in": {"in": "application/json"}, "out": {"out": "application/json"},
                      "config": {"pointer": "/items/0/key"}},
            "wrap": {"kind": "builtin", "name": "template",
                     "in": {"in": "application/json"}, "out": {"out": "text/plain"},
                     "config": {"template": "{{.}}"}}
        },
        "sinks": {"forget": {"kind": "item_delete", "of": "entry"}},
        "pipes": [
            {"from": "entries.value", "to": "list.value", "via": ["rows"]},
            {"from": "again.click", "to": "forget.delete", "via": ["first", "wrap"]}
        ]
    });
    let compiled = compile(
        &doc,
        &catalog(),
        &pipeui_core::test_support::FakeAssets::new(),
    )
    .unwrap();
    let world = world(&[entry()], &[]);
    let smoke = smoke(
        &compiled,
        &pipeui_core::test_support::FakeAssets::new(),
        runner(),
        &world,
    );
    assert_eq!(broken(&smoke, Rule::FixedPick).len(), 1, "{}", smoke.report);
    assert_eq!(
        broken(&smoke, Rule::NoFirstAction).len(),
        1,
        "{}",
        smoke.report
    );
}

#[test]
fn rules_read_their_words_and_fixed_indexes_are_told_apart() {
    assert!(fixed_index("/items/0"));
    assert!(fixed_index("/0/fields"));
    assert!(!fixed_index("/items"));
    assert!(!fixed_index(""));
    assert!(!fixed_index("/items/x0"));
    assert_eq!(rows_of(&json!({"rows": [1, 2]})), 2);
    assert_eq!(rows_of(&json!([1])), 1);
    assert_eq!(rows_of(&json!("x")), 0);
    let tree = json!([{"label": "a", "children": [{"id": "b"}]}, {"id": "c"}]);
    assert_eq!(ids_of(&tree), ["b", "c"]);
    assert!(ids_of(&json!(3)).is_empty());
    assert_eq!(Pick::First.of(0), None);
    assert_eq!(Pick::Last.of(3), Some(2));
    assert!(ill_formed("item_update", &json!({"fields": 1})).is_some());
    assert!(ill_formed("item_create", &json!({"fields": 1})).is_some());
    assert!(ill_formed("item_delete", &json!(3)).is_some());
    assert!(ill_formed("dispatch", &json!({"items": 1})).is_some());
    assert!(ill_formed("open", &json!({})).is_none());
    let _ = KindCatalog::with_project(Vec::new());
}

#[test]
fn samples_fill_every_field_type_and_every_slot() {
    let kind: KindDef = toml::from_str(
        r#"
id = "thing"
name = "Thing"
[fields]
type = "object"
[fields.properties.count]
type = "integer"
[fields.properties.done]
type = "boolean"
[fields.properties.tags]
type = "array"
[fields.properties.extra]
type = "object"
[fields.properties.name]
type = "string"
[[parts]]
name = "clip"
accepts = ["video/*"]
[[parts]]
name = "voice"
accepts = ["audio/*"]
[[parts]]
name = "data"
accepts = ["application/json"]
[[parts]]
name = "notes"
accepts = ["text/markdown"]
[[parts]]
name = "text"
accepts = ["text/plain"]
[[parts]]
name = "any"
accepts = ["*/*"]
[[parts]]
name = "raw"
accepts = ["application/zip"]
"#,
    )
    .unwrap();
    let made = samples(&kind);
    let first = &made["items"][0];
    assert_eq!(first["key"], "thing/sample-1");
    assert_eq!(
        first["fields"],
        json!({"count": 1, "done": true, "tags": [], "extra": {}, "name": "Sample name 1"})
    );
    let paths: Vec<&str> = first["parts"]
        .as_array()
        .unwrap()
        .iter()
        .map(|part| part["path"].as_str().unwrap())
        .collect();
    assert_eq!(
        paths,
        [
            "thing/sample-1-clip.mp4",
            "thing/sample-1-voice.wav",
            "thing/sample-1-data.json",
            "thing/sample-1-notes.md",
            "thing/sample-1-text.txt",
            "thing/sample-1-any.bin",
            "thing/sample-1-raw.bin"
        ]
    );
}

mod areas;
mod effects;
mod parts;
mod rough;
mod service;
mod social;
mod templates;

#[test]
fn a_progress_bar_nothing_feeds_is_static() {
    let doc = json!({
        "pipeui": 1, "id": "busy", "title": "Busy",
        "ui": {"kind": "column", "children": [
            {"kind": "progress", "label": "Working"},
            {"kind": "progress", "id": "fed"},
            {"kind": "button", "id": "go", "label": "Go"}
        ]},
        "commands": {"run": {"argv": ["make"], "category": "make"}},
        "pipes": [
            {"from": "go.click", "to": "run.run"},
            {"from": "run.state", "to": "fed.value"}
        ]
    });
    let assets = pipeui_core::test_support::FakeAssets::new();
    let compiled = compile(&doc, &catalog(), &assets).unwrap();
    let smoke = smoke(&compiled, &assets, runner(), &world(&[entry()], &[]));
    let statics = broken(&smoke, Rule::StaticBadge);
    assert_eq!(statics.len(), 1, "{}", smoke.report);
    assert!(statics[0].starts_with("/ui/children/0 "), "{statics:?}");
    assert!(statics[0].contains("sits at 0% forever"), "{statics:?}");
}

#[test]
fn a_table_of_whole_records_is_raw() {
    let doc = json!({
        "pipeui": 1, "id": "pieces", "title": "Pieces", "edits": ["entry"],
        "ui": {"kind": "column", "children": [
            {"kind": "table", "id": "raw"},
            {"kind": "table", "id": "nested"},
            {"kind": "table", "id": "never"},
            {"kind": "table", "id": "words"}
        ]},
        "sources": {"entries": {"kind": "items", "of": "entry"}},
        "transforms": {
            "all": {"kind": "builtin", "name": "pick",
                    "in": {"in": "application/json"}, "out": {"out": "application/json"},
                    "config": {"pointer": "/items", "default": []}},
            "rows": {"kind": "js", "src": "rows.js",
                     "in": {"in": "application/json"}, "out": {"out": "application/json"}},
            "listed": {"kind": "js", "src": "words.js",
                      "in": {"in": "application/json"}, "out": {"out": "application/json"}}
        },
        "pipes": [
            {"from": "entries.value", "to": "raw.value", "via": ["all"]},
            {"from": "entries.value", "to": "nested.value", "via": ["rows"]},
            {"from": "entries.value", "to": "words.value", "via": ["listed"]}
        ]
    });
    let assets = pipeui_core::test_support::FakeAssets::new().with(
        "pieces",
        "rows.js",
        "export function run() { return { out: { json: { rows: [{ name: 'a', tags: [1] }] } } }; }",
    )
    .with(
        "pieces",
        "words.js",
        "export function run() { return { out: { json: ['a', 'b'] } }; }",
    );
    let compiled = compile(&doc, &catalog(), &assets).unwrap();
    let smoke = smoke(&compiled, &assets, runner(), &world(&[entry()], &[]));
    let raw = broken(&smoke, Rule::RawCells);
    assert_eq!(raw.len(), 2, "{}", smoke.report);
    assert!(
        raw[0].contains("raw shows whole records: its fields column is JSON"),
        "{raw:?}"
    );
    assert!(raw[1].contains("its tags column"), "{raw:?}");
}

#[test]
fn editors_are_used_by_changing_and_saving_their_documents() {
    let doc = json!({
        "pipeui": 1, "id": "edit", "title": "Edit", "edits": ["entry"],
        "ui": {"kind": "column", "children": [
            {"kind": "raster", "id": "pic", "label": "Picture"},
            {"kind": "tile_grid", "id": "map", "label": "Map"},
            {"kind": "lanes", "id": "cut", "label": "Cut"}
        ]},
        "transforms": {
            "links": {"kind": "js", "src": "links.js",
                      "in": {"doc": "application/json"},
                      "out": {"update": {"mime": "application/json", "mode": "event"}}}
        },
        "sinks": {
            "part": {"kind": "item_part", "of": "entry"},
            "relink": {"kind": "item_update", "of": "entry"},
            "kept": {"kind": "file", "path": "edit/cut.json", "create": true}
        },
        "pipes": [
            {"from": "pic.save", "to": "part.write"},
            {"from": "map.change", "to": "links.doc"},
            {"from": "links.update", "to": "relink.update"},
            {"from": "cut.save", "to": "kept.write"}
        ]
    });
    let assets = pipeui_core::test_support::FakeAssets::new().with(
        "edit",
        "links.js",
        "export function run() { return { update: { json: { key: 'entry/sample-1', refs: { cast: null } } } }; }",
    );
    let compiled = compile(&doc, &catalog(), &assets).unwrap();
    let smoke = smoke(&compiled, &assets, runner(), &world(&[entry()], &[]));
    // Each editor's document reached what it feeds; the links it sent are
    // not links.
    assert!(broken(&smoke, Rule::Unfired).is_empty(), "{}", smoke.report);
    let wrong = broken(&smoke, Rule::IllFormed);
    assert_eq!(wrong.len(), 1, "{}", smoke.report);
    assert!(wrong[0].starts_with("/sinks/relink "), "{wrong:?}");
}

/// A Play picked button, disabled until a level with a map is open, runs
/// the game on that map: `guarded` pipes what says so to its disabled
/// port; `starts_disabled` gives it the prop.
fn play(guarded: bool, starts_disabled: bool) -> Value {
    let mut pipes = vec![
        json!({"from": "entries.value", "to": "open.items"}),
        json!({"from": "open.rows", "to": "list.value"}),
        json!({"from": "list.select", "to": "open.select"}),
        json!({"from": "open.part", "to": "has.part"}),
        json!({"from": "play.click", "to": "game.run"}),
        json!({"from": "game.stdout", "to": "log.append"}),
    ];
    if guarded {
        pipes.push(json!({"from": "has.disabled", "to": "play.disabled"}));
    }
    json!({
        "pipeui": 1, "id": "play", "title": "Play", "edits": ["entry"],
        "ui": {"kind": "column", "children": [
            {"kind": "table", "id": "list"},
            {"kind": "button", "id": "play", "label": "Play picked", "disabled": starts_disabled},
            {"kind": "log", "id": "log"}
        ]},
        "sources": {"entries": {"kind": "items", "of": "entry"}},
        "transforms": {
            "open": {"kind": "builtin", "name": "selection", "config": {"slot": "map", "first": true}},
            "has": {"kind": "js", "src": "has.js",
                    "in": {"part": {"mime": "application/json", "optional": true}},
                    "out": {"disabled": "application/json"}}
        },
        "commands": {"game": {"argv": ["./bin/game", "{map}"], "category": "run",
            "params": {"map": {"from": "open.part", "pointer": "/path", "pattern": ".+\\.json$"}}}},
        "pipes": pipes
    })
}

/// A Play picked button rightly disabled until a level with a map was
/// picked was clicked anyway, with no items: its command refused its empty
/// param, and the repair that followed let an empty param through and
/// undid the disabling to pass. The smoke test presses only what a user
/// could press; a button left pressable, or one nothing ever enables, is
/// still refused.
#[test]
fn a_button_is_pressed_only_while_a_user_could_press_it() {
    let has = "export function run(inputs) {\n  const part = inputs.part && inputs.part.json;\n  \
               const ok = !!(part && typeof part.path === 'string' && /\\.json$/.test(part.path));\n  \
               return { disabled: { json: !ok } };\n}\n";
    let assets = pipeui_core::test_support::FakeAssets::new().with("play", "has.js", has);
    let run = |doc: &Value| {
        let compiled = compile(doc, &catalog(), &assets).unwrap();
        smoke(&compiled, &assets, runner(), &world(&[entry()], &[]))
    };
    let guarded = run(&play(true, true));
    for rule in [Rule::Engine, Rule::Unfired, Rule::NeverEnabled] {
        assert!(broken(&guarded, rule).is_empty(), "{}", guarded.report);
    }
    // Left pressable with nothing open, its command refuses the empty map.
    let open = run(&play(false, false));
    let refused = broken(&open, Rule::Engine);
    assert!(
        refused
            .iter()
            .any(|line| line.contains("with no items") && line.contains("\"map\" was refused")),
        "{}",
        open.report
    );
    // Disabled for good, it is never pressed, and that is refused itself.
    let stuck = run(&play(false, true));
    assert!(broken(&stuck, Rule::Engine).is_empty(), "{}", stuck.report);
    let never = broken(&stuck, Rule::NeverEnabled);
    assert_eq!(never.len(), 1, "{}", stuck.report);
    assert!(
        never[0].contains("play starts disabled and nothing ever enables it"),
        "{never:?}"
    );
}

#[test]
fn an_animation_saves_a_bundle_in_a_smoke_run() {
    let saved = super::uses::edited("animation", Some(&json!({"states": []})));
    let bundle = saved.as_json().unwrap();
    assert_eq!(bundle["states"][0]["name"], "idle");
    assert!(bundle["sheet"].as_str().unwrap().starts_with("iVBOR"));
}

#[test]
fn a_value_reads_as_the_words_a_text_shows() {
    use pipeui_core::payload::Payload;
    let read = |payload: Payload| super::uses::worded(&payload);
    assert_eq!(read(Payload::text("null")), "null");
    assert_eq!(read(Payload::json(&json!("undefined"))), "undefined");
    assert_eq!(read(Payload::json(&json!(null))), "null");
    assert_eq!(read(Payload::json(&json!({"a": 1}))), "{\"a\":1}");
}
