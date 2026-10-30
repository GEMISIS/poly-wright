use panel_spec::contract::Contract;
use serde_json::json;

use super::*;
use crate::tests::contracts::{LAYOUT, incomplete, level, spec};

#[test]
fn a_part_is_read_only_by_the_contract_it_holds_to() {
    let one = level(None);
    let found = spec_of(&one, LAYOUT, Contract::TileMap).unwrap();
    assert_eq!(found["tileset"], "tileset");
    assert!(spec_of(&one, &format!("{LAYOUT}#2"), Contract::TileMap).is_ok());
    assert_eq!(
        slot_holding(&one, Contract::TileMap).map(|(slot, _)| slot),
        Some(LAYOUT)
    );
    assert!(slot_holding(&one, Contract::TileSheet).is_none());
    let errors = spec_of(&one, "art", Contract::Image).unwrap_err();
    assert_eq!(errors[0].actual, "art, which names no contract");
    assert!(errors[0].fix.contains("image@1"));
    let errors = spec_of(&one, LAYOUT, Contract::TileSheet).unwrap_err();
    assert_eq!(errors[0].actual, "one that holds to tile_map@1");
}

#[test]
fn an_incomplete_spec_is_its_problems() {
    let found = incomplete(Contract::TileMap, "width");
    let want = ContractRef::current(Contract::TileMap);
    assert_eq!(complete(&found, want).unwrap_err(), found.problems);
    let bare = spec(Contract::TileMap, Value::Null);
    let errors = complete(&bare, want).unwrap_err();
    assert_eq!(errors[0].actual, "none");
    assert!(complete(&spec(Contract::TileMap, json!({})), want).is_ok());
}

#[test]
fn an_items_id_is_its_key_past_its_kind() {
    assert_eq!(id_of("tile-set/pond"), "pond");
    assert_eq!(id_of("pond"), "pond");
}
