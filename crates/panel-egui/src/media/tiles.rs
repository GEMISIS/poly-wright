//! `view.tile_grid`: a tile map, each cell drawn as its tile.
//!
//! The rows of cells are an item's grid field (`cells_from`, `cells` by
//! default) or, with a `part` prop, a JSON part's content (the whole value
//! when it is a list of rows, else its `cells_from` member, else the first
//! of [`GRID_MEMBERS`] that is a list): a level's layout file, say. A row
//! is a list of cells or a string of one character per cell. Which tile a
//! cell holds, and where that tile's picture is (a tile set's separate
//! files, or the cells of one atlas sheet), follows one rule, the
//! legend's ([`crate::media::tileset`]): the cells show their tiles'
//! pictures, an empty cell shows nothing, and a tile with no picture yet
//! is a swatch marked with the cell's value.
//!
//! With `ctl.tile_paint` (and a tile in hand) a press, or a drag over
//! cells, is one paint gesture: the cells it passed are reported once,
//! when it ends, and drawn with the tile in hand until the map shows
//! them; else with `ctl.select_region` a drag selects a range of cells;
//! else with `ctl.navigate` it pans. A secondary drag pans and a pinch
//! zooms. Where it paints, a press on a thing placed on the map
//! ([`entities`]) drags it to another cell ([`drag`]).

use egui::{Color32, Painter, PointerButton, Pos2, Rect, Sense, Stroke, Ui, pos2, vec2};
use panel_spec::slice::{ModelSlice, Mutation, Region, SliceItem};
use serde_json::{Map, Value, json};

use crate::media::canvas::{UNDER, controls_row, navigate, tool};
use crate::media::tileset::{
    CONTENT, Legend, TileSet, is_empty_name, tile_size, typed, value_text,
};
use crate::media::{NOT_MADE, is_made, well};
use crate::states;
use crate::theme::Theme;
use crate::view::{ComponentState, Props, ViewComponent, ViewCx, ViewHost, ViewResponse};
use crate::views::flow;

/// A cell's side at zoom 1 when the `cell_size` prop names none.
pub const CELL: f32 = 32.0;
/// The tallest the grid gets.
pub const MAX_HEIGHT: f32 = 480.0;
/// The members of a JSON part looked in for its rows, first found first,
/// when `cells_from` names none.
pub const GRID_MEMBERS: [&str; 6] = ["cells", "tiles", "grid", "rows", "layout", "map"];
/// The members of a JSON part (or the fields of an item, for a grid
/// field) looked in for its legend.
pub const LEGEND_MEMBERS: [&str; 2] = ["legend", "tile_legend"];
/// The members of a JSON part looked in for its tiles' names in tile
/// order, when the tile set names none.
pub const ORDER_MEMBERS: [&str; 2] = ["tile_order", "tile_names"];
/// The link a map's tiles come through when `tiles_via_link` names none.
pub const TILE_LINK: &str = "tiles";
/// The smallest cell that is marked with its value.
pub const MIN_MARKED: f32 = 12.0;
/// How long a painted cell is drawn painted while the map does not show
/// the change yet, in seconds: past that, the change was not made.
pub const PAINTED_FOR: f64 = 3.0;

/// The shortest the grid's well gets.
pub const MIN_WELL: f32 = 60.0;

/// A square cell's side at zoom 1 for a map `[rows, cols]` big in a room
/// `room` big, and the tallest its well gets. Alone in a pane with an end
/// (`alone`), the map fits the pane, as big as its width and height allow,
/// leaving [`UNDER`] for the zoom row and the tiles to paint with (live
/// run 9's level was a strip of 6 px cells); otherwise its cells are the
/// `natural` size, or less to fit the width.
pub fn fitted_cell(
    [rows, cols]: [f32; 2],
    room: egui::Vec2,
    natural: f32,
    alone: bool,
) -> (f32, f32) {
    if alone && room.y.is_finite() {
        let most = (room.y - UNDER).max(MIN_WELL);
        return ((room.x / cols).min(most / rows), most);
    }
    (natural.min(room.x / cols), MAX_HEIGHT)
}

/// `view.tile_grid`.
pub struct TileGrid;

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
    /// A JSON part's file, at a JSON Pointer into its value.
    Part {
        /// The item's key.
        item: String,
        /// The part's slot.
        slot: String,
        /// The pointer to the rows.
        path: String,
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
            Target::Part { item, slot, path } => Some(Mutation::SetPartValue {
                item: item.clone(),
                slot: slot.clone(),
                path: format!("{path}{below}"),
                value,
            }),
            Target::Nowhere => None,
        }
    }
}

/// A grid's rows.
#[derive(Debug, Clone, PartialEq)]
pub enum Rows<'a> {
    /// Lists of cells, borrowed from the slice: nothing is copied.
    Cells(Vec<&'a [Value]>),
    /// Strings of one character per cell.
    Text(Vec<Vec<char>>),
}

/// What one cell holds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Look {
    /// Nothing.
    Empty,
    /// The tile at this place in the set.
    Tile(usize),
    /// The item of this key, as a tile of its own (a map of keys).
    Item(String),
    /// A value the legend does not name.
    Unknown,
}

/// One tile a palette offers.
#[derive(Debug, Clone, PartialEq)]
pub struct Swatch {
    /// The tile's place in the set.
    pub tile: usize,
    /// What painting it writes into a cell.
    pub value: Value,
    /// Its name, when the legend or the set gives one.
    pub name: Option<String>,
}

impl Swatch {
    /// What a person calls it: its name, else its number from 1.
    pub fn label(&self) -> String {
        match &self.name {
            Some(name) => format!("Tile {name}"),
            None => format!("Tile {}", self.tile + 1),
        }
    }
}

/// A grid as a tile map shows it.
#[derive(Debug, Clone, PartialEq)]
pub struct Grid<'a> {
    /// The item it belongs to, when it is one item's.
    pub item: Option<&'a SliceItem>,
    /// Where painting writes.
    pub target: Target,
    /// The rows.
    pub rows: Rows<'a>,
    /// What its values stand for.
    pub legend: Legend,
    /// Its tiles.
    pub set: TileSet,
    /// Its tiles' names, by place: the set's, else its part's own
    /// (`tile_order`, `tile_names`); empty when neither names them.
    pub names: Vec<String>,
    /// Whether its listed cells are numbers (so a value is written as one).
    pub numeric: bool,
    /// What stands on it besides tiles, from its part (`entities`).
    pub entities: Vec<entities::Entity>,
    /// Its part's whole value, when it is a part's.
    pub part: Option<&'a Value>,
}

/// The rows in `value`: lists of cells, or, when any row is a string,
/// strings (a row that is neither is empty).
fn rows_of(value: Option<&Value>) -> Rows<'_> {
    let rows: &[Value] = value.and_then(Value::as_array).map_or(&[], Vec::as_slice);
    if rows.iter().any(Value::is_string) {
        let text = rows
            .iter()
            .map(|row| row.as_str().unwrap_or_default().chars().collect())
            .collect();
        return Rows::Text(text);
    }
    Rows::Cells(
        rows.iter()
            .map(|row| row.as_array().map_or(&[][..], Vec::as_slice))
            .collect(),
    )
}

/// Where the rows are in `doc`, a JSON part's content: the pointer to
/// them and their value (the whole of a list; else the `cells_from`
/// member, else the first of [`GRID_MEMBERS`] that is a list).
fn in_part<'a>(doc: &'a Value, props: &Props<'_>) -> (String, Option<&'a Value>) {
    if doc.is_array() {
        return (String::new(), Some(doc));
    }
    let member = props.str("cells_from").or_else(|| {
        GRID_MEMBERS
            .into_iter()
            .find(|name| doc.get(*name).is_some_and(Value::is_array))
    });
    match member {
        Some(name) => (format!("/{name}"), doc.get(name)),
        None => (String::new(), None),
    }
}

/// The names a part gives its tiles, in order: the first of
/// [`ORDER_MEMBERS`] it has, else a legend kept as a list of names (live
/// run 12's `tile_legend`) less its empty one, else the ids of a legend
/// that lists its tiles ([`listed_legend`]), in its order.
fn tile_order(doc: Option<&Value>) -> Vec<String> {
    let Some(doc) = doc else {
        return Vec::new();
    };
    let names = ORDER_MEMBERS
        .into_iter()
        .find_map(|name| doc.get(name).and_then(Value::as_array));
    if let Some(names) = names {
        return names
            .iter()
            .filter_map(|name| name.as_str().map(str::to_owned))
            .collect();
    }
    let listed = LEGEND_MEMBERS
        .into_iter()
        .find_map(|name| doc.get(name).and_then(Value::as_array));
    let names: Option<Vec<&str>> =
        listed.and_then(|entries| entries.iter().map(Value::as_str).collect());
    if let Some(names) = names {
        return names
            .into_iter()
            .filter(|name| !is_empty_name(&json!(name)))
            .map(str::to_owned)
            .collect();
    }
    listed
        .and_then(|entries| listed_legend(entries))
        .map(|legend| {
            legend
                .order
                .into_iter()
                .filter(|id| {
                    legend
                        .map
                        .get(id)
                        .is_some_and(|means| !is_empty_name(means))
                })
                .collect()
        })
        .unwrap_or_default()
}

/// The legend `member` finds: the first of [`LEGEND_MEMBERS`] that is a
/// map, or a list of tiles by id ([`listed_legend`]).
fn legend_in<'a>(member: &dyn Fn(&str) -> Option<&'a Value>) -> Option<Map<String, Value>> {
    LEGEND_MEMBERS
        .into_iter()
        .find_map(|name| match member(name)? {
            Value::Object(map) => Some(map.clone()),
            Value::Array(entries) => listed_legend(entries).map(|legend| legend.map),
            _ => None,
        })
}

/// A legend kept as a list of tiles, each an object with its `id` (else
/// `name`), the value a cell holds for it (live run 9's levels): each id
/// is the tile of that name, and one whose `kind` is `empty` (or whose id
/// is an empty name) is an empty cell, so erasing writes its id. `None`
/// when no entry has an id.
fn listed_legend(entries: &[Value]) -> Option<Listed> {
    let mut legend = Map::new();
    let mut order = Vec::new();
    for entry in entries {
        let Some(id) = ["id", "name"]
            .into_iter()
            .find_map(|key| entry.get(key)?.as_str())
        else {
            continue;
        };
        let empty = entry.get("kind").and_then(Value::as_str) == Some("empty");
        let means = match empty {
            true => Value::Null,
            false => json!(id),
        };
        legend.insert(id.to_owned(), means);
        order.push(id.to_owned());
    }
    (!legend.is_empty()).then_some(Listed { map: legend, order })
}

/// A legend kept as a list: as a legend map, and its ids in its order.
struct Listed {
    map: Map<String, Value>,
    order: Vec<String>,
}

/// The items `linked` holds (a tile map's tile set).
fn linked_items(linked: Option<&ModelSlice>) -> Vec<&SliceItem> {
    match linked {
        Some(ModelSlice::Collection { items }) => items.iter().collect(),
        _ => Vec::new(),
    }
}

/// The grid `slice` holds, with the field or part, legend and tiles the
/// props name; the tile link's items are `linked`, their pictures'
/// sizes the `host`'s.
pub fn grid_of<'a>(
    slice: &'a ModelSlice,
    props: &Props<'_>,
    linked: Option<&ModelSlice>,
    host: &dyn ViewHost,
) -> Option<Grid<'a>> {
    let (target, value, doc, item) = match slice {
        ModelSlice::Item { item } => match props.str("part") {
            Some(slot) => {
                let doc = item
                    .part_of_type(slot, "application/json")
                    .and_then(|part| part.value.as_ref());
                let (path, value) = doc.map_or((String::new(), None), |doc| in_part(doc, props));
                let target = Target::Part {
                    item: item.key.clone(),
                    slot: slot.to_owned(),
                    path,
                };
                (target, value, doc, Some(item))
            }
            None => {
                let field = props.str("cells_from").unwrap_or("cells");
                let target = Target::Field {
                    item: item.key.clone(),
                    path: format!("/{field}"),
                };
                (target, item.fields.get(field), None, Some(item))
            }
        },
        ModelSlice::Field { item, path, value } => {
            let target = Target::Field {
                item: item.clone(),
                path: path.clone(),
            };
            (target, Some(value), None, None)
        }
        ModelSlice::Value { value } => (Target::Nowhere, Some(value), None, None),
        _ => return None,
    };
    let link = props.str("tiles_via_link").unwrap_or(TILE_LINK);
    let keys = item
        .and_then(|item| item.refs.get(link))
        .map_or(&[][..], Vec::as_slice);
    let fallback = tile_size(props.value("tile_size"))
        .or_else(|| tile_size(doc.and_then(|doc| doc.get("tile_size"))));
    let set = TileSet::of(
        keys,
        &linked_items(linked),
        props.str("tile_asset"),
        fallback,
        &|item, slot| host.image_size(item, slot),
    );
    let rows = rows_of(value);
    // The legend is the data's own, never the panel's: painting then
    // writes only values the project's code reads.
    let given = match (doc, item) {
        (Some(doc), _) => legend_in(&|name| doc.get(name)),
        (None, Some(item)) if props.str("part").is_none() => {
            legend_in(&|name| item.fields.get(name))
        }
        _ => None,
    };
    let names = set.names();
    let order = match names.is_empty() {
        true => tile_order(doc),
        false => names,
    };
    let (legend, numeric) = match &rows {
        Rows::Text(text) => {
            let mut cells = text.iter().flatten().map(char::to_string);
            (Legend::of(given.as_ref(), &order, &mut cells, true), false)
        }
        Rows::Cells(cells) => {
            let all = || cells.iter().flat_map(|row| row.iter());
            let numeric = all().any(Value::is_number) || !all().any(Value::is_string);
            let legend = Legend::of(given.as_ref(), &order, &mut std::iter::empty(), false);
            (legend, numeric)
        }
    };
    let mut grid = Grid {
        item,
        target,
        rows,
        legend,
        set,
        names: order,
        numeric,
        entities: Vec::new(),
        part: doc,
    };
    if let (Some(doc), Target::Part { path, .. }) = (doc, &grid.target) {
        grid.entities = entities::entities_of(doc, path, grid.size());
    }
    Some(grid)
}

impl Grid<'_> {
    /// Rows and columns: the longest row's length.
    pub fn size(&self) -> [usize; 2] {
        match &self.rows {
            Rows::Cells(rows) => [rows.len(), rows.iter().map(|r| r.len()).max().unwrap_or(0)],
            Rows::Text(rows) => [rows.len(), rows.iter().map(Vec::len).max().unwrap_or(0)],
        }
    }

    /// How many cells row `row` has.
    fn width(&self, row: usize) -> usize {
        match &self.rows {
            Rows::Cells(rows) => rows[row].len(),
            Rows::Text(rows) => rows[row].len(),
        }
    }

    /// The value of the cell `[row, col]` (one that is there) as text: its
    /// character, number or text; `None` for anything else.
    pub fn text(&self, row: usize, col: usize) -> Option<String> {
        match &self.rows {
            Rows::Cells(rows) => value_text(&rows[row][col]),
            Rows::Text(rows) => Some(rows[row][col].to_string()),
        }
    }

    /// What hovering the cell `[row, col]` says: its tile's name (else
    /// what it holds) and what stands on it; none for an empty cell with
    /// nothing on it.
    pub fn tip(&self, [row, col]: [usize; 2]) -> Option<String> {
        let look = match col < self.width(row) {
            true => self.look(row, col),
            false => Look::Empty,
        };
        let named = |at: usize| self.names.get(at).filter(|name| !name.is_empty()).cloned();
        let name = match look {
            Look::Empty => None,
            Look::Tile(at) => named(at).or_else(|| self.text(row, col)),
            _ => self.text(row, col),
        };
        let on = self.entities.iter().filter(|one| one.cell == [row, col]);
        let all: Vec<String> = name
            .into_iter()
            .chain(on.map(|one| one.label.clone()))
            .collect();
        (!all.is_empty()).then(|| all.join(" · "))
    }

    /// What the cell `[row, col]` (one that is there) holds.
    pub fn look(&self, row: usize, col: usize) -> Look {
        let text = self.text(row, col);
        let named = |text: &str| match self.legend.get(text) {
            Some(mark) => mark.tile.map_or(Look::Empty, Look::Tile),
            None => Look::Unknown,
        };
        match (&self.rows, text) {
            // So is an empty name the legend gives no tile.
            (Rows::Cells(rows), _) if self.is_empty_cell(&rows[row][col]) => Look::Empty,
            (Rows::Text(_), Some(text)) => named(&text),
            (Rows::Cells(_), Some(text)) if self.legend.given => named(&text),
            (Rows::Cells(rows), Some(text)) => self.unnamed(&rows[row][col], text),
            (_, None) => Look::Unknown,
        }
    }

    /// Whether a listed cell holding `cell` is empty: `null`, an empty
    /// name ([`is_empty_name`]) the legend gives no tile, or, with no
    /// legend, a number below 0.
    fn is_empty_cell(&self, cell: &Value) -> bool {
        match cell {
            Value::Null => true,
            Value::String(text) => is_empty_name(cell) && self.legend.get(text).is_none(),
            Value::Number(number) => !self.legend.given && number.as_i64().is_some_and(|n| n < 0),
            _ => false,
        }
    }

    /// What a listed cell holding `value` (`text`) is with no legend: a
    /// whole number is a tile's place, a text a linked tile's key, else a
    /// tile's name ([`Grid::names`]), else an item's key.
    fn unnamed(&self, value: &Value, text: String) -> Look {
        match value {
            Value::Number(number) => match number.as_u64() {
                Some(at) => Look::Tile(at as usize),
                None => Look::Unknown,
            },
            _ => {
                let at = self.set.tiles.iter().position(|tile| tile.item == text);
                let named = || self.names.iter().position(|name| *name == text);
                at.or_else(named).map_or(Look::Item(text), Look::Tile)
            }
        }
    }

    /// The tiles a palette offers, each with what it writes: each tile the
    /// legend names (a map of characters always has one); with no legend,
    /// each tile of the set or each name, whichever are more, or `plain`
    /// numbered ones when there are none,
    /// each written as the map's cells are (its name in a map of names).
    pub fn palette(&self, plain: usize) -> Vec<Swatch> {
        let name_of = |tile: usize| {
            let name = self.names.get(tile)?;
            (!is_empty_name(&json!(name))).then(|| name.clone())
        };
        if matches!(self.rows, Rows::Text(_)) || self.legend.given {
            return self
                .legend
                .tiles()
                .into_iter()
                .map(|(tile, mark)| Swatch {
                    tile,
                    value: self.written(&mark.value),
                    name: mark.name.clone().or_else(|| name_of(tile)),
                })
                .collect();
        }
        // A set made with no pictures yet stands as one tile: the names
        // say how many there are.
        let count = match (self.set.tiles.len(), self.names.len()) {
            (0, 0) => plain,
            (linked, named) => linked.max(named),
        };
        (0..count)
            .map(|tile| Swatch {
                tile,
                value: self.unnamed_value(tile, name_of(tile)),
                name: name_of(tile),
            })
            .collect()
    }

    /// What a map with no legend writes for the tile at `tile`, called
    /// `name`; the value's type follows the cells'. A map of numbers (or
    /// of nothing yet) writes its place; a map of texts its name, else its
    /// item's key when that item is one tile of the set (a map of keys),
    /// else its place.
    fn unnamed_value(&self, tile: usize, name: Option<String>) -> Value {
        if self.numeric {
            return json!(tile);
        }
        let tiles = &self.set.tiles;
        let own = tiles
            .get(tile)
            .map(|known| &known.item)
            .filter(|key| tiles.iter().filter(|other| other.item == **key).count() == 1);
        match (name, own) {
            (Some(name), _) => json!(name),
            (None, Some(key)) => json!(key),
            (None, None) => json!(tile),
        }
    }

    /// A legend's value `text` as a cell is written with it.
    fn written(&self, text: &str) -> Value {
        match self.rows {
            Rows::Text(_) => json!(text),
            Rows::Cells(_) => typed(text, self.numeric),
        }
    }

    /// What erasing writes into a cell: the legend's empty value, else
    /// `.` in a map of characters; in a map of lists, the empty value its
    /// cells already hold (the first, row by row: `"empty"`, `""`, `-1`,
    /// `null`), else, in a map of texts, the empty name its tiles' names
    /// list (`"empty"`), else `null`.
    pub fn eraser(&self) -> Value {
        let Rows::Cells(rows) = &self.rows else {
            let text = self.legend.value_of(None).unwrap_or(".");
            return json!(text);
        };
        if let Some(text) = self.legend.value_of(None) {
            return self.written(text);
        }
        let held = rows
            .iter()
            .flat_map(|row| row.iter())
            .find(|cell| self.is_empty_cell(cell));
        let listed = || {
            let name = self.names.iter().find(|name| is_empty_name(&json!(name)));
            name.filter(|_| !self.numeric).map(|name| json!(name))
        };
        held.cloned().or_else(listed).unwrap_or(Value::Null)
    }

    /// The one change that sets each of `cells` to `value` (a cell's
    /// value; a one-character text in a map of characters): the cell
    /// alone when one changes, its row when they are all in one row, else
    /// all the rows. None when no cell there changes, or the grid can't
    /// be written.
    pub fn paint(&self, cells: &[[u32; 2]], value: &Value) -> Option<Mutation> {
        let mut changed: Vec<[usize; 2]> = Vec::new();
        for &[row, col] in cells {
            let at = [row as usize, col as usize];
            let there = at[0] < self.size()[0] && at[1] < self.width(at[0]);
            if there && !changed.contains(&at) && self.holds(at) != *value {
                changed.push(at);
            }
        }
        let first = *changed.first()?;
        let mark = match &self.rows {
            Rows::Text(_) => Some(value.as_str()?.chars().next()?),
            Rows::Cells(_) => None,
        };
        if changed.len() == 1 && mark.is_none() {
            let [row, col] = first;
            return self.target.write(&format!("/{row}/{col}"), value.clone());
        }
        let mut rows = self.values();
        for &[row, col] in &changed {
            rows[row][col] = mark.map_or_else(|| value.clone(), |mark| json!(mark.to_string()));
        }
        let row_value = |row: &Vec<Value>| match mark {
            Some(_) => json!(row.iter().filter_map(Value::as_str).collect::<String>()),
            None => Value::Array(row.clone()),
        };
        if changed.iter().all(|at| at[0] == first[0]) {
            let row = first[0];
            return self.target.write(&format!("/{row}"), row_value(&rows[row]));
        }
        let all = rows.iter().map(row_value).collect();
        self.target.write("", Value::Array(all))
    }

    /// The one change that moves the thing its part holds at `pointer` to
    /// the cell `to`, in the form it is held ([`panel_spec::placed::moved`]);
    /// none when it is not on the map, stays put, or the map is no part.
    pub fn move_entity(&self, pointer: &str, to: [u32; 2]) -> Option<Mutation> {
        let (Target::Part { item, slot, .. }, Some(doc)) = (&self.target, self.part) else {
            return None;
        };
        let entity = self
            .entities
            .iter()
            .find(|one| one.placed.pointer == pointer)?;
        let to = [to[0] as usize, to[1] as usize];
        let value = panel_spec::placed::moved(doc, &entity.placed, to)?;
        Some(Mutation::SetPartValue {
            item: item.clone(),
            slot: slot.clone(),
            path: pointer.to_owned(),
            value,
        })
    }

    /// The value the cell `[row, col]` (one that is there) holds, as a
    /// change to it would write it.
    fn holds(&self, [row, col]: [usize; 2]) -> Value {
        match &self.rows {
            Rows::Cells(rows) => rows[row][col].clone(),
            Rows::Text(rows) => json!(rows[row][col].to_string()),
        }
    }

    /// Every cell's value, row by row (a character as a one-character
    /// text).
    fn values(&self) -> Vec<Vec<Value>> {
        match &self.rows {
            Rows::Cells(rows) => rows.iter().map(|row| row.to_vec()).collect(),
            Rows::Text(rows) => rows
                .iter()
                .map(|row| row.iter().map(|c| json!(c.to_string())).collect())
                .collect(),
        }
    }
}

/// Where a tile is drawn from, and how.
pub(crate) struct Drawn<'a> {
    /// The tiles.
    pub set: &'a TileSet,
    /// The slot a key's own picture is in (a map of keys).
    pub asset: &'a str,
    /// The corners' rounding.
    pub rounding: f32,
}

/// Draw `look` into `rect`: its tile's picture (the atlas cell of it, for
/// a tile cut from a sheet), else a swatch in the tile's hue marked with
/// `label` when there is room; an unknown value a warning swatch;
/// nothing for an empty cell.
pub(crate) fn draw_look(
    painter: &Painter,
    host: &dyn ViewHost,
    theme: &Theme,
    drawn: &Drawn<'_>,
    (look, rect): (&Look, Rect),
    label: Option<&str>,
) {
    let max = (rect.width() * 2.0).ceil() as u32;
    let (picture, hue) = match look {
        Look::Empty => return,
        Look::Tile(at) => (
            tile_picture(host, drawn.set, *at, max),
            tile_hue(theme, *at),
        ),
        Look::Item(key) => {
            let full = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
            let picture = host.image(key, drawn.asset, max).map(|id| (id, full));
            let hue = theme.series(drawn.set.tiles.len());
            (picture, hue.gamma_multiply(0.7))
        }
        Look::Unknown => (None, theme.warn.gamma_multiply(0.5)),
    };
    match picture {
        Some((texture, uv)) => {
            painter.image(texture, rect, uv, Color32::WHITE);
        }
        None => {
            painter.rect_filled(rect.shrink(1.0), drawn.rounding, hue);
            let font = theme.font((rect.width() * 0.5).min(theme.body_size));
            let fits = label
                .filter(|_| rect.width() >= MIN_MARKED)
                .and_then(|label| fitting(painter, label, font, theme.text, rect.width() - 2.0));
            if let Some(galley) = fits {
                let at = rect.center() - galley.size() / 2.0;
                painter.galley(at, galley, theme.text);
            }
        }
    }
}

/// The picture of the tile at `at` of `set`, at most `max` pixels, and
/// the part of it the tile is; none when it has none (yet).
pub(crate) fn tile_picture(
    host: &dyn ViewHost,
    set: &TileSet,
    at: usize,
    max: u32,
) -> Option<(egui::TextureId, Rect)> {
    let tile = set.tiles.get(at)?;
    let texture = host.image(&tile.item, &tile.slot, max)?;
    Some((texture, tile.uv()))
}

/// The colour a tile with no picture is filled with, by its place.
pub(crate) fn tile_hue(theme: &Theme, at: usize) -> Color32 {
    theme.series(at).gamma_multiply(0.7)
}

/// `label` laid out in `font` no wider than `width`: whole, else its
/// words' initials (`stone-platform` is `sp`), else its first three
/// letters, else its first; none when not even that fits.
fn fitting(
    painter: &Painter,
    label: &str,
    font: egui::FontId,
    color: Color32,
    width: f32,
) -> Option<std::sync::Arc<egui::Galley>> {
    let words: Vec<&str> = label
        .split(['-', '_', ' '])
        .filter(|word| !word.is_empty())
        .collect();
    let initials: String = words
        .iter()
        .filter_map(|word| word.chars().next())
        .collect();
    let mut tries = vec![label.to_owned()];
    if words.len() > 1 {
        tries.push(initials);
    }
    tries.push(label.chars().take(3).collect());
    tries.push(label.chars().take(1).collect());
    tries.into_iter().find_map(|text| {
        let galley = painter.layout_no_wrap(text, font.clone(), color);
        (galley.size().x <= width).then_some(galley)
    })
}

/// Where the grid's cells are on screen.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Layout {
    /// The top left of cell `[0, 0]`.
    origin: Pos2,
    /// A cell's side.
    cell: f32,
    /// Rows and columns.
    size: [usize; 2],
}

impl Layout {
    /// The cell `[row, column]` under `at`, when there is one.
    fn cell_at(&self, at: Pos2) -> Option<[u32; 2]> {
        let row = ((at.y - self.origin.y) / self.cell).floor();
        let col = ((at.x - self.origin.x) / self.cell).floor();
        let inside = row >= 0.0
            && col >= 0.0
            && (row as usize) < self.size[0]
            && (col as usize) < self.size[1];
        inside.then_some([row as u32, col as u32])
    }

    /// The rows and columns any of whose cells show in `clip`: only those
    /// are drawn, however large the grid.
    fn visible(&self, clip: Rect) -> [std::ops::Range<usize>; 2] {
        let span = |from: f32, to: f32, origin: f32, most: usize| {
            let first = ((from - origin) / self.cell).floor().max(0.0) as usize;
            let last = ((to - origin) / self.cell).ceil().max(0.0) as usize;
            first.min(most)..last.min(most)
        };
        [
            span(clip.top(), clip.bottom(), self.origin.y, self.size[0]),
            span(clip.left(), clip.right(), self.origin.x, self.size[1]),
        ]
    }

    /// The screen rect of cell `[row, column]`.
    fn rect(&self, row: usize, col: usize) -> Rect {
        Rect::from_min_size(
            self.origin + vec2(col as f32 * self.cell, row as f32 * self.cell),
            vec2(self.cell, self.cell),
        )
    }
}

/// The cell range from `a` to `b`.
fn range(a: [u32; 2], b: [u32; 2]) -> Region {
    Region::CellRange {
        row0: a[0].min(b[0]),
        col0: a[1].min(b[1]),
        row1: a[0].max(b[0]),
        col1: a[1].max(b[1]),
    }
}

/// A paint gesture, kept in egui's memory for the instance: the cells it
/// passed, and, once it ended, when and on which version of the item, so
/// its cells are drawn painted until the map shows the change.
#[derive(Debug, Clone, Default, PartialEq)]
struct Painting {
    /// The cells, in the order passed.
    cells: Vec<[u32; 2]>,
    /// When it ended, in seconds of the app's clock.
    ended: Option<f64>,
    /// The item's version when it ended.
    version: Option<u64>,
}

/// What the tile in hand paints, as `ctl.tile_paint` keeps it in the
/// instance's state (`ink`: a tile's place, or `erase`); `None` when it
/// says nothing.
fn ink(state: &ComponentState) -> Option<Look> {
    match state.get("ink")? {
        Value::String(word) if word == "erase" => Some(Look::Empty),
        tile => tile.as_u64().map(|tile| Look::Tile(tile as usize)),
    }
}

/// Follow a paint gesture: report its cells once, when it ends (a click,
/// pressed and let go even in one frame, is one cell: egui sees the press
/// on the map), and draw its cells painted with the tile in hand until
/// the map shows them.
fn paint_gesture(
    ui: &Ui,
    cx: &ViewCx<'_>,
    (grid, layout, response): (&Grid<'_>, &Layout, &egui::Response),
    state: &ComponentState,
    out: &mut ViewResponse,
) {
    let key = cx.id.with("painting");
    let mut painting: Painting = ui.ctx().data(|data| data.get_temp(key)).unwrap_or_default();
    let now = ui.input(|input| input.time);
    let version = grid.item.map(|item| item.version);
    if let Some(ended) = painting.ended
        && (painting.version != version || now - ended > PAINTED_FOR)
    {
        painting = Painting::default();
    }
    let at = response
        .interact_pointer_pos()
        .and_then(|at| layout.cell_at(at));
    let down = response.is_pointer_button_down_on()
        && ui.input(|input| input.pointer.button_down(PointerButton::Primary));
    if down {
        if painting.ended.is_some() {
            painting = Painting::default();
        }
        if let Some(cell) = at.filter(|cell| !painting.cells.contains(cell)) {
            painting.cells.push(cell);
        }
    } else if painting.ended.is_none() && !painting.cells.is_empty() {
        out.cells = painting.cells.clone();
        painting.ended = Some(now);
        painting.version = version;
    }
    let painter = ui.painter().with_clip_rect(response.rect);
    let drawn = Drawn {
        set: &grid.set,
        asset: CONTENT,
        rounding: 0.0,
    };
    let look = ink(state);
    for &[row, col] in &painting.cells {
        let rect = layout.rect(row as usize, col as usize);
        if let Some(look) = &look {
            painter.rect_filled(rect, 0.0, cx.theme.inset);
            draw_look(&painter, cx.host, cx.theme, &drawn, (look, rect), None);
        }
        if painting.ended.is_none() {
            painter.rect_stroke(
                rect,
                0.0,
                Stroke::new(2.0, cx.theme.accent),
                egui::StrokeKind::Inside,
            );
        }
    }
    if painting.ended.is_some() {
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_secs_f64(PAINTED_FOR));
    }
    ui.ctx()
        .data_mut(|data| match painting == Painting::default() {
            true => data.remove::<Painting>(key),
            false => {
                data.insert_temp(key, painting);
            }
        });
}

impl ViewComponent for TileGrid {
    fn id(&self) -> &'static str {
        "view.tile_grid"
    }

    fn render(
        &self,
        ui: &mut Ui,
        cx: &ViewCx<'_>,
        slice: &ModelSlice,
        props: &Props<'_>,
        state: &mut ComponentState,
    ) -> ViewResponse {
        let mut out = ViewResponse::default();
        if states::stateful(ui, cx.theme, slice, cx.empty_hint) {
            return out;
        }
        let Some(grid) = grid_of(slice, props, cx.linked, cx.host) else {
            states::unsupported(ui, cx.theme, self.id(), slice);
            return out;
        };
        let size = grid.size();
        if size[0] == 0 || size[1] == 0 {
            // A layout kept in a part not made yet says so.
            let unmade = match (slice, props.str("part")) {
                (ModelSlice::Item { item }, Some(slot)) => {
                    item.part(slot).is_none_or(|p| !is_made(p))
                }
                _ => false,
            };
            let hint = if unmade { NOT_MADE } else { cx.empty_hint };
            states::empty(ui, cx.theme, hint);
            return out;
        }
        let theme = cx.theme;
        let width = ui.available_width();
        let (pan, zoom) = flow::view_of(state);
        let natural = props.f64("cell_size").map_or(CELL, |side| side as f32);
        let (cell, most) = fitted_cell(
            [size[0] as f32, size[1] as f32],
            vec2(width, ui.available_height()),
            natural,
            cx.alone,
        );
        let cell = (cell * zoom).max(2.0);
        let drawn_size = vec2(size[1] as f32, size[0] as f32) * cell;
        // Alone in a pane with an end, the well fills the pane (live run
        // 12's wide map left the pane's lower half empty under it).
        let fills = cx.alone && ui.available_height().is_finite();
        let height = match fills {
            true => most,
            false => drawn_size.y.clamp(MIN_WELL, most),
        };
        let (rect, response) = ui.allocate_exact_size(vec2(width, height), Sense::click_and_drag());
        well(ui, theme, rect);
        // A map fitted to its pane but smaller than its well sits in the
        // middle of it.
        let spare = match (cx.alone, fills) {
            (true, true) => (rect.size() - drawn_size).max(vec2(0.0, 0.0)) / 2.0,
            (true, false) => vec2((width - drawn_size.x).max(0.0) / 2.0, 0.0),
            (false, _) => vec2(0.0, 0.0),
        };
        let layout = Layout {
            origin: rect.min + spare + vec2(pan[0], pan[1]),
            cell,
            size,
        };
        let painter = ui.painter().with_clip_rect(rect);
        let drawn = Drawn {
            set: &grid.set,
            asset: props.str("tile_asset").unwrap_or(CONTENT),
            rounding: 0.0,
        };
        let [rows, cols] = layout.visible(rect);
        for row in rows {
            let width = grid.width(row);
            for col in cols.start.min(width)..cols.end.min(width) {
                let at = layout.rect(row, col);
                painter.rect_stroke(
                    at,
                    0.0,
                    Stroke::new(1.0, theme.hairline),
                    egui::StrokeKind::Inside,
                );
                let look = grid.look(row, col);
                let label = grid.text(row, col);
                draw_look(
                    &painter,
                    cx.host,
                    theme,
                    &drawn,
                    (&look, at),
                    label.as_deref(),
                );
            }
        }
        if let Some(Region::CellRange {
            row0,
            col0,
            row1,
            col1,
        }) = cx.region
        {
            let picked = layout
                .rect(*row0 as usize, *col0 as usize)
                .union(layout.rect(*row1 as usize, *col1 as usize));
            painter.rect_filled(picked, 0.0, theme.accent.gamma_multiply(0.15));
            painter.rect_stroke(
                picked,
                0.0,
                Stroke::new(2.0, theme.accent),
                egui::StrokeKind::Inside,
            );
        }
        let dragged = cx.needs.cells
            && drag::follow(
                ui,
                cx,
                (&grid, &layout, &response),
                tool(state) != "select",
                &mut out,
            );
        let moving = drag::moving(ui, cx);
        let still = |entity: &&entities::Entity| moving.as_ref() != Some(&entity.placed.pointer);
        for entity in grid.entities.iter().filter(still) {
            draw_entity(
                &painter,
                theme,
                &grid.entities,
                entity,
                layout.rect(entity.cell[0], entity.cell[1]),
            );
        }
        let mut name = format!("Tile map, {} x {} cells", size[1], size[0]);
        if !grid.entities.is_empty() {
            name = format!("{name}; on it: {}", entities::summary(&grid.entities));
        }
        response
            .widget_info(move || egui::WidgetInfo::labeled(egui::Role::Image, true, name.clone()));
        // A cell too small for its name says it when hovered.
        let hovered = response.hover_pos().and_then(|at| layout.cell_at(at));
        let tip = hovered.and_then(|[row, col]| grid.tip([row as usize, col as usize]));
        let response = match tip {
            Some(tip) if !response.dragged() => response.on_hover_text_at_pointer(tip),
            _ => response,
        };
        let at = response.interact_pointer_pos();
        let key = cx.id.with("cells");
        if dragged {
            // The press moves a marker: it paints, selects and pans nothing.
        } else if cx.needs.cells && tool(state) != "select" {
            paint_gesture(ui, cx, (&grid, &layout, &response), state, &mut out);
        } else if cx.needs.region {
            if let Some(start) = at
                .filter(|_| response.drag_started_by(PointerButton::Primary))
                .and_then(|at| layout.cell_at(at))
            {
                ui.ctx().data_mut(|data| data.insert_temp(key, start));
            }
            let start = ui.ctx().data(|data| data.get_temp::<[u32; 2]>(key));
            let end = at.and_then(|at| layout.cell_at(at));
            if let (Some(start), Some(end)) = (start, end)
                && response.drag_stopped_by(PointerButton::Primary)
            {
                out.region = Some(range(start, end));
                ui.ctx().data_mut(|data| data.remove::<[u32; 2]>(key));
            }
        } else if cx.needs.navigate && response.dragged_by(PointerButton::Primary) {
            let delta = response.drag_delta();
            out.pan = Some([delta.x, delta.y]);
        }
        navigate(ui, cx, &response, &mut out);
        let readout = format!("{} x {} cells", size[1], size[0]);
        controls_row(ui, cx, Some(readout), &mut out);
        out
    }
}

/// A marker for `entity` over its cell `at`: a dot in its group's color
/// (one of [`MARKER_COLORS`], by the order groups first appear in `all`)
/// with its group's initial when the cell is big enough to read it.
fn draw_entity(
    painter: &Painter,
    theme: &Theme,
    all: &[entities::Entity],
    entity: &entities::Entity,
    at: Rect,
) {
    let mut groups: Vec<&str> = Vec::new();
    for one in all {
        if !groups.contains(&one.group.as_str()) {
            groups.push(&one.group);
        }
    }
    let place = groups
        .iter()
        .position(|group| *group == entity.group)
        .unwrap_or(0);
    let color = MARKER_COLORS[place % MARKER_COLORS.len()];
    let radius = (at.width() * 0.32).max(3.0);
    painter.circle(at.center(), radius, color, Stroke::new(1.5, Color32::WHITE));
    if at.width() >= MIN_MARKED {
        let initial: String = entity
            .group
            .chars()
            .take(1)
            .flat_map(char::to_uppercase)
            .collect();
        painter.text(
            at.center(),
            egui::Align2::CENTER_CENTER,
            initial,
            theme.font(radius * 1.1),
            Color32::WHITE,
        );
    }
}

/// The colors of things on a map, by group.
pub const MARKER_COLORS: [Color32; 5] = [
    Color32::from_rgb(255, 149, 0),
    Color32::from_rgb(175, 82, 222),
    Color32::from_rgb(255, 45, 85),
    Color32::from_rgb(0, 122, 255),
    Color32::from_rgb(52, 199, 89),
];

mod drag;
pub mod entities;

#[cfg(test)]
mod tests;
