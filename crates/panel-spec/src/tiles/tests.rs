//! Tests for a tile map's empty cell.

use serde_json::json;

use super::*;

#[test]
fn null_is_the_empty_cell_and_the_empty_names_read_as_it_too() {
    assert!(is_empty_name(&EMPTY_CELL));
    for empty in [
        "", " ", "empty", "EMPTY", " None ", "blank", "air", "nothing",
    ] {
        assert!(is_empty_name(&json!(empty)), "{empty:?}");
    }
    for tile in [
        json!("grass-top"),
        json!(0),
        json!(-1),
        json!([]),
        json!({}),
    ] {
        assert!(!is_empty_name(&tile), "{tile}");
    }
    // What agents are told names `null` as what a map writes, and every
    // other name a reader takes.
    assert!(EMPTY_CELL_WORDS.starts_with("an empty cell is `null`"));
    for name in EMPTY_NAMES {
        assert!(EMPTY_CELL_WORDS.contains(&format!("\"{name}\"")), "{name}");
    }
}
