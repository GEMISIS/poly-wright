//! What a map an agent laid out is held to beyond its contract.
//!
//! A map's contract ([`super::read`]) says what every reader needs: its
//! size, its cells naming tiles, its entities inside the grid. A map that
//! holds to all of that can still be no level at all. Live (2026-11-19) a
//! 100x20 map came back as a floor, a few one-tile platforms and four
//! markers; on 2026-11-24 a 96x15 one as flat ground and six platforms.
//! Nothing said how full a map should be but a sentence in a prompt, and
//! nothing looked at where its markers stood.
//!
//! [`review`] holds a map to what its spec says of that, in values a
//! person sees and sets:
//!
//! - `fill` ([`Fill`]): how much of the map holds a tile, as a band of its
//!   cells. A map under or over the band is found, with the numbers.
//! - every kind of entity the spec names is placed at least once;
//! - `placed` on a kind of entity ([`Placed`]): where one stands. One
//!   that stands above a tile and sits in a tile is buried; over an empty
//!   cell, it floats.
//!
//! A spec that says neither `fill` nor `placed` asks for neither: how full
//! a map is depends on what it is a map of, and only the grid itself says
//! what is ground. None of this is part of the contract, so a map being
//! painted by hand, or started empty, reads and draws as before. Whoever
//! lays a map out is told the same rules before it starts ([`rules`]).

use serde::{Deserialize, Serialize};

use super::{MapSpec, TileMap};
use crate::contract::{ContractError, Off};

/// How much of a map holds a tile.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Fill {
    /// Mostly open: a few tiles in a wide space.
    Sparse,
    /// A good part of it built.
    Medium,
    /// Mostly built.
    Dense,
}

impl Fill {
    /// Each, as a spec says it.
    pub const NAMES: [&'static str; 3] = ["sparse", "medium", "dense"];

    /// Every one, in order.
    const ALL: [Self; 3] = [Self::Sparse, Self::Medium, Self::Dense];

    /// It, as a spec says it.
    pub const fn name(self) -> &'static str {
        match self {
            Self::Sparse => "sparse",
            Self::Medium => "medium",
            Self::Dense => "dense",
        }
    }

    /// The share of a map's cells that hold a tile, in percent, from the
    /// least to the most.
    pub const fn band(self) -> (u32, u32) {
        match self {
            Self::Sparse => (2, 15),
            Self::Medium => (15, 35),
            Self::Dense => (35, 100),
        }
    }

    /// Its band in words: `15% to 35%`.
    fn band_in_words(self) -> String {
        match self.band() {
            (least, 100) => format!("{least}% and over"),
            (least, most) => format!("{least}% to {most}%"),
        }
    }

    /// The fewest and the most cells of `cells` that hold a tile.
    fn cells(self, cells: u64) -> (u64, u64) {
        let (least, most) = self.band();
        (
            (u64::from(least) * cells).div_ceil(100),
            u64::from(most) * cells / 100,
        )
    }

    /// Every band in words, for a spec's description.
    pub fn bands_in_words() -> String {
        let said: Vec<String> = Self::ALL
            .iter()
            .map(|fill| format!("{} ({} of its cells)", fill.name(), fill.band_in_words()))
            .collect();
        said.join(", ")
    }
}

/// Where on the grid a kind of entity stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Placed {
    /// In an empty cell directly above one that holds a tile: standing on
    /// the tiles, in a map seen from the side.
    AboveTile,
    /// In a cell that holds a tile: standing on the tiles, in a map seen
    /// from above.
    OnTile,
}

impl Placed {
    /// Each, as a spec says it.
    pub const NAMES: [&'static str; 2] = ["above_tile", "on_tile"];

    /// Where one stands, in words.
    const fn stands(self) -> &'static str {
        match self {
            Self::AboveTile => "in an empty cell directly above a cell that holds a tile",
            Self::OnTile => "in a cell that holds a tile",
        }
    }

    /// Both in words, for a spec's description.
    pub fn in_words() -> String {
        format!(
            "above_tile ({}, as on the ground of a map seen from the side) or on_tile ({}, as on \
             the floor of a map seen from above)",
            Self::AboveTile.stands(),
            Self::OnTile.stands()
        )
    }
}

/// `part` of `whole` in percent, rounded.
fn percent(part: u64, whole: u64) -> u64 {
    (part * 100 + whole / 2) / whole.max(1)
}

/// What `fill` asks of a map of `cells` cells, in words.
fn fill_rule(fill: Fill, cells: u64) -> String {
    let (least, most) = fill.cells(cells);
    format!(
        "{} of its cells holding a tile ({least} to {most} of {cells}), as its fill, {}, says",
        fill.band_in_words(),
        fill.name()
    )
}

/// What whoever lays out a map held to `spec` is told before it starts:
/// each rule [`review`] holds the map to, a sentence each. Empty when the
/// spec asks for nothing beyond the contract.
pub fn rules(spec: &MapSpec) -> Vec<String> {
    let mut rules = Vec::new();
    let cells = u64::from(spec.width) * u64::from(spec.height);
    if let Some(fill) = spec.fill {
        rules.push(format!("Lay it out with {}.", fill_rule(fill, cells)));
    }
    let names: Vec<&str> = spec.entities.iter().map(|e| e.name.as_str()).collect();
    if !names.is_empty() {
        rules.push(format!(
            "Place each kind of entity at least once: {}.",
            names.join(", ")
        ));
    }
    for placed in [Placed::AboveTile, Placed::OnTile] {
        let kinds: Vec<&str> = spec
            .entities
            .iter()
            .filter(|entity| entity.placed == Some(placed))
            .map(|entity| entity.name.as_str())
            .collect();
        if !kinds.is_empty() {
            rules.push(format!(
                "Place every {} {}.",
                kinds.join(", "),
                placed.stands()
            ));
        }
    }
    rules
}

/// What `map`, which holds to its contract, lacks of what `spec` asks of a
/// map an agent lays out (see the module docs): nothing when it meets it.
pub fn review(map: &TileMap, spec: &MapSpec) -> Vec<ContractError> {
    let mut found = Vec::new();
    let cells = u64::from(map.width) * u64::from(map.height);
    let filled = map.grid.iter().flatten().flatten().count() as u64;
    if let Some(fill) = spec.fill {
        let (least, most) = fill.cells(cells);
        let off = match (filled < least, filled > most) {
            (true, _) => Some((Off::Under, "lay out more of it: build on what is there")),
            (_, true) => Some((Off::Over, "open it up: clear cells until it is in the band")),
            _ => None,
        };
        if let Some((off, fix)) = off {
            let share = percent(filled, cells);
            found.push(
                ContractError::new(
                    "/grid",
                    fill_rule(fill, cells),
                    format!("{filled} of {cells} cells hold a tile ({share}%)"),
                )
                .off(off)
                .fix(fix)
                .held_by(&["fill"]),
            );
        }
    }
    for kind in &spec.entities {
        if !map.entities.iter().any(|entity| entity.kind == kind.name) {
            found.push(
                ContractError::new(
                    "/entities",
                    format!("at least one {} placed", kind.name),
                    format!("no {}", kind.name),
                )
                .fix(format!("place a {} at a cell of the map", kind.name))
                .held_by(&["entities"]),
            );
        }
    }
    for (at, entity) in map.entities.iter().enumerate() {
        let kind = spec.entities.iter().find(|kind| kind.name == entity.kind);
        let Some(placed) = kind.and_then(|kind| kind.placed) else {
            continue;
        };
        let (x, y) = (entity.x as usize, entity.y as usize);
        let here = map.cell(y, x);
        let wrong = match (placed, here) {
            (Placed::OnTile, Some(_)) => None,
            (Placed::OnTile, None) => Some(format!("x {x}, y {y} is an empty cell")),
            (Placed::AboveTile, Some(tile)) => Some(format!(
                "x {x}, y {y} holds the tile {tile:?}: it is buried"
            )),
            (Placed::AboveTile, None) if y + 1 >= map.grid.len() => Some(format!(
                "x {x}, y {y} is in the bottom row, with no cell below it"
            )),
            (Placed::AboveTile, None) => match map.cell(y + 1, x) {
                Some(_) => None,
                None => Some(format!("the cell below x {x}, y {y} is empty: it floats")),
            },
        };
        if let Some(wrong) = wrong {
            found.push(
                ContractError::new(
                    &format!("/entities/{at}"),
                    format!("a {} {}", entity.kind, placed.stands()),
                    wrong,
                )
                .fix(format!(
                    "move this {} to such a cell, or change the tiles around it",
                    entity.kind
                ))
                .held_by(&["entities"]),
            );
        }
    }
    found
}

/// The tiles of `tiles`, the linked set's, that no cell of `map` names, in
/// the set's order: said, never a problem (a set may hold more than one
/// map uses).
pub fn unused(map: &TileMap, tiles: &[String]) -> Vec<String> {
    let used = |name: &String| map.grid.iter().flatten().flatten().any(|cell| cell == name);
    tiles.iter().filter(|name| !used(name)).cloned().collect()
}

#[cfg(test)]
mod tests;
