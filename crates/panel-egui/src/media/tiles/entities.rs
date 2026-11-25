//! What stands on a tile map besides its tiles: its file's `entities`
//! ([`tile_map::Entity`]), each a kind of the map's spec at a cell, drawn
//! as a marker over it and moved by dragging it ([`super::drag`]).
//!
//! Where the map can be painted, one more is placed on a cell
//! ([`Grid::place_entity`]) and the ones on a cell are taken off
//! ([`Grid::remove_entities`]): each one change of the map's `entities`,
//! whole, since a list has no change that adds to it or takes from it.

use panel_spec::contract::tile_map::{self, TileMap};
use panel_spec::slice::Mutation;
use serde_json::{Map, Value, json};

use super::grid::{Grid, Target};
use crate::fields::humanize;

/// Where a tile map's file holds what is placed on it.
pub const ENTITIES: &str = "/entities";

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

impl Grid<'_> {
    /// The one change that makes the things placed on the map `placed`.
    /// None when the map is no part.
    fn set_entities(&self, placed: Vec<&tile_map::Entity>) -> Option<Mutation> {
        let Target::Part { item, slot } = &self.target else {
            return None;
        };
        Some(Mutation::SetPartValue {
            item: item.clone(),
            slot: slot.clone(),
            path: ENTITIES.to_owned(),
            value: json!(placed),
        })
    }

    /// The one change that places a thing of `kind` on the cell `at`
    /// (`[row, col]`), after the ones there are. None when the map's spec
    /// names no such kind, the cell is not on the map, one of that kind
    /// stands there already, or the map is no part.
    pub fn place_entity(&self, kind: &str, [row, col]: [u32; 2]) -> Option<Mutation> {
        let cell = [row as usize, col as usize];
        let on_map = cell[1] < self.width(cell[0]);
        let there = |one: &Entity| one.cell == cell && one.group() == kind;
        if !on_map
            || !self.places.iter().any(|known| known == kind)
            || self.entities.iter().any(there)
        {
            return None;
        }
        let placed = tile_map::Entity {
            kind: kind.to_owned(),
            x: col,
            y: row,
            props: Map::new(),
        };
        let mut all: Vec<&tile_map::Entity> = self.entities.iter().map(|one| &one.value).collect();
        all.push(&placed);
        self.set_entities(all)
    }

    /// The one change that takes everything placed on any of `cells` off
    /// the map. None when nothing stands on them, or the map is no part.
    pub fn remove_entities(&self, cells: &[[u32; 2]]) -> Option<Mutation> {
        let on = |one: &&Entity| {
            let at = [one.cell[0] as u32, one.cell[1] as u32];
            cells.contains(&at)
        };
        if !self.entities.iter().any(|one| on(&one)) {
            return None;
        }
        let kept = self.entities.iter().filter(|one| !on(one));
        self.set_entities(kept.map(|one| &one.value).collect())
    }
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
