//! What stands on a tile map besides its tiles, read from the same JSON
//! part: a level's flies, beetles, spawn and goal, drawn as markers over
//! their cells (live run 10's map showed tiles only, so its flies and
//! beetle patrol could not be seen; live run 11's, placed as bare
//! `[x, y]` cells, showed none either).
//!
//! The part is the one contract, read by [`panel_spec::placed`]'s rule:
//! a member that is a pair of numbers, or an object with its cell or
//! position, or a list of them, on the map; its rows and what describes
//! it left out.

use panel_spec::placed::{self, Placed};
use serde_json::Value;

use crate::fields::humanize;

/// One thing placed on the map.
#[derive(Debug, Clone, PartialEq)]
pub struct Entity {
    /// The member it is in (`flies`): things in one member look alike.
    pub group: String,
    /// What it is called: `Flies 2`, `Goal`.
    pub label: String,
    /// Its cell, `[row, col]`.
    pub cell: [usize; 2],
    /// How it is placed, as the part holds it: where (`/flies/1`), to
    /// move it.
    pub placed: Placed,
}

/// The things placed in `doc`, a tile map's part whose rows are its
/// member `rows` (`/tiles`), on a map `size` (`[rows, cols]`) big; those
/// off the map are left out.
pub fn entities_of(doc: &Value, rows: &str, size: [usize; 2]) -> Vec<Entity> {
    placed::placed_in(doc, rows, size)
        .into_iter()
        .map(|placed| {
            let group = humanize(&placed.member);
            let label = match placed.index {
                Some(at) => format!("{group} {}", at + 1),
                None => group,
            };
            Entity {
                group: placed.member.clone(),
                label,
                cell: placed.cell,
                placed,
            }
        })
        .collect()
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
