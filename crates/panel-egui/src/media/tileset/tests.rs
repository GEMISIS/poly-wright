use panel_spec::slice::SlicePart;
use serde_json::json;

use super::*;
use crate::tests::item;

fn sizes(item: &str, slot: &str) -> Option<[u32; 2]> {
    match (item, slot) {
        ("tileset/sheet", "tiles") => Some([48, 32]),
        ("tileset/strip", "art") => Some([64, 16]),
        ("tileset/one", "tiles") => Some([16, 16]),
        _ => None,
    }
}

fn set(id: &str, fields: Value, files: &[(&str, &str, &str)]) -> SliceItem {
    let mut set = item("tileset", id, fields);
    for (slot, path, mime) in files {
        set.parts.push(SlicePart::made(slot, path, mime));
    }
    set
}

#[test]
fn tile_sizes_are_numbers_or_width_by_height() {
    assert_eq!(tile_size(Some(&json!(16))), Some([16, 16]));
    assert_eq!(tile_size(Some(&json!("16x8"))), Some([16, 8]));
    assert_eq!(tile_size(Some(&json!(" 8 X 4 "))), Some([8, 4]));
    assert_eq!(tile_size(Some(&json!(0))), None);
    assert_eq!(tile_size(Some(&json!("16"))), None);
    assert_eq!(tile_size(Some(&json!("ax4"))), None);
    assert_eq!(tile_size(Some(&json!("4xb"))), None);
    assert_eq!(tile_size(Some(&json!("0x4"))), None);
    assert_eq!(tile_size(Some(&json!("4x0"))), None);
    // A width with no height is no size.
    let half = item("tileset", "half", json!({"tile_width": 16}));
    assert_eq!(item_tile_size(&half), None);
    assert_eq!(tile_size(Some(&json!([16, 16]))), None);
    assert_eq!(tile_size(None), None);
}

#[test]
fn an_atlas_is_cut_left_to_right_then_top_to_bottom() {
    let cells = atlas_cells([48, 32], [16, 16]);
    assert_eq!(cells.len(), 6);
    // Each half a texel inside its edges.
    assert_eq!(cells[0], [0.5 / 48.0, 0.5 / 32.0, 15.5 / 48.0, 15.5 / 32.0]);
    assert_eq!(
        cells[1],
        [16.5 / 48.0, 0.5 / 32.0, 31.5 / 48.0, 15.5 / 32.0]
    );
    assert_eq!(
        cells[3],
        [0.5 / 48.0, 16.5 / 32.0, 15.5 / 48.0, 31.5 / 32.0]
    );
    let tile = Tile {
        item: "tileset/a".into(),
        slot: "tiles".into(),
        cell: Some(cells[1]),
        name: None,
    };
    assert_eq!(tile.uv().min, egui::pos2(16.5 / 48.0, 0.5 / 32.0));
    let whole = Tile { cell: None, ..tile };
    assert_eq!(
        whole.uv(),
        egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0))
    );
    // One tile or less: not an atlas.
    assert!(atlas_cells([16, 16], [16, 16]).is_empty());
    assert!(atlas_cells([8, 8], [16, 16]).is_empty());
    assert!(atlas_cells([16, 16], [0, 0]).len() == 256);
}

#[test]
fn a_sets_tiles_are_its_files_or_its_atlas_cells() {
    // Separate files, named by the set.
    let separate = set(
        "pond",
        json!({"tile_names": ["grass", "", 3]}),
        &[
            ("tiles", "a.png", "image/png"),
            ("tiles", "b.png", "image/png"),
            ("tiles", "c.png", "image/png"),
        ],
    );
    // An atlas, its size from its fields.
    let sheet = set(
        "sheet",
        json!({"tile_width": 16, "tile_height": 16}),
        &[("tiles", "s.png", "image/png")],
    );
    // An atlas in its first picture slot, cut by the fallback size.
    let strip = set(
        "strip",
        json!({}),
        &[
            ("notes", "n.txt", "text/plain"),
            ("art", "s.png", "image/png"),
        ],
    );
    // A lone picture no bigger than a tile, and an item with none.
    let one = set(
        "one",
        json!({"tile_size": 16}),
        &[("tiles", "o.png", "image/png")],
    );
    let bare = item("tile", "grass", json!({}));
    let keys: Vec<String> = [
        "tileset/pond",
        "tileset/sheet",
        "tileset/strip",
        "tileset/one",
        "tile/grass",
        "tile/gone",
    ]
    .map(str::to_owned)
    .to_vec();
    let items = [&separate, &sheet, &strip, &one, &bare];
    let tiles = TileSet::of(&keys, &items, None, Some([16, 16]), &sizes);
    let places: Vec<(&str, &str, bool)> = tiles
        .tiles
        .iter()
        .map(|tile| (tile.item.as_str(), tile.slot.as_str(), tile.cell.is_some()))
        .collect();
    let mut want = vec![
        ("tileset/pond", "tiles", false),
        ("tileset/pond", "tiles#2", false),
        ("tileset/pond", "tiles#3", false),
    ];
    want.extend([("tileset/sheet", "tiles", true); 6]);
    want.extend([("tileset/strip", "art", true); 4]);
    want.extend([
        ("tileset/one", "tiles", false),
        ("tile/grass", "content", false),
        ("tile/gone", "content", false),
    ]);
    assert_eq!(places, want);
    assert_eq!(tiles.tiles[0].name.as_deref(), Some("grass"));
    assert_eq!(tiles.tiles[1].name, None);
    let names = tiles.names();
    assert_eq!(names[0], "grass");
    assert_eq!(names[1], "");
    // Asked for one slot, the slot; with no size known, a lone picture is
    // one tile.
    let tiles = TileSet::of(&keys[1..2], &items, Some("tiles"), None, &|_, _| None);
    assert_eq!(tiles.tiles.len(), 1);
    assert!(tiles.names().is_empty());
    let tiles = TileSet::of(&keys[5..], &items, Some("art"), None, &sizes);
    assert_eq!(tiles.tiles[0].slot, "art");
}

#[test]
fn empty_names_and_cell_values() {
    for empty in [json!(null), json!(""), json!(" Empty "), json!("air")] {
        assert!(is_empty_name(&empty), "{empty}");
    }
    assert!(!is_empty_name(&json!("grass")));
    assert!(!is_empty_name(&json!(0)));
    assert_eq!(value_text(&json!(3)), Some("3".into()));
    assert_eq!(value_text(&json!(1.5)), Some("1.5".into()));
    assert_eq!(value_text(&json!("G")), Some("G".into()));
    assert_eq!(value_text(&json!(null)), None);
    assert_eq!(value_text(&json!(true)), None);
    assert_eq!(typed("3", true), json!(3));
    assert_eq!(typed("3", false), json!("3"));
    assert_eq!(typed("G", true), json!("G"));
}

#[test]
fn a_legend_places_names_by_the_sets_order_else_its_own() {
    let given = json!({"10": "flower", "2": "dirt", "0": "empty", "1": "grass",
                       "x": 4, "n": -1, "b": true, "3": "dirt"});
    let given = given.as_object().unwrap();
    // Numbers in number order: grass, dirt, flower.
    let legend = Legend::of(Some(given), &[], &mut std::iter::empty(), false);
    assert!(legend.given);
    assert_eq!(legend.tile("1"), Some(0));
    assert_eq!(legend.tile("2"), Some(1));
    assert_eq!(legend.tile("3"), Some(1));
    assert_eq!(legend.tile("10"), Some(2));
    assert_eq!(legend.tile("x"), Some(4));
    assert_eq!(legend.tile("0"), None);
    assert_eq!(legend.tile("n"), None);
    assert_eq!(legend.tile("b"), None);
    assert!(legend.get("7").is_none());
    assert_eq!(legend.get("0").unwrap().name.as_deref(), Some("empty"));
    assert_eq!(legend.value_of(None), Some("0"));
    assert_eq!(legend.value_of(Some(1)), Some("2"));
    assert_eq!(legend.value_of(Some(9)), None);
    let tiles: Vec<(Option<usize>, &str)> = legend
        .tiles()
        .into_iter()
        .map(|(tile, mark)| (Some(tile), mark.value.as_str()))
        .collect();
    assert_eq!(
        tiles,
        [
            (Some(0), "1"),
            (Some(1), "2"),
            (Some(2), "10"),
            (Some(4), "x")
        ]
    );
    // The set's names place them.
    let order = ["flower".to_owned(), "grass".to_owned()];
    let legend = Legend::of(Some(given), &order, &mut std::iter::empty(), false);
    assert_eq!(legend.tile("10"), Some(0));
    assert_eq!(legend.tile("1"), Some(1));
    assert_eq!(legend.tile("2"), Some(2));
    // Characters: a legend's keys of more than one character are left
    // out, and every other character is a tile of its own, blanks empty.
    let given = json!({"#": "ground", "note": "not a mark"});
    let mut cells = ["#", ".", "X", " ", "X"].into_iter().map(str::to_owned);
    let legend = Legend::of(given.as_object(), &[], &mut cells, true);
    assert_eq!(legend.tile("#"), Some(0));
    assert_eq!(legend.tile("X"), Some(1));
    assert_eq!(legend.tile("."), None);
    assert!(legend.get(" ").is_some());
    assert!(legend.get("note").is_none());
    assert_eq!(Legend::default().value_of(None), None);
    assert!(!Legend::default().given);
}
