//! `tile_grid`: a grid of cells drawn from an atlas picture, in layers,
//! with objects (points with a type and properties) placed on it.
//!
//! Its gestures do what the tool it was given does (paint, erase, fill,
//! rect, pick, object, none) and its `ops` port takes edits; the tools,
//! tiles, layers and buttons are other elements piped to it. Only the
//! cells on screen are drawn. While focused, Cmd/Ctrl+Z undoes,
//! Shift+Cmd/Ctrl+Z redoes, Cmd/Ctrl+S saves, Delete removes the picked
//! object and Escape lets it go.

use egui::{
    Align2, Key, Modifiers, PointerButton, Pos2, Response, Sense, Stroke, StrokeKind, Ui, pos2,
    vec2,
};
use pipeui_core::payload::{ContentHash, Payload};
use serde_json::{Value, json};

use super::atlas::{self, Atlas};
use super::tilemap::{EMPTY, MAX_TILE, MAX_TILES, TileMap, snap};
use super::view::{self, Nudge, View};
use super::{
    Arrival, Command, Docket, Echoes, Watched, area, arrival, commands, height, inbox, index, key,
    label, number, op_batches, pointer, points, reload_bar, size, status_line,
};
use crate::decode::prop_strings;
use crate::elements::{Cx, El};
use crate::host::placeholder;

/// A new map's size in cells when the element names none.
pub const SIZE: [usize; 2] = [16, 12];
/// A new map's cell size in pixels when the element names none.
pub const TILE: [usize; 2] = [16, 16];
/// What screen readers call the grid when the element names nothing.
pub const NAME: &str = "Tile grid";
/// The least on-screen size of a cell at which the grid lines show.
pub const GRID_FROM: f32 = 8.0;
/// The type of an object placed with no type named.
pub const OBJECT: &str = "object";

/// What a gesture on the grid does.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum Tool {
    /// Paint the tile in hand.
    #[default]
    Paint,
    /// Clear cells.
    Erase,
    /// Fill an area of one tile.
    Fill,
    /// Fill a rectangle.
    Rect,
    /// Take the tile under the pointer.
    Pick,
    /// Place, pick and move objects.
    Object,
    /// Nothing: gestures only emit `pointer`.
    None,
}

/// Every tool by name.
pub(crate) const TOOLS: [(&str, Tool); 7] = [
    ("paint", Tool::Paint),
    ("erase", Tool::Erase),
    ("fill", Tool::Fill),
    ("rect", Tool::Rect),
    ("pick", Tool::Pick),
    ("object", Tool::Object),
    ("none", Tool::None),
];

/// The tool in hand: what it does, and the tile or object type it uses.
#[derive(Debug, Clone, PartialEq, Default)]
pub(crate) struct Brush {
    /// What a gesture does.
    pub tool: Tool,
    /// The tile it paints, overriding the tile in hand.
    pub tile: Option<i64>,
    /// The type of the objects it places.
    pub kind: Option<String>,
}

/// The brush a `tool` value names: a tool's name, or `{"tool", "tile",
/// "type"}`; an unknown tool does nothing.
pub(crate) fn brush(value: &Value) -> Brush {
    let name = value
        .as_str()
        .or_else(|| value.get("tool").and_then(Value::as_str))
        .unwrap_or_default();
    let tool = TOOLS
        .iter()
        .find(|(known, _)| *known == name)
        .map_or(Tool::None, |(_, tool)| *tool);
    Brush {
        tool,
        tile: value.get("tile").and_then(Value::as_i64),
        kind: value.get("type").and_then(Value::as_str).map(str::to_owned),
    }
}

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

/// One tile grid's state.
#[derive(Debug, Default)]
pub(crate) struct GridState {
    /// The map being edited.
    map: Option<TileMap>,
    /// The value that arrived last.
    loaded: Option<ContentHash>,
    /// Why the value that arrived last isn't a map.
    error: Option<String>,
    /// A changed map waiting for Reload.
    incoming: Option<TileMap>,
    /// History, unsaved edits and focus.
    doc: Docket<TileMap>,
    /// The maps emitted lately.
    echoes: Echoes<Value>,
    /// The tool in hand, once given.
    brush: Option<Brush>,
    /// The `tool` port.
    tool_port: Watched,
    /// The tile in hand.
    tile: i64,
    /// The `tile` port.
    tile_port: Watched,
    /// The layer edited.
    layer: usize,
    /// The `layer` port.
    layer_port: Watched,
    /// The view, once zoomed or panned.
    view: Option<View>,
    /// A zoom asked for under the grid, for the next frame.
    nudge: Option<Nudge>,
    /// A drag in progress.
    drag: Option<Drag>,
    /// The picked object, by index.
    picked: Option<usize>,
    /// The layers last emitted.
    sent_layers: Option<Value>,
}

impl GridState {
    /// Whether it has edits not saved.
    pub(crate) fn dirty(&self) -> bool {
        self.doc.dirty
    }

    /// Say its dirty and undo state again when next drawn.
    pub(crate) fn resend(&mut self) {
        self.doc.resend();
    }
}

/// Draw a tile grid.
pub(crate) fn tile_grid(ui: &mut Ui, el: &El<'_>, cx: &mut Cx<'_>) {
    let mut state = cx.state(el.key).grid.take().unwrap_or_default();
    show(ui, el, cx, &mut state);
    cx.state(el.key).grid = Some(state);
}

/// Draw it with `state`.
fn show(ui: &mut Ui, el: &El<'_>, cx: &mut Cx<'_>, state: &mut GridState) {
    let mut map = match load(el, cx, state) {
        Ok(map) => map,
        Err(note) => {
            let (id, rect) = ui.allocate_space(vec2(ui.available_width(), height(el)));
            placeholder(ui, &cx.host.theme().clone(), id, rect, &note);
            return;
        }
    };
    if let Some(incoming) = state.incoming.clone().filter(|_| reload_bar(ui, cx)) {
        replace(state);
        map = incoming;
    }
    take_ports(el, cx, state, &map);
    clamp(state, &map);
    for patch in inbox(cx, el, "object") {
        let before = map.clone();
        if let Some(at) = map.update_object(&patch) {
            state.picked = Some(at);
            finish(el, cx, state, &map, before);
        }
    }
    for batch in op_batches(cx, el) {
        let before = map.clone();
        let picked = state.picked;
        for op in &batch {
            apply(state, &mut map, op);
            clamp(state, &map);
        }
        if state.picked != picked {
            emit_pick(el, cx, state, &map);
        }
        finish(el, cx, state, &map, before);
    }
    let canvas_id = el.id().with("canvas");
    let focused = super::focus(ui, canvas_id, &mut state.doc.refocus);
    for command in commands(ui, cx, el, focused) {
        run(el, cx, state, &mut map, command);
    }
    keys(ui, el, cx, state, &mut map, focused);
    let path = map.tileset.clone();
    let set = atlas::load(
        ui,
        el,
        cx,
        ("tileset", path.as_deref().or(el.str("tileset"))),
        [map.tile_width, map.tile_height],
    );
    let nudge = state.nudge.take().or(view::keys(ui, focused));
    canvas(ui, el, cx, state, &mut map, (canvas_id, nudge, set));
    if state.nudge.is_some() {
        ui.ctx().request_repaint();
    }
    let layers = map.layer_list();
    if state.sent_layers.as_ref() != Some(&layers) {
        cx.emit(el.node, "layers", Payload::json(&layers));
        state.sent_layers = Some(layers);
    }
    state.doc.emit(cx, el);
    state.map = Some(map);
}

/// Keep the layer and the picked object on the map.
fn clamp(state: &mut GridState, map: &TileMap) {
    state.layer = state.layer.min(map.layers.len() - 1);
    state.picked = state.picked.filter(|at| *at < map.objects.len());
}

/// The map to edit: the one held, the one that arrived, or a blank one; or
/// why there is none.
fn load(el: &El<'_>, cx: &Cx<'_>, state: &mut GridState) -> Result<TileMap, String> {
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

/// A map arrived: load it, offer it, or know it as the grid's own.
fn arrived(state: &mut GridState, map: TileMap) {
    let own = state.echoes.knows(&map.json()) || state.map.as_ref() == Some(&map);
    match arrival(true, own, state.doc.dirty) {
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
fn replace(state: &mut GridState) {
    state.doc.reset();
    state.incoming = None;
    state.picked = None;
}

/// Take the tool, the tile and the layer from their ports when they
/// change, or the tool from the props at first.
fn take_ports(el: &El<'_>, cx: &Cx<'_>, state: &mut GridState, map: &TileMap) {
    if let Some(value) = state.tool_port.changed(cx, el, "tool") {
        state.brush = Some(brush(&value));
    }
    if state.brush.is_none() {
        let named = el.str("tool").map(|tool| brush(&json!(tool)));
        state.brush = Some(named.unwrap_or_default());
    }
    if let Some(tile) = state
        .tile_port
        .changed(cx, el, "tile")
        .and_then(|v| v.as_i64())
    {
        state.tile = tile;
    }
    let layer = state.layer_port.changed(cx, el, "layer");
    if let Some(layer) = layer.and_then(|value| map.layer_named(&value)) {
        state.layer = layer;
    }
}

/// The tool in hand.
fn tool(state: &GridState) -> Brush {
    state.brush.clone().unwrap_or_default()
}

/// The tile the tool in hand paints.
fn ink(state: &GridState) -> i64 {
    tool(state).tile.unwrap_or(state.tile)
}

/// Apply `op` to `map`.
fn apply(state: &mut GridState, map: &mut TileMap, op: &Value) {
    let layer = op
        .get("layer")
        .and_then(|layer| map.layer_named(layer))
        .unwrap_or(state.layer);
    let open = !map.layers[layer].locked;
    let tile = op.get("tile").and_then(Value::as_i64).unwrap_or(ink(state));
    let id = op.get("id").and_then(Value::as_str).unwrap_or_default();
    match op.get("op").and_then(Value::as_str).unwrap_or_default() {
        "set" if open => points(op)
            .into_iter()
            .for_each(|at| map.put(layer, at, tile)),
        "erase" if open => points(op)
            .into_iter()
            .for_each(|at| map.put(layer, at, EMPTY)),
        "fill" if open => {
            if let Some(at) = points(op).first().and_then(|at| map.cell(*at)) {
                map.fill(layer, at, tile);
            }
        }
        "rect" if open => {
            if let Some(target) = area(op).and_then(|asked| map.clip(asked)) {
                map.paint(layer, target, tile);
            }
        }
        "object_add" => {
            let kind = op.get("type").and_then(Value::as_str).unwrap_or(OBJECT);
            let at = [number(op, "x"), number(op, "y")].map(|v| v.unwrap_or(0.0));
            let index = map.add_object(kind, at);
            if let Some(properties) = op.get("properties").and_then(Value::as_object) {
                map.objects[index].properties = properties.clone();
            }
            state.picked = Some(index);
        }
        "object_move" => {
            if let Some(at) = map.object(id) {
                let object = &mut map.objects[at];
                object.x = number(op, "x").unwrap_or(object.x);
                object.y = number(op, "y").unwrap_or(object.y);
            }
        }
        "object_delete" => {
            if let Some(at) = map.object(id) {
                map.objects.remove(at);
                state.picked = None;
            }
        }
        "select" => state.picked = map.object(id),
        "layer_add" => {
            let name = op.get("name").and_then(Value::as_str);
            state.layer = map.add_layer(name, index(op, "at"));
        }
        "layer_remove" => map.remove_layer(index(op, "index").unwrap_or(layer)),
        "layer_move" => {
            if let (Some(from), Some(to)) = (index(op, "from"), index(op, "to")) {
                map.move_layer(from, to);
                if state.layer == from {
                    state.layer = to.min(map.layers.len() - 1);
                }
            }
        }
        "layer_set" => map.set_layer(index(op, "index").unwrap_or(layer), op),
        _ => {}
    }
}

/// Undo, redo or save.
fn run(el: &El<'_>, cx: &mut Cx<'_>, state: &mut GridState, map: &mut TileMap, command: Command) {
    match command {
        Command::Save => {
            state.doc.dirty = false;
            let value = map.json();
            cx.emit(el.node, "save", Payload::json(&value));
            state.echoes.sent(value);
        }
        _ => {
            if state.doc.step(map, command == Command::Undo) {
                clamp(state, map);
                changed(el, cx, state, map);
            }
        }
    }
}

/// The keys pressed while the grid has focus: Escape lets the picked
/// object go, Delete removes it.
fn keys(
    ui: &Ui,
    el: &El<'_>,
    cx: &mut Cx<'_>,
    state: &mut GridState,
    map: &mut TileMap,
    focused: bool,
) {
    let none = Modifiers::NONE;
    if key(ui, focused, none, Key::Escape) {
        pick(el, cx, state, map, None);
    }
    let delete = key(ui, focused, none, Key::Delete) || key(ui, focused, none, Key::Backspace);
    if let Some(at) = state.picked.filter(|_| delete) {
        let before = map.clone();
        map.objects.remove(at);
        pick(el, cx, state, map, None);
        finish(el, cx, state, map, before);
    }
}

/// The map changed: `change` says so.
fn changed(el: &El<'_>, cx: &mut Cx<'_>, state: &mut GridState, map: &TileMap) {
    let value = map.json();
    cx.emit(el.node, "change", Payload::json(&value));
    state.echoes.sent(value);
}

/// An edit ended: when it changed the map, remember the map before it.
fn finish(el: &El<'_>, cx: &mut Cx<'_>, state: &mut GridState, map: &TileMap, before: TileMap) {
    if state.doc.finish(map, before) {
        changed(el, cx, state, map);
    }
}

/// Pick object `at` (or none) and emit it.
fn pick(el: &El<'_>, cx: &mut Cx<'_>, state: &mut GridState, map: &TileMap, at: Option<usize>) {
    state.picked = at;
    emit_pick(el, cx, state, map);
}

/// Emit the picked object, or null.
fn emit_pick(el: &El<'_>, cx: &mut Cx<'_>, state: &GridState, map: &TileMap) {
    let value = state
        .picked
        .and_then(|at| serde_json::to_value(&map.objects[at]).ok())
        .unwrap_or(Value::Null);
    cx.emit(el.node, "select", Payload::json(&value));
}

/// What the canvas needs besides the map: its id, a zoom asked for and
/// the atlas.
type Extras = (egui::Id, Option<Nudge>, Option<Atlas>);

/// The canvas: the map zoomed and panned, its layers, grid and objects;
/// the tool acts on it.
fn canvas(
    ui: &mut Ui,
    el: &El<'_>,
    cx: &mut Cx<'_>,
    state: &mut GridState,
    map: &mut TileMap,
    (id, nudge, set): Extras,
) {
    let (_, rect) = ui.allocate_space(view::canvas_size(ui, super::fitted(ui, el)));
    let response = ui.interact(rect, id, Sense::click_and_drag());
    let name = label(el, NAME);
    response.widget_info(move || egui::WidgetInfo::labeled(egui::Role::Canvas, true, name.clone()));
    super::focus_on_press(ui, &response);
    let fit = View::fit(rect, vec2(map.width as f32, map.height as f32));
    state.view = view::navigate(ui, &response, rect, state.view, fit, nudge);
    let view = state.view.unwrap_or(fit);
    gestures(ui, el, cx, state, map, &response, &view);
    paint(ui, cx, state, map, &response, (&view, set));
    state.nudge = status(ui, cx, state, map, &response, &view);
}

/// What a pointer event says was hit: the cell, the layer and the exact
/// point in cells.
fn hit(state: &GridState, [x, y]: [usize; 2], point: [f64; 2]) -> Value {
    json!({"x": x, "y": y, "layer": state.layer, "point": point})
}

/// What the tool in hand does with this frame's pointer on the canvas.
fn gestures(
    ui: &Ui,
    el: &El<'_>,
    cx: &mut Cx<'_>,
    state: &mut GridState,
    map: &mut TileMap,
    response: &Response,
    view: &View,
) {
    let (rect, size) = (response.rect, map.size());
    let clicked = response.clicked();
    let started = response.drag_started_by(PointerButton::Primary);
    let origin = match started {
        true => ui.input(|input| input.pointer.press_origin()),
        false => response.interact_pointer_pos(),
    };
    let exact = |pos: Pos2| {
        let point = view.grid(rect, pos);
        [f64::from(point.x), f64::from(point.y)]
    };
    let pressed = origin.filter(|_| clicked || started);
    if let Some((pos, at)) =
        pressed.and_then(|pos| view::cell(view, rect, pos, size).map(|at| (pos, at)))
    {
        begin(ui, el, cx, state, map, (at, exact(pos)));
    }
    let held = response.dragged_by(PointerButton::Primary) || clicked;
    if let Some(pos) = response.interact_pointer_pos().filter(|_| held) {
        let at = view::clamped(view, rect, pos, size);
        extend(ui, el, cx, state, map, (at, exact(pos)));
    }
    if clicked || response.drag_stopped_by(PointerButton::Primary) {
        end(ui, el, cx, state, map);
    }
    let secondary = response
        .interact_pointer_pos()
        .filter(|_| response.secondary_clicked());
    if let Some(pos) = secondary {
        let at = view::clamped(view, rect, pos, size);
        let hit = hit(state, at, exact(pos));
        pointer(ui, cx, el, "click", PointerButton::Secondary, hit);
    }
}

/// The tool in hand starts on cell `at`, at `point` in cells.
fn begin(
    ui: &Ui,
    el: &El<'_>,
    cx: &mut Cx<'_>,
    state: &mut GridState,
    map: &mut TileMap,
    (at, point): ([usize; 2], [f64; 2]),
) {
    pointer(
        ui,
        cx,
        el,
        "down",
        PointerButton::Primary,
        hit(state, at, point),
    );
    let before = map.clone();
    let (layer, brush, tile) = (state.layer, tool(state), ink(state));
    let open = !map.layers[layer].locked;
    let mut moving = None;
    match brush.tool {
        Tool::Fill if open => map.fill(layer, at, tile),
        Tool::Pick => {
            let picked = map.get(layer, at);
            if picked != EMPTY {
                state.tile = picked;
                cx.emit(el.node, "tile", Payload::json(&json!(picked)));
            }
        }
        Tool::Paint if open => map.set(layer, at, tile),
        Tool::Erase if open => map.set(layer, at, EMPTY),
        Tool::Object => {
            let index = match map.object_at(point) {
                Some(index) => index,
                None => {
                    let kind = brush.kind.as_deref().unwrap_or(OBJECT);
                    map.add_object(kind, snap(point))
                }
            };
            pick(el, cx, state, map, Some(index));
            moving = Some(index);
        }
        _ => {}
    }
    state.drag = Some(Drag {
        before,
        anchor: at,
        last: at,
        moving,
    });
}

/// The drag moved to cell `at`, `point` in cells.
fn extend(
    ui: &Ui,
    el: &El<'_>,
    cx: &mut Cx<'_>,
    state: &mut GridState,
    map: &mut TileMap,
    (at, point): ([usize; 2], [f64; 2]),
) {
    let brush = tool(state);
    let tile = match brush.tool {
        Tool::Erase => EMPTY,
        _ => ink(state),
    };
    let (layer, hit) = (state.layer, hit(state, at, point));
    let open = !map.layers[layer].locked;
    let Some(drag) = &mut state.drag else {
        return;
    };
    if let Some(index) = drag.moving {
        let [x, y] = snap(point);
        map.objects[index].x = x.clamp(0.0, map.width as f64);
        map.objects[index].y = y.clamp(0.0, map.height as f64);
    }
    if drag.last == at {
        return;
    }
    if open && matches!(brush.tool, Tool::Paint | Tool::Erase) {
        for cell in view::line(drag.last, at) {
            map.set(layer, cell, tile);
        }
    }
    drag.last = at;
    pointer(ui, cx, el, "drag", PointerButton::Primary, hit);
}

/// The drag ended.
fn end(ui: &Ui, el: &El<'_>, cx: &mut Cx<'_>, state: &mut GridState, map: &mut TileMap) {
    let Some(drag) = state.drag.take() else {
        return;
    };
    let layer = state.layer;
    if tool(state).tool == Tool::Rect && !map.layers[layer].locked {
        map.rect(layer, drag.anchor, drag.last, ink(state));
    }
    let [x, y] = drag.last.map(|v| v as f64 + 0.5);
    pointer(
        ui,
        cx,
        el,
        "up",
        PointerButton::Primary,
        hit(state, drag.last, [x, y]),
    );
    finish(el, cx, state, map, drag.before);
}

/// Paint the canvas: the visible layers' cells on screen, the grid lines,
/// the rectangle being drawn, the objects and the cell under the pointer.
fn paint(
    ui: &Ui,
    cx: &Cx<'_>,
    state: &GridState,
    map: &TileMap,
    response: &Response,
    (view, set): (&View, Option<Atlas>),
) {
    let (theme, rect) = (cx.host.theme().clone(), response.rect);
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, theme.radius, theme.inset);
    let whole = view.rect(rect, Pos2::ZERO, pos2(map.width as f32, map.height as f32));
    let border = Stroke::new(1.0, theme.border);
    painter.rect(whole, 0.0, theme.raised, border, StrokeKind::Outside);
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
                    atlas::draw(&painter, &theme, set.as_ref(), tile, cell([x, y]));
                }
            }
        }
    }
    for [a, b] in view::grid_lines(view, rect, map.size(), GRID_FROM) {
        painter.line_segment([a, b], Stroke::new(1.0, theme.hairline.gamma_multiply(0.6)));
    }
    if let Some(drag) = state
        .drag
        .as_ref()
        .filter(|_| tool(state).tool == Tool::Rect)
    {
        let [x, y, w, h] = view::span(drag.anchor, drag.last);
        let area = cell([x, y]).union(cell([x + w - 1, y + h - 1]));
        let stroke = Stroke::new(1.5, theme.accent);
        painter.rect_stroke(area, 0.0, stroke, StrokeKind::Inside);
    }
    let radius = (view.zoom * 0.3).max(5.0);
    for (index, object) in map.objects.iter().enumerate() {
        let at = view.screen(rect, pos2(object.x as f32, object.y as f32));
        let fill = theme.series(object.kind.bytes().map(usize::from).sum());
        painter.circle(at, radius, fill, Stroke::new(1.5, theme.text));
        if state.picked == Some(index) {
            painter.circle_stroke(at, radius + 3.0, Stroke::new(2.0, theme.accent));
        }
        let font = theme.font(theme.caption_size);
        let label_at = at - vec2(0.0, radius + 2.0);
        painter.text(
            label_at,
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
        let stroke = Stroke::new(1.0, theme.accent);
        painter.rect_stroke(cell(at), 0.0, stroke, StrokeKind::Inside);
    }
}

/// The line under the canvas: the map's size, the layer, the tile in hand,
/// and the cell and tile under the pointer; the zoom asked for.
fn status(
    ui: &mut Ui,
    cx: &Cx<'_>,
    state: &GridState,
    map: &TileMap,
    response: &Response,
    view: &View,
) -> Option<Nudge> {
    let layer = &map.layers[state.layer];
    let mut parts = vec![
        format!("{} x {} cells", map.width, map.height),
        format!("layer {}", layer.name),
        format!("tile {}", ink(state)),
    ];
    if let Some(at) = response
        .hover_pos()
        .and_then(|pos| view::cell(view, response.rect, pos, map.size()))
    {
        let under = map.get(state.layer, at);
        parts.push(format!("x {}, y {}: {under}", at[0], at[1]));
    }
    status_line(ui, cx, &parts)
}
