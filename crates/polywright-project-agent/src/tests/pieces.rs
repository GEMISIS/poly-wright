//! A tile sheet end to end, on live run 6's Sprite Artist: its tile set's
//! task ran the design's character sheet stage, then its tile stage once,
//! which drew one picture of all six tiles, and failed; live run 14's drew
//! a 4646x468 strip. A dispatch for the tiles now runs the pieces' graph,
//! a tile a piece, and what it hands back is packed into the sheet's grid,
//! its spec's tiles in order.

use polywright_backend::TaskEvent;
use polywright_backend::tools::DISPATCH_SPECIALIST;
use polywright_context::testing::Seed;
use polywright_core::Event;
use polywright_core::capability::ModelInfo;
use polywright_core::decision::AutonomyLevel;
use polywright_core::item::ItemKey;
use polywright_core::settings::UserSettings;
use polywright_core::store::{ItemStore, StateStore};
use polywright_core::task::{TaskDisposition, TaskResult, TaskStatus};
use serde_json::json;

use super::animation::drawn;
use super::following::running_in;
use super::kinds::*;
use super::support::*;
use crate::pieces::tests::{SHEET, hop_kinds, named_set, sheet_kind, sprite_artist};

/// Meta's image model, as Leviath's catalog lists it.
fn muse_image() -> ModelInfo {
    ModelInfo {
        model: "muse-image-1.0".to_string(),
        provider: "meta".to_string(),
        ..brush()
    }
}

#[test]
fn a_tile_set_task_draws_a_tile_a_piece_and_packs_them_into_the_spec_s_grid() {
    let args = json!({
        "specialist": "sprite-artist",
        "title": "Slice: tileset/pond-tiles",
        "task": "Make 3 pond-shore tiles at 16x16: grass top, dirt fill and water.",
        "target": "tileset/pond-tiles",
        "slot": "tiles",
        "count": 3
    });
    let rig = Rig::new(vec![
        calls(vec![call("d", DISPATCH_SPECIALIST, args)]),
        reply("Started."),
    ])
    .settings(UserSettings {
        autonomy: AutonomyLevel::Autonomous,
        ..UserSettings::default()
    })
    .with_lander();
    let mut kinds = hop_kinds();
    kinds[0] = sheet_kind(SHEET);
    for kind in kinds {
        rig.store.inner.save_kind(&kind).unwrap();
    }
    let set = named_set(&["grass-top", "dirt", "water"], None);
    rig.store.inner.save_item(&set).unwrap();
    rig.store.inner.save_specialist(&sprite_artist()).unwrap();
    rig.backend.inner.on_models(Ok(vec![muse(), muse_image()]));
    std::fs::create_dir_all(rig.project.root.join(".polywright")).unwrap();
    std::fs::write(rig.project.root.join(".polywright/project.toml"), "").unwrap();
    let mut h = rig.start();
    let conversation = h.open();
    h.say(&conversation, "Make the pond tiles");
    let task = h.task_started();
    let request = h.rig.backend.wait_started(1)[0].clone();
    let stages: Vec<&str> = request.graph["stages"]
        .as_array()
        .unwrap()
        .iter()
        .map(|stage| stage["name"].as_str().unwrap())
        .collect();
    // No character sheet, and no one stage drawing every tile.
    assert_eq!(
        stages,
        [
            "plan", "draw_1", "keep_1", "load_2", "draw_2", "keep_2", "load_3", "draw_3", "keep_3",
            "report"
        ]
    );
    let sent = |name: &str| {
        let found = request.context.iter().find(|(input, _)| input == name);
        found.map(|(_, text)| text.clone()).unwrap()
    };
    assert!(
        sent("pieces").contains("- piece 3 (water), a fill: save it as .pw-pieces/3.png"),
        "{}",
        sent("pieces")
    );
    assert!(sent("pieces").contains("one 48x16 sheet"));
    assert!(sent("piece_2").starts_with("piece 2 (dirt) of the 3"));
    // Leviath is sent no mark of PolyWright's own.
    for stage in request.graph["stages"].as_array().unwrap() {
        assert!(stage.get(crate::context_mcp::OWN_TOOLS).is_none());
    }
    // The run saves the second and first tiles.
    for n in [2, 1, 3] {
        let path = request.workdir.join(format!(".pw-pieces/{n}.png"));
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, drawn(48)).unwrap();
    }
    running_in(&h, &task, "Sprite-Artist-1", "report");
    h.rig.backend.emit(
        &task,
        TaskEvent::Finished {
            task: task.clone(),
            status: TaskStatus::Succeeded,
            result: Some(TaskResult {
                summary: passed_report("Saved .pw-pieces/1.png, 2.png and 3.png."),
                ..TaskResult::default()
            }),
        },
    );
    h.until("the task lands", &|seen: &[Event]| {
        seen.iter().any(|e| {
            matches!(e, Event::TaskUpdated(record)
                if record.disposition == TaskDisposition::Landed)
        })
    });
    let root = h.rig.project.root.clone();
    let set = ItemStore::load_item(
        &h.rig.store.inner,
        &ItemKey::parse("tileset/pond-tiles").unwrap(),
    )
    .unwrap()
    .unwrap();
    let paths: Vec<&str> = set.parts.iter().map(|part| part.path.as_str()).collect();
    assert_eq!(paths, ["art/tilesets/pond-tiles-tiles.png"]);
    let sheet = image::open(root.join(paths[0])).unwrap();
    assert_eq!(
        (sheet.width(), sheet.height()),
        (48, 16),
        "exactly its grid"
    );
    assert_eq!(set.fields["tiles"][2]["name"], "water");
    assert!(!root.join(".pw-pieces").exists());
    h.stop();
}

#[test]
fn a_saved_design_making_two_kinds_one_after_another_branches_when_it_runs() {
    // A task for a part of one still picture draws with the design's own
    // stages: those of live run 6's Sprite Artist, saved before the rule,
    // branch by the task.
    let args = json!({
        "specialist": "sprite-artist",
        "title": "Draw the tile sheet",
        "task": "Draw the pond tiles as one sheet",
        "target": "tileset/pond-tiles"
    });
    let rig = Rig::new(vec![
        calls(vec![call("d", DISPATCH_SPECIALIST, args)]),
        reply("Started."),
    ])
    .settings(UserSettings {
        autonomy: AutonomyLevel::Autonomous,
        ..UserSettings::default()
    });
    let mut kinds = hop_kinds();
    kinds[0].parts[0].many = false;
    kinds[0].parts[0].spec.remove("pieces");
    for kind in kinds {
        rig.store.inner.save_kind(&kind).unwrap();
    }
    rig.store.inner.save_specialist(&sprite_artist()).unwrap();
    rig.backend.inner.on_models(Ok(vec![muse(), muse_image()]));
    let mut h = rig.start();
    let conversation = h.open();
    h.say(&conversation, "Draw the tile sheet");
    h.task_started();
    let request = h.rig.backend.wait_started(1)[0].clone();
    let edges = request.graph["edges"].as_array().unwrap();
    let leads = |from: &str, to: &str| {
        let plain = |edge: &&serde_json::Value| edge.get("when").is_none();
        edges
            .iter()
            .filter(plain)
            .any(|edge| edge["from"] == from && edge["to"] == to)
    };
    assert!(!leads("make_character_sheets", "make_tiles"));
    assert!(leads("brief_and_style", "make_character_sheets"));
    assert!(leads("brief_and_style", "make_tiles"));
    h.stop();
}

#[test]
fn a_dispatch_for_a_set_of_more_pieces_than_a_task_draws_is_refused_before_it_starts() {
    let rig = Rig::new(Vec::new());
    for kind in hop_kinds() {
        rig.store.inner.save_kind(&kind).unwrap();
    }
    rig.store.inner.save_specialist(&sprite_artist()).unwrap();
    let mut set = item("tileset/pond-tiles");
    let names: Vec<_> = (0..25).map(|n| json!({"name": format!("p{n}")})).collect();
    set.fields.insert("pieces".to_owned(), json!(names));
    rig.store.inner.save_item(&set).unwrap();
    let unit = rig.unit();
    let copy = tempfile::tempdir().unwrap();
    let args = polywright_backend::tools::DispatchArgs {
        slot: Some("tiles".to_owned()),
        ..handing("sprite-artist", &[], Some("tileset/pond-tiles"))
    };
    let graph = sprite_artist().graph;
    // The item's own pieces are too many: the user's list is never
    // replaced by a plan, so it is refused with what to fix.
    let refused = unit.service.hand_items(&args, &graph, copy.path());
    let Err(crate::spec_first::Unmade::Said(refused)) = refused else {
        panic!("refused in words");
    };
    // The fields to fix go with it, for a panel to say where.
    assert_eq!(refused.unfilled.unwrap().verb, "Fix");
    let refused = refused.said;
    assert!(refused.contains("/pieces"), "{refused}");
    assert!(
        refused.starts_with("Fix the tile set's pieces"),
        "{refused}"
    );
}
