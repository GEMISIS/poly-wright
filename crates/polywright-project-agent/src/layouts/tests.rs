use serde_json::json;

use polywright_core::ItemId;
use polywright_core::kind::KindId;

use super::*;

/// Live run 8's tile set: seven tiles, named in order.
fn pond_tiles() -> TileSetOf {
    let names = [
        "grass-top",
        "dirt-fill",
        "stone-block",
        "water-surface",
        "water-fill",
        "lily-pad",
        "sandy-shore",
    ];
    TileSetOf {
        key: "tile-set/pondside-tiles".to_string(),
        names: names.map(str::to_string).to_vec(),
        files: (1..=7)
            .map(|n| format!("art/tiles/pondside-tiles-tiles-{n}.png"))
            .collect(),
    }
}

/// Live run 8's level map, cut down: its legend, 40 cells wide.
fn run_8_map() -> Value {
    let row: Vec<u8> = vec![1; 40];
    json!({
        "tile_size": 16,
        "width": 40,
        "height": 2,
        "legend": {
            "0": "empty",
            "1": "grass (solid)",
            "2": "dirt (solid)",
            "4": "stone (solid)",
            "6": "water (non-solid)"
        },
        "tiles": [row.clone(), row]
    })
}

/// A level's fields as live run 8 planned them.
fn run_8_level() -> Map<String, Value> {
    let fields = json!({
        "description": "Frog starts col 1; platforms cols 3-4, 7-8, 11-12; water gap cols 6-7; \
            beetle cols 9-13; goal col 15.",
        "fly_count": 3,
        "level_number": 1
    });
    fields.as_object().unwrap().clone()
}

#[test]
fn a_legend_that_names_tiles_its_tile_set_hasnt_is_a_gap() {
    let gaps = legend_gaps(&run_8_map(), "level/one's map", &pond_tiles());
    assert_eq!(gaps.len(), 1, "{gaps:?}");
    let gap = &gaps[0];
    for said in [
        "level/one's map's legend names tiles tile-set/pondside-tiles hasn't",
        "\"grass (solid)\", \"dirt (solid)\", \"stone (solid)\", \"water (non-solid)\"",
        "Its tiles are grass-top, dirt-fill, stone-block",
        "a tile with no picture",
    ] {
        assert!(gap.contains(said), "{said}: {gap}");
    }
    // Named as the set names them, or by place, with empty cells: no gap.
    let good = json!({
        "legend": {"0": "empty", "1": "grass-top", "2": 3, "3": null, "4": "", "5": [1]},
        "tiles": [[0, 1, 2]]
    });
    assert!(legend_gaps(&good, "m", &pond_tiles()).is_empty());
    // A layout with no legend has nothing to check.
    assert!(legend_gaps(&json!({"tiles": [[1]]}), "m", &pond_tiles()).is_empty());
}

#[test]
fn a_legend_place_past_the_sets_last_tile_or_more_names_than_pictures_is_a_gap() {
    let past = json!({"tile_legend": {"1": 7, "2": 9, "3": -1}});
    let gaps = legend_gaps(&past, "level/one's map", &pond_tiles());
    assert_eq!(
        gaps,
        [
            "level/one's map's legend names tile 7, 9 by its place, but \
          tile-set/pondside-tiles has 7 tiles, 0 to 6."
        ]
    );
    // A set that names none takes the legend's names in order: one more
    // name than it has pictures has no picture.
    let unnamed = TileSetOf {
        names: Vec::new(),
        ..pond_tiles()
    };
    let names: Map<String, Value> = (1..=8)
        .map(|n| (n.to_string(), json!(format!("tile {n}"))))
        .chain([("9".to_string(), json!("tile 1"))])
        .collect();
    let gaps = legend_gaps(&json!({"legend": names}), "m", &unnamed);
    assert_eq!(
        gaps,
        [
            "m's legend names 8 tiles, but tile-set/pondside-tiles has 7 pictures: the level \
          editor shows the rest with no picture."
        ]
    );
    let seven: Map<String, Value> = (1..=7)
        .map(|n| (n.to_string(), json!(format!("tile {n}"))))
        .collect();
    assert!(legend_gaps(&json!({"legend": seven}), "m", &unnamed).is_empty());
}

#[test]
fn a_layout_wider_than_its_level_places_things_is_a_gap() {
    let planned = planned_size(&run_8_level());
    assert_eq!(
        planned.width,
        Some(Want {
            least: 15,
            most: 16,
            why: "its description places things up to column 15".to_string()
        })
    );
    assert_eq!(planned.height, None);
    assert_eq!(
        size_gaps(&run_8_map(), "level/one's map", &planned),
        [
            "level/one's map is 40 cells wide, but it is planned 16 wide: its description places \
          things up to column 15."
        ]
    );
    // Counted from 0 or from 1, the level fits.
    for width in [15, 16] {
        let rows = vec![vec![0; width]; 3];
        assert!(size_gaps(&json!({"tiles": rows}), "m", &planned).is_empty());
    }
    // A size field says it exactly, and outweighs the description.
    let mut fields = run_8_level();
    fields.insert("columns".to_string(), json!(20));
    fields.insert("rows".to_string(), json!(10));
    fields.insert("description".to_string(), json!("rows 2 to 4 and row 30"));
    let planned = planned_size(&fields);
    assert_eq!(
        size_gaps(&json!({"rows": ["ab", "c"]}), "m", &planned),
        [
            "m is 2 cells wide, but it is planned 20 wide: its columns field says 20.",
            "m is 2 cells high, but it is planned 10 high: its rows field says 10."
        ]
    );
    // What says nothing of its size, or isn't a grid, has no gap.
    assert!(size_gaps(&json!({"tiles": [[1]]}), "m", &PlannedSize::default()).is_empty());
    assert!(size_gaps(&json!({"tiles": [1, 2]}), "m", &planned).is_empty());
    assert!(size_gaps(&json!({}), "m", &planned).is_empty());
    assert!(size_gaps(&json!({"tiles": []}), "m", &planned).is_empty());
    // A width without a height is read from the rows.
    assert_eq!(
        layout_size(&json!({"width": 9, "tiles": [[1, 2]]})),
        Some((2, 1))
    );
    let unread = [
        json!({"width": "9", "height": 3, "tiles": [[1]]}),
        json!({"width": 9, "height": "3", "tiles": [[1]]}),
    ];
    for doc in unread {
        assert_eq!(layout_size(&doc), Some((1, 1)), "{doc}");
    }
}

#[test]
fn a_description_places_things_by_its_furthest_column_or_row() {
    assert_eq!(furthest("Goal at COLUMN 3 to 12.", &COLUMN_WORDS), Some(12));
    assert_eq!(furthest("cols 3-4 and 9 - 2", &COLUMN_WORDS), Some(9));
    assert_eq!(furthest("col x; row 4", &COLUMN_WORDS), None);
    assert_eq!(furthest("col x; row 4", &ROW_WORDS), Some(4));
    assert_eq!(furthest("", &ROW_WORDS), None);
    assert_eq!(planned_size(&Map::new()), PlannedSize::default());
    let zero = json!({"width": 0, "description": "col 0"});
    assert_eq!(
        planned_size(zero.as_object().unwrap()).width,
        Some(Want {
            least: 1,
            most: 1,
            why: "its description places things up to column 0".to_string()
        })
    );
}

#[test]
fn the_code_is_told_the_tile_set_s_names_in_order_and_the_planned_size() {
    let told = tiles_words(&pond_tiles());
    for said in [
        "drawn from tile-set/pondside-tiles",
        "each cell (or its legend) names its tile exactly as tile-set/pondside-tiles does, \
         or by its place from 0",
        "0 grass-top (art/tiles/pondside-tiles-tiles-1.png), 1 dirt-fill (",
        "6 sandy-shore (art/tiles/pondside-tiles-tiles-7.png).",
    ] {
        assert!(told.contains(said), "{said}: {told}");
    }
    let unnamed = TileSetOf {
        names: Vec::new(),
        files: vec!["a.png".to_string()],
        ..pond_tiles()
    };
    assert!(tiles_words(&unnamed).contains("which names no tiles"));
    // Live run 13: the brief said a legend gives an empty cell "empty", the
    // map its agent wrote had `null` cells and no legend, and its report
    // failed the task over it. Both the map's writer and the code that
    // reads it are told the one contract the level editor reads by.
    for told in [told.clone(), tiles_words(&unnamed)] {
        assert!(told.contains(panel_spec::tiles::EMPTY_CELL_WORDS), "{told}");
        assert!(!told.contains("an empty cell \"empty\""), "{told}");
    }
    assert!(tiles_words(&unnamed).contains("0 (a.png)."));
    let more_names = TileSetOf {
        names: vec!["a".to_string(), String::new()],
        files: Vec::new(),
        ..pond_tiles()
    };
    assert_eq!(more_names.words(), "0 a, 1 ()");
    assert_eq!(
        size_words(&planned_size(&run_8_level())),
        " It is 16 cells wide (its description places things up to column 15, counting from 0)."
    );
    let both = json!({"width": 20, "height": 12});
    assert_eq!(
        size_words(&planned_size(both.as_object().unwrap())),
        " It is 20 cells wide (its width field says 20) and 12 cells high (its height field \
         says 12)."
    );
    assert_eq!(size_words(&PlannedSize::default()), "");
}

#[test]
fn a_tile_set_is_an_item_that_names_its_tiles_or_holds_pictures() {
    let registry = leviath_core::mime::MimeRegistry::builtin();
    let mut set = ItemRecord::new(KindId::new("tile-set").unwrap(), ItemId("pond".to_string()));
    assert_eq!(TileSetOf::of(&set), None);
    let part = |slot: &str, path: &str, bytes: &[u8]| {
        polywright_core::item::PartRef::detect(
            slot,
            panel_spec::path::ProjectPath::new(path).unwrap(),
            bytes.to_vec(),
            &registry,
        )
    };
    let mut png = Vec::new();
    image::RgbaImage::new(2, 2)
        .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
        .unwrap();
    set.parts.push(part("values", "data/pond.json", b"{}"));
    set.parts.push(part("tiles", "art/a.png", &png));
    set.parts.push(part("tiles", "art/b.png", &png));
    set.parts.push(part("tiles", "art/c.json", b"{}"));
    set.parts.push(part("cover", "art/d.png", &png));
    set.fields
        .insert(TILE_NAMES.to_string(), json!([" grass ", 3]));
    assert_eq!(
        TileSetOf::of(&set),
        Some(TileSetOf {
            key: "tile-set/pond".to_string(),
            names: vec!["grass".to_string(), String::new()],
            files: vec!["art/a.png".to_string(), "art/b.png".to_string()],
        })
    );
}
