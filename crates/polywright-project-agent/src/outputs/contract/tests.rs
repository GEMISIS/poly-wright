//! A tile sheet is never kept as a model drew it; a JSON part is held to
//! its contract's file schema.

use polywright_core::kind::{ContractRef, PartSpec};
use serde_json::json;

use super::*;

fn spec(contract: Contract, spec: serde_json::Value) -> PartSpec {
    PartSpec {
        contract: ContractRef::current(contract),
        spec,
    }
}

#[test]
fn a_whole_tile_sheet_a_model_drew_is_refused() {
    // Live run 14's 4646x468 strip, sliced into 1536 "tiles" by every reader.
    let sheet = spec(Contract::TileSheet, json!({"tile_size": 16}));
    let refused = holds(&sheet, b"png").unwrap_err();
    assert!(refused.contains("packed by PolyWright"), "{refused}");
    assert!(holds(&spec(Contract::Image, json!({})), b"png").is_ok());
}

#[test]
fn a_json_part_is_held_to_its_file_schema() {
    let map = spec(
        Contract::TileMap,
        json!({"width": 1, "height": 1, "tileset": "tileset", "entities": []}),
    );
    let good = br#"{"width":1,"height":1,"tileset":"t","grid":[[null]],"entities":[]}"#;
    assert!(holds(&map, good).is_ok());
    let old = br#"{"width":1,"height":1,"tile_size":16,"grid":[[null]]}"#;
    let refused = holds(&map, old).unwrap_err();
    assert!(
        refused.contains("breaks its contract tile_map@1"),
        "{refused}"
    );
    assert!(holds(&map, b"nope").unwrap_err().contains("isn't JSON"));
    let data = spec(
        Contract::Data,
        json!({"schema": {"type": "object", "required": ["beats"]}}),
    );
    assert!(holds(&data, br#"{"beats": []}"#).is_ok());
    assert!(holds(&data, b"{}").is_err());
    let values = spec(Contract::Values, json!({}));
    assert!(holds(&values, br#"{"a": 1}"#).is_ok());
    assert!(holds(&values, b"[1]").is_err());
}
