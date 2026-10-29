//! A tile map's empty cell: the one contract for it, which the level
//! editor reads and paints by, a new map is started with, the gap review
//! holds a layout to, and every agent that writes or reads a map is told
//! ([`EMPTY_CELL_WORDS`]).
//!
//! A map writes an empty cell as `null` ([`EMPTY_CELL`]). A reader takes
//! more as empty, so a map written another way still reads: `""`, one of
//! [`EMPTY_NAMES`] in any case (as a cell, or as what a legend gives a
//! cell's value), or a negative place.
//!
//! Live run 13's Level Designer was told, by its own design, to write
//! `null` for an empty cell, and by its task that a map's legend gives an
//! empty cell `"empty"`. It wrote `null`, which the level editor reads as
//! empty, its check passed, and its report then failed the task: "empty
//! cells encoded as null instead of \"empty\"". The level never got a map.

use serde_json::Value;

/// What a map writes for an empty cell.
pub const EMPTY_CELL: Value = Value::Null;

/// The names that are an empty cell too, besides `null` and `""`, in any
/// case.
pub const EMPTY_NAMES: [&str; 5] = ["empty", "none", "blank", "air", "nothing"];

/// What an agent that writes or reads a tile map is told of its empty
/// cell.
pub const EMPTY_CELL_WORDS: &str = "an empty cell is `null`, written so in every map; code \
    that reads a map also takes \"\", \"empty\", \"none\", \"blank\", \"air\" or \"nothing\" \
    (in any case) or a negative number as an empty cell, so a map written either way reads";

/// Whether `value` (a cell, or what a legend gives a cell's value) is an
/// empty cell by name: `null`, `""` or one of [`EMPTY_NAMES`], whatever its
/// case and the space around it.
pub fn is_empty_name(value: &Value) -> bool {
    match value {
        Value::Null => true,
        Value::String(name) => {
            let name = name.trim().to_lowercase();
            name.is_empty() || EMPTY_NAMES.contains(&name.as_str())
        }
        _ => false,
    }
}

#[cfg(test)]
mod tests;
