//! `view.tile_grid`: a tile map, its cells drawn from linked tiles.
//!
//! An item's grid field (`cells_from`, `cells` by default) holds rows of
//! cells; a cell is a tile's place in the item's tile link
//! (`tiles_via_link`, `tiles` by default), a tile's key, or empty (null
//! or negative). Each tile's picture is its item's `tile_asset` part
//! (`content` by default), from the host; a tile with no picture yet is a
//! numbered swatch. A grid field or value bound on its own shows numbered
//! swatches.
//!
//! With `ctl.tile_paint` (and a tile in hand) pressing or dragging over
//! cells reports each cell painted; else with `ctl.select_region` a drag
//! selects a range of cells; else with `ctl.navigate` it pans. A
//! secondary drag pans and a pinch zooms.

use std::collections::HashMap;

use egui::{PointerButton, Pos2, Rect, Sense, Stroke, Ui, pos2, vec2};
use panel_spec::slice::{ModelSlice, Region, SliceItem};
use serde_json::Value;

use crate::media::canvas::{controls_row, navigate, tool};
use crate::media::well;
use crate::states;
use crate::view::{ComponentState, Props, ViewComponent, ViewCx, ViewResponse};
use crate::views::flow;

/// A cell's side at zoom 1 when the `cell_size` prop names none.
pub const CELL: f32 = 32.0;
/// The tallest the grid gets.
pub const MAX_HEIGHT: f32 = 480.0;

/// `view.tile_grid`.
pub struct TileGrid;

/// A grid as a tile map shows it, borrowed from its slice: nothing is
/// copied to draw it.
#[derive(Debug, Clone, PartialEq)]
pub struct Grid<'a> {
    /// The item it belongs to, when it is one item's field.
    pub item: Option<&'a SliceItem>,
    /// The JSON Pointer of the grid field, for painting (empty when read
    /// only).
    pub path: String,
    /// The rows of cells.
    pub cells: Vec<&'a [Value]>,
    /// The tiles' keys, in link order.
    pub tiles: &'a [String],
}

/// Rows of cells from a JSON value; a row that isn't a list is empty.
fn rows(value: Option<&Value>) -> Vec<&[Value]> {
    value
        .and_then(Value::as_array)
        .map(|rows| {
            rows.iter()
                .map(|row| row.as_array().map_or(&[][..], Vec::as_slice))
                .collect()
        })
        .unwrap_or_default()
}

/// The grid `slice` holds, with the field and link the props name.
pub fn grid_of<'a>(slice: &'a ModelSlice, props: &Props<'_>) -> Option<Grid<'a>> {
    match slice {
        ModelSlice::Item { item } => {
            let field = props.str("cells_from").unwrap_or("cells");
            let link = props.str("tiles_via_link").unwrap_or("tiles");
            Some(Grid {
                item: Some(item),
                path: format!("/{field}"),
                cells: rows(item.fields.get(field)),
                tiles: item.refs.get(link).map_or(&[][..], Vec::as_slice),
            })
        }
        ModelSlice::Field { path, value, .. } => Some(Grid {
            item: None,
            path: path.clone(),
            cells: rows(Some(value)),
            tiles: &[],
        }),
        ModelSlice::Value { value } => Some(Grid {
            item: None,
            path: String::new(),
            cells: rows(Some(value)),
            tiles: &[],
        }),
        _ => None,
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
        let size = [
            grid.cells.len(),
            grid.cells.iter().map(|row| row.len()).max().unwrap_or(0),
        ];
        if size[0] == 0 || size[1] == 0 {
            states::empty(ui, cx.theme, cx.empty_hint);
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
            let cells = grid.cells[row];
            let shown = cols.start.min(cells.len())..cols.end.min(cells.len());
            for col in shown {
                let value = &cells[col];
                let at = layout.rect(row, col);
                painter.rect_stroke(
                    at,
                    0.0,
                    Stroke::new(1.0, theme.hairline),
                    egui::StrokeKind::Inside,
                );
                let Some((index, key)) = tiles.of(value) else {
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
                            painter.text(
                                at.center(),
                                egui::Align2::CENTER_CENTER,
                                index,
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
