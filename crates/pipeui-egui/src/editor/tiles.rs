//! `tile_map`: a tile map editor over a tileset picture.
//!
//! Tools: paint (B), erase (E), fill (G), rectangle (R), pick a tile from
//! the map (I) and objects (O: click empty ground to place one, click one to
//! pick it, drag it to move it). Cmd/Ctrl+Z undoes, Shift+Cmd/Ctrl+Z redoes,
//! Cmd/Ctrl+S saves, Delete removes the picked object and Escape lets it
//! go. Only the cells on screen are drawn.

use egui::{
    Align2, Color32, Key, Modifiers, Painter, PointerButton, Pos2, Rect, Response, Sense, Stroke,
    StrokeKind, TextureId, Ui, Vec2, pos2, vec2,
};
use pipeui_core::payload::{ContentHash, Payload};
use serde_json::Value;

use super::tilemap::{EMPTY, Layer, MAX_TILE, MAX_TILES, TileMap, snap};
use super::view::{self, Nudge, View};
use super::{
    Arrival, Command, Echoes, History, arrival, button, emit_dirty, height, history_buttons, inbox,
    key, label, reload_bar, size,
};
use crate::decode::prop_strings;
use crate::elements::{Cx, El};
use crate::host::{ImageRequest, placeholder};
use crate::media::{file_path, source};
use crate::theme::Theme;

/// A new map's size in tiles when the element names none.
pub const SIZE: [usize; 2] = [16, 12];
/// A new map's tile size in pixels when the element names none.
pub const TILE: [usize; 2] = [16, 16];
/// How many numbered tiles a map without a tileset offers.
pub const PLAIN_TILES: i64 = 16;
/// What screen readers call the map when the element names nothing.
pub const NAME: &str = "Tile map";
/// A tile in the picker, in points.
pub const PICK: f32 = 28.0;
/// The least on-screen size of a tile at which the grid shows.
pub const GRID_FROM: f32 = 8.0;

/// What the layer and object controls say.
pub const LAYER: &str = "Layer";
/// See [`LAYER`].
pub const ADD_LAYER: &str = "Add layer";
/// See [`LAYER`].
pub const HIDE_LAYER: &str = "Hide layer";
/// See [`LAYER`].
pub const SHOW_LAYER: &str = "Show layer";
/// See [`LAYER`].
pub const OBJECT_TYPE: &str = "Object type";
/// See [`LAYER`].
pub const DELETE_OBJECT: &str = "Delete object";

/// A map tool.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum Tool {
    /// Paint the picked tile.
    #[default]
    Paint,
    /// Clear cells.
    Erase,
    /// Fill an area of one tile.
    Fill,
    /// Fill a rectangle.
    Rect,
    /// Pick the tile under the pointer.
    Pick,
    /// Place, pick and move objects.
    Objects,
}

/// Every tool: its label, its key and what it is.
pub(crate) const TOOLS: [(&str, Key, Tool); 6] = [
    ("Paint", Key::B, Tool::Paint),
    ("Erase", Key::E, Tool::Erase),
    ("Fill", Key::G, Tool::Fill),
    ("Rectangle", Key::R, Tool::Rect),
    ("Pick tile", Key::I, Tool::Pick),
    ("Objects", Key::O, Tool::Objects),
];

/// A drag in progress.
#[derive(Debug, Clone)]
struct Drag {
    /// The map before it, for undo.
    before: TileMap,
    /// The cell it started on.
    anchor: [usize; 2],
    /// The cell it is on now.
    last: [usize; 2],
    /// The object it moves, if any.
    moving: Option<usize>,
}

/// One tile map's state.
#[derive(Debug, Default)]
pub(crate) struct TileState {
    /// The map being edited.
    map: Option<TileMap>,
    /// The value that arrived last.
    loaded: Option<ContentHash>,
    /// Why the value that arrived last isn't a map.
    error: Option<String>,
    /// A changed map waiting for Reload.
    incoming: Option<TileMap>,
    /// Undo and redo.
    history: History<TileMap>,
    /// The maps emitted lately.
    echoes: Echoes<Value>,
    /// The tool in hand.
    tool: Tool,
    /// The tile in hand.
    tile: i64,
    /// The layer edited.
    layer: usize,
    /// The object type placed, by index.
    kind: usize,
    /// The view, once zoomed or panned.
    view: Option<View>,
    /// A drag in progress.
    drag: Option<Drag>,
    /// The picked object, by index.
    picked: Option<usize>,
    /// Whether the canvas takes keyboard focus back next frame.
    refocus: bool,
    /// Whether there are unsaved edits.
    dirty: bool,
    /// The `dirty` last emitted.
    sent_dirty: Option<bool>,
}

/// Something the user asked for this frame.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Act {
    Tool(Tool),
    Command(Command),
    Nudge(Nudge),
    Tile(i64),
    Layer(usize),
    AddLayer,
    ToggleLayer,
    Kind(usize),
    Delete,
    Deselect,
    Reload,
}

/// The tileset as drawn: its texture, its size in pixels and how many
/// tiles across and down it holds.
#[derive(Debug, Clone, Copy)]
struct Tileset {
    texture: TextureId,
    size: Vec2,
    tile: Vec2,
    columns: i64,
    count: i64,
}

/// Draw a tile map.
pub(crate) fn tile_map(ui: &mut Ui, el: &El<'_>, cx: &mut Cx<'_>) {
    let mut state = cx.state(el.key).tiles.take().unwrap_or_default();
    show(ui, el, cx, &mut state);
    cx.state(el.key).tiles = Some(state);
}

/// Draw it with `state`.
fn show(ui: &mut Ui, el: &El<'_>, cx: &mut Cx<'_>, state: &mut TileState) {
    let mut map = match load(el, cx, state) {
        Ok(map) => map,
        Err(note) => {
            let (id, rect) = ui.allocate_space(vec2(ui.available_width(), height(el)));
            placeholder(ui, &cx.host.theme().clone(), id, rect, &note);
            return;
        }
    };
    state.layer = state.layer.min(map.layers.len() - 1);
    state.picked = state.picked.filter(|at| *at < map.objects.len());
    for patch in inbox(cx, el, "object") {
        let before = map.clone();
        if let Some(at) = map.update_object(&patch) {
            state.picked = Some(at);
            finish(el, cx, state, &map, before);
        }
    }
    let tileset = tileset(ui, el, cx, &map);
    let kinds = kinds(el);
    let canvas_id = el.id().with("canvas");
    let focused = super::focus(ui, canvas_id, &mut state.refocus);
    let mut acts = toolbar(ui, el, cx, state, &map, &kinds);
    acts.extend(picker(ui, cx, state, tileset));
    if state.incoming.is_some() && reload_bar(ui, cx) {
        acts.push(Act::Reload);
    }
    // A press on the toolbar took focus from the canvas; it gets it back next
    // frame.
    if !acts.is_empty() {
        state.refocus = true;
        ui.ctx().request_repaint();
    }
    acts.extend(keys(ui, focused));
    let nudge = acts.iter().find_map(|act| match act {
        Act::Nudge(nudge) => Some(*nudge),
        _ => None,
    });
    for act in acts {
        apply(el, cx, state, &mut map, act);
    }
    let kind = kinds[state.kind.min(kinds.len() - 1)].clone();
    canvas(
        ui,
        el,
        cx,
        state,
        &mut map,
        (canvas_id, nudge, tileset, &kind),
    );
    emit_dirty(cx, el, state.dirty, &mut state.sent_dirty);
    state.map = Some(map);
}

/// The map to edit: the one held, the one that arrived, or a blank one; or
/// why there is none.
fn load(el: &El<'_>, cx: &Cx<'_>, state: &mut TileState) -> Result<TileMap, String> {
    if let Some(payload) = cx.value(el.node, "value") {
        let hash = payload.hash();
        if state.loaded != Some(hash) {
            state.loaded = Some(hash);
            state.error = None;
            let read = payload
                .as_json()
                .map_err(|error| error.to_string())
                .and_then(|value| TileMap::read(&value));
            match read {
                Ok(map) => arrived(state, map),
                Err(why) => state.error = Some(why),
            }
        }
    }
    match (state.map.take(), &state.error) {
        (Some(map), _) => Ok(map),
        (None, Some(why)) => Err(why.clone()),
        (None, None) => {
            let names = prop_strings(el.element, "layers");
            let layers = match names.is_empty() {
                true => vec!["ground".to_owned()],
                false => names,
            };
            let tile = size(el, "tile_size", TILE, MAX_TILE);
            Ok(TileMap::blank(
                size(el, "size", SIZE, MAX_TILES),
                tile,
                &layers,
            ))
        }
    }
}

/// A map arrived: load it, offer it, or know it as the editor's own.
fn arrived(state: &mut TileState, map: TileMap) {
    let own = state.echoes.knows(&map.json()) || state.map.as_ref() == Some(&map);
    match arrival(true, own, state.dirty) {
        Arrival::Keep => {}
        Arrival::Load => {
            replace(state);
            state.map = Some(map);
        }
        Arrival::Offer => state.incoming = Some(map),
    }
}

/// A different map is edited from now on: forget the history and the
/// picked object.
fn replace(state: &mut TileState) {
    state.history.clear();
    state.incoming = None;
    state.picked = None;
    state.dirty = false;
}

/// The object types the element offers.
fn kinds(el: &El<'_>) -> Vec<String> {
    let kinds = prop_strings(el.element, "object_types");
    match kinds.is_empty() {
        true => vec!["marker".to_owned()],
        false => kinds,
    }
}

/// The tileset picture, once decoded.
fn tileset(ui: &Ui, el: &El<'_>, cx: &mut Cx<'_>, map: &TileMap) -> Option<Tileset> {
    let port = cx.value(el.node, "tileset").cloned();
    let file = file_path(port.as_ref());
    let prop = map.tileset.as_deref().or(el.str("tileset"));
    let source = source(port.as_ref(), file.as_deref(), prop)?;
    let request = ImageRequest {
        node: el.node,
        source,
        pixels: false,
    };
    let (texture, size) = cx.host.image(ui.ctx(), &request).ready()?;
    let columns = (size.x as usize / map.tile_width).max(1) as i64;
    let rows = (size.y as usize / map.tile_height).max(1) as i64;
    Some(Tileset {
        texture,
        size,
        tile: vec2(map.tile_width as f32, map.tile_height as f32),
        columns,
        count: columns * rows,
    })
}

/// The tools, history, zoom, layer and object controls; what was pressed.
fn toolbar(
    ui: &mut Ui,
    el: &El<'_>,
    cx: &Cx<'_>,
    state: &TileState,
    map: &TileMap,
    kinds: &[String],
) -> Vec<Act> {
    let mut acts = Vec::new();
    ui.horizontal_wrapped(|ui| {
        for (name, key, tool) in TOOLS {
            if button(ui, cx, name, key.name(), state.tool == tool, true) {
                acts.push(Act::Tool(tool));
            }
        }
    });
    ui.horizontal_wrapped(|ui| {
        let (undo, redo) = (state.history.can_undo(), state.history.can_redo());
        acts.extend(history_buttons(ui, cx, undo, redo, state.dirty).map(Act::Command));
        acts.extend(view::buttons(ui, cx).map(Act::Nudge));
    });
    ui.horizontal_wrapped(|ui| {
        let names: Vec<String> = map.layers.iter().map(|layer| layer.name.clone()).collect();
        let mut layer = Some(state.layer);
        let id = el.id().with("layer");
        if cx
            .host
            .controls()
            .select(ui, id, LAYER, &names, &mut layer)
            .changed()
        {
            acts.extend(layer.map(Act::Layer));
        }
        let shown = map.layers[state.layer].visible;
        if button(
            ui,
            cx,
            if shown { HIDE_LAYER } else { SHOW_LAYER },
            "",
            false,
            true,
        ) {
            acts.push(Act::ToggleLayer);
        }
        if button(ui, cx, ADD_LAYER, "", false, true) {
            acts.push(Act::AddLayer);
        }
        if state.tool == Tool::Objects {
            let mut kind = Some(state.kind.min(kinds.len() - 1));
            let id = el.id().with("kind");
            if cx
                .host
                .controls()
                .select(ui, id, OBJECT_TYPE, kinds, &mut kind)
                .changed()
            {
                acts.extend(kind.map(Act::Kind));
            }
            if button(
                ui,
                cx,
                DELETE_OBJECT,
                "Delete",
                false,
                state.picked.is_some(),
            ) {
                acts.push(Act::Delete);
            }
        }
    });
    acts
}

/// The tiles to paint with; the one picked.
fn picker(ui: &mut Ui, cx: &Cx<'_>, state: &TileState, tileset: Option<Tileset>) -> Vec<Act> {
    let theme = cx.host.theme().clone();
    let count = tileset.map_or(PLAIN_TILES, |tileset| tileset.count);
    let mut acts = Vec::new();
    ui.horizontal_wrapped(|ui| {
        for tile in 0..count {
            let (rect, response) = ui.allocate_exact_size(vec2(PICK, PICK), Sense::click());
            draw_tile(ui.painter(), &theme, tileset, tile, rect);
            let stroke = match tile == state.tile {
                true => Stroke::new(2.0, theme.accent),
                false => Stroke::new(1.0, theme.hairline),
            };
            ui.painter()
                .rect_stroke(rect, 2.0, stroke, StrokeKind::Inside);
            let name = format!("Tile {tile}");
            response.widget_info(move || {
                egui::WidgetInfo::labeled(egui::Role::Button, true, name.clone())
            });
            if response.clicked() {
                acts.push(Act::Tile(tile));
            }
        }
    });
    acts
}

/// Draw tile `tile` in `rect`: its part of the tileset, or a numbered
/// swatch without one.
fn draw_tile(painter: &Painter, theme: &Theme, tileset: Option<Tileset>, tile: i64, rect: Rect) {
    match tileset {
        Some(set) => {
            let (column, row) = ((tile % set.columns) as f32, (tile / set.columns) as f32);
            let share = set.tile / set.size;
            let uv = Rect::from_min_size(pos2(column * share.x, row * share.y), share);
            painter.image(set.texture, rect, uv, Color32::WHITE);
        }
        None => {
            painter.rect_filled(rect, 0.0, theme.series(tile as usize).gamma_multiply(0.7));
            if rect.height() >= 14.0 {
                let font = theme.font((rect.height() * 0.4).min(theme.caption_size));
                painter.text(rect.center(), Align2::CENTER_CENTER, tile, font, theme.text);
            }
        }
    }
}

/// The keys pressed while the map has focus.
fn keys(ui: &Ui, focused: bool) -> Vec<Act> {
    let none = Modifiers::NONE;
    let mut acts: Vec<Act> = super::shortcut(ui, focused)
        .map(Act::Command)
        .into_iter()
        .collect();
    acts.extend(
        TOOLS.iter().filter_map(|(_, code, tool)| {
            key(ui, focused, none, *code).then_some(Act::Tool(*tool))
        }),
    );
    acts.extend(view::keys(ui, focused).map(Act::Nudge));
    for (code, act) in [
        (Key::Escape, Act::Deselect),
        (Key::Delete, Act::Delete),
        (Key::Backspace, Act::Delete),
    ] {
        if key(ui, focused, none, code) {
            acts.push(act);
        }
    }
    acts
}

/// Do what the user asked.
fn apply(el: &El<'_>, cx: &mut Cx<'_>, state: &mut TileState, map: &mut TileMap, act: Act) {
    let before = map.clone();
    match act {
        Act::Tool(tool) => state.tool = tool,
        Act::Command(Command::Undo) => {
            if state.history.undo(map) {
                changed(el, cx, state, map);
            }
        }
        Act::Command(Command::Redo) => {
            if state.history.redo(map) {
                changed(el, cx, state, map);
            }
        }
        Act::Command(Command::Save) => {
            state.dirty = false;
            let value = map.json();
            cx.emit(el.node, "save", Payload::json(&value));
            state.echoes.sent(value);
        }
        Act::Nudge(_) => {}
        Act::Tile(tile) => {
            state.tile = tile;
            if state.tool != Tool::Paint && state.tool != Tool::Fill && state.tool != Tool::Rect {
                state.tool = Tool::Paint;
            }
        }
        Act::Layer(layer) => state.layer = layer,
        Act::AddLayer => {
            let name = format!("layer {}", map.layers.len() + 1);
            let mut layer = Layer::named(&name);
            layer.tiles = vec![EMPTY; map.width * map.height];
            map.layers.push(layer);
            state.layer = map.layers.len() - 1;
            finish(el, cx, state, map, before);
        }
        Act::ToggleLayer => {
            let layer = &mut map.layers[state.layer];
            layer.visible = !layer.visible;
            finish(el, cx, state, map, before);
        }
        Act::Kind(kind) => state.kind = kind,
        Act::Delete => {
            if let Some(at) = state.picked.take() {
                map.objects.remove(at);
                pick(el, cx, state, map, None);
                finish(el, cx, state, map, before);
            }
        }
        Act::Deselect => pick(el, cx, state, map, None),
        Act::Reload => {
            if let Some(incoming) = state.incoming.take() {
                replace(state);
                *map = incoming;
            }
        }
    }
}

/// The map changed: it has unsaved edits, and `change` says so.
fn changed(el: &El<'_>, cx: &mut Cx<'_>, state: &mut TileState, map: &TileMap) {
    state.dirty = true;
    state.layer = state.layer.min(map.layers.len() - 1);
    state.picked = state.picked.filter(|at| *at < map.objects.len());
    let value = map.json();
    cx.emit(el.node, "change", Payload::json(&value));
    state.echoes.sent(value);
}

/// An edit ended: when it changed the map, remember the map before it.
fn finish(el: &El<'_>, cx: &mut Cx<'_>, state: &mut TileState, map: &TileMap, before: TileMap) {
    if *map != before {
        state.history.record(before);
        changed(el, cx, state, map);
    }
}

/// Pick object `at` (or none) and emit it.
fn pick(el: &El<'_>, cx: &mut Cx<'_>, state: &mut TileState, map: &TileMap, at: Option<usize>) {
    state.picked = at;
    let value = at
        .and_then(|at| serde_json::to_value(&map.objects[at]).ok())
        .unwrap_or(Value::Null);
    cx.emit(el.node, "select", Payload::json(&value));
}

/// What the canvas needs besides the map: its id, a zoom asked for, the
/// tileset and the object type placed.
type Extras<'a> = (egui::Id, Option<Nudge>, Option<Tileset>, &'a str);

/// The canvas: the map zoomed and panned, its layers, grid and objects;
/// the tools act on it.
fn canvas(
    ui: &mut Ui,
    el: &El<'_>,
    cx: &mut Cx<'_>,
    state: &mut TileState,
    map: &mut TileMap,
    (id, nudge, tileset, kind): Extras<'_>,
) {
    let (_, rect) = ui.allocate_space(view::canvas_size(ui, height(el)));
    let response = ui.interact(rect, id, Sense::click_and_drag());
    let name = label(el, NAME);
    response.widget_info(move || egui::WidgetInfo::labeled(egui::Role::Canvas, true, name.clone()));
    super::focus_on_press(ui, &response);
    let fit = View::fit(rect, vec2(map.width as f32, map.height as f32));
    state.view = view::navigate(ui, &response, rect, state.view, fit, nudge);
    let view = state.view.unwrap_or(fit);
    tools(ui, el, cx, state, map, &response, (&view, kind));
    paint(ui, cx, state, map, &response, &view, tileset);
    status(ui, cx, state, map, &response, &view);
}

/// What the tool in hand does with this frame's pointer on the canvas.
fn tools(
    ui: &Ui,
    el: &El<'_>,
    cx: &mut Cx<'_>,
    state: &mut TileState,
    map: &mut TileMap,
    response: &Response,
    (view, kind): (&View, &str),
) {
    let (rect, size) = (response.rect, map.size());
    let clicked = response.clicked();
    let started = response.drag_started_by(PointerButton::Primary);
    let origin = match started {
        true => ui.input(|input| input.pointer.press_origin()),
        false => response.interact_pointer_pos(),
    };
    let pressed = origin.filter(|_| clicked || started);
    if let Some((pos, at)) =
        pressed.and_then(|pos| view::cell(view, rect, pos, size).map(|at| (pos, at)))
    {
        let point = view.grid(rect, pos);
        let point = [f64::from(point.x), f64::from(point.y)];
        begin(el, cx, state, map, (at, point), kind);
    }
    let held = response.dragged_by(PointerButton::Primary) || clicked;
    if let Some(pos) = response.interact_pointer_pos().filter(|_| held) {
        let point = view.grid(rect, pos);
        let at = view::clamped(view, rect, pos, size);
        extend(state, map, at, [f64::from(point.x), f64::from(point.y)]);
    }
    if clicked || response.drag_stopped_by(PointerButton::Primary) {
        end(el, cx, state, map);
    }
}

/// The tool in hand starts on cell `at`, at `point` in tiles.
fn begin(
    el: &El<'_>,
    cx: &mut Cx<'_>,
    state: &mut TileState,
    map: &mut TileMap,
    (at, point): ([usize; 2], [f64; 2]),
    kind: &str,
) {
    let before = map.clone();
    let layer = state.layer;
    let mut moving = None;
    match state.tool {
        Tool::Fill => {
            map.fill(layer, at, state.tile);
            finish(el, cx, state, map, before);
            return;
        }
        Tool::Pick => {
            let tile = map.get(layer, at);
            state.tile = if tile == EMPTY { state.tile } else { tile };
            state.tool = Tool::Paint;
            return;
        }
        Tool::Paint => map.set(layer, at, state.tile),
        Tool::Erase => map.set(layer, at, EMPTY),
        Tool::Rect => {}
        Tool::Objects => {
            let index = match map.object_at(point) {
                Some(index) => index,
                None => map.add_object(kind, snap(point)),
            };
            pick(el, cx, state, map, Some(index));
            moving = Some(index);
        }
    }
    state.drag = Some(Drag {
        before,
        anchor: at,
        last: at,
        moving,
    });
}

/// The drag moved to cell `at`, `point` in tiles.
fn extend(state: &mut TileState, map: &mut TileMap, at: [usize; 2], point: [f64; 2]) {
    let tile = match state.tool {
        Tool::Erase => EMPTY,
        _ => state.tile,
    };
    let Some(drag) = &mut state.drag else {
        return;
    };
    if matches!(state.tool, Tool::Paint | Tool::Erase) {
        for cell in view::line(drag.last, at) {
            map.set(state.layer, cell, tile);
        }
    }
    if let Some(index) = drag.moving {
        let [x, y] = snap(point);
        map.objects[index].x = x.clamp(0.0, map.width as f64);
        map.objects[index].y = y.clamp(0.0, map.height as f64);
    }
    drag.last = at;
}

/// The drag ended.
fn end(el: &El<'_>, cx: &mut Cx<'_>, state: &mut TileState, map: &mut TileMap) {
    let Some(drag) = state.drag.take() else {
        return;
    };
    if state.tool == Tool::Rect {
        map.rect(state.layer, drag.anchor, drag.last, state.tile);
    }
    finish(el, cx, state, map, drag.before);
}

/// Paint the canvas: the visible layers' cells on screen, the grid, the
/// rectangle being drawn, the objects and the cell under the pointer.
fn paint(
    ui: &Ui,
    cx: &Cx<'_>,
    state: &TileState,
    map: &TileMap,
    response: &Response,
    view: &View,
    tileset: Option<Tileset>,
) {
    let (theme, rect) = (cx.host.theme().clone(), response.rect);
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, theme.radius, theme.inset);
    let whole = view.rect(rect, Pos2::ZERO, pos2(map.width as f32, map.height as f32));
    painter.rect(
        whole,
        0.0,
        theme.raised,
        Stroke::new(1.0, theme.border),
        StrokeKind::Outside,
    );
    let cell = |[x, y]: [usize; 2]| {
        let min = pos2(x as f32, y as f32);
        view.rect(rect, min, min + vec2(1.0, 1.0))
    };
    let [left, top] = view::clamped(view, rect, rect.min, map.size());
    let [right, bottom] = view::clamped(view, rect, rect.max, map.size());
    for layer in map.layers.iter().filter(|layer| layer.visible) {
        for y in top..=bottom {
            for x in left..=right {
                let tile = layer.tiles[y * map.width + x];
                if tile != EMPTY {
                    draw_tile(&painter, &theme, tileset, tile, cell([x, y]));
                }
            }
        }
    }
    for [a, b] in view::grid_lines(view, rect, map.size(), GRID_FROM) {
        painter.line_segment([a, b], Stroke::new(1.0, theme.hairline.gamma_multiply(0.6)));
    }
    if let Some(drag) = state.drag.as_ref().filter(|_| state.tool == Tool::Rect) {
        let [x, y, w, h] = view::span(drag.anchor, drag.last);
        let area = cell([x, y]).union(cell([x + w - 1, y + h - 1]));
        painter.rect_stroke(
            area,
            0.0,
            Stroke::new(1.5, theme.accent),
            StrokeKind::Inside,
        );
    }
    let radius = (view.zoom * 0.3).max(5.0);
    for (index, object) in map.objects.iter().enumerate() {
        let at = view.screen(rect, pos2(object.x as f32, object.y as f32));
        painter.circle(
            at,
            radius,
            theme.series(object.kind.len()),
            Stroke::new(1.5, theme.text),
        );
        if state.picked == Some(index) {
            painter.circle_stroke(at, radius + 3.0, Stroke::new(2.0, theme.accent));
        }
        let font = theme.font(theme.caption_size);
        painter.text(
            at - vec2(0.0, radius + 2.0),
            Align2::CENTER_BOTTOM,
            &object.kind,
            font,
            theme.text,
        );
    }
    if let Some(at) = response
        .hover_pos()
        .and_then(|pos| view::cell(view, rect, pos, map.size()))
    {
        painter.rect_stroke(
            cell(at),
            0.0,
            Stroke::new(1.0, theme.accent),
            StrokeKind::Inside,
        );
    }
}

/// The line under the canvas: the map's size, the layer, and the cell and
/// tile under the pointer.
fn status(
    ui: &mut Ui,
    cx: &Cx<'_>,
    state: &TileState,
    map: &TileMap,
    response: &Response,
    view: &View,
) {
    let theme = cx.host.theme();
    let layer = &map.layers[state.layer];
    let mut parts = vec![
        format!("{} x {} tiles", map.width, map.height),
        format!("layer {}", layer.name),
        format!("tile {}", state.tile),
    ];
    if let Some(at) = response
        .hover_pos()
        .and_then(|pos| view::cell(view, response.rect, pos, map.size()))
    {
        parts.push(format!(
            "x {}, y {}: {}",
            at[0],
            at[1],
            map.get(state.layer, at)
        ));
    }
    let text = egui::RichText::new(parts.join("  |  "))
        .size(theme.caption_size)
        .color(theme.text_secondary);
    ui.label(text);
}
