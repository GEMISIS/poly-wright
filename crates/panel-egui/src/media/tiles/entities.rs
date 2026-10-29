//! What stands on a tile map besides its tiles: its file's `entities`
//! ([`tile_map::Entity`]), each a kind of the map's spec at a cell, drawn
//! as a marker over it and moved by dragging it ([`super::drag`]).

use panel_spec::contract::tile_map::{self, TileMap};
use serde_json::Value;

use crate::fields::humanize;

/// One thing placed on the map.
#[derive(Debug, Clone, PartialEq)]
pub struct Entity {
    /// Its place in the map's `entities`.
    pub index: usize,
    /// What it is called: its kind.
    pub label: String,
    /// Its cell, `[row, col]`: its `y` and `x`.
    pub cell: [usize; 2],
    /// It, as the map holds it.
    pub value: tile_map::Entity,
}

impl Entity {
    /// Where the map holds it: `/entities/<index>`.
    pub fn pointer(&self) -> String {
        format!("/entities/{}", self.index)
    }

    /// Its kind: things of one kind look alike.
    pub fn group(&self) -> &str {
        &self.value.kind
    }

    /// It moved to the cell `to` (`[row, col]`), as the map holds it;
    /// `None` when that is where it is.
    pub fn moved(&self, [row, col]: [u32; 2]) -> Option<Value> {
        if [row as usize, col as usize] == self.cell {
            return None;
        }
        let mut moved = self.value.clone();
        moved.x = col;
        moved.y = row;
        serde_json::to_value(moved).ok()
    }
}

/// The things placed on `map`, in its order.
pub fn entities_of(map: &TileMap) -> Vec<Entity> {
    map.entities
        .iter()
        .enumerate()
        .map(|(index, entity)| Entity {
            index,
            label: entity.kind.clone(),
            cell: [entity.y as usize, entity.x as usize],
            value: entity.clone(),
        })
        .collect()
}

/// What the map says it holds besides tiles: each kind and how many.
pub fn summary(entities: &[Entity]) -> String {
    let mut groups: Vec<(&str, usize)> = Vec::new();
    for entity in entities {
        match groups
            .iter_mut()
            .find(|(group, _)| *group == entity.group())
        {
            Some((_, count)) => *count += 1,
            None => groups.push((entity.group(), 1)),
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
