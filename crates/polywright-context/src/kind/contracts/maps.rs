//! A tile map declared as free-form data.
//!
//! A level's map laid out from a tile set's tiles has a contract of its
//! own (`tile_map@1`): its panel draws it as a grid of that set's tiles
//! with what is placed on it, and its file is checked cell by cell. The
//! same map declared as `data@1` is any JSON, shown as text. Which of the
//! two a JSON part is can be told from the kind alone: it has a width and a
//! height (its schema says so), and its kind links to exactly one item of a
//! kind that holds a tile sheet. [`kept_as_data`] names each such part, with
//! the spec that makes it a map, so whoever shapes the kind (the Project
//! Agent, through `propose_structure` or `set_kind`) is sent back to the
//! contract its panel can draw rather than left to pick it.
//!
//! Live (2026-11-24), a level's map was first proposed as a `tile_map@1`,
//! refused for how its entities were written, and proposed again as
//! `data@1` with `width`, `height`, `tiles` and `entities` in its schema:
//! the Levels panel printed 14 KB of JSON.
//!
//! Only a kind being made or changed is checked, by its caller: a kind a
//! project already keeps this way still loads and draws as before.

use panel_spec::contract::Contract;
use serde_json::Value;

use super::KindDef;

/// The schema properties that say a JSON part is laid out on a grid.
const GRID: [&str; 2] = ["width", "height"];

/// A line for each JSON part of `defs` that is declared `data@1` yet is a
/// tile map (see the module docs), saying what to declare instead; the
/// kinds are looked up among `defs`.
pub fn kept_as_data(defs: &[KindDef]) -> Vec<String> {
    let holds_sheet = |id: &str| {
        defs.iter()
            .filter(|def| def.id.as_str() == id)
            .any(|def| def.parts.iter().any(|slot| slot.holds(Contract::TileSheet)))
    };
    let mut lines = Vec::new();
    for def in defs {
        let tileset = def.refs.iter().find(|link| {
            !link.many
                && link
                    .kind
                    .as_ref()
                    .is_some_and(|kind| holds_sheet(kind.as_str()))
        });
        let Some(tileset) = tileset else { continue };
        for slot in def.parts.iter().filter(|slot| slot.holds(Contract::Data)) {
            let properties = &slot.spec["schema"]["properties"];
            if !GRID
                .iter()
                .all(|name| properties.get(name).is_some_and(Value::is_object))
            {
                continue;
            }
            lines.push(format!(
                "The kind {:?}: its part {:?} is a grid (its schema has a width and a height) \
                 on a kind that links to a tile set ({:?}), so it is a tile map, and data@1 is \
                 only shown as text. Give it \"contract\": \"tile_map@1\" and \"spec\": \
                 {{\"width\": <cells across>, \"height\": <cells down>, \"tileset\": {:?}, \
                 \"entities\": [\"start\", \"goal\"], \"fill\": \"medium\"}} (the things placed on \
                 it, and how much of it an agent builds: sparse, medium or dense), with no \
                 schema: PolyWright then draws it with that set's tiles and checks every cell. \
                 Keep data@1 only for JSON that is no grid, and leave width and height out of \
                 its schema then.",
                def.id.as_str(),
                slot.name,
                tileset.name,
                tileset.name,
            ));
        }
    }
    lines
}

#[cfg(test)]
mod tests;
