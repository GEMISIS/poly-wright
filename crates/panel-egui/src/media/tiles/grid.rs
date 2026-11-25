//! A tile map's grid, read one way: by its part's contract.
//!
//! With a `part` prop the grid is that part's file, which must hold to
//! `tile_map@1` ([`panel_spec::contract::tile_map`]): read by
//! [`TileMap::read`] against the item's spec of the part, its cells
//! naming tiles of the linked tile set's sheet ([`Sheet`]). With none, it
//! is an item's field (`cells_from`, [`CELLS`] by default), a bound field
//! or a value holding the same rows: each a list of cells, each a tile's
//! name or `null` for an empty cell. Nothing else is read as a grid: a
//! file or field of any other shape, a part with no contract or another,
//! or a spec that isn't complete is [`Unreadable`], with its problems,
//! never reinterpreted.
//!
//! The tile set is the item the map links to through `tiles_via_link`,
//! else through the ref its spec's `tileset` names ([`link_of`]); with
//! neither, none is linked. Its spec is the legend: a cell holds a tile's
//! `name`, painting writes it, and erasing writes `null`.

use panel_spec::contract::tile_map::{MapSpec, TileMap};
use panel_spec::contract::{self, Contract, ContractError, Linked};
use panel_spec::slice::{ModelSlice, Mutation, SliceItem};
use serde_json::{Value, json};

use super::entities::{self, Entity};
use crate::media::contracted::{id_of, slot_holding, spec_of};
use crate::media::is_made;
use crate::media::tileset::{Picture, Sheet};
use crate::view::{Props, ViewHost};

/// The field a grid is in when `cells_from` names none.
pub const CELLS: &str = "cells";
/// Where a tile map's rows are in its file.
pub const GRID: &str = "/grid";

/// Where painting a grid writes.
#[derive(Debug, Clone, PartialEq)]
pub enum Target {
    /// An item's field, at a JSON Pointer.
    Field {
        /// The item's key.
        item: String,
        /// The pointer to the rows.
        path: String,
    },
    /// A tile map part's file: its rows are at [`GRID`].
    Part {
        /// The item's key.
        item: String,
        /// The part's slot.
        slot: String,
    },
    /// Nowhere: a value bound on its own.
    Nowhere,
}

impl Target {
    /// The change that sets the value `below` the rows (`/2/5`, or `""`
    /// for the rows themselves) to `value`.
    fn write(&self, below: &str, value: Value) -> Option<Mutation> {
        match self {
            Target::Field { item, path } => Some(Mutation::SetField {
                item: item.clone(),
                path: format!("{path}{below}"),
                value,
            }),
            Target::Part { item, slot } => Some(Mutation::SetPartValue {
                item: item.clone(),
                slot: slot.clone(),
                path: format!("{GRID}{below}"),
                value,
            }),
            Target::Nowhere => None,
        }
    }
}

/// What one cell holds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Look {
    /// Nothing: `null`.
    Empty,
    /// The linked sheet's tile at this place.
    Tile(usize),
    /// A tile by name, with no sheet linked to draw it from.
    Named(String),
}

/// One tile a palette offers: a tile of the sheet's spec.
#[derive(Debug, Clone, PartialEq)]
pub struct Swatch {
    /// Its place in the sheet.
    pub tile: usize,
    /// What painting it writes into a cell: its name.
    pub value: Value,
    /// Its name.
    pub name: String,
}

impl Swatch {
    /// What a person calls it.
    pub fn label(&self) -> String {
        format!("Tile {}", self.name)
    }
}

/// A grid as a tile map shows it.
#[derive(Debug, Clone, PartialEq)]
pub struct Grid<'a> {
    /// The item it belongs to, when it is one item's.
    pub item: Option<&'a SliceItem>,
    /// Where painting writes.
    pub target: Target,
    /// Its rows from the top, each cell a tile's name or empty.
    pub cells: Vec<Vec<Option<String>>>,
    /// The tile set's sheet it draws from, when one is linked.
    pub sheet: Option<Sheet>,
    /// What it says of its tile set: none linked, not made, or not its
    /// spec's grid.
    pub note: Option<String>,
    /// What is placed on it (a part's map).
    pub entities: Vec<Entity>,
    /// The kinds of thing that may be placed on it: the ones its part's
    /// spec names, in its order; none for a field's grid.
    pub places: Vec<String>,
}

/// Why a grid can't be shown, and how it can be started over.
#[derive(Debug, Clone, PartialEq)]
pub struct Unreadable {
    /// Its problems; none for a part not made yet.
    pub errors: Vec<ContractError>,
    /// The one change that starts it over empty, at its spec's size on
    /// the linked set: a [`Mutation::StartPart`] for a part not made, a
    /// [`Mutation::SetPartValue`] of the whole file for one that is.
    /// `None` when it can't be (a field, an incomplete spec, no set).
    pub start: Option<Box<Mutation>>,
}

impl Unreadable {
    /// A part not made yet.
    pub fn is_unmade(&self) -> bool {
        self.errors.is_empty()
    }
}

/// What a grid view shows of a slice.
pub type Read<'a> = Result<Grid<'a>, Unreadable>;

/// The link `item`'s map draws its tiles through: the `tiles_via_link`
/// prop, else the `tileset` its part's spec names (the `part` prop's, else
/// its first map's); `None` when neither names one.
pub fn link_of(item: &SliceItem, props: &Props<'_>) -> Option<String> {
    if let Some(link) = props.str("tiles_via_link") {
        return Some(link.to_owned());
    }
    let named = props.str("part").and_then(|slot| item.specs.get(slot));
    let spec = named.or_else(|| slot_holding(item, Contract::TileMap).map(|(_, spec)| spec));
    let link = spec.and_then(|spec| spec.spec.get("tileset")?.as_str())?;
    Some(link.to_owned())
}

/// The sheet `item`'s map draws from through `link` (none when nothing
/// names one), among `linked`, with what it says of it; the link's
/// target's id even when its sheet isn't there.
fn linked_sheet(
    item: &SliceItem,
    link: Option<&str>,
    linked: Option<&ModelSlice>,
    host: &dyn ViewHost,
) -> (Option<Sheet>, Option<String>, Option<String>) {
    let Some(link) = link else {
        let note = "No tile set is linked: its map's spec names no tileset ref, and no \
                    tiles_via_link prop names a link"
            .to_owned();
        return (None, Some(note), None);
    };
    let Some(key) = item.refs.get(link).and_then(|keys| keys.first()) else {
        let note = format!("No tile set is linked ({link}): link one to paint with its tiles");
        return (None, Some(note), None);
    };
    let id = Some(id_of(key).to_owned());
    let found = match linked {
        Some(ModelSlice::Collection { items }) => items.iter().find(|one| &one.key == key),
        _ => None,
    };
    let Some(set) = found else {
        return (None, None, id);
    };
    let size = |item: &str, slot: &str| host.image_size(item, slot);
    let note = |text: String| Some(format!("{key}: {text}"));
    match Sheet::of(set, &size) {
        None => (None, note("holds no tile sheet".to_owned()), id),
        Some(Err(errors)) => {
            let why = errors.first().map(ToString::to_string).unwrap_or_default();
            (None, note(format!("its spec isn't complete: {why}")), id)
        }
        Some(Ok(sheet)) => {
            let said = match &sheet.picture {
                Picture::NotItsGrid(errors) => {
                    let why = errors
                        .first()
                        .map(|error| format!(": it is {}, not {}", error.actual, error.expected))
                        .unwrap_or_default();
                    note(format!(
                        "its sheet is not its spec's grid, so it isn't cut{why}"
                    ))
                }
                Picture::NotMade => note("its sheet is not made yet".to_owned()),
                Picture::Cut | Picture::Unknown => None,
            };
            (Some(sheet), said, id)
        }
    }
}

/// The grid `slice` holds, read as the module says, with the field or
/// part the props name; the tile link's items are `linked`, their
/// pictures' sizes the `host`'s. `None` for a slice no grid is.
pub fn grid_of<'a>(
    slice: &'a ModelSlice,
    props: &Props<'_>,
    linked: Option<&ModelSlice>,
    host: &dyn ViewHost,
) -> Option<Read<'a>> {
    let (item, rows, target) = match slice {
        ModelSlice::Item { item } => {
            if let Some(slot) = props.str("part") {
                return Some(part_grid(item, slot, props, linked, host));
            }
            let field = props.str("cells_from").unwrap_or(CELLS);
            let target = Target::Field {
                item: item.key.clone(),
                path: format!("/{field}"),
            };
            (Some(item), item.fields.get(field), target)
        }
        ModelSlice::Field { item, path, value } => {
            let target = Target::Field {
                item: item.clone(),
                path: path.clone(),
            };
            (None, Some(value), target)
        }
        ModelSlice::Value { value } => (None, Some(value), Target::Nowhere),
        _ => return None,
    };
    let (sheet, note, _) = match item {
        Some(item) => linked_sheet(item, link_of(item, props).as_deref(), linked, host),
        None => (None, None, None),
    };
    let names = sheet.as_ref().map(Sheet::names);
    let at = match &target {
        Target::Field { path, .. } => path.clone(),
        _ => String::new(),
    };
    let cells = match rows.map(|rows| rows_of(rows, names.as_deref())) {
        None => Vec::new(),
        Some(Ok(cells)) => cells,
        Some(Err(errors)) => {
            let errors = errors.into_iter().map(|e| e.under(&at)).collect();
            return Some(Err(Unreadable {
                errors,
                start: None,
            }));
        }
    };
    Some(Ok(Grid {
        item,
        target,
        cells,
        sheet,
        note,
        entities: Vec::new(),
        places: Vec::new(),
    }))
}

/// The rows of a grid field, `value`: lists of cells, each a tile's name
/// (one of `names`, when a sheet is linked) or `null`; every problem
/// when it is not.
fn rows_of(
    value: &Value,
    names: Option<&[String]>,
) -> Result<Vec<Vec<Option<String>>>, Vec<ContractError>> {
    let schema =
        json!({"type": "array", "items": {"type": "array", "items": {"type": ["string", "null"]}}});
    let errors = contract::from_schema(panel_spec::schema::validate(&schema, value), value);
    if !errors.is_empty() {
        return Err(errors
            .into_iter()
            .map(|error| error.fix("hold rows of tile names, null for an empty cell"))
            .collect());
    }
    let rows: Vec<Vec<Option<String>>> = serde_json::from_value(value.clone()).unwrap_or_default();
    let Some(names) = names else {
        return Ok(rows);
    };
    let mut errors = Vec::new();
    for (row, cells) in rows.iter().enumerate() {
        for (col, cell) in cells.iter().enumerate() {
            if let Some(name) = cell.as_ref().filter(|name| !names.contains(name)) {
                errors.push(
                    ContractError::new(
                        &format!("/{row}/{col}"),
                        format!("null or one of the tile set's tiles ({})", names.join(", ")),
                        format!("{name:?}"),
                    )
                    .fix("name a tile of the linked tile set, or null for an empty cell"),
                );
            }
        }
    }
    match errors.is_empty() {
        true => Ok(rows),
        false => Err(errors),
    }
}

/// The map in `item`'s part `slot`, held to `tile_map@1`.
fn part_grid<'a>(
    item: &'a SliceItem,
    slot: &str,
    props: &Props<'_>,
    linked: Option<&ModelSlice>,
    host: &dyn ViewHost,
) -> Read<'a> {
    let unreadable = |errors| Unreadable {
        errors,
        start: None,
    };
    let resolved = spec_of(item, slot, Contract::TileMap).map_err(unreadable)?;
    let Some(spec) = MapSpec::of(resolved) else {
        let error = ContractError::new("", "a tile_map@1 spec", "one it can't read")
            .fix("give the map's spec its width, height and tileset");
        return Err(unreadable(vec![error]));
    };
    let (sheet, note, set) = linked_sheet(item, link_of(item, props).as_deref(), linked, host);
    let start = |made: bool| {
        let value = item
            .starts
            .get(slot)
            .cloned()
            .or_else(|| set.as_deref().map(|id| spec.empty(id)))?;
        Some(Box::new(match made {
            false => Mutation::StartPart {
                item: item.key.clone(),
                slot: slot.to_owned(),
                value,
            },
            true => Mutation::SetPartValue {
                item: item.key.clone(),
                slot: slot.to_owned(),
                path: String::new(),
                value,
            },
        }))
    };
    // The first file is what is meant: a tile map's slot holds its one
    // picture.
    let part = item.first_part(slot).filter(|part| is_made(part));
    let Some(part) = part else {
        return Err(Unreadable {
            errors: Vec::new(),
            start: start(false),
        });
    };
    let Some(doc) = part.value.as_ref() else {
        let error = ContractError::new("", "a JSON tile map", "a file that isn't JSON")
            .fix("start it again as an empty map");
        return Err(Unreadable {
            errors: vec![error],
            start: start(true),
        });
    };
    let linked = Linked {
        tiles: sheet.as_ref().map(Sheet::names),
        ..Linked::default()
    };
    let map = TileMap::read(doc, resolved, &linked).map_err(|errors| Unreadable {
        errors,
        start: start(true),
    })?;
    Ok(Grid {
        item: Some(item),
        target: Target::Part {
            item: item.key.clone(),
            slot: slot.to_owned(),
        },
        entities: entities::entities_of(&map),
        places: spec.entities.iter().map(|one| one.name.clone()).collect(),
        cells: map.grid,
        sheet,
        note,
    })
}

impl Grid<'_> {
    /// Rows and columns: the longest row's length.
    pub fn size(&self) -> [usize; 2] {
        let cols = self.cells.iter().map(Vec::len).max().unwrap_or(0);
        [self.cells.len(), cols]
    }

    /// How many cells row `row` has.
    pub fn width(&self, row: usize) -> usize {
        self.cells.get(row).map_or(0, Vec::len)
    }

    /// The tile name the cell `[row, col]` holds; none when it is empty
    /// or not there.
    pub fn name(&self, row: usize, col: usize) -> Option<&str> {
        self.cells.get(row)?.get(col)?.as_deref()
    }

    /// What the cell `[row, col]` holds.
    pub fn look(&self, row: usize, col: usize) -> Look {
        let Some(name) = self.name(row, col) else {
            return Look::Empty;
        };
        let place = self.sheet.as_ref().and_then(|sheet| sheet.spec.place(name));
        place.map_or_else(|| Look::Named(name.to_owned()), Look::Tile)
    }

    /// What hovering the cell `[row, col]` says: its tile's name and what
    /// stands on it; none for an empty cell with nothing on it.
    pub fn tip(&self, [row, col]: [usize; 2]) -> Option<String> {
        let on = self.entities.iter().filter(|one| one.cell == [row, col]);
        let all: Vec<String> = self
            .name(row, col)
            .map(str::to_owned)
            .into_iter()
            .chain(on.map(|one| one.label.clone()))
            .collect();
        (!all.is_empty()).then(|| all.join(" · "))
    }

    /// The tiles a palette offers: the sheet's, in its spec's order, each
    /// writing its name; none with no sheet.
    pub fn palette(&self) -> Vec<Swatch> {
        let tiles = self.sheet.iter().flat_map(|sheet| &sheet.spec.tiles);
        tiles
            .enumerate()
            .map(|(tile, spec)| Swatch {
                tile,
                value: json!(spec.name),
                name: spec.name.clone(),
            })
            .collect()
    }

    /// The one change that sets each of `cells` to `value` (a tile's
    /// name, or `null`): the cell alone when one changes, its row when
    /// they are all in one row, else all the rows. None when no cell there
    /// changes, or the grid can't be written.
    pub fn paint(&self, cells: &[[u32; 2]], value: &Value) -> Option<Mutation> {
        let mut changed: Vec<[usize; 2]> = Vec::new();
        for &[row, col] in cells {
            let at = [row as usize, col as usize];
            let there = at[1] < self.width(at[0]);
            if there && !changed.contains(&at) && self.holds(at) != *value {
                changed.push(at);
            }
        }
        let first = *changed.first()?;
        if changed.len() == 1 {
            let [row, col] = first;
            return self.target.write(&format!("/{row}/{col}"), value.clone());
        }
        let mut rows: Vec<Vec<Value>> = self
            .cells
            .iter()
            .map(|row| row.iter().map(|cell| json!(cell)).collect())
            .collect();
        for &[row, col] in &changed {
            rows[row][col] = value.clone();
        }
        if changed.iter().all(|at| at[0] == first[0]) {
            let row = first[0];
            return self
                .target
                .write(&format!("/{row}"), Value::Array(rows.swap_remove(row)));
        }
        let all = rows.into_iter().map(Value::Array).collect();
        self.target.write("", Value::Array(all))
    }

    /// The one change that moves the thing placed at `pointer`
    /// (`/entities/2`) to the cell `to` (`[row, col]`): the entity with
    /// its new `x` and `y`. None when it is not there, stays put, or the
    /// map is no part.
    pub fn move_entity(&self, pointer: &str, to: [u32; 2]) -> Option<Mutation> {
        let Target::Part { item, slot } = &self.target else {
            return None;
        };
        let entity = self.entities.iter().find(|one| one.pointer() == pointer)?;
        let value = entity.moved(to)?;
        Some(Mutation::SetPartValue {
            item: item.clone(),
            slot: slot.clone(),
            path: pointer.to_owned(),
            value,
        })
    }

    /// The value the cell `[row, col]` (one that is there) holds.
    fn holds(&self, [row, col]: [usize; 2]) -> Value {
        json!(self.cells[row][col])
    }
}
