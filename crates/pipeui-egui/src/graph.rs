//! The graph element: nodes and edges laid out and drawn natively, on a
//! dotted-grid canvas the user pans and zooms. Node cards have a colored
//! top border, a label and a mono text; edges are hairline curves with
//! arrowheads and label chips; groups are frames around their nodes.
//!
//! ```text
//! ┌ canvas ──────────────────────────────────────────────┐
//! │ ·  ┌ CLIENTS ──────────┐  ·   ·   ·   ·   ·   ·   ·  │
//! │ ·  │ ▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀ │  ·  ▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀  ·  │
//! │ ·  │ Web app           │ ───▶ API server         │ ·  │
//! │ ·  │ react · vite      │  ·  node · express      │ ·  │
//! │ ·  └───────────────────┘  ·   ·   ·   ·   ·   ·   ·  │
//! │ ·   ·   ·   ·   ·   ·   ·   ·  [ −  100%  +  Fit ]   │
//! └──────────────────────────────────────────────────────┘
//! ```
//!
//! - **Data:** `value` (graph+json, or Mermaid text) or else the `source`
//!   prop is read and laid out once, keeping the result under a hash of
//!   the data and the screen's scale, then drawn every frame without
//!   blocking. Data that isn't a graph draws a calm note saying why.
//! - **Selection:** a click selects a node or an edge, shift or ⌘ adds or
//!   removes one, a click on the background clears it, and `select` sets
//!   it. Each change emits `select`; every click emits `click`.
//! - **Menu:** a click on a node, or Enter on it, opens its menu when it
//!   has `actions` or an `open`: an action emits `action`, "Open" emits
//!   `open` with the node's open payload.
//! - **Keyboard:** Tab and the arrows move between nodes, Enter opens the
//!   menu, Escape closes it, and Delete or Backspace deletes the selection
//!   where allowed. `focus` scrolls to a node and centres it.
//! - **Editing:** each edit shows only when its `edit` flag is on and its
//!   port is piped somewhere, so there is never a dead control; a node's
//!   `locked` and `deletable`, and an edge's `deletable`, restrict it
//!   further. Edits are events: the graph changes when new data arrives.
//!   A dragged node stays where it was dropped until then.

pub(crate) mod canvas;
pub(crate) mod card;
pub(crate) mod edge;
pub(crate) mod menu;

use std::collections::BTreeMap;
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::sync::Arc;

use egui::{
    Align2, Id, Key, Margin, Modifiers, Pos2, Rect, Response, Role, Sense, Stroke, Ui, Vec2,
    WidgetInfo, vec2,
};
use pipeui_core::payload::Payload;
use pipeui_core::wellknown;
use pipeui_graph::{Direction, Graph, Layout, Point, Rect as Box2, Route, layout_graph};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::decode;
use crate::elements::{Cx, El};
use crate::theme::Theme;
use canvas::{Transform, View};
use menu::Pick;

/// The shortest a canvas is.
const MIN_HEIGHT: f32 = 240.0;

/// The space around a fitted graph.
const MARGIN: f32 = 24.0;

/// A connect handle's radius.
const HANDLE: f32 = 5.0;

/// What the canvas says when the graph has no nodes.
pub(crate) const EMPTY: &str = "This graph has no nodes yet.";

/// What the note over data that isn't a graph starts with.
pub(crate) const CANT: &str = "This graph can't be drawn";

/// Which nodes and edges are selected, by id: what `select` carries.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Selection {
    /// The selected nodes.
    #[serde(default)]
    pub nodes: Vec<String>,
    /// The selected edges.
    #[serde(default)]
    pub edges: Vec<String>,
}

impl Selection {
    /// Nothing selected but `id`, or `id` added or removed when
    /// `additive`, in `list` (the nodes or the edges).
    pub fn pick(&mut self, id: &str, additive: bool, edges: bool) {
        if !additive {
            *self = Self::default();
        }
        let list = match edges {
            true => &mut self.edges,
            false => &mut self.nodes,
        };
        match list.iter().position(|item| item == id) {
            Some(at) => {
                list.remove(at);
            }
            None => list.push(id.to_owned()),
        }
    }

    /// Only what `graph` has.
    fn within(mut self, graph: &Graph) -> Self {
        self.nodes.retain(|id| graph.node(id).is_some());
        self.edges.retain(|id| graph.edge(id).is_some());
        self
    }
}

/// Which edits a graph offers this frame: each one's `edit` flag is on and
/// its port is piped somewhere.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct Gates {
    /// Dragging nodes, emitting `moved`.
    pub moves: bool,
    /// Drawing edges, emitting `connect`.
    pub connect: bool,
    /// Asking for nodes, emitting `create`.
    pub create: bool,
    /// Deleting the selection, emitting `delete`.
    pub delete: bool,
    /// Renaming nodes, emitting `rename`.
    pub rename: bool,
}

impl Gates {
    /// The edits `el` offers.
    fn of(el: &El<'_>, cx: &Cx<'_>) -> Self {
        let edit = el.element.prop("edit");
        let on = |flag: &str, port: &str| {
            let wanted = edit
                .and_then(|edit| edit.get(flag))
                .and_then(Value::as_bool);
            wanted == Some(true) && cx.piped(el.node, port)
        };
        Self {
            moves: on("move", "moved"),
            connect: on("connect", "connect"),
            create: on("create", "create"),
            delete: on("delete", "delete"),
            rename: on("rename", "rename"),
        }
    }
}

/// The data read and laid out, and what it was made from.
#[derive(Debug)]
struct Prepared {
    /// A hash of the data.
    data: u64,
    /// What text measures by: the screen's scale.
    scale: u32,
    /// The graph and its layout, or why there is none.
    graph: Result<(Graph, Layout), String>,
}

/// A rename in progress.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Renaming {
    /// The node, by id.
    node: String,
    /// The text so far.
    text: String,
    /// Whether the field still has to take the focus.
    focus: bool,
}

/// What a graph keeps between frames.
#[derive(Debug, Default)]
pub(crate) struct GraphState {
    /// The data read and laid out.
    prepared: Option<Arc<Prepared>>,
    /// Where the user moved the view, or `None` to fit the graph.
    view: Option<View>,
    /// What is selected.
    selection: Selection,
    /// A hash of the last `select` value applied.
    select_seen: Option<u64>,
    /// A node to centre, from `focus`.
    focus: Option<String>,
    /// The node whose menu is open, by id.
    menu: Option<String>,
    /// How far each dragged node moved, in graph points, until new data.
    moved: BTreeMap<String, Vec2>,
    /// A rename in progress.
    rename: Option<Renaming>,
    /// The node an edge is being drawn from, by id.
    wire: Option<String>,
}

/// A hash of `value`.
fn hash_of(value: impl Hash) -> u64 {
    let mut hasher = DefaultHasher::new();
    value.hash(&mut hasher);
    hasher.finish()
}

/// The graph in `payload` (graph+json, or Mermaid text), or else in the
/// Mermaid `source`; an empty graph when there is neither.
pub(crate) fn read(payload: Option<&Payload>, source: Option<&str>) -> Result<Graph, String> {
    let mermaid = |text: &str| Graph::from_mermaid(text).map_err(|e| e.to_string());
    match payload {
        Some(payload) if payload.mime.is_json() => payload
            .as_json()
            .map_err(|e| e.to_string())
            .and_then(|value| Graph::from_value(value).map_err(|e| e.to_string())),
        Some(payload) => mermaid(&decode::text_of(payload)),
        None => source.map_or(Ok(Graph::default()), mermaid),
    }
}

/// A graph of nodes and edges.
pub(crate) fn graph(ui: &mut Ui, el: &El<'_>, cx: &mut Cx<'_>) {
    let theme = cx.host.theme().clone();
    let mut state = cx.state(el.key).graph.take().unwrap_or_default();
    let prepared = prepare(ui, &theme, el, cx, &mut state);
    match &prepared.graph {
        Ok((graph, layout)) => {
            inputs(el, cx, graph, &mut state);
            let scene = Scene {
                el,
                id: el.id(),
                rect: Rect::NOTHING,
                graph,
                layout,
                theme: &theme,
                gates: Gates::of(el, cx),
            };
            scene.show(ui, cx, &mut state);
        }
        Err(message) => failed(ui, &theme, message),
    }
    cx.state(el.key).graph = Some(state);
}

/// The data read and laid out, from `state` when nothing it depends on
/// changed. New data drops the dragged nodes' places, fits the view when
/// the `fit` prop asks, and keeps only the selection that is still there.
fn prepare(
    ui: &Ui,
    theme: &Theme,
    el: &El<'_>,
    cx: &Cx<'_>,
    state: &mut GraphState,
) -> Arc<Prepared> {
    let payload = cx.value(el.node, "value");
    let data = match payload {
        Some(payload) => hash_of((payload.mime.essence(), &*payload.data)),
        None => hash_of(el.str("source")),
    };
    let scale = ui.ctx().pixels_per_point().to_bits();
    if let Some(prepared) = &state.prepared {
        if prepared.data == data && prepared.scale == scale {
            return Arc::clone(prepared);
        }
        if prepared.data != data {
            state.moved.clear();
            if el.bool("fit", false) {
                state.view = None;
            }
        }
    }
    let graph = read(payload, el.str("source")).map(|graph| {
        let layout = layout_graph(&graph, &|item| card::measure(ui, theme, item));
        state.selection = std::mem::take(&mut state.selection).within(&graph);
        (graph, layout)
    });
    let prepared = Arc::new(Prepared { data, scale, graph });
    state.prepared = Some(Arc::clone(&prepared));
    prepared
}

/// Apply what arrived on `select` and `focus`.
fn inputs(el: &El<'_>, cx: &mut Cx<'_>, graph: &Graph, state: &mut GraphState) {
    if let Some(payload) = cx.value(el.node, "select") {
        let seen = hash_of(&*payload.data);
        if state.select_seen != Some(seen) {
            state.select_seen = Some(seen);
            let wanted: Selection = payload.from_json().unwrap_or_default();
            state.selection = wanted.within(graph);
        }
    }
    let inbox = el.node.and_then(|node| cx.store.inbox.get_mut(node));
    for (port, signal) in inbox.into_iter().flat_map(std::mem::take) {
        if port == "focus" {
            let id = signal.payload().map(decode::text_of);
            state.focus = id.map(|id| id.trim().to_owned());
        }
    }
}

/// Data that isn't a graph: a calm note saying why.
fn failed(ui: &mut Ui, theme: &Theme, message: &str) {
    egui::Frame::NONE
        .fill(theme.warn.gamma_multiply(0.12))
        .stroke(Stroke::new(1.0, theme.warn))
        .corner_radius(theme.radius)
        .inner_margin(Margin::same(10))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            let note = format!("{CANT}: {message}");
            ui.add(egui::Label::new(egui::RichText::new(note).color(theme.text)).wrap());
        });
}

/// `number` of `noun`s, such as "1 node" or "3 edges".
pub(crate) fn count(number: usize, noun: &str) -> String {
    let plural = if number == 1 { "" } else { "s" };
    format!("{number} {noun}{plural}")
}

/// Where a node's connect handle sits on `rect`: the side the graph flows
/// out of.
pub(crate) fn handle_pos(rect: Rect, direction: Direction) -> Pos2 {
    match direction {
        Direction::LeftRight => rect.right_center(),
        Direction::RightLeft => rect.left_center(),
        Direction::TopDown => rect.center_bottom(),
        Direction::BottomUp => rect.center_top(),
    }
}

/// One frame of a graph: what it draws from and what it may offer.
#[derive(Clone, Copy)]
struct Scene<'a> {
    /// The element.
    el: &'a El<'a>,
    /// The element's egui id.
    id: Id,
    /// The canvas, once allocated.
    rect: Rect,
    /// The graph.
    graph: &'a Graph,
    /// Its layout.
    layout: &'a Layout,
    /// The look.
    theme: &'a Theme,
    /// The edits it offers.
    gates: Gates,
}

/// What the nodes did this frame.
#[derive(Debug, Default)]
struct Nodes {
    /// Each node's widget id.
    ids: Vec<Id>,
    /// The node under the pointer.
    hovered: Option<usize>,
    /// The node with the keyboard focus.
    focused: Option<usize>,
    /// Where each shown handle is, and its node.
    handles: Vec<(usize, Pos2)>,
}

impl Scene<'_> {
    /// Each node's box, in graph points, dragged nodes where they were
    /// dropped.
    fn boxes(&self, state: &GraphState) -> Vec<Box2> {
        let moved = |id: &str| state.moved.get(id).copied().unwrap_or_default();
        self.graph
            .nodes
            .iter()
            .zip(&self.layout.nodes)
            .map(|(node, rect)| {
                let by = moved(&node.id);
                Box2 {
                    min: Point::new(rect.min.x + by.x, rect.min.y + by.y),
                    max: Point::new(rect.max.x + by.x, rect.max.y + by.y),
                }
            })
            .collect()
    }

    /// Edge `index`'s route: as laid out, moved with its nodes when they
    /// moved together, or straight between them when they moved apart.
    fn route(&self, state: &GraphState, boxes: &[Box2], index: usize) -> Route {
        let edge = &self.graph.edges[index];
        let moved = |id: &str| state.moved.get(id).copied().unwrap_or_default();
        let (from, to) = (moved(&edge.from), moved(&edge.to));
        let placed = &self.layout.edges[index];
        match from == to {
            true => edge::shifted(placed, Point::new(from.x, from.y)),
            false => {
                let at = |id: &str| boxes[self.graph.node(id).unwrap_or_default()];
                edge::straight(at(&edge.from), at(&edge.to), placed.label)
            }
        }
    }

    /// Draw the canvas and everything on it, and handle what the user did.
    fn show(self, ui: &mut Ui, cx: &mut Cx<'_>, state: &mut GraphState) {
        let width = ui.available_width();
        let room = ui.clip_rect().height();
        let size = self.layout.size;
        let height = self.el.f64("height").map_or_else(
            || canvas::height(size, width, room, MARGIN, MIN_HEIGHT),
            |height| height as f32,
        );
        let (rect, response) = ui.allocate_exact_size(vec2(width, height), Sense::click_and_drag());
        let scene = Scene { rect, ..self };
        let summary = format!(
            "Graph, {} and {}",
            count(self.graph.nodes.len(), "node"),
            count(self.graph.edges.len(), "edge")
        );
        response.widget_info(|| WidgetInfo::labeled(Role::Canvas, true, &summary));
        let fit = canvas::fit(rect, size, MARGIN);
        state.view = canvas::navigate(ui, &response, rect, state.view, fit);
        let boxes = self.boxes(state);
        if let Some(at) = state.focus.take().and_then(|id| self.graph.node(&id)) {
            let view = state.view.unwrap_or(fit);
            state.view = Some(canvas::center_on(view, rect, boxes[at]));
        }
        scene.frame(ui, cx, state, &response, fit);
    }

    /// The canvas allocated, the frame's input handled and everything
    /// drawn.
    fn frame(
        &self,
        ui: &mut Ui,
        cx: &mut Cx<'_>,
        state: &mut GraphState,
        response: &Response,
        fit: View,
    ) {
        let rect = self.rect;
        let nodes = self.nodes(ui, cx, state, fit);
        let boxes = self.boxes(state);
        let transform = Transform::new(rect, state.view.unwrap_or(fit));
        let vertical = self.graph.direction.is_vertical();
        let lines: Vec<(Vec<Pos2>, Option<Rect>)> = (0..self.graph.edges.len())
            .map(|index| {
                let route = self.route(state, &boxes, index);
                let edge = &self.graph.edges[index];
                let looped = edge.from == edge.to;
                let line = edge::polyline(&route.points, looped, vertical, &transform);
                (line, route.label.map(|label| transform.rect(label)))
            })
            .collect();
        self.background(ui, cx, state, response, &transform, &lines);
        self.keys(ui, cx, state, response, &nodes);
        self.paint(ui, state, &transform, &boxes, &lines, &nodes);
        canvas::controls(
            ui,
            cx.host.controls(),
            self.theme,
            rect,
            &mut state.view,
            fit,
        );
        self.floating(ui, cx, state, &transform, &boxes);
    }

    /// The nodes' widgets: selection, the menu, renaming, dragging, and
    /// the connect handles.
    fn nodes(&self, ui: &mut Ui, cx: &mut Cx<'_>, state: &mut GraphState, fit: View) -> Nodes {
        let transform = Transform::new(self.rect, state.view.unwrap_or(fit));
        let boxes = self.boxes(state);
        let modifiers = ui.input(|input| input.modifiers);
        let additive = modifiers.shift || modifiers.command;
        let mut out = Nodes::default();
        for (index, node) in self.graph.nodes.iter().enumerate() {
            let screen = transform.rect(boxes[index]);
            let sense = match self.gates.moves && !node.locked {
                true => Sense::click_and_drag(),
                false => Sense::click(),
            };
            let id = self.id.with(("node", index));
            let response = ui.interact(screen.intersect(self.rect), id, sense);
            out.ids.push(response.id);
            let selected = state.selection.nodes.contains(&node.id);
            let label = card::name(node);
            response.widget_info(|| WidgetInfo::selected(Role::Button, true, selected, &label));
            if response.clicked() {
                let before = state.selection.clone();
                state.selection.pick(&node.id, additive, false);
                self.changed(cx, state, &before);
                let open = !additive && menu::has_items(node);
                state.menu = open.then(|| node.id.clone());
                click(ui, self.el, cx, "node", Some(&node.id));
            }
            if response.double_clicked() && self.gates.rename && !node.locked {
                state.menu = None;
                state.rename = Some(Renaming {
                    node: node.id.clone(),
                    text: node.label.clone(),
                    focus: true,
                });
            }
            if response.dragged() {
                let by = response.drag_delta() / transform.zoom();
                *state.moved.entry(node.id.clone()).or_default() += by;
            }
            if response.drag_stopped() {
                let at = self.boxes(state)[index].min;
                let moved = json!({"node": node.id, "x": at.x.round(), "y": at.y.round()});
                cx.emit(self.el.node, "moved", Payload::json(&moved));
            }
            if response.gained_focus() && !self.rect.shrink(MARGIN / 2.0).contains_rect(screen) {
                let view = canvas::center_on(transform.view(), self.rect, boxes[index]);
                state.view = Some(view);
            }
            if response.hovered() {
                out.hovered = Some(index);
            }
            if response.has_focus() {
                out.focused = Some(index);
            }
        }
        if self.gates.connect || self.gates.create {
            self.handles(ui, cx, state, &transform, &mut out);
        }
        out
    }

    /// The connect handles: on the node under the pointer, the focused
    /// one, and the one an edge is being drawn from. Dropping on another
    /// node connects them; dropping on empty canvas asks for a node.
    fn handles(
        &self,
        ui: &mut Ui,
        cx: &mut Cx<'_>,
        state: &mut GraphState,
        transform: &Transform,
        out: &mut Nodes,
    ) {
        let boxes = self.boxes(state);
        let pointer = ui.input(|input| input.pointer.latest_pos());
        for (index, node) in self.graph.nodes.iter().enumerate() {
            let screen = transform.rect(boxes[index]);
            let wiring = state.wire.as_deref() == Some(node.id.as_str());
            let near = pointer.is_some_and(|at| screen.expand(3.0 * HANDLE).contains(at));
            if !(near || wiring || out.focused == Some(index)) {
                continue;
            }
            let at = handle_pos(screen, self.graph.direction);
            let area = Rect::from_center_size(at, Vec2::splat(3.0 * HANDLE)).intersect(self.rect);
            let id = self.id.with(("handle", index));
            let response = ui.interact(area, id, Sense::drag());
            let label = format!("Connect from {}", node.label);
            response.widget_info(|| WidgetInfo::labeled(Role::Button, true, &label));
            out.handles.push((index, at));
            if response.drag_started() {
                state.wire = Some(node.id.clone());
            }
            if response.drag_stopped() {
                state.wire = None;
                // With no pointer, it is let go on its own node: nothing.
                let at = pointer.unwrap_or(screen.center());
                self.drop_wire(cx, &boxes, transform, index, at);
            }
        }
    }

    /// An edge drawn from node `from` was dropped at `at`.
    fn drop_wire(
        &self,
        cx: &mut Cx<'_>,
        boxes: &[Box2],
        transform: &Transform,
        from: usize,
        at: Pos2,
    ) {
        let target = (0..boxes.len()).find(|&index| transform.rect(boxes[index]).contains(at));
        let from_id = &self.graph.nodes[from].id;
        match target {
            Some(to) if to != from && self.gates.connect => {
                let to = &self.graph.nodes[to].id;
                let connect = json!({"from": from_id, "to": to});
                cx.emit(self.el.node, "connect", Payload::json(&connect));
            }
            None if self.gates.create => {
                let point = transform.point(at);
                let create = json!({"x": point.x.round(), "y": point.y.round(), "from": from_id});
                cx.emit(self.el.node, "create", Payload::json(&create));
            }
            _ => {}
        }
    }

    /// Emit `select` when the selection is no longer `before`.
    fn changed(&self, cx: &mut Cx<'_>, state: &GraphState, before: &Selection) {
        if state.selection != *before {
            let value = serde_json::to_value(&state.selection).unwrap_or_default();
            cx.emit(self.el.node, "select", Payload::json(&value));
        }
    }

    /// A click or double click on the canvas, off the nodes: on an edge it
    /// selects the edge, on the background it clears the selection (or,
    /// double clicked, asks for a node or fits the view).
    fn background(
        &self,
        ui: &Ui,
        cx: &mut Cx<'_>,
        state: &mut GraphState,
        response: &Response,
        transform: &Transform,
        lines: &[(Vec<Pos2>, Option<Rect>)],
    ) {
        let modifiers = ui.input(|input| input.modifiers);
        let additive = modifiers.shift || modifiers.command;
        let at = response.interact_pointer_pos();
        if response.clicked() {
            let near = |at: Pos2| {
                let hit = |line: &(Vec<Pos2>, Option<Rect>)| edge::distance(&line.0, at);
                lines.iter().position(|line| hit(line) <= edge::HIT)
            };
            let before = state.selection.clone();
            state.menu = None;
            match at.and_then(near) {
                Some(index) => {
                    let id = &self.graph.edges[index].id;
                    state.selection.pick(id, additive, true);
                    self.changed(cx, state, &before);
                    click(ui, self.el, cx, "edge", Some(id));
                }
                None => {
                    if !additive {
                        state.selection = Selection::default();
                    }
                    self.changed(cx, state, &before);
                    click(ui, self.el, cx, "background", None);
                }
            }
        }
        if response.double_clicked() {
            match (self.gates.create, at) {
                (true, Some(at)) => {
                    let point = transform.point(at);
                    let create = json!({"x": point.x.round(), "y": point.y.round()});
                    cx.emit(self.el.node, "create", Payload::json(&create));
                }
                _ => state.view = None,
            }
        }
    }

    /// The keys the graph takes while it is in use: Escape closes the menu,
    /// and Delete or Backspace deletes the selection where allowed.
    fn keys(
        &self,
        ui: &Ui,
        cx: &mut Cx<'_>,
        state: &mut GraphState,
        response: &Response,
        nodes: &Nodes,
    ) {
        let focus = ui.memory(|memory| memory.focused());
        let ours = focus.is_some_and(|id| id == response.id || nodes.ids.contains(&id));
        let active = ours || (focus.is_none() && ui.rect_contains_pointer(response.rect));
        let escape = |input: &mut egui::InputState| input.consume_key(Modifiers::NONE, Key::Escape);
        if state.menu.is_some() && ui.input_mut(escape) {
            state.menu = None;
        }
        let selected = !(state.selection.nodes.is_empty() && state.selection.edges.is_empty());
        if !(self.gates.delete && active && selected && state.rename.is_none()) {
            return;
        }
        let pressed = ui.input_mut(|input| {
            input.consume_key(Modifiers::NONE, Key::Delete)
                | input.consume_key(Modifiers::NONE, Key::Backspace)
        });
        if !pressed {
            return;
        }
        let graph = self.graph;
        let deletable = |id: &String| graph.node(id).is_some_and(|at| graph.nodes[at].deletable);
        let nodes: Vec<&String> = state
            .selection
            .nodes
            .iter()
            .filter(|id| deletable(id))
            .collect();
        let deletable = |id: &String| graph.edge(id).is_some_and(|at| graph.edges[at].deletable);
        let edges: Vec<&String> = state
            .selection
            .edges
            .iter()
            .filter(|id| deletable(id))
            .collect();
        if !(nodes.is_empty() && edges.is_empty()) {
            let delete = json!({"nodes": nodes, "edges": edges});
            cx.emit(self.el.node, "delete", Payload::json(&delete));
        }
    }

    /// Paint the canvas: the grid, group frames, edges, nodes, handles,
    /// the edge being drawn, and the border.
    fn paint(
        &self,
        ui: &Ui,
        state: &GraphState,
        transform: &Transform,
        boxes: &[Box2],
        lines: &[(Vec<Pos2>, Option<Rect>)],
        nodes: &Nodes,
    ) {
        let theme = self.theme;
        let painter = ui.painter_at(self.rect);
        let zoom = transform.zoom();
        canvas::background(&painter, self.rect, transform.view(), theme);
        card::frames(ui, &painter, theme, self.graph, self.layout, transform);
        let selection = &state.selection;
        let hovered = nodes.hovered.map(|at| self.graph.nodes[at].id.as_str());
        for (edge, (line, label)) in self.graph.edges.iter().zip(lines) {
            let touches = |id: &String| *id == edge.from || *id == edge.to;
            let selected =
                selection.edges.contains(&edge.id) || selection.nodes.iter().any(touches);
            let hover = hovered.is_some_and(|id| id == edge.from || id == edge.to);
            let emphasis = edge::Emphasis::of(selected, hover);
            edge::paint(&painter, theme, line, edge.style, emphasis, zoom);
            if let (Some(text), Some(chip)) = (&edge.label, label) {
                edge::chip(&painter, theme, text, *chip, zoom, emphasis);
            }
        }
        for (index, node) in self.graph.nodes.iter().enumerate() {
            let look = card::Look {
                hovered: nodes.hovered == Some(index),
                selected: selection.nodes.contains(&node.id),
                focused: nodes.focused == Some(index),
            };
            let screen = transform.rect(boxes[index]);
            card::paint(ui, &painter, theme, node, screen, zoom, look);
        }
        for &(index, at) in &nodes.handles {
            let node = &self.graph.nodes[index].id;
            if state.wire.as_deref() == Some(node.as_str())
                && let Some(pointer) = ui.input(|input| input.pointer.latest_pos())
            {
                painter.line_segment([at, pointer], Stroke::new(1.5, theme.accent));
            }
            painter.circle(at, HANDLE, theme.accent, Stroke::new(1.5, theme.raised));
        }
        if self.graph.nodes.is_empty() {
            painter.text(
                self.rect.center(),
                Align2::CENTER_CENTER,
                EMPTY,
                theme.font(theme.body_size),
                theme.text_tertiary,
            );
        }
        canvas::border(&painter, self.rect, theme);
    }

    /// What floats over the canvas: the open node menu and the rename
    /// field.
    fn floating(
        &self,
        ui: &Ui,
        cx: &mut Cx<'_>,
        state: &mut GraphState,
        transform: &Transform,
        boxes: &[Box2],
    ) {
        let graph = self.graph;
        if let Some(at) = state.menu.as_deref().and_then(|id| graph.node(id)) {
            let node = &graph.nodes[at];
            let anchor = transform.rect(boxes[at]);
            let id = self.id.with("menu");
            let controls = cx.host.controls();
            match menu::menu(ui, controls, self.theme, id, anchor, self.rect, node) {
                Some(Pick::Action(action)) => {
                    state.menu = None;
                    let picked = json!({"node": node.id, "action": action});
                    cx.emit(self.el.node, "action", Payload::json(&picked));
                }
                Some(Pick::Open) => {
                    state.menu = None;
                    let open = node.open.as_ref().unwrap_or(&Value::Null);
                    let mime = decode::mime(wellknown::OPEN);
                    cx.emit(self.el.node, "open", Payload::json_as(mime, open));
                }
                None => {}
            }
        }
        let renaming = state.rename.take();
        let Some((at, mut rename)) =
            renaming.and_then(|rename| Some((graph.node(&rename.node)?, rename)))
        else {
            return;
        };
        let node = &graph.nodes[at];
        let anchor = transform.rect(boxes[at]);
        let id = self.id.with(("rename", at));
        let controls = cx.host.controls();
        let focus = rename.focus;
        rename.focus = false;
        match menu::rename(
            ui,
            controls,
            self.theme,
            id,
            anchor,
            &mut rename.text,
            focus,
        ) {
            Some(true) => {
                let label = rename.text.trim();
                if !label.is_empty() && label != node.label {
                    let renamed = json!({"node": node.id, "label": label});
                    cx.emit(self.el.node, "rename", Payload::json(&renamed));
                }
            }
            Some(false) => {}
            None => state.rename = Some(rename),
        }
    }
}

/// Emit `click` with what was hit (`on` a node, an edge or the background),
/// its id, and the modifiers held.
fn click(ui: &Ui, el: &El<'_>, cx: &mut Cx<'_>, on: &str, hit: Option<&str>) {
    let modifiers = ui.input(|input| input.modifiers);
    let hit = hit.map(|id| Value::String(id.to_owned()));
    let event = decode::event_valued("click", modifiers, hit, Some(json!({"on": on})));
    cx.emit(el.node, "click", event);
}
