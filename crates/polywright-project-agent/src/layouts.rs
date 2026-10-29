//! A level's layout and the tile set it is drawn from: what the code that
//! writes one is told, and what the gap review checks of one.
//!
//! Live run 8's coder was told only where the level's map goes. It wrote a
//! map 40 cells wide for a level whose description places everything up
//! to column 15, with a legend of its own (`1 grass`, `4 stone`,
//! `6 water`) while the tile set it links names its tiles `grass-top`,
//! `dirt-fill`, `stone-block`, `water-surface`...; in the game its stone
//! drew the water's surface and its water a lily pad, and the level
//! editor showed each of its names as a tile with no picture
//! (`panel_egui::media::tileset`, which places a legend's name by the
//! set's `tile_names` and a number as a tile's place from 0).
//!
//! So a layout's item says what it is drawn from ([`TileSetOf`]: the tile
//! set it links to, its tiles' names in order and each one's file) and
//! how big it is planned ([`planned_size`]: its size fields, else how far
//! its description places things); the code task is told both
//! ([`Service::layout_words`]), and the gap review holds the layout to
//! them ([`Service::layout_gaps`]): a legend naming a tile the set hasn't,
//! or a size other than the planned one, is a gap.

use serde_json::{Map, Value};

use polywright_core::item::{ItemKey, ItemRecord};
use polywright_core::kind::pieces::TILE_NAMES;

use crate::service::Service;

/// The members of a layout that hold its legend, first found first, as
/// the level editor reads them.
pub(crate) const LEGEND_MEMBERS: [&str; 2] = ["legend", "tile_legend"];

/// The legend names that are an empty cell, besides `null` and `""`, as the
/// level editor reads them.
pub(crate) const EMPTY_NAMES: [&str; 4] = ["empty", "none", "blank", "air"];

/// The fields that say how many cells wide a layout is.
const WIDTH_FIELDS: [&str; 6] = [
    "width",
    "map_width",
    "columns",
    "cols",
    "width_tiles",
    "tiles_wide",
];

/// The fields that say how many cells high a layout is.
const HEIGHT_FIELDS: [&str; 5] = ["height", "map_height", "rows", "height_tiles", "tiles_high"];

/// The words a description places things in a column with.
const COLUMN_WORDS: [&str; 4] = ["col", "cols", "column", "columns"];

/// The words a description places things in a row with.
const ROW_WORDS: [&str; 2] = ["row", "rows"];

/// The tile set a layout is drawn from.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct TileSetOf {
    /// Its item's key.
    pub(crate) key: String,
    /// Its tiles' names, in its order; empty when it names none.
    pub(crate) names: Vec<String>,
    /// Its pictures' files, in its order.
    pub(crate) files: Vec<String>,
}

impl TileSetOf {
    /// The tile set `set` is, when it is one: an item that names its tiles
    /// ([`TILE_NAMES`]) or holds pictures.
    pub(crate) fn of(set: &ItemRecord) -> Option<Self> {
        let names: Vec<String> = set
            .fields
            .get(TILE_NAMES)
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .map(|name| name.as_str().unwrap_or_default().trim().to_owned())
            .collect();
        let pictures = |slot: &str| {
            set.parts
                .iter()
                .filter(|part| part.slot == slot)
                .filter(|part| part.blob.mime_type.as_str().starts_with("image/"))
                .map(|part| part.path.as_str().to_owned())
                .collect::<Vec<_>>()
        };
        let first = set
            .parts
            .iter()
            .find(|part| part.blob.mime_type.as_str().starts_with("image/"));
        let files = first.map(|part| pictures(&part.slot)).unwrap_or_default();
        (!names.is_empty() || !files.is_empty()).then(|| Self {
            key: set.key().to_string(),
            names,
            files,
        })
    }

    /// Its tiles in words for a layout's code, in order from 0:
    /// `0 grass-top (art/tiles/a.png), 1 dirt-fill (...)`; a tile it doesn't
    /// name by its place alone.
    pub(crate) fn words(&self) -> String {
        let count = self.names.len().max(self.files.len());
        let tiles: Vec<String> = (0..count)
            .map(|at| {
                let name = self.names.get(at).filter(|name| !name.is_empty());
                let file = self.files.get(at);
                match (name, file) {
                    (Some(name), Some(file)) => format!("{at} {name} ({file})"),
                    (Some(name), None) => format!("{at} {name}"),
                    (None, file) => format!("{at} ({})", file.map_or("", String::as_str)),
                }
            })
            .collect();
        tiles.join(", ")
    }
}

/// How many cells a layout is planned along one side: from `least` to
/// `most`, and why.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Want {
    /// The fewest cells it may have.
    pub(crate) least: u64,
    /// The most cells it may have.
    pub(crate) most: u64,
    /// What says so, in words.
    pub(crate) why: String,
}

/// How big a layout is planned: its width and height, each when something
/// says it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct PlannedSize {
    /// Its width in cells.
    pub(crate) width: Option<Want>,
    /// Its height in cells.
    pub(crate) height: Option<Want>,
}

/// The size a layout's item with `fields` is planned at: a size field of
/// its own (`width`, `columns`...), else, from its description, one past
/// the furthest column or row it places something in ("goal col 15" is 16
/// wide counting from 0, or 15 counting from 1: either is planned).
pub(crate) fn planned_size(fields: &Map<String, Value>) -> PlannedSize {
    let description = fields
        .get("description")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let side = |names: &[&str], words: &[&str], line: &str| {
        let field = names.iter().find_map(|name| {
            let cells = fields.get(*name)?.as_u64().filter(|cells| *cells > 0)?;
            Some(Want {
                least: cells,
                most: cells,
                why: format!("its {name} field says {cells}"),
            })
        });
        field.or_else(|| {
            let furthest = furthest(description, words)?;
            Some(Want {
                least: furthest.max(1),
                most: furthest + 1,
                why: format!("its description places things up to {line} {furthest}"),
            })
        })
    };
    PlannedSize {
        width: side(&WIDTH_FIELDS, &COLUMN_WORDS, "column"),
        height: side(&HEIGHT_FIELDS, &ROW_WORDS, "row"),
    }
}

/// The furthest number `text` gives after one of `words` ("cols 11-12",
/// "column 3 to 5"); `None` when it gives none.
fn furthest(text: &str, words: &[&str]) -> Option<u64> {
    let lower = text.to_lowercase();
    let tokens: Vec<&str> = lower
        .split(|c: char| !(c.is_ascii_alphanumeric() || c == '-'))
        .filter(|token| !token.is_empty())
        .collect();
    let mut found: Option<u64> = None;
    for (at, token) in tokens.iter().enumerate() {
        if !words.contains(token) {
            continue;
        }
        let after = tokens.iter().skip(at + 1);
        let numbers = after.take_while(|token| {
            ["to", "and", "-"].contains(token)
                || token
                    .split('-')
                    .all(|part| !part.is_empty() && part.parse::<u64>().is_ok())
        });
        let numbers = numbers.flat_map(|token| token.split('-').filter_map(|n| n.parse().ok()));
        found = numbers.chain(found).max();
    }
    found
}

/// How many cells wide and high `doc`, a layout, is: its own `width` and
/// `height`, else its rows' (the longest row, and how many there are).
pub(crate) fn layout_size(doc: &Value) -> Option<(u64, u64)> {
    let said = |of: &Value| Some((of.get("width")?.as_u64()?, of.get("height")?.as_u64()?));
    if let Some(size) = said(doc) {
        return Some(size);
    }
    let rows = crate::data_parts::grid_rows(doc)?;
    let length = |row: &Value| match row {
        Value::Array(cells) => Some(cells.len() as u64),
        Value::String(text) => Some(text.chars().count() as u64),
        _ => None,
    };
    let widest = rows.iter().map(length).collect::<Option<Vec<u64>>>()?;
    Some((widest.into_iter().max()?, rows.len() as u64))
}

/// Whether a legend's `value` makes a cell empty.
fn is_empty_name(value: &Value) -> bool {
    match value {
        Value::Null => true,
        Value::String(name) => {
            let name = name.trim().to_lowercase();
            name.is_empty() || EMPTY_NAMES.contains(&name.as_str())
        }
        _ => false,
    }
}

/// What is wrong with the legend of `doc`, the layout `named` (`level/x's
/// map`), drawn from `set`, a line each: names the set doesn't give its
/// tiles, places past its last tile, or (a set that names none) more
/// tiles than it has pictures. None when it has no legend.
pub(crate) fn legend_gaps(doc: &Value, named: &str, set: &TileSetOf) -> Vec<String> {
    let Some(legend) = LEGEND_MEMBERS
        .iter()
        .find_map(|member| doc.get(*member)?.as_object())
    else {
        return Vec::new();
    };
    let tiles = set.names.len().max(set.files.len());
    let mut unknown: Vec<String> = Vec::new();
    let mut past: Vec<u64> = Vec::new();
    let mut names: Vec<&str> = Vec::new();
    for value in legend.values().filter(|value| !is_empty_name(value)) {
        match value {
            Value::String(name) if !set.names.is_empty() => {
                if !set.names.contains(name) && !unknown.contains(name) {
                    unknown.push(name.clone());
                }
            }
            Value::String(name) => {
                if !names.contains(&name.as_str()) {
                    names.push(name);
                }
            }
            // A negative place is an empty cell, as the level editor reads it.
            Value::Number(place) => {
                if let Some(place) = place.as_u64().filter(|place| *place >= tiles as u64) {
                    past.push(place);
                }
            }
            _ => {}
        }
    }
    let key = &set.key;
    let mut lines = Vec::new();
    if !unknown.is_empty() {
        let quoted: Vec<String> = unknown.iter().map(|name| format!("\"{name}\"")).collect();
        lines.push(format!(
            "{named}'s legend names tiles {key} hasn't: {}. Its tiles are {}. The level \
             editor shows each name it hasn't as a tile with no picture: name each tile \
             exactly as {key} does, or by its place from 0.",
            quoted.join(", "),
            set.names.join(", ")
        ));
    }
    if !past.is_empty() {
        let places: Vec<String> = past.iter().map(u64::to_string).collect();
        lines.push(format!(
            "{named}'s legend names tile {} by its place, but {key} has {tiles} tiles, \
             0 to {}.",
            places.join(", "),
            tiles.saturating_sub(1)
        ));
    }
    if set.names.is_empty() && set.files.len() > 1 && names.len() > set.files.len() {
        lines.push(format!(
            "{named}'s legend names {} tiles, but {key} has {} pictures: the level editor \
             shows the rest with no picture.",
            names.len(),
            set.files.len()
        ));
    }
    lines
}

/// What is wrong with the size of `doc`, the layout `named`, planned at
/// `planned`, a line each.
pub(crate) fn size_gaps(doc: &Value, named: &str, planned: &PlannedSize) -> Vec<String> {
    let Some((width, height)) = layout_size(doc) else {
        return Vec::new();
    };
    let sides = [
        ("wide", width, planned.width.as_ref()),
        ("high", height, planned.height.as_ref()),
    ];
    sides
        .into_iter()
        .filter_map(|(side, cells, want)| {
            let want = want?;
            let fits = (want.least..=want.most).contains(&cells);
            (!fits).then(|| {
                format!(
                    "{named} is {cells} cells {side}, but it is planned {} {side}: {}.",
                    want.most, want.why
                )
            })
        })
        .collect()
}

/// What a layout's code is told of how big it is planned:
/// ` It is 16 cells wide (its description places things up to column 15,
/// counting from 0).`; empty when nothing says.
pub(crate) fn size_words(planned: &PlannedSize) -> String {
    let sides = [("wide", &planned.width), ("high", &planned.height)];
    let told: Vec<String> = sides
        .into_iter()
        .filter_map(|(side, want)| {
            let want = want.as_ref()?;
            let counting = match want.least == want.most {
                true => "",
                false => ", counting from 0",
            };
            Some(format!(
                "{} cells {side} ({}{counting})",
                want.most, want.why
            ))
        })
        .collect();
    match told.is_empty() {
        true => String::new(),
        false => format!(" It is {}.", told.join(" and ")),
    }
}

/// What a layout's code is told of the tile set `set` it is drawn from.
pub(crate) fn tiles_words(set: &TileSetOf) -> String {
    let key = &set.key;
    match set.names.is_empty() {
        false => format!(
            " It is drawn from {key}: its legend names each tile exactly as {key} does (or by \
             its place from 0), and an empty cell \"empty\". Its tiles, in order: {}.",
            set.words()
        ),
        true => format!(
            " It is drawn from {key}, which names no tiles: its legend gives each tile by its \
             place from 0, and an empty cell \"empty\". Its tiles, in order: {}.",
            set.words()
        ),
    }
}

impl Service {
    /// The tile set `item` links to, the first item it links to that is
    /// one ([`TileSetOf::of`]).
    pub(crate) fn tile_set_of(&self, item: &ItemRecord) -> Option<TileSetOf> {
        item.refs.iter().find_map(|link| {
            let key = ItemKey {
                kind: link.kind.clone(),
                id: link.id.clone(),
            };
            let set = self.store.load_item(&key).ok().flatten()?;
            TileSetOf::of(&set)
        })
    }

    /// What the code that writes `item`'s layout is told beyond its path:
    /// the tile set it is drawn from and the size it is planned at; empty
    /// when nothing says either.
    pub(crate) fn layout_words(&self, item: &ItemRecord) -> String {
        let tiles = self.tile_set_of(item).map(|set| tiles_words(&set));
        let size = size_words(&planned_size(&item.fields));
        format!("{}{size}", tiles.unwrap_or_default())
    }

    /// The gaps in the project's layouts, a line each: each grid JSON part
    /// of an item of its own kinds whose legend names tiles its linked tile
    /// set hasn't ([`legend_gaps`]) or whose size isn't the one planned
    /// ([`size_gaps`]).
    pub(crate) fn layout_gaps(&self) -> Vec<String> {
        let Ok((catalog, _)) = self.kinds() else {
            return Vec::new();
        };
        let own = self.seen().kinds;
        let items = self.store.load_all_items().unwrap_or_default();
        let live = items.into_iter().filter(|item| item.tombstone.is_none());
        let mut lines = Vec::new();
        for item in live.filter(|item| own.contains(&item.kind.to_string())) {
            let kind = item.kind.as_str();
            let laid = item.parts.iter().filter(|part| {
                catalog.slot(kind, &part.slot).is_some_and(|slot| {
                    crate::data_parts::is_json(&slot.accepts) && crate::data_parts::is_grid(slot)
                })
            });
            for part in laid {
                let read = std::fs::read(self.project.root.join(part.path.as_str()));
                let Some(doc) = read
                    .ok()
                    .and_then(|bytes| serde_json::from_slice(&bytes).ok())
                else {
                    continue;
                };
                let named = format!("{}'s {}", item.key(), part.slot);
                if let Some(set) = self.tile_set_of(&item) {
                    lines.extend(legend_gaps(&doc, &named, &set));
                }
                lines.extend(size_gaps(&doc, &named, &planned_size(&item.fields)));
            }
        }
        lines
    }
}

#[cfg(test)]
mod tests;
