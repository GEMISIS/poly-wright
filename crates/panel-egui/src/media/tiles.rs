//! `view.tile_grid`: a tile map, its cells drawn from linked tiles.
//!
//! The rows of cells are an item's grid field (`cells_from`, `cells` by
//! default) or, with a `part` binding prop, a JSON part's content (the
//! whole value when it is a list of rows, else its `cells_from` member,
//! else the first of [`GRID_MEMBERS`] that is a list): a level's layout
//! file, say. A row is a list of cells or a string of one character per
//! cell. A listed cell is a tile's place in the item's tile link
//! (`tiles_via_link`, `tiles` by default), a tile's key, or empty (null or
//! negative). A character names its tile through a legend: the `legend`
//! prop, else the part's `legend` or `tile_legend` member, mapping each
//! character to a tile's place, a tile's name (its place in the part's
//! `tile_order`, else in the order names first appear) or null for empty;
//! a character no legend names is a tile of its own, and `.` and a space
//! are empty. Each tile's picture is its linked item's `tile_asset` part
//! (`content` by default), from the host; a tile with no picture yet is a
//! swatch, numbered, or marked with its character. A grid field or value
//! bound on its own shows numbered swatches.
//!
//! With `ctl.tile_paint` (and a tile in hand) pressing or dragging over
//! cells reports each cell painted; else with `ctl.select_region` a drag
//! selects a range of cells; else with `ctl.navigate` it pans. A
//! secondary drag pans and a pinch zooms.

use std::collections::HashMap;

use egui::{PointerButton, Pos2, Rect, Sense, Stroke, Ui, pos2, vec2};
use panel_spec::slice::{ModelSlice, Mutation, Region, SliceItem};
use serde_json::{Map, Value, json};

use crate::media::canvas::{controls_row, navigate, tool};
use crate::media::{NOT_MADE, is_made, well};
use crate::states;
use crate::view::{ComponentState, Props, ViewComponent, ViewCx, ViewResponse};
use crate::views::flow;

/// A cell's side at zoom 1 when the `cell_size` prop names none.
pub const CELL: f32 = 32.0;
/// The tallest the grid gets.
pub const MAX_HEIGHT: f32 = 480.0;
/// The members of a JSON part looked in for its rows, first found first,
/// when `cells_from` names none.
pub const GRID_MEMBERS: [&str; 6] = ["cells", "tiles", "grid", "rows", "layout", "map"];
/// The members of a JSON part looked in for its legend.
pub const LEGEND_MEMBERS: [&str; 2] = ["legend", "tile_legend"];
/// The characters that are empty cells when no legend says otherwise.
pub const BLANKS: [char; 2] = ['.', ' '];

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
    /// The change that sets the value `below` the rows (`/2/5`) to `value`.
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

/// What characters stand for, in a grid of strings.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Legend {
    /// Each character and the tile's place it stands for (`None`: empty),
    /// in the order given.
    pub marks: Vec<(char, Option<usize>)>,
}

impl Legend {
    /// The legend of `rows`: what `given` (a legend map) says, with the
    /// names it uses placed by `order` (else as they first appear), and
    /// every other character in the rows a tile of its own (or empty, for
    /// a blank).
    fn of(given: Option<&Map<String, Value>>, order: &[String], rows: &[Vec<char>]) -> Self {
        let mut names: Vec<String> = order.to_vec();
        let mut place = |name: &str| match names.iter().position(|known| known == name) {
            Some(at) => at,
            None => {
                names.push(name.to_owned());
                names.len() - 1
            }
        };
        let mut marks: Vec<(char, Option<usize>)> = Vec::new();
        for (text, value) in given.into_iter().flatten() {
            let mut chars = text.chars();
            let (Some(mark), None) = (chars.next(), chars.next()) else {
                continue;
            };
            let tile = match value {
                Value::Number(number) => number.as_u64().map(|at| at as usize),
                Value::String(name) => Some(place(name)),
                _ => None,
            };
            marks.push((mark, tile));
        }
        for &mark in rows.iter().flatten() {
            if !marks.iter().any(|(known, _)| *known == mark) {
                let tile = (!BLANKS.contains(&mark)).then(|| place(&mark.to_string()));
                marks.push((mark, tile));
            }
        }
        Self { marks }
    }

    /// The tile's place `mark` stands for; `None` for an empty cell.
    pub fn tile(&self, mark: char) -> Option<usize> {
        self.marks
            .iter()
            .find(|(known, _)| *known == mark)
            .and_then(|(_, tile)| *tile)
    }

    /// The character that stands for the tile at `tile` (`None`: an empty
    /// cell's), when there is one.
    pub fn mark(&self, tile: Option<usize>) -> Option<char> {
        let found = self.marks.iter().find(|(_, known)| *known == tile);
        match (found, tile) {
            (Some((mark, _)), _) => Some(*mark),
            (None, None) => Some(BLANKS[0]),
            (None, Some(_)) => None,
        }
    }

    /// The tiles the legend names, each once, by place.
    pub fn tiles(&self) -> Vec<(usize, char)> {
        let mut tiles: Vec<(usize, char)> = Vec::new();
        for (mark, tile) in &self.marks {
            if let Some(tile) = tile
                && !tiles.iter().any(|(known, _)| known == tile)
            {
                tiles.push((*tile, *mark));
            }
        }
        tiles.sort_unstable();
        tiles
    }
}

/// A grid's rows.
#[derive(Debug, Clone, PartialEq)]
pub enum Rows<'a> {
    /// Lists of cells, borrowed from the slice: nothing is copied.
    Cells(Vec<&'a [Value]>),
    /// Strings of one character per cell, and what each character means.
    Text(Vec<Vec<char>>, Legend),
}

/// What one cell shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Shown<'a> {
    /// The tile's place in the link.
    pub tile: usize,
    /// The tile's key, when there is one.
    pub key: Option<&'a str>,
    /// The character it is written as, in a grid of strings.
    pub mark: Option<char>,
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
    /// The tiles' keys, in link order.
    pub tiles: &'a [String],
}

/// The rows in `value`: lists of cells, or, when any row is a string,
/// strings, their legend still to find (a row that is neither is empty).
fn rows_of(value: Option<&Value>) -> Rows<'_> {
    let rows: &[Value] = value.and_then(Value::as_array).map_or(&[], Vec::as_slice);
    if rows.iter().any(Value::is_string) {
        let text = rows
            .iter()
            .map(|row| row.as_str().unwrap_or_default().chars().collect())
            .collect();
        return Rows::Text(text, Legend::default());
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

/// `rows` with their legend: the `legend` prop, else `doc`'s.
fn with_legend<'a>(rows: Rows<'a>, doc: Option<&Value>, props: &Props<'_>) -> Rows<'a> {
    let Rows::Text(text, _) = rows else {
        return rows;
    };
    let given = props.object("legend").or_else(|| {
        let doc = doc?;
        LEGEND_MEMBERS
            .into_iter()
            .find_map(|name| doc.get(name).and_then(Value::as_object))
    });
    let order: Vec<String> = doc
        .and_then(|doc| doc.get("tile_order"))
        .and_then(Value::as_array)
        .map(|names| {
            names
                .iter()
                .filter_map(|name| name.as_str().map(str::to_owned))
                .collect()
        })
        .unwrap_or_default();
    let legend = Legend::of(given, &order, &text);
    Rows::Text(text, legend)
}

/// The grid `slice` holds, with the field or part, link and legend the
/// props name.
pub fn grid_of<'a>(slice: &'a ModelSlice, props: &Props<'_>) -> Option<Grid<'a>> {
    let (target, value, doc, item, tiles) = match slice {
        ModelSlice::Item { item } => {
            let link = props.str("tiles_via_link").unwrap_or("tiles");
            let tiles = item.refs.get(link).map_or(&[][..], Vec::as_slice);
            match props.str("part") {
                Some(slot) => {
                    let doc = item
                        .part_of_type(slot, "application/json")
                        .and_then(|part| part.value.as_ref());
                    let (path, value) =
                        doc.map_or((String::new(), None), |doc| in_part(doc, props));
                    let target = Target::Part {
                        item: item.key.clone(),
                        slot: slot.to_owned(),
                        path,
                    };
                    (target, value, doc, Some(item), tiles)
                }
                None => {
                    let field = props.str("cells_from").unwrap_or("cells");
                    let target = Target::Field {
                        item: item.key.clone(),
                        path: format!("/{field}"),
                    };
                    (target, item.fields.get(field), None, Some(item), tiles)
                }
            }
        }
        ModelSlice::Field { item, path, value } => {
            let target = Target::Field {
                item: item.clone(),
                path: path.clone(),
            };
            (target, Some(value), None, None, &[][..])
        }
        ModelSlice::Value { value } => (Target::Nowhere, Some(value), None, None, &[][..]),
        _ => return None,
    };
    Some(Grid {
        item,
        target,
        rows: with_legend(rows_of(value), doc, props),
        tiles,
    })
}

impl Grid<'_> {
    /// Rows and columns: the longest row's length.
    pub fn size(&self) -> [usize; 2] {
        match &self.rows {
            Rows::Cells(rows) => [rows.len(), rows.iter().map(|r| r.len()).max().unwrap_or(0)],
            Rows::Text(rows, _) => [rows.len(), rows.iter().map(Vec::len).max().unwrap_or(0)],
        }
    }

    /// How many cells row `row` has.
    fn width(&self, row: usize) -> usize {
        match &self.rows {
            Rows::Cells(rows) => rows[row].len(),
            Rows::Text(rows, _) => rows[row].len(),
        }
    }

    /// What the cell `[row, col]` (one that is there) shows; `None` when
    /// it is empty.
    fn shown<'t>(&'t self, tiles: &Tiles<'t>, row: usize, col: usize) -> Option<Shown<'t>> {
        match &self.rows {
            Rows::Cells(rows) => tiles.of(&rows[row][col]).map(|(tile, key)| Shown {
                tile,
                key,
                mark: None,
            }),
            Rows::Text(rows, legend) => {
                let mark = rows[row][col];
                legend.tile(mark).map(|tile| Shown {
                    tile,
                    key: self.tiles.get(tile).map(String::as_str),
                    mark: Some(mark),
                })
            }
        }
    }

    /// The tiles a palette offers: each tile's place and the character it
    /// is written as (a grid of lists has none, and offers each linked
    /// tile, or `plain` numbered ones when nothing is linked).
    pub fn palette(&self, plain: usize) -> Vec<(usize, Option<char>)> {
        match &self.rows {
            Rows::Text(_, legend) => legend
                .tiles()
                .into_iter()
                .map(|(tile, mark)| (tile, Some(mark)))
                .collect(),
            Rows::Cells(_) => {
                let count = match self.tiles.len() {
                    0 => plain,
                    linked => linked,
                };
                (0..count).map(|tile| (tile, None)).collect()
            }
        }
    }

    /// The change that paints the cell `[row, col]` with the tile at
    /// `tile` (`None`: empties it); none when the cell is not there,
    /// already holds it, or the grid can't be written.
    pub fn paint(&self, [row, col]: [u32; 2], tile: Option<usize>) -> Option<Mutation> {
        let (row, col) = (row as usize, col as usize);
        match &self.rows {
            Rows::Cells(rows) => {
                let have = rows.get(row)?.get(col)?;
                let value = tile.map_or(Value::Null, |tile| json!(tile));
                (*have != value)
                    .then(|| self.target.write(&format!("/{row}/{col}"), value))
                    .flatten()
            }
            Rows::Text(rows, legend) => {
                let cells = rows.get(row)?;
                let have = *cells.get(col)?;
                let mark = legend.mark(tile)?;
                if have == mark {
                    return None;
                }
                let mut painted = cells.clone();
                painted[col] = mark;
                let text: String = painted.into_iter().collect();
                self.target.write(&format!("/{row}"), json!(text))
            }
        }
    }
}

/// A grid's tiles, with each key's place, so a cell naming its tile by key
/// is found at once rather than by a search per cell.
struct Tiles<'a> {
    /// The keys, in link order.
    keys: &'a [String],
    /// Each key's first place.
    places: HashMap<&'a str, usize>,
}

impl<'a> Tiles<'a> {
    /// `keys`, indexed.
    fn new(keys: &'a [String]) -> Self {
        let mut places = HashMap::with_capacity(keys.len());
        for (at, key) in keys.iter().enumerate() {
            places.entry(key.as_str()).or_insert(at);
        }
        Self { keys, places }
    }

    /// What `cell` holds: its tile's place in the link (when it has one)
    /// and its key (when there is one).
    fn of<'c>(&self, cell: &'c Value) -> Option<(usize, Option<&'c str>)>
    where
        'a: 'c,
    {
        match cell {
            Value::Number(number) => {
                let at = usize::try_from(number.as_i64()?).ok()?;
                Some((at, self.keys.get(at).map(String::as_str)))
            }
            Value::String(key) => {
                let at = self
                    .places
                    .get(key.as_str())
                    .copied()
                    .unwrap_or(self.keys.len());
                Some((at, Some(key)))
            }
            _ => None,
        }
    }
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
        let Some(grid) = grid_of(slice, props) else {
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
        let cell = (natural.min(width / size[1] as f32) * zoom).max(2.0);
        let height = (size[0] as f32 * cell).clamp(60.0, MAX_HEIGHT);
        let (rect, response) = ui.allocate_exact_size(vec2(width, height), Sense::click_and_drag());
        well(ui, theme, rect);
        let layout = Layout {
            origin: rect.min + vec2(pan[0], pan[1]),
            cell,
            size,
        };
        let painter = ui.painter().with_clip_rect(rect);
        let asset = props.str("tile_asset").unwrap_or("content");
        let tiles = Tiles::new(grid.tiles);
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
                let Some(Shown {
                    tile: index,
                    key,
                    mark,
                }) = grid.shown(&tiles, row, col)
                else {
                    continue;
                };
                match key.and_then(|key| cx.host.image(key, asset, (cell * 2.0) as u32)) {
                    Some(texture) => {
                        let full = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
                        painter.image(texture, at, full, egui::Color32::WHITE);
                    }
                    None => {
                        painter.rect_filled(
                            at.shrink(1.0),
                            0.0,
                            theme.series(index).gamma_multiply(0.7),
                        );
                        if cell >= 14.0 {
                            let label = mark.map_or_else(|| index.to_string(), String::from);
                            painter.text(
                                at.center(),
                                egui::Align2::CENTER_CENTER,
                                label,
                                theme.font((cell * 0.4).min(theme.caption_size)),
                                theme.text,
                            );
                        }
                    }
                }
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
        let name = format!("Tile map, {} x {} cells", size[1], size[0]);
        response
            .widget_info(move || egui::WidgetInfo::labeled(egui::Role::Image, true, name.clone()));
        let at = response.interact_pointer_pos();
        let primary = ui.input(|input| input.pointer.button_down(PointerButton::Primary));
        let key = cx.id.with("cells");
        if cx.needs.cells && tool(state) != "select" {
            if primary || response.clicked() {
                out.cell = at.and_then(|at| layout.cell_at(at));
            }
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

#[cfg(test)]
mod tests;
