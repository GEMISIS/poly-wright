//! Data parts: a JSON part holds to its contract, wherever it shows.

use polywright_backend::tools::{ItemText, ProposedAgent};
use polywright_context::testing::Seed;
use polywright_core::creation::CreationRecord;
use polywright_core::kind::KindDef;
use polywright_core::store::StateStore;
use serde_json::json;

use super::*;
use crate::tests::kinds::*;
use crate::tests::support::*;

/// What live run 5 saved as the level's tile map: its size alone.
const STUB: &str = r#"{"tile_size":16,"width":3,"height":2}"#;

/// A 3x2 map that holds to `tile_map@1`, drawn from the meadow set.
const REAL: &str = r#"{"width":3,"height":2,"tileset":"meadow","grid":[[null,null,"flower"],["grass","grass","grass"]],"entities":[{"kind":"start","x":0,"y":0}]}"#;

/// A level that keeps its tile map (a 3x2 `tile_map@1` drawn from its tile
/// set), its values file and its music, and the tile set it links.
const LEVEL: &str = r#"
id = "level"
name = "Level"
fields = { type = "object", properties = { speed = { type = "number" } } }
[[parts]]
name = "tilemap"
accepts = ["application/json"]
contract = "tile_map@1"
spec = { width = 3, height = 2, tileset = "tileset", entities = [{ name = "start" }] }
[[parts]]
name = "music"
accepts = ["audio/*"]
contract = "audio@1"
[[refs]]
name = "tileset"
kind = "tileset"
[layout]
folder = "levels"
file = "{id}-{slot}.{ext}"
"#;

/// The tile set a level is drawn from: 16 pixel tiles.
const TILESET: &str = r#"
id = "tileset"
name = "Tile set"
[[parts]]
name = "tiles"
accepts = ["image/*"]
contract = "tile_sheet@1"
spec = { tile_size = 16 }
"#;

fn kinds() -> Vec<KindDef> {
    vec![
        toml::from_str(TILESET).unwrap(),
        toml::from_str(LEVEL).unwrap(),
    ]
}

fn catalog() -> KindCatalog {
    KindCatalog::with_project(kinds()).0
}

/// A rig with the level and tile set kinds, and the meadow set naming
/// grass and flower.
fn rig() -> Rig {
    let rig = Rig::new(Vec::new());
    for kind in kinds() {
        rig.store.inner.save_kind(&kind).unwrap();
    }
    let mut meadow = item("tileset/meadow");
    meadow.fields.insert(
        "tiles".to_owned(),
        json!([{"name": "grass", "shape": "fill"}, {"name": "flower", "shape": "subject"}]),
    );
    rig.store.inner.save_item(&meadow).unwrap();
    rig
}

/// The level pond-hop, linked to the meadow set.
fn level_item() -> ItemRecord {
    let mut record = item("level/pond-hop");
    record.refs.push(polywright_core::item::ItemRef {
        name: "tileset".to_owned(),
        kind: kind("tileset"),
        id: polywright_core::ItemId("meadow".to_owned()),
    });
    record
}

#[test]
fn a_map_is_checked_by_its_contract_its_spec_and_its_tile_set() {
    let rig = rig();
    let unit = rig.unit();
    let catalog = catalog();
    let at = |slot: &str, text: &str| {
        unit.service
            .check_part(&catalog, &level_item(), slot, text.as_bytes())
    };
    assert_eq!(
        at("tilemap", REAL),
        Some(Ok("3x2 cells, 1 placed".to_owned()))
    );
    let stub = at("tilemap", STUB).unwrap().unwrap_err();
    assert!(stub.iter().any(|e| e.pointer.is_empty()), "{stub:?}");
    // A cell naming a tile the linked set hasn't is the cell's problem.
    let lava = REAL.replace("\"flower\"", "\"lava\"");
    let errors = at("tilemap", &lava).unwrap().unwrap_err();
    assert_eq!(errors[0].pointer, "/grid/0/2");
    assert!(errors[0].expected.contains("grass, flower"));
    // Not JSON at all says so.
    let errors = at("tilemap", "width: 3").unwrap().unwrap_err();
    assert_eq!(errors[0].expected, "JSON");
    // Media, and a slot the kind hasn't, are not checked here.
    assert_eq!(at("music", REAL), None);
    assert_eq!(at("nothing", REAL), None);
    assert!(is_json(&["application/vnd.level+json".to_owned()]));
    assert!(!is_json(&["text/plain".to_owned()]));
}

#[test]
fn a_values_file_holds_only_its_items_fields_and_a_spec_not_complete_is_its_problems() {
    let rig = rig();
    let unit = rig.unit();
    let catalog = catalog();
    let record = level_item();
    let values = unit
        .service
        .check_part(&catalog, &record, "values", br#"{"speed": 3}"#);
    assert_eq!(values, Some(Ok("1 values".to_owned())));
    let wrong =
        unit.service
            .check_part(&catalog, &record, "values", br#"{"speed": "fast", "x": 1}"#);
    assert_eq!(wrong.unwrap().unwrap_err().len(), 2);
    // A map whose item gives it a size its schema refuses can't be read.
    let mut odd = level_item();
    odd.fields.insert("width".to_owned(), json!("wide"));
    let errors = unit
        .service
        .check_part(&catalog, &odd, "tilemap", REAL.as_bytes());
    assert_eq!(errors.unwrap().unwrap_err()[0].pointer, "/width");
    // A media part's spec problems are no data part's.
    let mut kinds = kinds();
    kinds[0].parts[0].spec.clear();
    let loose = KindCatalog::with_project(kinds).0;
    let set = item("tileset/meadow");
    assert_eq!(unit.service.check_part(&loose, &set, "tiles", b"x"), None);
}

#[test]
fn a_writer_is_told_the_part_s_contract_spec_and_tiles_as_json() {
    let rig = rig();
    let unit = rig.unit();
    let context = unit.service.part_context(&level_item(), "tilemap").unwrap();
    assert_eq!(context["contract"], "tile_map@1");
    assert_eq!(context["spec"]["width"], 3);
    assert_eq!(context["tileset"]["item"], "meadow");
    assert_eq!(context["tileset"]["tiles"], json!(["grass", "flower"]));
    assert!(context["file_schema"]["properties"]["grid"].is_object());
    let words = unit.service.layout_words(&level_item(), "tilemap");
    assert!(
        words.starts_with(" It holds to its contract, exactly: {"),
        "{words}"
    );
    // A map that links no set says so; a part with no contract says nothing.
    let alone = unit
        .service
        .part_context(&item("level/alone"), "tilemap")
        .unwrap();
    assert!(alone["tileset"].is_null());
    assert_eq!(unit.service.layout_words(&level_item(), "nothing"), "");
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
    let rig = rig();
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
    let mut other = planned(REAL);
    other.item = "meadow".to_owned();
    let routed = unit.service.real_data(plan(vec![planned(STUB), other]));
    assert_eq!(routed.items[0].text, None);
    assert_eq!(routed.items[1].text.as_ref().unwrap().content, REAL);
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
        piece.what.contains("as its contract and spec say"),
        "{}",
        piece.what
    );
    assert!(piece.what.contains("expected"), "{}", piece.what);
}

#[test]
fn a_stub_no_agent_makes_is_left_for_the_slice_s_code() {
    let rig = rig();
    let mut saved = crate::tests::routing::mine("composer", Vec::new(), false);
    saved.produces = vec![KindRef {
        kind: kind("level"),
        slot: Some("music".to_owned()),
    }];
    rig.store.inner.save_specialist(&saved).unwrap();
    let unit = rig.unit();
    let routed = unit.service.real_data(plan(vec![planned(STUB)]));
    assert_eq!(routed.items[0].text, None);
    assert!(routed.media.is_empty());
    // So the coder is told where it goes.
    assert!(
        unit.service.laid_out_parts(&routed)[0]
            .starts_with("- level/pond-hop's tilemap: levels/pond-hop-tilemap.json"),
        "{:?}",
        unit.service.laid_out_parts(&routed)
    );
    // A plan kept from before the check saves no stub.
    let mut music = planned(STUB);
    music.text.as_mut().unwrap().slot = "music".to_owned();
    let mut odd = planned(STUB);
    odd.item = "Not An Id".to_owned();
    let kept = unit
        .service
        .without_stubs(&[planned(STUB), planned(REAL), music, odd]);
    assert_eq!(kept[0].text, None);
    assert!(kept[1].text.is_some());
    assert!(kept[2].text.is_some(), "no JSON part, nothing to check");
    assert!(kept[3].text.is_some(), "no item, nothing to check");
    // Without the kinds, a plan stays as it was.
    unit.rig.store.fail.set("load_kinds");
    let as_it_was = unit.service.real_data(plan(vec![planned(STUB)]));
    assert!(as_it_was.items[0].text.is_some());
    assert!(!unit.service.data_slot("level", "tilemap"));
    assert!(unit.service.layout_gaps().is_empty());
    assert!(
        unit.service
            .part_context(&level_item(), "tilemap")
            .is_none()
    );
}

#[test]
fn save_item_refuses_a_part_that_breaks_its_contract() {
    let rig = rig();
    let unit = rig.unit();
    let refused = unit.service.save_item(&planned(STUB)).unwrap_err();
    assert!(
        refused.starts_with("level/pond-hop's tilemap breaks its contract"),
        "{refused}"
    );
    assert!(refused.contains("expected"), "{refused}");
    assert!(unit.service.data_slot("level", "tilemap"));
    assert!(!unit.service.data_slot("level", "music"));
}

/// The level pond-hop, its tile map `content`, saved in `unit`'s project,
/// with its music, and a values file that is gone.
fn saved(unit: &Unit, content: &str) -> ItemRecord {
    let root = &unit.service.project.root;
    std::fs::create_dir_all(root.join("levels")).unwrap();
    std::fs::write(root.join("levels/pond-hop-tilemap.json"), content).unwrap();
    let mut record = level_item();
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
        "values",
        "levels/gone.json",
        "application/json",
        b"{}",
    ));
    unit.service.store.save_item(&record).unwrap();
    record
}

#[test]
fn the_gap_review_and_the_setup_s_summary_say_a_part_that_breaks_its_contract() {
    let rig = rig();
    let unit = rig.unit();
    let record = saved(&unit, STUB);
    let problems = unit.service.part_problems(&catalog(), &record);
    // The map, and the byte that stands in for its music: every part is
    // measured and held to its contract, a values file that is gone passed
    // over.
    assert_eq!(problems.len(), 2, "{problems:?}");
    assert!(
        problems[0].starts_with("level/pond-hop's tilemap at"),
        "{problems:?}"
    );
    assert!(
        problems[1].contains("music at the whole: expected a file audio@1 takes"),
        "{problems:?}"
    );
    let subjects = unit.service.subjects(None);
    assert_eq!(subjects.stubs, problems);
    let mut unsaved = planned(STUB);
    unsaved.item = "ghost".to_owned();
    let slice = serde_json::to_value(plan(vec![planned(STUB), unsaved])).unwrap();
    unit.service.begin_record(CreationRecord {
        slice: Some(slice),
        ..CreationRecord::default()
    });
    let made = unit.service.setup_made();
    assert!(
        made.iter()
            .any(|line| line.starts_with("Data parts held: level/pond-hop's tilemap at")),
        "{made:?}"
    );
    // Once it is laid out, it is said with its cells.
    saved(&unit, REAL);
    let made = unit.service.setup_made();
    assert!(
        made.contains(&"Data parts: level/pond-hop tilemap (3x2 cells, 1 placed)".to_owned()),
        "{made:?}"
    );
    let stubs = unit.service.subjects(None).stubs;
    assert!(
        !stubs.iter().any(|stub| stub.contains("tilemap")),
        "{stubs:?}"
    );
    // Without the kinds, nothing is said.
    unit.rig.store.fail.set("load_kinds");
    let made = unit.service.setup_made();
    assert!(
        !made.iter().any(|line| line.starts_with("Data")),
        "{made:?}"
    );
}

#[test]
fn the_pass_over_the_parts_takes_one_slot_and_a_sheet_it_cannot_measure() {
    let rig = rig();
    let unit = rig.unit();
    let record = saved(&unit, STUB);
    let root = unit.service.project.root.clone();
    // Only the music: the map's problems are left out.
    let music = problems_of(&root, &catalog(), &record, Some("music"), &|_| None);
    assert_eq!(music.len(), 1, "{music:?}");
    assert!(music[0].starts_with("level/pond-hop's music"), "{music:?}");
    // A sprite's index is placed in the sheet it names: a sheet whose file
    // is gone, or that isn't a picture, gives the index no size, and the
    // index is checked without it.
    for kind in crate::tests::animation::animated_kinds() {
        unit.rig.store.inner.save_kind(&kind).unwrap();
    }
    let catalog = KindCatalog::with_project(crate::tests::animation::animated_kinds()).0;
    let index = json!({"frame_size": "4x4", "fps": 8, "sheet": "sprite.png", "states": [
        {"name": "idle", "frames": [{"x": 0, "y": 0}, {"x": 4, "y": 0}]},
        {"name": "walk", "frames": [{"x": 0, "y": 4}, {"x": 4, "y": 4}, {"x": 8, "y": 4}]}
    ]});
    let bytes = index.to_string().into_bytes();
    std::fs::create_dir_all(root.join("art/heroes/knight")).unwrap();
    std::fs::write(root.join("art/heroes/knight/sprite.json"), &bytes).unwrap();
    let mut knight = item("hero/knight");
    knight.parts = vec![
        part(
            "sprite",
            "art/heroes/knight/sprite.json",
            "application/json",
            &bytes,
        ),
        part(
            "sprite",
            "art/heroes/knight/sprite.png",
            "image/png",
            b"\x89PNG",
        ),
    ];
    let gone = problems_of(&root, &catalog, &knight, None, &|_| None);
    assert_eq!(gone, Vec::<String>::new());
    std::fs::write(root.join("art/heroes/knight/sprite.png"), b"not a picture").unwrap();
    let junk = problems_of(&root, &catalog, &knight, None, &|_| None);
    assert_eq!(junk.len(), 1, "{junk:?}");
    assert!(junk[0].contains("isn't a picture"), "{junk:?}");
}

/// A deck keeping a set of three 8x8 pictures (cover, back, spine) and a
/// logo of one.
const DECK: &str = r#"
id = "deck"
name = "Deck"
[[parts]]
name = "cards"
accepts = ["image/*"]
many = true
contract = "image@1"
spec = { width = 8, height = 8, pieces = [{ name = "cover" }, { name = "back" }, { name = "spine" }] }
[[parts]]
name = "logo"
accepts = ["image/*"]
contract = "image@1"
spec = { width = 8, height = 8 }
"#;

/// The deck `spring` with a picture on disk at `root` for each of `files`,
/// each a part of its cards.
fn spring(root: &Path, files: &[&str]) -> ItemRecord {
    let mut spring = item("deck/spring");
    let bytes = crate::tests::wrong_files::png_of(8, 8);
    std::fs::create_dir_all(root.join("art")).unwrap();
    for file in files {
        std::fs::write(root.join(file), &bytes).unwrap();
        spring.parts.push(part("cards", file, "image/png", &bytes));
    }
    spring
}

#[test]
fn the_pass_flags_a_set_missing_a_piece_or_holding_an_extra_one() {
    let root = tempfile::tempdir().unwrap();
    let catalog = KindCatalog::with_project(vec![toml::from_str(DECK).unwrap()]).0;
    let whole = [
        "art/spring-cover.png",
        "art/spring-back.png",
        "art/spring-spine.png",
    ];
    let full = spring(root.path(), &whole);
    assert_eq!(
        problems_of(root.path(), &catalog, &full, None, &|_| None),
        Vec::<String>::new()
    );
    // Two of three: the third is said at its place in the spec.
    let two = spring(root.path(), &whole[..2]);
    let lines = problems_of(root.path(), &catalog, &two, None, &|_| None);
    assert_eq!(lines.len(), 1, "{lines:?}");
    assert!(
        lines[0].starts_with("deck/spring's cards at /pieces/2: expected a picture of the piece"),
        "{lines:?}"
    );
    // A picture of no piece is extra.
    let mut files = whole.to_vec();
    files.push("art/spring-title.png");
    let extra = spring(root.path(), &files);
    let lines = problems_of(root.path(), &catalog, &extra, None, &|_| None);
    assert_eq!(lines.len(), 1, "{lines:?}");
    assert!(lines[0].contains("at /pieces/3"), "{lines:?}");
    assert!(
        lines[0].contains("another picture of \"title\""),
        "{lines:?}"
    );
    // Another slot's pass leaves the set alone.
    let logo = problems_of(root.path(), &catalog, &two, Some("logo"), &|_| None);
    assert_eq!(logo, Vec::<String>::new());
    let cards = problems_of(root.path(), &catalog, &two, Some("cards"), &|_| None);
    assert_eq!(cards.len(), 1, "{cards:?}");
    // A spec the set can't be read by is said by each file, and not again
    // for the set.
    let mut odd = spring(root.path(), &whole[..2]);
    odd.fields
        .insert("pieces".to_owned(), json!([{"name": "A b"}]));
    let lines = problems_of(root.path(), &catalog, &odd, None, &|_| None);
    assert_eq!(lines.len(), 2, "{lines:?}");
    assert!(lines[0].contains("/pieces"), "{lines:?}");
}
