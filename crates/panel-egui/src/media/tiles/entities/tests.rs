use serde_json::json;

use super::*;

/// Live run 10's Pond's Edge layout, its tiles cut short.
fn ponds_edge() -> Value {
    json!({
        "meta": {"tile_size": 16, "width": 20, "height": 10, "legend": {"-1": {"name": "empty"}}},
        "tileset": "tileset/pondside-tiles",
        "enemies": ["character/pond-beetle"],
        "beetle_sprite": {"character": "character/pond-beetle", "fps": 8},
        "tiles": [[-1, -1], [-1, -1]],
        "player_spawn": {"x": 40, "y": 104},
        "player": [40, 104],
        "goal": {"x": 304, "y": 104, "tile_x": 19, "tile_y": 6, "name": "exit"},
        "beetles": [{"x": 168, "y": 64, "patrol_tiles": [7, 14], "patrol_row": 5}],
        "flies": [{"x": 72, "y": 88}, {"x": 136, "y": 40}, {"x": 900, "y": 40}],
        "flies_count": 5
    })
}

#[test]
fn a_levels_flies_beetles_spawn_and_goal_stand_on_their_cells() {
    let found = entities_of(&ponds_edge(), "/tiles", [10, 20]);
    let placed: Vec<(&str, [usize; 2])> = found
        .iter()
        .map(|entity| (entity.label.as_str(), entity.cell))
        .collect();
    assert_eq!(
        placed,
        [
            ("Beetles 1", [4, 10]),
            ("Flies 1", [5, 4]),
            ("Flies 2", [2, 8]),
            // The third fly is off the map.
            ("Goal", [6, 19]),
            // A bare pair past the map in cells is in pixels.
            ("Player", [6, 2]),
            ("Player spawn", [6, 2]),
        ]
    );
    assert_eq!(
        summary(&found),
        "Beetles 1, Flies 2, Goal 1, Player 1, Player spawn 1"
    );
}

#[test]
fn positions_are_cells_with_no_tile_size_and_cells_by_col_and_row() {
    let doc = json!({
        "cells": [[0]],
        "legend": {"0": "grass"},
        "tile_order": ["grass"],
        "keys": [{"col": 3, "row": 1}, {"x": 2.5, "y": 4}, {"x": -1, "y": 0}, "door",
                 {"x": 1, "y": "high"}, {"y": 2}, {"x": "left", "y": 2}],
        "start": {"x": 1, "y": 1}
    });
    let found = entities_of(&doc, "/cells", [10, 10]);
    let cells: Vec<[usize; 2]> = found.iter().map(|entity| entity.cell).collect();
    assert_eq!(cells, [[1, 3], [4, 2], [1, 1]]);
    assert!(entities_of(&json!([[0]]), "", [1, 1]).is_empty());
    assert_eq!(summary(&[]), "");
}

/// Live run 11's Pondside Hop layout: its things placed as bare `[x, y]`
/// cells, its rows cut to the two the test needs.
fn pondside_hop() -> Value {
    json!({
        "beetle_patrol_tiles": [12, 19],
        "beetle_start": [15, 9],
        "flies": [[1, 8], [5, 6]],
        "goal": [19, 9],
        "height": 12,
        "hero_start": [1, 9],
        "rows": [["empty"], ["dirt"]],
        "tile_size": 16,
        "width": 20
    })
}

#[test]
fn run_11s_bare_cells_are_markers_too() {
    let found = entities_of(&pondside_hop(), "/rows", [12, 20]);
    let placed: Vec<(&str, [usize; 2])> = found
        .iter()
        .map(|entity| (entity.label.as_str(), entity.cell))
        .collect();
    assert_eq!(
        placed,
        [
            ("Beetle start", [9, 15]),
            ("Flies 1", [8, 1]),
            ("Flies 2", [6, 5]),
            ("Goal", [9, 19]),
            ("Hero start", [9, 1]),
        ]
    );
    assert_eq!(found[1].placed.pointer, "/flies/0");
}
