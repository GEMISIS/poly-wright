use panel_spec::contract::tile_map::{self, MapSpec};
use serde_json::json;

use super::*;
use crate::tests::contracts::{map_spec, pond_map};

fn map() -> TileMap {
    let spec = MapSpec::of(&map_spec(4, 3).spec).unwrap();
    tile_map::read(&pond_map(), &spec, None).unwrap()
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
