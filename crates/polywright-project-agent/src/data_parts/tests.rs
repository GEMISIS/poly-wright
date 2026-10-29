//! Data parts: a tile map with its size alone is a stub, wherever it shows.

use polywright_backend::tools::{ItemText, ProposedAgent};
use polywright_context::testing::Seed;
use polywright_core::creation::CreationRecord;
use polywright_core::kind::KindDef;
use polywright_core::store::StateStore;
use serde_json::json;

use super::*;
use crate::tests::kinds::*;
use crate::tests::support::*;

/// What live run 5 saved as the level's tile map.
const STUB: &str = r#"{"tile_size":16,"width":20,"height":11}"#;

/// A level that keeps its tile map and its settings as JSON, and its music.
const LEVEL: &str = r#"
id = "level"
name = "Level"
[[parts]]
name = "tilemap"
accepts = ["application/json"]
description = "Laid out on a tile grid."
[[parts]]
name = "settings"
accepts = ["application/json"]
description = "How fast it scrolls."
[[parts]]
name = "music"
accepts = ["audio/*"]
[layout]
folder = "levels"
file = "{id}-{slot}.{ext}"
"#;

fn level() -> KindDef {
    toml::from_str(LEVEL).unwrap()
}

fn catalog() -> KindCatalog {
    KindCatalog::with_project(vec![level()]).0
}

#[test]
fn a_grid_part_holds_its_cells_or_says_what_it_lacks() {
    let grid = |text: &str| check(text.as_bytes(), true);
    assert_eq!(grid(STUB), Err("has no cells".to_owned()));
    assert_eq!(
        grid(r#"{"width":2,"height":2,"cells":[[1,2],[3]]}"#),
        Err("has 3 of its 4 cells".to_owned())
    );
    assert_eq!(
        grid(r#"{"width":2,"height":2,"rows":["ab","cd"]}"#),
        Ok("4 cells".to_owned())
    );
    assert_eq!(grid("[[1,null],[0,2]]"), Ok("4 cells".to_owned()));
    // A size it doesn't say whole is no size.
    assert_eq!(
        grid(r#"{"width":9,"rows":["ab"]}"#),
        Ok("2 cells".to_owned())
    );
    assert_eq!(
        grid(r#"{"width":9,"height":"x","rows":["ab"]}"#),
        Ok("2 cells".to_owned())
    );
    assert_eq!(
        grid(r#"{"width":"x","height":9,"rows":["ab"]}"#),
        Ok("2 cells".to_owned())
    );
    // A layer's flat data, sized by the layer or by the map.
    assert_eq!(
        grid(r#"{"layers":[{"name":"x"},{"data":[1,2,3,4],"width":2,"height":2}]}"#),
        Ok("4 cells".to_owned())
    );
    assert_eq!(
        grid(r#"{"width":3,"height":2,"layers":[{"data":[1,2]}]}"#),
        Err("has 2 of its 6 cells".to_owned())
    );
    assert_eq!(
        grid(r#"{"layers":[{"name":"x"}]}"#),
        Err("has no cells".to_owned())
    );
    assert_eq!(grid(r#"{"layers":3}"#), Err("has no cells".to_owned()));
    assert!(grid("tile_size: 16").unwrap_err().starts_with("isn't JSON"));
    // Any other JSON part must not be empty, and needs no more.
    for empty in ["null", "\"  \"", "[]", "{}"] {
        assert_eq!(check(empty.as_bytes(), false), Err("is empty".to_owned()));
    }
    for real in ["3", r#"{"a":1}"#, "[1]", "\"x\""] {
        assert_eq!(check(real.as_bytes(), false), Ok("has content".to_owned()));
    }
}

#[test]
fn a_part_is_checked_when_it_keeps_json_and_on_a_grid_by_its_words() {
    let catalog = catalog();
    let at = |slot: &str, text: &str| check_part(&catalog, ("level", slot), text.as_bytes());
    assert_eq!(at("tilemap", STUB), Some(Err("has no cells".to_owned())));
    assert_eq!(at("settings", STUB), Some(Ok("has content".to_owned())));
    assert_eq!(at("music", STUB), None);
    assert_eq!(at("nothing", STUB), None);
    assert!(is_json(&["application/vnd.level+json".to_owned()]));
    assert!(!is_json(&["text/plain".to_owned()]));
}

fn proposed(id: &str, produces: &str) -> ProposedAgent {
    serde_json::from_value(json!({
        "id": id, "name": id, "purpose": "p", "why": "w",
        "produces": [{"kind": "level", "slot": produces}]
    }))
    .unwrap()
}

fn planned(content: &str) -> SaveItemArgs {
    SaveItemArgs {
        kind: "level".to_owned(),
        item: "pond-hop".to_owned(),
        fields: serde_json::Map::new(),
        links: Vec::new(),
        text: Some(ItemText {
            slot: "tilemap".to_owned(),
            content: content.to_owned(),
        }),
    }
}

fn plan(items: Vec<SaveItemArgs>) -> SlicePlanned {
    SlicePlanned {
        summary: "s".to_owned(),
        items,
        ..SlicePlanned::default()
    }
}

#[test]
fn a_stub_in_the_plan_goes_to_the_agent_that_makes_it_and_a_real_one_stays() {
    let rig = Rig::new(Vec::new());
    rig.store.inner.save_kind(&level()).unwrap();
    let unit = rig.unit();
    // The agent still being set up makes the map; another only its music.
    {
        let starting = &mut unit.service.state().starting_agents;
        starting.insert("composer".to_owned(), proposed("composer", "music"));
        starting.insert(
            "level-designer".to_owned(),
            proposed("level-designer", "tilemap"),
        );
    }
    let real = r#"{"rows":["..#"]}"#;
    let mut other = planned(real);
    other.item = "meadow".to_owned();
    let routed = unit.service.real_data(plan(vec![planned(STUB), other]));
    assert_eq!(routed.items[0].text, None);
    assert_eq!(routed.items[1].text.as_ref().unwrap().content, real);
    assert_eq!(routed.media.len(), 1, "{:?}", routed.media);
    let piece = &routed.media[0];
    assert_eq!(
        (
            piece.item.as_str(),
            piece.slot.as_str(),
            piece.agent.as_str()
        ),
        ("level/pond-hop", "tilemap", "level-designer")
    );
    assert!(
        piece
            .what
            .contains("every cell written, an empty one as `null`"),
        "{}",
        piece.what
    );
    assert!(piece.what.contains("has no cells"), "{}", piece.what);
}

#[test]
fn a_stub_no_agent_makes_is_left_for_the_slice_s_code() {
    let rig = Rig::new(Vec::new());
    rig.store.inner.save_kind(&level()).unwrap();
    let mut saved = crate::tests::routing::mine("composer", Vec::new(), false);
    saved.produces = vec![KindRef {
        kind: level().id,
        slot: Some("music".to_owned()),
    }];
    rig.store.inner.save_specialist(&saved).unwrap();
    let unit = rig.unit();
    let routed = unit.service.real_data(plan(vec![planned(STUB)]));
    assert_eq!(routed.items[0].text, None);
    assert!(routed.media.is_empty());
    // So the coder is told where it goes.
    assert_eq!(
        unit.service.laid_out_parts(&routed)[0],
        "- level/pond-hop's tilemap: levels/pond-hop-tilemap.json"
    );
    // A plan kept from before the check saves no stub.
    let mut music = planned(STUB);
    music.text.as_mut().unwrap().slot = "music".to_owned();
    let kept = unit
        .service
        .without_stubs(&[planned(STUB), planned("[[1]]"), music]);
    assert_eq!(kept[0].text, None);
    assert!(kept[1].text.is_some());
    assert!(kept[2].text.is_some(), "no JSON part, nothing to check");
    // Without the kinds, a plan stays as it was.
    unit.rig.store.fail.set("load_kinds");
    let as_it_was = unit.service.real_data(plan(vec![planned(STUB)]));
    assert!(as_it_was.items[0].text.is_some());
    assert!(!unit.service.data_slot("level", "tilemap"));
}

#[test]
fn save_item_refuses_a_stub_data_part() {
    let rig = Rig::new(Vec::new());
    rig.store.inner.save_kind(&level()).unwrap();
    let unit = rig.unit();
    let refused = unit.service.save_item(&planned(STUB)).unwrap_err();
    assert_eq!(
        refused,
        "level/pond-hop's tilemap has no cells: write it whole (every cell written, an empty one as `null`), or leave \
         the part out for the agent that makes it."
    );
    assert!(unit.service.data_slot("level", "tilemap"));
    assert!(!unit.service.data_slot("level", "music"));
}

/// The level pond-hop, its tile map `content`, saved in `unit`'s project,
/// with its music, and settings whose file is gone.
fn saved(unit: &Unit, content: &str) -> ItemRecord {
    let root = &unit.service.project.root;
    std::fs::create_dir_all(root.join("levels")).unwrap();
    std::fs::write(root.join("levels/pond-hop-tilemap.json"), content).unwrap();
    let mut record = item("level/pond-hop");
    record.parts.push(part(
        "tilemap",
        "levels/pond-hop-tilemap.json",
        "application/json",
        content.as_bytes(),
    ));
    std::fs::write(root.join("levels/pond-hop-music.mp3"), b"x").unwrap();
    record.parts.push(part(
        "music",
        "levels/pond-hop-music.mp3",
        "audio/mpeg",
        b"x",
    ));
    record.parts.push(part(
        "settings",
        "levels/gone.json",
        "application/json",
        b"{}",
    ));
    unit.service.store.save_item(&record).unwrap();
    record
}

#[test]
fn the_gap_review_and_the_setup_s_summary_say_a_stub_part() {
    let rig = Rig::new(Vec::new());
    rig.store.inner.save_kind(&level()).unwrap();
    let unit = rig.unit();
    let record = saved(&unit, STUB);
    assert_eq!(
        stubs(&catalog(), &unit.service.project.root, &record),
        ["level/pond-hop's tilemap has no cells"]
    );
    let subjects = unit.service.subjects(None);
    assert_eq!(subjects.stubs, ["level/pond-hop's tilemap has no cells"]);
    let gaps = crate::gaps::gaps(&subjects, &[], &Default::default());
    assert!(
        gaps.contains(&"level/pond-hop's tilemap has no cells.".to_owned()),
        "{gaps:?}"
    );
    let slice = serde_json::to_value(plan(vec![planned(STUB)])).unwrap();
    unit.service.begin_record(CreationRecord {
        slice: Some(slice),
        ..CreationRecord::default()
    });
    let made = unit.service.setup_made();
    assert!(
        made.contains(&"Data parts held: level/pond-hop's tilemap has no cells".to_owned()),
        "{made:?}"
    );
    // Once it is laid out, it is said with its cells.
    saved(&unit, r#"{"width":2,"height":1,"rows":["ab"]}"#);
    let made = unit.service.setup_made();
    assert!(
        made.contains(&"Data parts: level/pond-hop tilemap (2 cells)".to_owned()),
        "{made:?}"
    );
    assert!(unit.service.subjects(None).stubs.is_empty());
    // Without the kinds, nothing is said.
    unit.rig.store.fail.set("load_kinds");
    let made = unit.service.setup_made();
    assert!(
        !made.iter().any(|line| line.starts_with("Data")),
        "{made:?}"
    );
}
