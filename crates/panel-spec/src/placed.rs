//! What stands on a tile map besides its tiles, read from the map's own
//! JSON part: a level's flies, enemies, start and goal. A tile map view
//! draws them as markers (and moves one the user drags), and a new map
//! started from a sibling's leaves them all out.
//!
//! The rule, for each member of the part other than its rows and the
//! members that describe it ([`DESCRIBING`], and any `*_size`): a member
//! is a placed thing, or a list of them, when it holds
//!
//! - **a pair** `[x, y]` of numbers: a cell, column then row, when every
//!   pair of the member is on the map; else a position in pixels when the
//!   part says its tile size (at its top or under `meta`), every pair is
//!   on the map in pixels and one of them is past every side of the map
//!   in cells (so a range like a patrol's `[12, 19]` is no position). A
//!   pair that is the map's size either way round is its size;
//! - **an object** with its cell (`tile_x`/`tile_y`, or `col`/`row`), else
//!   its position `x`/`y`, in pixels when the tile size is said.
//!
//! Three numbers (a colour), a list of names, a number and anything off
//! the map are no place.

use serde_json::{Map, Value};

/// The member a part keeps its own description in.
pub const META: &str = "meta";

/// The members that describe a map rather than stand on it: its legend,
/// its tiles' order, its size and where it sits.
pub const DESCRIBING: [&str; 13] = [
    META,
    "legend",
    "tile_legend",
    "tile_order",
    "tile_names",
    "size",
    "dimensions",
    "bounds",
    "origin",
    "offset",
    "scale",
    "anchor",
    "pivot",
];

/// One thing placed on the map.
#[derive(Debug, Clone, PartialEq)]
pub struct Placed {
    /// The member it is in (`flies`).
    pub member: String,
    /// Its place in that member, when the member is a list of them.
    pub index: Option<usize>,
    /// Its cell, `[row, col]`.
    pub cell: [usize; 2],
    /// Where it is in the part: `/flies/2`, `/goal`.
    pub pointer: String,
    /// How many of its `x`/`y` (or its pair's) units make a cell: the
    /// tile size when they are pixels, else 1.
    pub side: f64,
}

/// The tile size `doc` says, at its top or under [`META`].
pub fn tile_size(doc: &Value) -> Option<f64> {
    [
        doc.get("tile_size"),
        doc.get(META).and_then(|meta| meta.get("tile_size")),
    ]
    .into_iter()
    .flatten()
    .find_map(Value::as_f64)
    .filter(|size| *size > 0.0)
}

/// The size of the map whose rows are at `rows` in `doc`, `[rows, cols]`:
/// its rows and its longest row's cells (a row of text, its characters).
pub fn size_of(doc: &Value, rows: &str) -> [usize; 2] {
    let rows = doc.pointer(rows).and_then(Value::as_array);
    let rows = rows.map_or(&[][..], Vec::as_slice);
    let width = |row: &Value| match row {
        Value::Array(cells) => cells.len(),
        Value::String(text) => text.chars().count(),
        _ => 0,
    };
    [rows.len(), rows.iter().map(width).max().unwrap_or(0)]
}

/// Whether the member `name` describes the map ([`DESCRIBING`], a
/// `*_size`) or holds its rows (`rows`, a pointer).
fn describes(name: &str, rows: &str) -> bool {
    DESCRIBING.contains(&name) || name.ends_with("_size") || rows.strip_prefix('/') == Some(name)
}

/// `one` as a pair `[x, y]` of numbers.
fn pair(one: &Value) -> Option<[f64; 2]> {
    match one.as_array()?.as_slice() {
        [x, y] => Some([x.as_f64()?, y.as_f64()?]),
        _ => None,
    }
}

/// The cell `[row, col]` at `[x, y]` in units `side` to a cell, when it
/// is on a map `size` big.
fn on_map([x, y]: [f64; 2], side: f64, [rows, cols]: [usize; 2]) -> Option<[usize; 2]> {
    let [col, row] = [(x / side).floor(), (y / side).floor()];
    let inside = col >= 0.0 && row >= 0.0 && (row as usize) < rows && (col as usize) < cols;
    inside.then_some([row as usize, col as usize])
}

/// How many units of `pairs` (one member's) make a cell: 1 when they are
/// all on the map as cells; the tile size `tile` when they are all on it
/// in pixels and one is past every side in cells; else 1.
fn side_of(pairs: &[[f64; 2]], tile: Option<f64>, size: [usize; 2]) -> f64 {
    if pairs.iter().all(|one| on_map(*one, 1.0, size).is_some()) {
        return 1.0;
    }
    let most = size[0].max(size[1]) as f64;
    let pixels = tile.filter(|tile| {
        pairs.iter().all(|one| on_map(*one, *tile, size).is_some())
            && pairs.iter().any(|[x, y]| x.max(*y) >= most)
    });
    pixels.unwrap_or(1.0)
}

/// The cell an object `one` names: its `tile_x`/`tile_y`, else its
/// `col`/`row`, else its `x`/`y` in units `side` to a cell.
fn object_cell(one: &Map<String, Value>, side: f64, size: [usize; 2]) -> Option<[usize; 2]> {
    let pair = |x: &str, y: &str| Some([one.get(x)?.as_f64()?, one.get(y)?.as_f64()?]);
    match pair("tile_x", "tile_y").or_else(|| pair("col", "row")) {
        Some(cell) => on_map(cell, 1.0, size),
        None => on_map(pair("x", "y")?, side, size),
    }
}

/// The things placed in `doc`, a tile map's part whose rows are at the
/// pointer `rows` (`/tiles`), on a map `size` (`[rows, cols]`) big, by
/// member then place; those off the map are left out.
pub fn placed_in(doc: &Value, rows: &str, size: [usize; 2]) -> Vec<Placed> {
    let Some(members) = doc.as_object() else {
        return Vec::new();
    };
    let tile = tile_size(doc);
    let the_size = |[x, y]: [f64; 2]| {
        let [rows, cols] = [size[0] as f64, size[1] as f64];
        (x == cols && y == rows) || (x == rows && y == cols)
    };
    let mut found = Vec::new();
    for (name, value) in members.iter().filter(|(name, _)| !describes(name, rows)) {
        let (entries, listed): (Vec<&Value>, bool) = match value {
            Value::Array(list) if pair(value).is_none() => (list.iter().collect(), true),
            one => (vec![one], false),
        };
        let pairs: Vec<[f64; 2]> = entries.iter().filter_map(|one| pair(one)).collect();
        if !listed && pairs.first().is_some_and(|one| the_size(*one)) {
            continue;
        }
        let side = side_of(&pairs, tile, size);
        for (at, one) in entries.into_iter().enumerate() {
            let (cell, side) = match (pair(one), one.as_object()) {
                (Some(xy), _) => (on_map(xy, side, size), side),
                (None, Some(object)) => {
                    let side = tile.unwrap_or(1.0);
                    (object_cell(object, side, size), side)
                }
                (None, None) => (None, 1.0),
            };
            let Some(cell) = cell else { continue };
            let pointer = crate::pointer::push("", name);
            found.push(Placed {
                member: name.clone(),
                index: listed.then_some(at),
                cell,
                pointer: match listed {
                    true => format!("{pointer}/{at}"),
                    false => pointer,
                },
                side,
            });
        }
    }
    found
}

/// `number` moved by `by` units, a whole number when it was one and
/// still is; anything else as it is.
fn shifted(number: &Value, by: f64) -> Value {
    let Some(was) = number.as_f64() else {
        return number.clone();
    };
    let moved = was + by;
    let whole = number.is_i64() || number.is_u64();
    match whole && moved.fract() == 0.0 {
        true => Value::from(moved as i64),
        false => Value::from(moved),
    }
}

/// What `placed` (one of `doc`'s) holds once moved to the cell `to`
/// (`[row, col]`), in the form it has: a pair or an object, its cell and
/// its position moved by as many cells, so where it stands within its
/// cell stays. `None` when it stays put or is no longer there.
pub fn moved(doc: &Value, placed: &Placed, to: [usize; 2]) -> Option<Value> {
    let rows = to[0] as f64 - placed.cell[0] as f64;
    let cols = to[1] as f64 - placed.cell[1] as f64;
    if rows == 0.0 && cols == 0.0 {
        return None;
    }
    let mut value = doc.pointer(&placed.pointer)?.clone();
    let side = placed.side;
    let moves = [
        ("tile_x", cols),
        ("col", cols),
        ("x", cols * side),
        ("tile_y", rows),
        ("row", rows),
        ("y", rows * side),
    ];
    match &mut value {
        Value::Array(xy) => {
            for (at, by) in [cols * side, rows * side].into_iter().enumerate() {
                xy[at] = shifted(&xy[at], by);
            }
        }
        Value::Object(object) => {
            for (name, by) in moves {
                if let Some(old) = object.get(name) {
                    let new = shifted(old, by);
                    object.insert(name.to_owned(), new);
                }
            }
        }
        _ => return None,
    }
    Some(value)
}

/// Take every placed thing out of `doc`, a tile map's part with its rows
/// at `rows`, on a map `size` big, so a map started from it starts with
/// nothing on it: a list of them (or of objects) emptied, one alone taken
/// off. Its rows and what describes it ([`DESCRIBING`]) stay.
pub fn clear_placed(doc: &mut Value, rows: &str, size: [usize; 2]) {
    let placed: Vec<String> = placed_in(doc, rows, size)
        .into_iter()
        .map(|one| one.member)
        .collect();
    let Some(members) = doc.as_object_mut() else {
        return;
    };
    let objects = |value: &Value| {
        value
            .as_array()
            .is_some_and(|list| !list.is_empty() && list.iter().all(Value::is_object))
    };
    let names: Vec<String> = members.keys().cloned().collect();
    for name in names.into_iter().filter(|name| !describes(name, rows)) {
        let list = members[&name].is_array() && pair(&members[&name]).is_none();
        if list && (placed.contains(&name) || objects(&members[&name])) {
            members.insert(name, Value::Array(Vec::new()));
        } else if placed.contains(&name) {
            members.remove(&name);
        }
    }
}

#[cfg(test)]
mod tests;
