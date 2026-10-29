//! Tile sets and legends: which tile a tile map's cell holds, and where
//! that tile's picture is.
//!
//! **A cell's tile.** A cell's value names its tile through the map's
//! legend, which is the data's own, never a panel's (so painting writes
//! only values the project's code reads): its part's `legend` or
//! `tile_legend` member, or, for an item's grid field, the item's field
//! of that name. `legend[value]` is a tile's name, a tile's place in the
//! set (a number from 0), or empty (`null`, `""` or one of
//! [`EMPTY_NAMES`]). A name is the tile the set calls that (its
//! `tile_names` field, in tile order, else the part's `tile_order` or
//! `tile_names` member); when neither names them, the names are its tiles
//! in the legend's order: the legend's first name (by value, numbers in
//! number order) is the set's first tile, the next new name its second,
//! and so on. A legend may instead list its tiles by id
//! (`[{id: sky, ...}, {id: empty, kind: empty}]`): each id is the value a
//! cell holds for the tile of that name, named in the list's order, and
//! one of kind `empty` is an empty cell. In a map of characters a character no legend names is a
//! tile of its own (`.` and a space are empty); in a map of lists a value
//! the legend does not name is unknown, except an empty name, which is
//! empty. With no legend, a listed number is a tile's place, `null`, an
//! empty name or a negative number is empty, and a text is a tile's key,
//! else its name.
//!
//! **What painting writes follows the cells.** With a legend, a tile is
//! written as the value the legend gives it, and erasing writes the
//! legend's empty value. With none, a map of numbers writes a tile's place
//! and a map of texts its name (else its key, in a map of keys); erasing
//! writes the empty value the cells already hold (the first, row by row:
//! `"empty"`, `""`, `-1`, `null`), else, in a map of texts, the empty name
//! the tiles' names list, else `null`.
//!
//! **The set's tiles.** The tile set is what the map's tile link points
//! at, each linked item in turn: its pictures in the `tile_asset` slot
//! (else its first slot with a picture), each picture one tile; a lone
//! picture bigger than one tile (the item's `tile_size` field, a number
//! or `WxH`, else the `tile_size` prop, else the map's own `tile_size`) is
//! an atlas, cut into a grid of tiles read left to right, top to bottom
//! (Godot's atlas order); an item with no picture is one tile itself.

use std::collections::HashMap;

use panel_spec::slice::SliceItem;
use serde_json::{Map, Value, json};

/// The legend names that are an empty cell, besides `null` and `""`.
pub const EMPTY_NAMES: [&str; 4] = ["empty", "none", "blank", "air"];
/// The characters that are empty cells when no legend says otherwise.
pub const BLANKS: [char; 2] = ['.', ' '];
/// The slot a tile's picture is in when nothing names one.
pub const CONTENT: &str = "content";

/// One tile of a set: whose picture it is, and which part of it.
#[derive(Debug, Clone, PartialEq)]
pub struct Tile {
    /// The item whose picture it is.
    pub item: String,
    /// The picture's address in the item (`tiles`, `tiles#3`).
    pub slot: String,
    /// The cell of an atlas it is, as fractions of the picture
    /// (`[left, top, right, bottom]`); `None` for the whole picture.
    pub cell: Option<[f32; 4]>,
    /// What the set calls it, when it names it.
    pub name: Option<String>,
}

impl Tile {
    /// Where in its picture it is, as texture coordinates: its atlas
    /// cell, else the whole picture.
    pub fn uv(&self) -> egui::Rect {
        let [left, top, right, bottom] = self.cell.unwrap_or([0.0, 0.0, 1.0, 1.0]);
        egui::Rect::from_min_max(egui::pos2(left, top), egui::pos2(right, bottom))
    }
}

/// A map's tiles, in place order.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct TileSet {
    /// The tiles.
    pub tiles: Vec<Tile>,
}

/// A tile's size in pixels, from a field or prop: a number (square) or
/// `WxH`.
pub fn tile_size(value: Option<&Value>) -> Option<[u32; 2]> {
    let side = |value: f64| (value >= 1.0).then_some(value as u32);
    match value? {
        Value::Number(number) => side(number.as_f64().unwrap_or_default()).map(|side| [side, side]),
        Value::String(text) => {
            let (w, h) = text.split_once(['x', 'X'])?;
            Some([side(w.trim().parse().ok()?)?, side(h.trim().parse().ok()?)?])
        }
        _ => None,
    }
}

/// The tile size an item says it has: its `tile_size` field, else its
/// `tile_width` and `tile_height`.
pub(crate) fn item_tile_size(item: &SliceItem) -> Option<[u32; 2]> {
    tile_size(item.fields.get("tile_size")).or_else(|| {
        let w = tile_size(item.fields.get("tile_width"))?;
        let h = tile_size(item.fields.get("tile_height"))?;
        Some([w[0], h[0]])
    })
}

/// The slot an item's tiles are in: `asset`, else its first slot with a
/// picture, else [`CONTENT`].
fn tile_slot<'a>(item: &'a SliceItem, asset: Option<&'a str>) -> &'a str {
    asset
        .or_else(|| {
            item.parts
                .iter()
                .find(|part| {
                    part.mime
                        .as_deref()
                        .is_some_and(|mime| mime.starts_with("image/"))
                })
                .map(|part| part.slot.as_str())
        })
        .unwrap_or(CONTENT)
}

/// How far inside its cell an atlas tile is sampled, in texels: drawn
/// scaled, a cell sampled to its very edge picks up its neighbour's
/// pixels as a seam.
pub const CELL_INSET: f32 = 0.5;

/// The atlas cells of a `size` picture cut into `tile` tiles, read left to
/// right, top to bottom, each [`CELL_INSET`] inside its edges; none when
/// the picture is one tile or less.
pub fn atlas_cells(size: [u32; 2], tile: [u32; 2]) -> Vec<[f32; 4]> {
    let across = size[0] / tile[0].max(1);
    let down = size[1] / tile[1].max(1);
    if across * down <= 1 {
        return Vec::new();
    }
    let (w, h) = (size[0] as f32, size[1] as f32);
    let mut cells = Vec::new();
    for row in 0..down {
        for col in 0..across {
            let left = ((col * tile[0]) as f32 + CELL_INSET) / w;
            let top = ((row * tile[1]) as f32 + CELL_INSET) / h;
            let right = (((col + 1) * tile[0]) as f32 - CELL_INSET) / w;
            let bottom = (((row + 1) * tile[1]) as f32 - CELL_INSET) / h;
            cells.push([left, top, right, bottom]);
        }
    }
    cells
}

impl TileSet {
    /// The tiles of the items `keys` names (a key's item from `items`
    /// when it is there, else a tile of its own in `asset`, or
    /// [`CONTENT`]), each cut as the module says, with `fallback` the tile
    /// size of an item that says none and `size` each picture's size.
    pub fn of(
        keys: &[String],
        items: &[&SliceItem],
        asset: Option<&str>,
        fallback: Option<[u32; 2]>,
        size: &dyn Fn(&str, &str) -> Option<[u32; 2]>,
    ) -> Self {
        let mut tiles = Vec::new();
        for key in keys {
            let Some(item) = items.iter().find(|item| &item.key == key) else {
                tiles.push(Tile {
                    item: key.clone(),
                    slot: asset.unwrap_or(CONTENT).to_owned(),
                    cell: None,
                    name: None,
                });
                continue;
            };
            let slot = tile_slot(item, asset);
            let names: Vec<String> = item
                .fields
                .get("tile_names")
                .and_then(Value::as_array)
                .map(|names| {
                    names
                        .iter()
                        .map(|name| name.as_str().unwrap_or_default().to_owned())
                        .collect()
                })
                .unwrap_or_default();
            let start = tiles.len();
            let pictures = item.pictures(slot);
            let cut = match pictures.as_slice() {
                [(address, _)] => item_tile_size(item)
                    .or(fallback)
                    .zip(size(&item.key, address))
                    .map(|(tile, size)| atlas_cells(size, tile))
                    .unwrap_or_default(),
                _ => Vec::new(),
            };
            match (pictures.as_slice(), cut.is_empty()) {
                // With no pictures (yet), a tile for each name it gives,
                // else the item is one tile (live run 12's set named its
                // twelve tiles, made none, and was one tile called the
                // first name).
                ([], _) => tiles.extend((0..names.len().max(1)).map(|_| Tile {
                    item: item.key.clone(),
                    slot: slot.to_owned(),
                    cell: None,
                    name: None,
                })),
                ([(address, _)], false) => tiles.extend(cut.into_iter().map(|cell| Tile {
                    item: item.key.clone(),
                    slot: address.clone(),
                    cell: Some(cell),
                    name: None,
                })),
                (many, _) => tiles.extend(many.iter().map(|(address, _)| Tile {
                    item: item.key.clone(),
                    slot: address.clone(),
                    cell: None,
                    name: None,
                })),
            }
            for (tile, name) in tiles[start..].iter_mut().zip(names) {
                tile.name = (!name.is_empty()).then_some(name);
            }
        }
        Self { tiles }
    }

    /// The names of the set's tiles, by place (`""` for one it doesn't
    /// name); empty when it names none.
    pub fn names(&self) -> Vec<String> {
        if self.tiles.iter().all(|tile| tile.name.is_none()) {
            return Vec::new();
        }
        self.tiles
            .iter()
            .map(|tile| tile.name.clone().unwrap_or_default())
            .collect()
    }
}

/// Whether a legend's `value` makes a cell empty.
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

/// A cell's value as a legend names it: a whole number as its digits, a
/// text as itself; `None` for `null` and anything else.
pub fn value_text(value: &Value) -> Option<String> {
    match value {
        Value::Number(number) => Some(
            number
                .as_i64()
                .map_or_else(|| number.to_string(), |n| n.to_string()),
        ),
        Value::String(text) => Some(text.clone()),
        _ => None,
    }
}

/// What a legend says of one value.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mark {
    /// The value, as text (a character, in a map of characters).
    pub value: String,
    /// The tile's place it stands for; `None` for an empty cell.
    pub tile: Option<usize>,
    /// The name the legend gives it, when it gives one.
    pub name: Option<String>,
}

/// What the values of a map stand for.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Legend {
    /// Each value the legend names, in its order (numbers in number
    /// order, then the rest).
    pub marks: Vec<Mark>,
    /// Whether the map has a legend of its own (else, in a map of lists,
    /// values are places and keys).
    pub given: bool,
    /// Each value's place in `marks`, so a cell is found at once.
    places: HashMap<String, usize>,
}

impl Legend {
    /// The legend `given` (a legend map) states, its names placed by
    /// `order` (else as they first come), followed, in a map of
    /// characters (`text`), by each other character of `cells` as a tile
    /// of its own (or empty, for a blank).
    pub fn of(
        given: Option<&Map<String, Value>>,
        order: &[String],
        cells: &mut dyn Iterator<Item = String>,
        text: bool,
    ) -> Self {
        let mut names: Vec<String> = order.to_vec();
        let mut place = |name: &str| match names.iter().position(|known| known == name) {
            Some(at) => at,
            None => {
                names.push(name.to_owned());
                names.len() - 1
            }
        };
        let mut entries: Vec<(&String, &Value)> = given.into_iter().flatten().collect();
        entries.sort_by_key(|(value, _)| value.trim().parse::<i64>().map_or((1, 0), |n| (0, n)));
        let mut legend = Legend {
            given: given.is_some(),
            ..Legend::default()
        };
        for (value, means) in entries {
            if text && value.chars().count() != 1 {
                continue;
            }
            let (tile, name) = match means {
                _ if is_empty_name(means) => (None, means.as_str().map(str::to_owned)),
                Value::Number(number) => (number.as_u64().map(|at| at as usize), None),
                Value::String(name) => (Some(place(name)), Some(name.clone())),
                _ => (None, None),
            };
            legend.push(value.clone(), tile, name);
        }
        if text {
            for mark in cells {
                if !legend.places.contains_key(&mark) {
                    let blank = mark.chars().all(|c| BLANKS.contains(&c));
                    let tile = (!blank).then(|| place(&mark));
                    legend.push(mark, tile, None);
                }
            }
        }
        legend
    }

    /// Add what `value` stands for.
    fn push(&mut self, value: String, tile: Option<usize>, name: Option<String>) {
        self.places.insert(value.clone(), self.marks.len());
        self.marks.push(Mark { value, tile, name });
    }

    /// What the legend says of `value`, when it names it.
    pub fn get(&self, value: &str) -> Option<&Mark> {
        self.places.get(value).map(|&at| &self.marks[at])
    }

    /// The tile's place `value` stands for; `None` for an empty cell, or
    /// one the legend doesn't name.
    pub fn tile(&self, value: &str) -> Option<usize> {
        self.get(value).and_then(|mark| mark.tile)
    }

    /// The value that stands for the tile at `tile` (`None`: an empty
    /// cell), the first the legend gives; `None` when it gives none.
    pub fn value_of(&self, tile: Option<usize>) -> Option<&str> {
        self.marks
            .iter()
            .find(|mark| mark.tile == tile)
            .map(|mark| mark.value.as_str())
    }

    /// The tiles the legend names, each once, by place, with the first
    /// value that stands for it.
    pub fn tiles(&self) -> Vec<(usize, &Mark)> {
        let mut tiles: Vec<(usize, &Mark)> = Vec::new();
        for mark in &self.marks {
            if let Some(tile) = mark.tile
                && !tiles.iter().any(|(known, _)| *known == tile)
            {
                tiles.push((tile, mark));
            }
        }
        tiles.sort_by_key(|(tile, _)| *tile);
        tiles
    }
}

/// `text`, a legend's value, as a list cell holds it: a whole number when
/// it is one and the map's cells are numbers (`numeric`), else the text.
pub fn typed(text: &str, numeric: bool) -> Value {
    match text.trim().parse::<i64>() {
        Ok(number) if numeric => json!(number),
        _ => json!(text),
    }
}

#[cfg(test)]
mod tests;
