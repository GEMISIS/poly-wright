use panel_spec::contract::Linked;
use serde_json::json;

use super::*;
use crate::tests::contracts::{map_spec, pond_map};

fn map() -> TileMap {
    TileMap::read(&pond_map(), &map_spec(4, 3).spec, &Linked::default()).unwrap()
}

#[test]
fn a_maps_entities_stand_on_their_cells_by_kind() {
    let found = entities_of(&map());
    let placed: Vec<(&str, [usize; 2], String)> = found
        .iter()
        .map(|one| (one.label.as_str(), one.cell, one.pointer()))
        .collect();
    assert_eq!(
        placed,
        [
            ("start", [0, 0], "/entities/0".to_owned()),
            ("fly", [0, 2], "/entities/1".to_owned()),
            ("goal", [0, 3], "/entities/2".to_owned()),
        ]
    );
    assert_eq!(summary(&found), "Start 1, Fly 1, Goal 1");
    let mut two = map();
    two.entities.push(two.entities[1].clone());
    assert_eq!(summary(&entities_of(&two)), "Start 1, Fly 2, Goal 1");
}

#[test]
fn a_moved_entity_keeps_what_it_carries() {
    let found = entities_of(&map());
    assert_eq!(
        found[1].moved([2, 1]),
        Some(json!({"kind": "fly", "x": 1, "y": 2, "props": {"buzz": true}}))
    );
    assert_eq!(
        found[0].moved([0, 1]),
        Some(json!({"kind": "start", "x": 1, "y": 0}))
    );
    assert_eq!(found[0].moved([0, 0]), None);
}

/// The pond map as a part's grid, written back to `target`.
fn grid(target: Target) -> Grid<'static> {
    let map = map();
    Grid {
        item: None,
        target,
        entities: entities_of(&map),
        places: vec!["start".into(), "fly".into(), "goal".into()],
        cells: map.grid,
        sheet: None,
        note: None,
    }
}

fn part() -> Target {
    Target::Part {
        item: "level/one".into(),
        slot: "layout".into(),
    }
}

fn entities(value: serde_json::Value) -> Option<Mutation> {
    Some(Mutation::SetPartValue {
        item: "level/one".into(),
        slot: "layout".into(),
        path: ENTITIES.into(),
        value,
    })
}

#[test]
fn a_thing_is_placed_after_the_ones_there_are() {
    let map = grid(part());
    assert_eq!(
        map.place_entity("fly", [1, 3]),
        entities(json!([
            {"kind": "start", "x": 0, "y": 0},
            {"kind": "fly", "x": 2, "y": 0, "props": {"buzz": true}},
            {"kind": "goal", "x": 3, "y": 0},
            {"kind": "fly", "x": 3, "y": 1}
        ]))
    );
    // Another kind may share a cell; the same kind is there already.
    assert!(map.place_entity("goal", [0, 0]).is_some());
    assert_eq!(map.place_entity("start", [0, 0]), None);
    // A kind the spec doesn't name, and a cell off the map.
    assert_eq!(map.place_entity("boss", [1, 1]), None);
    assert_eq!(map.place_entity("fly", [1, 4]), None);
    assert_eq!(map.place_entity("fly", [3, 0]), None);
    // A grid that is no part has nowhere to keep it.
    assert_eq!(grid(Target::Nowhere).place_entity("fly", [1, 3]), None);
}

#[test]
fn what_stands_on_the_cells_is_taken_off_together() {
    let map = grid(part());
    assert_eq!(
        map.remove_entities(&[[0, 2], [0, 3], [2, 2]]),
        entities(json!([{"kind": "start", "x": 0, "y": 0}]))
    );
    assert_eq!(map.remove_entities(&[[1, 1]]), None);
    assert_eq!(map.remove_entities(&[]), None);
}
