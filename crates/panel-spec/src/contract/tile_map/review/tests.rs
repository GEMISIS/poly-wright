use serde_json::{Map, Value, json};

use super::super::{Entity, MapSpec, TileMap, read};
use super::{Fill, Placed, review, rules, unused};
use crate::contract::{Contract, Need, Off, resolve};

/// The spec of a level `width` x `height`, with what `more` adds.
fn spec(width: u32, height: u32, more: Value) -> MapSpec {
    let mut given = json!({"width": width, "height": height, "tileset": "tileset"});
    for (name, value) in more.as_object().cloned().unwrap_or_default() {
        given[name] = value;
    }
    let given: Map<String, Value> = given.as_object().cloned().unwrap();
    let resolved = resolve(Contract::TileMap, &[&given], Need::Make).unwrap();
    MapSpec::of(&resolved).unwrap()
}

/// An empty map of `spec`'s size.
fn empty(spec: &MapSpec) -> TileMap {
    read(&spec.empty("forest"), spec, None).unwrap()
}

/// `map` with the cells of row `y` from `from` up to `to` holding `tile`.
fn row(mut map: TileMap, y: usize, (from, to): (usize, usize), tile: &str) -> TileMap {
    for cell in &mut map.grid[y][from..to] {
        *cell = Some(tile.to_owned());
    }
    map
}

/// `map` with a `kind` placed at `x`, `y`.
fn with(mut map: TileMap, kind: &str, x: u32, y: u32) -> TileMap {
    map.entities.push(Entity {
        kind: kind.to_owned(),
        x,
        y,
        props: Map::new(),
    });
    map
}

/// A side-view level's entities: what stands on the ground says so, and a
/// pickup may be anywhere.
fn side_view() -> Value {
    json!({"entities": [
        {"name": "start", "placed": "above_tile"},
        {"name": "enemy", "placed": "above_tile"},
        {"name": "star"},
    ]})
}

#[test]
fn a_spec_says_fill_and_where_an_entity_stands_and_one_that_says_neither_asks_nothing() {
    let said = spec(
        4,
        3,
        json!({"fill": "dense", "entities": [{"name": "door", "placed": "on_tile"}, "key"]}),
    );
    assert_eq!(said.fill, Some(Fill::Dense));
    assert_eq!(said.entities[0].placed, Some(Placed::OnTile));
    assert_eq!(said.entities[1].placed, None);
    // What it says goes back out as it came in, and what it doesn't say
    // isn't written.
    let out = serde_json::to_value(&said).unwrap();
    assert_eq!(out["fill"], "dense");
    assert_eq!(out["entities"][0]["placed"], "on_tile");
    assert_eq!(out["entities"][1].get("placed"), None);
    let bare = spec(4, 3, json!({}));
    assert_eq!(bare.fill, None);
    assert_eq!(serde_json::to_value(&bare).unwrap().get("fill"), None);
    // An empty map of a spec that asks nothing is found lacking nothing.
    assert_eq!(review(&empty(&bare), &bare), Vec::new());
    assert_eq!(rules(&bare), Vec::<String>::new());
    // A fill or a place the contract doesn't know is refused as a spec.
    let wrong = json!({"width": 4, "height": 3, "tileset": "t", "fill": "packed"});
    let wrong: Map<String, Value> = wrong.as_object().cloned().unwrap();
    assert!(resolve(Contract::TileMap, &[&wrong], Need::Make).is_err());
}

#[test]
fn the_schema_says_each_band_and_each_place() {
    let schema = Contract::TileMap.spec_schema();
    let fill = &schema["properties"]["fill"];
    assert_eq!(fill["enum"], json!(["sparse", "medium", "dense"]));
    assert_eq!(
        fill["description"],
        "How much of it holds a tile when an agent lays it out: sparse (2% to 15% of its \
         cells), medium (15% to 35% of its cells), dense (35% and over of its cells). Left \
         out, any amount is taken."
    );
    let placed = &schema["properties"]["entities"]["items"]["properties"]["placed"];
    assert_eq!(placed["enum"], json!(["above_tile", "on_tile"]));
    assert_eq!(
        placed["description"],
        "Where one stands when an agent lays the map out: above_tile (in an empty cell \
         directly above a cell that holds a tile, as on the ground of a map seen from the \
         side) or on_tile (in a cell that holds a tile, as on the floor of a map seen from \
         above). Left out, anywhere on the map."
    );
    assert!(Contract::TileMap.params().contains(&"fill"));
    assert_eq!(
        [Fill::Sparse, Fill::Medium, Fill::Dense].map(Fill::name),
        Fill::NAMES
    );
}

#[test]
fn a_map_emptier_or_fuller_than_its_fill_is_found_with_the_numbers() {
    // The live map's shape: 100x20, one row of floor and a few one-tile
    // platforms.
    let medium = spec(100, 20, json!({"fill": "medium"}));
    let floor = row(empty(&medium), 19, (0, 100), "ground");
    let thin = row(floor.clone(), 12, (10, 20), "platform");
    let found = review(&thin, &medium);
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(found[0].pointer, "/grid");
    assert_eq!(
        found[0].expected,
        "15% to 35% of its cells holding a tile (300 to 700 of 2000), as its fill, medium, says"
    );
    assert_eq!(found[0].actual, "110 of 2000 cells hold a tile (6%)");
    assert_eq!(found[0].off, Some(Off::Under));
    assert_eq!(found[0].params, ["fill"]);
    assert_eq!(found[0].fix, "lay out more of it: build on what is there");
    // The same map is what a sparse level is.
    let sparse = spec(100, 20, json!({"fill": "sparse"}));
    assert_eq!(review(&thin, &sparse), Vec::new());
    // Built up into the band, it holds; both ends of a band are inside it.
    let mut built = thin;
    for y in 16..19 {
        built = row(built, y, (0, 100), "ground");
    }
    assert_eq!(review(&built, &medium), Vec::new());
    let mut least = empty(&medium);
    for y in 0..3 {
        least = row(least, y, (0, 100), "ground");
    }
    assert_eq!(review(&least, &medium), Vec::new());
    let mut most = least.clone();
    for y in 3..7 {
        most = row(most, y, (0, 100), "ground");
    }
    assert_eq!(review(&most, &medium), Vec::new());
    // One cell more is over it, and a sparse map that full is over too.
    let over = row(most.clone(), 7, (0, 1), "ground");
    let found = review(&over, &medium);
    assert_eq!(found[0].actual, "701 of 2000 cells hold a tile (35%)");
    assert_eq!(found[0].off, Some(Off::Over));
    assert_eq!(
        found[0].fix,
        "open it up: clear cells until it is in the band"
    );
    let found = review(&most, &sparse);
    assert_eq!(
        found[0].expected,
        "2% to 15% of its cells holding a tile (40 to 300 of 2000), as its fill, sparse, says"
    );
    // A dense map has no most.
    let dense = spec(100, 20, json!({"fill": "dense"}));
    let found = review(&least, &dense);
    assert_eq!(
        found[0].expected,
        "35% and over of its cells holding a tile (700 to 2000 of 2000), as its fill, dense, says"
    );
}

#[test]
fn every_kind_of_entity_is_placed_and_stands_where_its_kind_says() {
    let level = spec(8, 4, side_view());
    let ground = row(empty(&level), 3, (0, 8), "ground");
    // Nothing placed: each kind is missing, once.
    let found = review(&ground, &level);
    let said: Vec<(&str, &str, &str)> = found
        .iter()
        .map(|e| (e.pointer.as_str(), e.expected.as_str(), e.actual.as_str()))
        .collect();
    assert_eq!(
        said,
        [
            ("/entities", "at least one start placed", "no start"),
            ("/entities", "at least one enemy placed", "no enemy"),
            ("/entities", "at least one star placed", "no star"),
        ]
    );
    assert_eq!(found[0].fix, "place a start at a cell of the map");
    assert_eq!(found[0].params, ["entities"]);
    // Standing on the ground, with a star in the air: nothing is found.
    let good = with(ground.clone(), "start", 1, 2);
    let good = with(good, "enemy", 5, 2);
    let good = with(good, "star", 3, 0);
    assert_eq!(review(&good, &level), Vec::new());
    // Buried in the ground, floating over nothing, and in the bottom row.
    let bad = with(ground.clone(), "start", 1, 3);
    let bad = with(bad, "enemy", 5, 1);
    let bad = with(bad, "star", 3, 3);
    let holed = {
        let mut map = with(bad, "enemy", 7, 3);
        map.grid[3][7] = None;
        map
    };
    let found = review(&holed, &level);
    let said: Vec<(&str, &str)> = found
        .iter()
        .map(|e| (e.pointer.as_str(), e.actual.as_str()))
        .collect();
    assert_eq!(
        said,
        [
            (
                "/entities/0",
                "x 1, y 3 holds the tile \"ground\": it is buried"
            ),
            ("/entities/1", "the cell below x 5, y 1 is empty: it floats"),
            (
                "/entities/3",
                "x 7, y 3 is in the bottom row, with no cell below it"
            ),
        ]
    );
    assert_eq!(
        found[0].expected,
        "a start in an empty cell directly above a cell that holds a tile"
    );
    assert_eq!(
        found[0].fix,
        "move this start to such a cell, or change the tiles around it"
    );
    // Seen from above, a thing stands in a cell that holds a tile.
    let above = spec(
        8,
        4,
        json!({"entities": [{"name": "door", "placed": "on_tile"}]}),
    );
    let floor = row(empty(&above), 1, (0, 4), "floor");
    assert_eq!(
        review(&with(floor.clone(), "door", 2, 1), &above),
        Vec::new()
    );
    let found = review(&with(floor, "door", 6, 1), &above);
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].expected, "a door in a cell that holds a tile");
    assert_eq!(found[0].actual, "x 6, y 1 is an empty cell");
    // An entity of no kind the spec names is the contract's to refuse.
    assert_eq!(review(&with(empty(&above), "ghost", 0, 0), &above).len(), 1);
}

#[test]
fn whoever_lays_a_map_out_is_told_the_same_rules_first() {
    let mut given = side_view();
    given["fill"] = json!("medium");
    given["entities"]
        .as_array_mut()
        .unwrap()
        .push(json!({"name": "door", "placed": "on_tile"}));
    assert_eq!(
        rules(&spec(96, 15, given)),
        [
            "Lay it out with 15% to 35% of its cells holding a tile (216 to 504 of 1440), as \
             its fill, medium, says.",
            "Place each kind of entity at least once: start, enemy, star, door.",
            "Place every start, enemy in an empty cell directly above a cell that holds a tile.",
            "Place every door in a cell that holds a tile.",
        ]
    );
}

#[test]
fn the_tiles_of_the_set_a_map_never_uses_are_listed() {
    let level = spec(4, 2, json!({}));
    let map = row(empty(&level), 1, (0, 4), "ground");
    let tiles = ["ground", "platform", "leaf"].map(str::to_owned);
    assert_eq!(unused(&map, &tiles), ["platform", "leaf"]);
    assert_eq!(unused(&map, &tiles[..1]), Vec::<String>::new());
}
