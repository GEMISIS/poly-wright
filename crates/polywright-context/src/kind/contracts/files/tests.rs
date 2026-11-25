use serde_json::json;

use super::*;
use crate::ids::ItemId;
use crate::item::ItemRef;
use crate::kind::{KindDef, KindId};

/// A tile set kind of 16 pixel tiles, a level kind whose 3x2 map draws
/// from it, and a note kind keeping data of a schema of its own.
fn catalog() -> KindCatalog {
    let kinds: Vec<KindDef> = [
        r#"
id = "tileset"
name = "Tile set"
[[parts]]
name = "tiles"
accepts = ["image/*"]
contract = "tile_sheet@1"
spec = { tile_size = 16 }
"#,
        r#"
id = "level"
name = "Level"
fields = { type = "object", properties = { speed = { type = "number" } } }
[[parts]]
name = "map"
accepts = ["application/json"]
contract = "tile_map@1"
spec = { width = 3, height = 2, tileset = "tileset" }
[[parts]]
name = "music"
accepts = ["audio/*"]
contract = "audio@1"
[[refs]]
name = "tileset"
kind = "tileset"
"#,
        r#"
id = "note"
name = "Note"
[[parts]]
name = "data"
accepts = ["application/json"]
contract = "data@1"
spec = { schema = { type = "object", required = ["beats"] } }
"#,
    ]
    .iter()
    .map(|text| toml::from_str(text).unwrap())
    .collect();
    let (catalog, problems) = KindCatalog::with_project(kinds);
    assert!(problems.is_empty(), "{problems:?}");
    catalog
}

fn record(key: &str) -> ItemRecord {
    let key = ItemKey::parse(key).unwrap();
    ItemRecord::new(key.kind, key.id)
}

/// The meadow set, naming grass and flower.
fn meadow() -> ItemRecord {
    let mut set = record("tileset/meadow");
    set.fields.insert(
        "tiles".to_owned(),
        json!([{"name": "grass", "shape": "fill"}, {"name": "flower", "shape": "subject"}]),
    );
    set
}

/// A level linked to the meadow set.
fn level() -> ItemRecord {
    let mut level = record("level/one");
    level.refs.push(ItemRef {
        name: "tileset".to_owned(),
        kind: KindId::new("tileset").unwrap(),
        id: ItemId("meadow".to_owned()),
    });
    level
}

fn found(key: &ItemKey) -> Option<ItemRecord> {
    (key.id.0 == "meadow").then(meadow)
}

const MAP: &str = r#"{"width":3,"height":2,"tileset":"meadow","grid":[[null,null,"flower"],["grass","grass","grass"]],"entities":[]}"#;

#[test]
fn a_map_is_read_by_its_spec_and_its_linked_sets_tiles() {
    let catalog = catalog();
    let checked = check_part(&catalog, &level(), "map", MAP.as_bytes(), &found);
    assert_eq!(checked, Some(Ok("3x2 cells, 0 placed".to_owned())));
    let lava = MAP.replace("flower", "lava");
    let errors = check_part(&catalog, &level(), "map", lava.as_bytes(), &found)
        .unwrap()
        .unwrap_err();
    assert_eq!(errors[0].pointer, "/grid/0/2");
    // With the set gone, or a lookup that links nothing, the cells' names
    // go unchecked.
    let alone = check_part(&catalog, &level(), "map", lava.as_bytes(), &|_| None);
    assert!(alone.unwrap().is_ok());
    let alone = check_part(&catalog, &level(), "map", lava.as_bytes(), &unlinked);
    assert!(alone.unwrap().is_ok());
    let (id, sheet) = tiles_of(
        &catalog,
        &level(),
        &catalog
            .part_spec("level", "map", &level().fields)
            .unwrap()
            .unwrap()
            .map()
            .unwrap(),
        &found,
    )
    .unwrap();
    assert_eq!((id.as_str(), sheet.size()), ("meadow", (32, 16)));
}

#[test]
fn a_values_file_and_a_data_part_hold_to_their_schemas() {
    let catalog = catalog();
    let level = level();
    let ok = check_part(&catalog, &level, "values", br#"{"speed": 2}"#, &found);
    assert_eq!(ok, Some(Ok("1 values".to_owned())));
    let wrong = check_part(&catalog, &level, "values", br#"{"speed": "x"}"#, &found);
    assert_eq!(wrong.unwrap().unwrap_err()[0].pointer, "/speed");
    let note = record("note/a");
    let ok = check_part(&catalog, &note, "data", br#"{"beats": []}"#, &found);
    assert_eq!(ok, Some(Ok("1 values".to_owned())));
    let wrong = check_part(&catalog, &note, "data", b"{}", &found);
    assert!(wrong.unwrap().unwrap_err()[0].expected.contains("beats"));
    let junk = check_part(&catalog, &note, "data", b"nope", &found);
    assert_eq!(junk.unwrap().unwrap_err()[0].expected, "JSON");
}

#[test]
fn only_a_json_part_is_checked_and_an_incomplete_spec_is_its_problems() {
    let catalog = catalog();
    assert_eq!(check_part(&catalog, &level(), "music", b"x", &found), None);
    assert_eq!(check_part(&catalog, &level(), "nope", b"x", &found), None);
    // A tile sheet's incomplete spec (no tiles) is no JSON part's problem.
    let bare = record("tileset/bare");
    assert_eq!(check_part(&catalog, &bare, "tiles", b"x", &found), None);
    // A map whose item gives a size its schema refuses is the spec's.
    let mut odd = level();
    odd.fields.insert("width".to_owned(), json!("wide"));
    let errors = check_part(&catalog, &odd, "map", MAP.as_bytes(), &found);
    assert_eq!(errors.unwrap().unwrap_err()[0].pointer, "/width");
}

#[test]
fn a_writer_is_told_the_contract_the_spec_and_the_tiles() {
    let catalog = catalog();
    let context = part_context(&catalog, &level(), "map", &found)
        .unwrap()
        .unwrap();
    assert_eq!(context["contract"], "tile_map@1");
    assert_eq!(
        context["tileset"],
        json!({"item": "meadow", "tiles": ["grass", "flower"]})
    );
    let unlinked = part_context(&catalog, &record("level/two"), "map", &found).unwrap();
    assert!(unlinked.unwrap()["tileset"].is_null());
    let sheet = part_context(&catalog, &meadow(), "tiles", &found)
        .unwrap()
        .unwrap();
    assert!(sheet.get("tileset").is_none());
    let bare = part_context(&catalog, &record("tileset/bare"), "tiles", &found).unwrap();
    assert_eq!(bare.unwrap_err()[0].pointer, "/tiles");
    assert!(part_context(&catalog, &level(), "nope", &found).is_none());
}

#[test]
fn a_linked_set_that_is_no_tile_sheet_names_no_tiles() {
    let catalog = catalog();
    let map = catalog
        .part_spec("level", "map", &level().fields)
        .unwrap()
        .unwrap()
        .map()
        .unwrap();
    // A linked item of a kind the catalog hasn't, of a kind with no tile
    // sheet, and of one whose spec isn't complete.
    let ghost = |key: &ItemKey| {
        let mut found = record(&format!("ghost/{}", key.id.0));
        found.kind = KindId::new("ghost").unwrap();
        Some(found)
    };
    assert!(tiles_of(&catalog, &level(), &map, &ghost).is_none());
    let note = |_: &ItemKey| Some(record("note/a"));
    assert!(tiles_of(&catalog, &level(), &map, &note).is_none());
    let bare = |_: &ItemKey| Some(record("tileset/bare"));
    assert!(tiles_of(&catalog, &level(), &map, &bare).is_none());
}

/// A mono 16-bit WAV of one second at 8 kHz, silent.
fn wav() -> Vec<u8> {
    let data = vec![0_u8; 16_000];
    let mut out = b"RIFF".to_vec();
    out.extend_from_slice(&(36 + data.len() as u32).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    out.extend_from_slice(&16_u32.to_le_bytes());
    out.extend_from_slice(&1_u16.to_le_bytes());
    out.extend_from_slice(&1_u16.to_le_bytes());
    out.extend_from_slice(&8000_u32.to_le_bytes());
    out.extend_from_slice(&16_000_u32.to_le_bytes());
    out.extend_from_slice(&2_u16.to_le_bytes());
    out.extend_from_slice(&16_u16.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&(data.len() as u32).to_le_bytes());
    out.extend(data);
    out
}

#[test]
fn any_part_s_file_is_measured_and_held_to_its_contract() {
    let catalog = catalog();
    let level = level();
    // No contract, nothing to hold to.
    let none = check_file(&catalog, &level, "nope", (b"x", "text/plain"), None, &found);
    assert_eq!(none, None);
    // A sound is measured; a byte that isn't one is the problem.
    let sound = check_file(
        &catalog,
        &level,
        "music",
        (&wav(), "audio/wav"),
        None,
        &found,
    );
    assert!(
        matches!(sound, Some(Ok(FileFacts::Audio { seconds, .. })) if seconds == 1.0),
        "{sound:?}"
    );
    let junk = check_file(
        &catalog,
        &level,
        "music",
        (b"x", "audio/mpeg"),
        None,
        &found,
    );
    let errors = junk.unwrap().unwrap_err();
    assert_eq!(errors[0].expected, "a file audio@1 takes, readable as one");
    assert!(errors[0].actual.contains("isn't a sound"), "{errors:?}");
    // A map's cells are held to its linked set, as the JSON check holds them.
    let lava = MAP.replace("flower", "lava");
    let file = (lava.as_bytes(), "application/json");
    let errors = check_file(&catalog, &level, "map", file, None, &found);
    assert_eq!(errors.unwrap().unwrap_err()[0].pointer, "/grid/0/2");
    let file = (MAP.as_bytes(), "application/json");
    let read = check_file(&catalog, &level, "map", file, None, &found);
    assert!(matches!(read, Some(Ok(FileFacts::Json(_)))), "{read:?}");
    // A spec that isn't complete is its problems.
    let mut odd = level.clone();
    odd.fields.insert("width".to_owned(), json!("wide"));
    let errors = check_file(&catalog, &odd, "map", file, None, &found);
    assert_eq!(errors.unwrap().unwrap_err()[0].pointer, "/width");
}

fn deck() -> KindCatalog {
    let kind: KindDef = toml::from_str(
        r#"
id = "deck"
name = "Deck"
[[parts]]
name = "cards"
accepts = ["image/*"]
many = true
contract = "image@1"
spec = { width = 8, height = 8, pieces = [{ name = "cover", look = "a red door" }, { name = "back" }, { name = "spine" }] }
[[parts]]
name = "logo"
accepts = ["image/*"]
contract = "image@1"
spec = { width = 8, height = 8 }
"#,
    )
    .unwrap();
    let (catalog, problems) = KindCatalog::with_project(vec![kind]);
    assert!(problems.is_empty(), "{problems:?}");
    catalog
}

/// The deck `spring` holding the pictures at `files`, in its cards part.
fn deck_of(files: &[&str]) -> ItemRecord {
    let mut deck = record("deck/spring");
    let registry = leviath_core::mime::MimeRegistry::builtin();
    for file in files {
        let path = panel_spec::path::ProjectPath::new(file).unwrap();
        let part = crate::item::PartRef::detect("cards", path, vec![1], &registry);
        deck.parts.push(part);
    }
    deck
}

#[test]
fn a_set_of_pictures_is_held_to_the_pieces_its_spec_names() {
    let catalog = deck();
    let all = [
        "art/spring-cover.png",
        "art/spring-back.png",
        "art/spring-spine.png",
    ];
    let whole = check_pieces(&catalog, &deck_of(&all), "cards", &[]);
    let names = ["cover", "back", "spine"].map(str::to_owned).to_vec();
    assert_eq!(whole, Some(Ok(FileFacts::Pieces(names))));
    // Two of three: the third is missing at its place in the spec.
    let two = check_pieces(&catalog, &deck_of(&all[..2]), "cards", &[]);
    let errors = two.unwrap().unwrap_err();
    assert_eq!(errors.len(), 1);
    assert_eq!(errors[0].pointer, "/pieces/2");
    assert!(errors[0].fix.contains("\"spine\""));
    // Files about to be kept count too.
    let more = check_pieces(&catalog, &deck_of(&all[..2]), "cards", &[all[2]]);
    assert!(more.unwrap().is_ok());
    // A file of no piece is extra.
    let extra = deck_of(&[all[0], all[1], all[2], "art/spring-title.png"]);
    let errors = check_pieces(&catalog, &extra, "cards", &[])
        .unwrap()
        .unwrap_err();
    assert_eq!(errors.len(), 1);
    assert_eq!(errors[0].pointer, "/pieces/3");
    // A part that keeps one picture, or none, is no set.
    assert_eq!(check_pieces(&catalog, &deck_of(&all), "logo", &[]), None);
    assert_eq!(check_pieces(&catalog, &deck_of(&all), "nothing", &[]), None);
}

#[test]
fn a_set_whose_item_gives_a_spec_it_cannot_read_is_that_problem() {
    let catalog = deck();
    let mut broken = deck_of(&[]);
    broken
        .fields
        .insert("pieces".to_owned(), json!([{"name": "A b"}]));
    let errors = check_pieces(&catalog, &broken, "cards", &[])
        .unwrap()
        .unwrap_err();
    assert!(errors[0].pointer.starts_with("/pieces"), "{errors:?}");
}

/// A tile set kind, a note kind, and a stage kind whose 4x3 map says how
/// full it is and where a start stands.
fn staged() -> KindCatalog {
    let kinds: Vec<KindDef> = [
        r#"
id = "tileset"
name = "Tile set"
[[parts]]
name = "tiles"
accepts = ["image/*"]
contract = "tile_sheet@1"
spec = { tile_size = 16 }
"#,
        r#"
id = "note"
name = "Note"
[[parts]]
name = "data"
accepts = ["application/json"]
contract = "data@1"
spec = { schema = { type = "object" } }
"#,
        r#"
id = "stage"
name = "Stage"
[[parts]]
name = "map"
accepts = ["application/json"]
contract = "tile_map@1"
[parts.spec]
width = 4
height = 3
tileset = "tileset"
fill = "medium"
entities = [{ name = "start", placed = "above_tile" }, { name = "coin" }]
[[refs]]
name = "tileset"
kind = "tileset"
"#,
    ]
    .iter()
    .map(|text| toml::from_str(text).unwrap())
    .collect();
    let (catalog, problems) = KindCatalog::with_project(kinds);
    assert!(problems.is_empty(), "{problems:?}");
    catalog
}

/// A stage linked to the meadow set.
fn stage() -> ItemRecord {
    let mut stage = level();
    stage.kind = KindId::new("stage").unwrap();
    stage
}

#[test]
fn a_map_an_agent_made_is_held_to_its_fill_and_its_entities_and_its_writer_is_told_first() {
    let catalog = staged();
    // The item sees the kind's fill as a field of its own, a choice.
    let fields = catalog.get("stage").unwrap().fields.clone().unwrap();
    let fill = &fields["properties"]["fill"];
    assert_eq!(fill["enum"], json!(["sparse", "medium", "dense"]));
    assert_eq!(fill["default"], "medium");
    let context = part_context(&catalog, &stage(), "map", &found)
        .unwrap()
        .unwrap();
    assert_eq!(
        context["rules"],
        json!([
            "Lay it out with 15% to 35% of its cells holding a tile (2 to 4 of 12), as its \
             fill, medium, says.",
            "Place each kind of entity at least once: start, coin.",
            "Place every start in an empty cell directly above a cell that holds a tile.",
        ])
    );
    // A map whose spec asks nothing more is told no rules.
    let plain = part_context(&self::catalog(), &level(), "map", &found).unwrap();
    assert_eq!(plain.unwrap().get("rules"), None);

    let thin = json!({"width": 4, "height": 3, "tileset": "meadow",
        "grid": [[null, null, null, null], [null, null, null, null], ["grass", null, null, null]],
        "entities": [{"kind": "start", "x": 2, "y": 1}]});
    let thin = FileFacts::Json(thin);
    let made = review_made(&catalog, &stage(), "map", &thin, &found);
    let said: Vec<(&str, &str)> = made
        .lacks
        .iter()
        .map(|e| (e.pointer.as_str(), e.actual.as_str()))
        .collect();
    assert_eq!(
        said,
        [
            ("/grid", "1 of 12 cells hold a tile (8%)"),
            ("/entities", "no coin"),
            ("/entities/0", "the cell below x 2, y 1 is empty: it floats"),
        ]
    );
    assert_eq!(
        made.notes,
        ["One tile of its tile set is not used: flower."]
    );
    // Laid out as asked, it lacks nothing.
    let good = json!({"width": 4, "height": 3, "tileset": "meadow",
        "grid": [[null, null, null, null], [null, null, null, "flower"], ["grass", "grass", "grass", null]],
        "entities": [{"kind": "start", "x": 0, "y": 1}, {"kind": "coin", "x": 3, "y": 0}]});
    let made = review_made(&catalog, &stage(), "map", &FileFacts::Json(good), &found);
    assert_eq!(made, Made::default());
    let empty = json!({"width": 4, "height": 3, "tileset": "meadow",
        "grid": [[null, null, null, null], [null, null, null, null], [null, null, null, null]],
        "entities": []});
    let made = review_made(&catalog, &stage(), "map", &FileFacts::Json(empty), &found);
    assert_eq!(
        made.notes,
        ["2 tiles of its tile set are not used: grass, flower."]
    );
    // With no set found, no tile is said unused.
    let alone = review_made(&catalog, &stage(), "map", &thin, &unlinked);
    assert_eq!((alone.lacks.len(), alone.notes.len()), (3, 0));
    // The item's own fill is the one it is held to.
    let mut sparse = stage();
    sparse.fields.insert("fill".to_owned(), json!("sparse"));
    let made = review_made(&catalog, &sparse, "map", &thin, &found);
    assert_eq!(made.lacks.len(), 2);
    // Nothing is asked of a part that is no map, of a file that is no
    // JSON or does not read as a map, or of a map whose spec asks nothing.
    let none = Made::default();
    let sound = FileFacts::Audio {
        seconds: 1.0,
        channels: 1,
        sample_rate: 44_100,
    };
    assert_eq!(review_made(&catalog, &stage(), "map", &sound, &found), none);
    let other = FileFacts::Json(json!({"beats": []}));
    assert_eq!(review_made(&catalog, &stage(), "map", &other, &found), none);
    let note = record("note/a");
    assert_eq!(review_made(&catalog, &note, "data", &other, &found), none);
    let map = FileFacts::Json(serde_json::from_str(MAP).unwrap());
    let plain = self::catalog();
    assert_eq!(review_made(&plain, &level(), "map", &map, &found), none);
}
