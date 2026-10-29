//! Tests for things placed on a tile map.

use serde_json::json;

use super::*;

/// Live run 11's Pondside Hop layout, its rows cut to two of twelve.
fn pondside() -> Value {
    json!({
        "beetle_patrol_tiles": [12, 19],
        "beetle_start": [15, 9],
        "flies": [[1, 8], [5, 6], [9, 4], [14, 6], [17, 8]],
        "goal": [19, 9],
        "height": 12,
        "hero_start": [1, 9],
        "rows": [["empty", "empty"], ["dirt", "dirt"]],
        "tile_size": 16,
        "width": 20
    })
}

fn cells(found: &[Placed]) -> Vec<(&str, [usize; 2])> {
    found
        .iter()
        .map(|one| (one.pointer.as_str(), one.cell))
        .collect()
}

#[test]
fn bare_pairs_are_cells_as_x_then_y() {
    let found = placed_in(&pondside(), "/rows", [12, 20]);
    assert_eq!(
        cells(&found),
        [
            // The patrol's [12, 19] is a range of columns: as a cell its
            // y is off the map, and it is no position in pixels either.
            ("/beetle_start", [9, 15]),
            ("/flies/0", [8, 1]),
            ("/flies/1", [6, 5]),
            ("/flies/2", [4, 9]),
            ("/flies/3", [6, 14]),
            ("/flies/4", [8, 17]),
            ("/goal", [9, 19]),
            ("/hero_start", [9, 1]),
        ]
    );
    assert_eq!(found[1].member, "flies");
    assert_eq!(found[1].index, Some(0));
    assert_eq!(found[0].index, None);
    assert!(found.iter().all(|one| one.side == 1.0));
}

#[test]
fn sizes_colours_and_grids_are_no_places() {
    let doc = json!({
        "size": [20, 12],
        "map_size": [3, 4],
        "dimensions": [2, 2],
        "origin": [0, 0],
        "span": [12, 20],
        "same": [20, 12],
        "tint": [255, 128, 0],
        "palette": [[255, 0, 0], [0, 255, 0]],
        "cells": [[1, 2], [3, 4]],
        "names": ["a", "b"],
        "count": 5,
        "flag": true,
        "meta": {"start": [1, 1]},
        "legend": [{"id": "grass", "x": 1, "y": 1}],
        "mixed": [[1, 1], "two", [2.5, "x"], [-1, 2]],
    });
    let found = placed_in(&doc, "/cells", [12, 20]);
    assert_eq!(cells(&found), [("/mixed/0", [1, 1])]);
    assert!(placed_in(&json!([[0]]), "", [1, 1]).is_empty());
}

#[test]
fn pairs_past_the_map_are_pixels_when_a_tile_size_says_so() {
    let doc = json!({
        "meta": {"tile_size": 16},
        "tiles": [[0]],
        // Pixels: one value is past every side of the map in cells.
        "flies": [[8, 8], [72, 88], [136, 40]],
        "player": [40, 104],
        // Past the map in pixels too: nowhere.
        "far": [900, 40],
        // In cells: every pair fits.
        "keys": [[3, 1], [19, 9]],
    });
    let found = placed_in(&doc, "/tiles", [10, 20]);
    assert_eq!(
        cells(&found),
        [
            ("/flies/0", [0, 0]),
            ("/flies/1", [5, 4]),
            ("/flies/2", [2, 8]),
            ("/keys/0", [1, 3]),
            ("/keys/1", [9, 19]),
            ("/player", [6, 2]),
        ]
    );
    assert_eq!(found[0].side, 16.0);
    assert_eq!(found[3].side, 1.0);
    // With no tile size, a pair past the map is nowhere.
    let bare = json!({"tiles": [[0]], "player": [40, 104]});
    assert!(placed_in(&bare, "/tiles", [10, 20]).is_empty());
}

#[test]
fn objects_name_their_cell_or_their_position() {
    let doc = json!({
        "tile_size": 16,
        "tiles": [[0]],
        "goal": {"x": 304, "y": 104, "tile_x": 19, "tile_y": 6},
        "spawn": {"x": 40, "y": 104},
        "door": {"col": 3, "row": 1},
        "beetles": [{"x": 168, "y": 64, "patrol_tiles": [7, 14]}, {"y": 2}, {"x": -16, "y": 0}],
        "sign": {"x": "left", "y": 2},
        "half": {"tile_x": 1, "x": 16, "y": 16},
        "odd": {"tile_x": 1, "tile_y": "top", "x": 32, "y": 16},
    });
    let found = placed_in(&doc, "/tiles", [10, 20]);
    assert_eq!(
        cells(&found),
        [
            ("/beetles/0", [4, 10]),
            ("/door", [1, 3]),
            ("/goal", [6, 19]),
            // A cell half named is no cell: its position is.
            ("/half", [1, 1]),
            ("/odd", [1, 2]),
            ("/spawn", [6, 2]),
        ]
    );
    // The goal's position is past the map in cells: pixels. The door has
    // only its cell, so no unit to its position.
    assert_eq!(found[2].side, 16.0);
    assert_eq!(found[1].side, 1.0);
}

#[test]
fn a_move_keeps_the_form_and_the_spot_within_the_cell() {
    let doc = json!({
        "tile_size": 16,
        "tiles": [[0]],
        "flies": [[72, 88]],
        "hero_start": [1, 9],
        "goal": {"x": 304.5, "y": 104, "tile_x": 19, "tile_y": 6, "name": "exit"},
        "door": {"col": 3, "row": 1},
    });
    let found = placed_in(&doc, "/tiles", [10, 20]);
    let at = |pointer: &str| found.iter().find(|one| one.pointer == pointer).unwrap();
    assert_eq!(moved(&doc, at("/flies/0"), [6, 5]), Some(json!([88, 104])));
    assert_eq!(moved(&doc, at("/hero_start"), [8, 2]), Some(json!([2, 8])));
    assert_eq!(
        moved(&doc, at("/goal"), [5, 17]),
        Some(json!({"x": 272.5, "y": 88, "tile_x": 17, "tile_y": 5, "name": "exit"}))
    );
    assert_eq!(
        moved(&doc, at("/door"), [0, 0]),
        Some(json!({"col": 0, "row": 0}))
    );
    // What is not a number stays as it is.
    let named = json!({"tiles": [[0]], "sign": {"col": 1, "row": 1, "x": "left"}});
    let sign = &placed_in(&named, "/tiles", [10, 20])[0];
    assert_eq!(
        moved(&named, sign, [2, 2]),
        Some(json!({"col": 2, "row": 2, "x": "left"}))
    );
    // Staying put, or a place no longer there, is no move.
    assert_eq!(moved(&doc, at("/door"), [1, 3]), None);
    let mut gone = at("/door").clone();
    gone.pointer = "/nothing".to_owned();
    assert_eq!(moved(&doc, &gone, [0, 0]), None);
    assert_eq!(moved(&json!({"door": 5}), at("/door"), [0, 0]), None);
}

#[test]
fn clearing_takes_every_placed_thing_and_keeps_the_rest() {
    let mut doc = pondside();
    doc["enemies"] = json!([{"kind": "beetle"}]);
    doc["legend"] = json!([{"id": "empty"}, {"id": "dirt"}]);
    doc["meta"] = json!({"tile_size": 16, "spawn": [1, 1]});
    clear_placed(&mut doc, "/rows", [12, 20]);
    assert_eq!(
        doc,
        json!({
            "beetle_patrol_tiles": [12, 19],
            "enemies": [],
            "flies": [],
            "height": 12,
            "legend": [{"id": "empty"}, {"id": "dirt"}],
            "meta": {"tile_size": 16, "spawn": [1, 1]},
            "rows": [["empty", "empty"], ["dirt", "dirt"]],
            "tile_size": 16,
            "width": 20
        })
    );
    let mut list = json!([[0]]);
    clear_placed(&mut list, "", [1, 1]);
    assert_eq!(list, json!([[0]]));
}

#[test]
fn a_maps_size_is_its_rows_and_longest_row() {
    assert_eq!(size_of(&pondside(), "/rows"), [2, 2]);
    assert_eq!(size_of(&json!({"t": ["..#", "#"]}), "/t"), [2, 3]);
    assert_eq!(size_of(&json!({"t": [1, [2]]}), "/t"), [2, 1]);
    assert_eq!(size_of(&json!({}), "/t"), [0, 0]);
    assert_eq!(tile_size(&json!({"tile_size": 0})), None);
    assert_eq!(tile_size(&json!({"meta": {"tile_size": 8}})), Some(8.0));
}

/// Live run 12's Pond Bank Hop layout, its grid cut to two rows: objects
/// whose `x`/`y` are cells though the file says its tile size.
fn pond_bank() -> Value {
    json!({
        "tile_size": 16,
        "width": 48,
        "height": 14,
        "tile_legend": ["grass-top", "dirt"],
        "grid": [["empty"], ["dirt"]],
        "start": {"x": 1, "y": 9},
        "goal": {"x": 46, "y": 7},
        "enemies": [{"character_id": "character/beetle", "x": 19, "y": 9,
            "patrol_min_x": 17, "patrol_max_x": 21, "patrol_y": 9}],
        "flies": [{"x": 13, "y": 8, "detour": false}, {"x": 44, "y": 4, "detour": true}],
        "hop_envelope": {"max_horizontal_gap_tiles": 3},
    })
}

#[test]
fn objects_whose_positions_all_fit_as_cells_are_cells() {
    let doc = pond_bank();
    let found = placed_in(&doc, "/grid", [14, 48]);
    assert_eq!(
        cells(&found),
        [
            ("/enemies/0", [9, 19]),
            ("/flies/0", [8, 13]),
            ("/flies/1", [4, 44]),
            ("/goal", [7, 46]),
            ("/start", [9, 1]),
        ]
    );
    assert!(found.iter().all(|one| one.side == 1.0));
    // A drag writes cells back, not pixels.
    let start = found.iter().find(|one| one.pointer == "/start").unwrap();
    assert_eq!(moved(&doc, start, [10, 3]), Some(json!({"x": 3, "y": 10})));
    let beetle = &found[0];
    assert_eq!(
        moved(&doc, beetle, [9, 20]),
        Some(json!({"character_id": "character/beetle", "x": 20, "y": 9,
            "patrol_min_x": 17, "patrol_max_x": 21, "patrol_y": 9}))
    );
}

#[test]
fn objects_past_the_map_in_cells_are_pixels_member_by_member() {
    let doc = json!({
        "tile_size": 16,
        "tiles": [[0]],
        // Pixels: one fly is past the map in cells, so all of them are.
        "flies": [{"x": 8, "y": 8}, {"x": 136, "y": 40}],
        // Cells: every one fits.
        "keys": [{"x": 3, "y": 1}],
    });
    let found = placed_in(&doc, "/tiles", [10, 20]);
    assert_eq!(
        cells(&found),
        [
            ("/flies/0", [0, 0]),
            ("/flies/1", [2, 8]),
            ("/keys/0", [1, 3])
        ]
    );
    assert_eq!(found[0].side, 16.0);
    assert_eq!(found[2].side, 1.0);
    assert_eq!(
        moved(&doc, &found[0], [1, 1]),
        Some(json!({"x": 24, "y": 24}))
    );
    // With no tile size, positions past the map are nowhere.
    let bare = json!({"tiles": [[0]], "spawn": {"x": 40, "y": 104}});
    assert!(placed_in(&bare, "/tiles", [10, 20]).is_empty());
}

#[test]
fn a_named_unit_wins_over_the_guess() {
    let doc = json!({
        "tile_size": 16,
        "tiles": [[0]],
        // Named pixels, though they fit as cells.
        "coin": {"x_px": 8, "y_px": 8},
        "gem": {"pixel_x": 40, "pixel_y": 24},
        "bat": {"px": 72, "py": 88},
        // Named cells, though the file says its tile size.
        "door": {"cell_x": 3, "cell_y": 1},
    });
    let found = placed_in(&doc, "/tiles", [10, 20]);
    assert_eq!(
        cells(&found),
        [
            ("/bat", [5, 4]),
            ("/coin", [0, 0]),
            ("/door", [1, 3]),
            ("/gem", [1, 2]),
        ]
    );
    let at = |pointer: &str| found.iter().find(|one| one.pointer == pointer).unwrap();
    assert_eq!(
        moved(&doc, at("/coin"), [1, 2]),
        Some(json!({"x_px": 40, "y_px": 24}))
    );
    assert_eq!(
        moved(&doc, at("/bat"), [0, 0]),
        Some(json!({"px": 8, "py": 8}))
    );
    assert_eq!(
        moved(&doc, at("/door"), [2, 4]),
        Some(json!({"cell_x": 4, "cell_y": 2}))
    );
    // Named pixels with no tile size are nowhere.
    let bare = json!({"tiles": [[0]], "coin": {"x_px": 8, "y_px": 8}});
    assert!(placed_in(&bare, "/tiles", [10, 20]).is_empty());
}
