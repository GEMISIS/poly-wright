//! What stands on a tile map besides its tiles, read from the same JSON
//! part: a level's flies, beetles, spawn and goal, drawn as markers over
//! their cells (live run 10's map showed tiles only, so its flies and
//! beetle patrol could not be seen).
//!
//! The part is the one contract: any member other than the rows, the
//! legend, the tile order and `meta` that is a placed thing (an object
//! with a cell, `tile_x`/`tile_y` or `col`/`row`, or a position `x`/`y`),
//! or a list of them, is one. A position is in pixels when the part
//! says its tile size (`tile_size`, at the top or under `meta`), else in
//! cells.

use serde_json::Value;

use super::{LEGEND_MEMBERS, ORDER_MEMBERS};
use crate::fields::humanize;

/// The member a part keeps its own description in.
pub const META: &str = "meta";

/// One thing placed on the map.
#[derive(Debug, Clone, PartialEq)]
pub struct Entity {
    /// The member it is in (`flies`): things in one member look alike.
    pub group: String,
    /// What it is called: `Flies 2`, `Goal`.
    pub label: String,
    /// Its cell, `[row, col]`.
    pub cell: [usize; 2],
}

/// The things placed in `doc`, a tile map's part whose rows are its
/// member `rows` (`/tiles`), on a map `size` (`[rows, cols]`) big; those
/// off the map are left out.
pub fn entities_of(doc: &Value, rows: &str, size: [usize; 2]) -> Vec<Entity> {
    let Some(members) = doc.as_object() else {
        return Vec::new();
    };
    let tile = tile_size(doc);
    let skipped = |name: &str| {
        name == META
            || rows.strip_prefix('/') == Some(name)
            || LEGEND_MEMBERS.contains(&name)
            || ORDER_MEMBERS.contains(&name)
    };
    let mut found = Vec::new();
    for (name, value) in members.iter().filter(|(name, _)| !skipped(name)) {
        let group = humanize(name);
        let placed: Vec<(String, [usize; 2])> = match value {
            Value::Array(list) => list
                .iter()
                .enumerate()
                .filter_map(|(at, one)| Some((format!("{group} {}", at + 1), cell_of(one, tile)?)))
                .collect(),
            one => cell_of(one, tile)
                .map(|cell| (group.clone(), cell))
                .into_iter()
                .collect(),
        };
        found.extend(
            placed
                .into_iter()
                .filter(|(_, [row, col])| *row < size[0] && *col < size[1])
                .map(|(label, cell)| Entity {
                    group: name.clone(),
                    label,
                    cell,
                }),
        );
    }
    found
}

/// The tile size `doc` says, at its top or under [`META`].
fn tile_size(doc: &Value) -> Option<f64> {
    [
        doc.get("tile_size"),
        doc.get(META).and_then(|meta| meta.get("tile_size")),
    ]
    .into_iter()
    .flatten()
    .find_map(Value::as_f64)
    .filter(|size| *size > 0.0)
}

/// The cell `one` stands on, when it is a placed thing: its cell named
/// as one, else its position, in pixels of `tile` when given.
fn cell_of(one: &Value, tile: Option<f64>) -> Option<[usize; 2]> {
    let pair = |x: &str, y: &str| Some([one.get(y)?.as_f64()?, one.get(x)?.as_f64()?]);
    let [row, col] = match pair("tile_x", "tile_y").or_else(|| pair("col", "row")) {
        Some(cell) => cell,
        None => {
            let [row, col] = pair("x", "y")?;
            let side = tile.unwrap_or(1.0);
            [row / side, col / side]
        }
    };
    (row >= 0.0 && col >= 0.0).then(|| [row.floor() as usize, col.floor() as usize])
}

/// What the map says it holds besides tiles: each group and how many.
pub fn summary(entities: &[Entity]) -> String {
    let mut groups: Vec<(&str, usize)> = Vec::new();
    for entity in entities {
        match groups.iter_mut().find(|(group, _)| *group == entity.group) {
            Some((_, count)) => *count += 1,
            None => groups.push((&entity.group, 1)),
        }
    }
    groups
        .iter()
        .map(|(group, count)| format!("{} {count}", humanize(group)))
        .collect::<Vec<_>>()
        .join(", ")
}

#[cfg(test)]
mod tests;
