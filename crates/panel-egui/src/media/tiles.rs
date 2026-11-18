//! `view.tile_grid`: a tile map, each cell drawn as its tile.
//!
//! What it shows is read one way, by its part's contract ([`grid`]): a
//! `tile_map@1` part's file (the `part` prop), or an item's grid field of
//! the same rows, each cell a tile's name of the linked tile set or
//! `null`. Each cell shows its tile, cut from the set's sheet where its
//! spec places it; an empty cell shows nothing; a tile whose sheet is not
//! made, or is not its spec's grid, is a swatch marked with its name, and
//! the map says why above it. A part that doesn't hold to its contract,
//! or whose spec isn't complete, shows as invalid with its problems
//! ([`states::invalid`]), never reinterpreted; with `ctl.tile_paint` it
//! offers to start it over empty ([`START_EMPTY`]). A part not made yet
//! offers to start it the same way.
//!
//! With `ctl.tile_paint` (and a tile in hand) a press, or a drag over
//! cells, is one paint gesture: the cells it passed are reported once,
//! when it ends, and drawn with the tile in hand until the map shows
//! them; else with `ctl.select_region` a drag selects a range of cells;
//! else with `ctl.navigate` it pans. A secondary drag pans and a pinch
//! zooms. Where it paints, a press on a thing placed on the map
//! ([`entities`]) drags it to another cell ([`drag`]).

use egui::{Color32, Painter, PointerButton, Pos2, Rect, Sense, Stroke, Ui, vec2};
use panel_spec::slice::{ModelSlice, Region};
use serde_json::Value;

use crate::media::canvas::{controls_row, navigate, tool, under_row};
use crate::media::tileset::Sheet;
use crate::media::{NOT_MADE, well};
use crate::states;
use crate::theme::Theme;
use crate::view::{ComponentState, Props, ViewComponent, ViewCx, ViewHost, ViewResponse};
use crate::views::flow;

pub use grid::{CELLS, GRID, Grid, Look, Read, Swatch, Target, Unreadable, grid_of, link_of};

/// A cell's side at zoom 1 when the `cell_size` prop names none.
pub const CELL: f32 = 32.0;
/// The tallest the grid gets.
pub const MAX_HEIGHT: f32 = 480.0;
/// The smallest cell that is marked with its tile's name.
pub const MIN_MARKED: f32 = 12.0;
/// How long a painted cell is drawn painted while the map does not show
/// the change yet, in seconds: past that, the change was not made.
pub const PAINTED_FOR: f64 = 3.0;
/// What starting a map over, or one not made yet, empty is called.
pub const START_EMPTY: &str = "Start an empty one";
/// What a part's map that doesn't hold to its contract says.
pub const INVALID_MAP: &str = "This map can't be read as a tile map (tile_map@1)";
/// What a grid field that isn't rows of tile names says.
pub const INVALID_ROWS: &str = "This grid can't be read: it must be rows of tile names or null";

/// The shortest the grid's well gets.
pub const MIN_WELL: f32 = 60.0;

/// A square cell's side at zoom 1 for a map `[rows, cols]` big in a room
/// `room` big, and the tallest its well gets. Alone in a pane with an end
/// (`alone`), the map fits the pane, as big as its width and height allow,
/// leaving `under` for the row under it (its zoom row, measured: it wraps
/// in a narrow pane; the tiles to paint with are pinned under the room it
/// was given) (live run 9's level was a strip of 6 px cells); otherwise
/// its cells are the `natural` size, or less to fit the width.
pub fn fitted_cell(
    [rows, cols]: [f32; 2],
    under: f32,
    room: egui::Vec2,
    natural: f32,
    alone: bool,
) -> (f32, f32) {
    if alone && room.y.is_finite() {
        let most = (room.y - under).max(MIN_WELL);
        return ((room.x / cols).min(most / rows), most);
    }
    (natural.min(room.x / cols), MAX_HEIGHT)
}

/// `view.tile_grid`.
pub struct TileGrid;

/// Where a tile is drawn from, and how.
pub(crate) struct Drawn<'a> {
    /// The tile set's sheet, when one is linked.
    pub sheet: Option<&'a Sheet>,
    /// The corners' rounding.
    pub rounding: f32,
}

/// The largest picture any tile is asked for, in pixels.
pub const MAX_SHEET: f32 = 4096.0;

/// Draw `look` into `rect`: its tile's cell of the sheet, else (a sheet
/// not made, or not its spec's grid, or no sheet linked) a swatch in the
/// tile's hue marked with `label` when there is room; nothing for an
/// empty cell.
pub(crate) fn draw_look(
    painter: &Painter,
    host: &dyn ViewHost,
    theme: &Theme,
    drawn: &Drawn<'_>,
    (look, rect): (&Look, Rect),
    label: Option<&str>,
) {
    let (picture, hue) = match look {
        Look::Empty => return,
        Look::Tile(at) => (
            drawn
                .sheet
                .and_then(|sheet| tile_picture(host, sheet, *at, rect.width())),
            tile_hue(theme, *at),
        ),
        Look::Named(_) => (None, theme.text_tertiary.gamma_multiply(0.5)),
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

/// The sheet's picture and the cell of it tile `at` is, the picture asked
/// for big enough that the cell covers `side` points sharply; none when
/// the sheet isn't cut or has no picture (yet).
pub(crate) fn tile_picture(
    host: &dyn ViewHost,
    sheet: &Sheet,
    at: usize,
    side: f32,
) -> Option<(egui::TextureId, Rect)> {
    let uv = sheet.uv(at)?;
    let (w, h) = sheet.spec.size();
    let scale = (side * 2.0 / sheet.spec.tile_size as f32).max(1.0);
    let max = (w.max(h) as f32 * scale).min(MAX_SHEET).ceil() as u32;
    let texture = host.image(&sheet.item, &sheet.slot, max)?;
    Some((texture, uv))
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
        sheet: grid.sheet.as_ref(),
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
        let top = ui.cursor().top();
        let grid = match grid_of(slice, props, cx.linked, cx.host) {
            None => {
                states::unsupported(ui, cx.theme, self.id(), slice);
                return out;
            }
            Some(Err(unreadable)) => {
                let title = match props.str("part") {
                    Some(_) => INVALID_MAP,
                    None => INVALID_ROWS,
                };
                out.fix = unreadable_state(ui, cx, slice, &unreadable, title);
                return out;
            }
            Some(Ok(grid)) => grid,
        };
        if let Some(note) = &grid.note {
            ui.label(
                egui::RichText::new(note)
                    .size(cx.theme.caption_size)
                    .color(cx.theme.warn),
            );
        }
        let size = grid.size();
        if size[0] == 0 || size[1] == 0 {
            states::empty(ui, cx.theme, cx.empty_hint);
            return out;
        }
        let theme = cx.theme;
        // Alone in its pane the map grows to it: it needs its note and the
        // least well.
        let under = under_row(ui, cx);
        crate::view::keep_least_height(ui, cx, ui.cursor().top() - top + MIN_WELL + under);
        let width = ui.available_width();
        let (pan, zoom) = flow::view_of(state);
        let natural = props.f64("cell_size").map_or(CELL, |side| side as f32);
        let (cell, most) = fitted_cell(
            [size[0] as f32, size[1] as f32],
            under,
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
        let spare = match cx.alone {
            true => (rect.size() - drawn_size).max(vec2(0.0, 0.0)) / 2.0,
            false => vec2(0.0, 0.0),
        };
        let layout = Layout {
            origin: rect.min + spare + vec2(pan[0], pan[1]),
            cell,
            size,
        };
        let painter = ui.painter().with_clip_rect(rect);
        let drawn = Drawn {
            sheet: grid.sheet.as_ref(),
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
                let label = grid.name(row, col);
                draw_look(&painter, cx.host, theme, &drawn, (&look, at), label);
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
        let still = |entity: &&entities::Entity| moving.as_ref() != Some(&entity.pointer());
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
        controls_row(ui, cx, (Some(readout), rect.bottom()), &mut out);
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
        if !groups.contains(&one.group()) {
            groups.push(one.group());
        }
    }
    let place = groups
        .iter()
        .position(|group| *group == entity.group())
        .unwrap_or(0);
    let color = MARKER_COLORS[place % MARKER_COLORS.len()];
    let radius = (at.width() * 0.32).max(3.0);
    painter.circle(at.center(), radius, color, Stroke::new(1.5, Color32::WHITE));
    if at.width() >= MIN_MARKED {
        let initial: String = entity
            .group()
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

/// What a part's map that can't be shown shows: not made yet, with
/// [`START_EMPTY`] when it can be started; else invalid ([`states::invalid`])
/// with its problems under `title`, and [`START_EMPTY`] to start it over
/// when it can be. The button is there only where the map can be painted
/// (`ctl.tile_paint` writes the change), and off when the item's edit
/// policy refuses it; `true` on its press.
fn unreadable_state(
    ui: &mut Ui,
    cx: &ViewCx<'_>,
    slice: &ModelSlice,
    unreadable: &Unreadable,
    title: &str,
) -> bool {
    let start = unreadable.start.as_ref().filter(|_| cx.needs.cells);
    let permitted = match (slice, start) {
        (ModelSlice::Item { item }, Some(change)) => item.policy.permits(change.kind()),
        _ => false,
    };
    let fix = start.map(|_| (START_EMPTY, permitted));
    if !unreadable.is_unmade() {
        let invalid = states::Invalid {
            title,
            errors: &unreadable.errors,
            fix,
            part: &super::part_name(slice),
        };
        return states::invalid(ui, cx.theme, &invalid);
    }
    states::empty(ui, cx.theme, NOT_MADE);
    let mut pressed = false;
    if let Some((label, enabled)) = fix {
        ui.vertical_centered(|ui| {
            let style = crate::controls::ButtonStyle::Primary;
            pressed = crate::controls::button(ui, label, style, enabled).clicked();
        });
    }
    pressed
}

mod drag;
pub mod entities;
mod grid;

#[cfg(test)]
mod tests;
