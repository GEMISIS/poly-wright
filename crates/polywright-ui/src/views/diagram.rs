//! A Mermaid flowchart drawn natively: a dotted-grid canvas the user pans
//! and zooms, node cards with a colored top border, a title and a mono
//! subtitle, hairline connectors with arrowheads and label chips, and
//! subgraph frames. Clicking a node, or tabbing to it and pressing Enter,
//! opens its details with what can be done about it.
//!
//! ```text
//! ┌ canvas ──────────────────────────────────────────────┐
//! │ ·  ┌ CLIENTS ──────────┐  ·   ·   ·   ·   ·   ·   ·  │
//! │ ·  │ ▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀ │  ·  ▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀▀  ·  │
//! │ ·  │ Web app           │ ───▶ API server         │ ·  │
//! │ ·  │ react · vite      │  ·  node · express      │ ·  │
//! │ ·  └───────────────────┘  ·   ·   ·   ·   ·   ·   ·  │
//! │ ·   ·   ·   ·   ·   ·   ·   ·   ·  [ −  100%  +  ⛶ ] │
//! └──────────────────────────────────────────────────────┘
//! ```
//!
//! [`show`] parses and lays the source out once, keeping the result in the
//! caller's [`DiagramState`] under a hash of the source and the screen's
//! scale, then draws it every frame without blocking. A source that doesn't
//! parse draws a calm note naming its line, with the source tucked away
//! below it, and never panics.

mod canvas;
mod card;
mod edge;
mod popover;

use std::collections::BTreeMap;
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::sync::Arc;

use eframe::egui::{
    self, Align, CursorIcon, Id, Key, Layout, Margin, Modifiers, Rect, Role, Sense, Shape, Stroke,
    Ui, WidgetInfo, vec2,
};
use polywright_diagram::{DiagramError, Flowchart, Layout as Placed};

use crate::icons::{self, Icon};
use crate::theme::{Text, colors, radius, space};
use crate::widgets::disclosure;
use canvas::{Transform, View};

/// What a panel says about one of its diagram's nodes, by Mermaid id,
/// beyond the node's label: a description, the file behind it, and the
/// panel that shows more.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct NodeDetail {
    /// A description.
    pub(crate) text: Option<String>,
    /// A project file that implements it, relative to the project root.
    pub(crate) file: Option<String>,
    /// The id of a panel that shows more.
    pub(crate) panel: Option<String>,
}

/// What the user asked a diagram to do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum DiagramAction {
    /// Open this project file.
    OpenFile(String),
    /// Show the panel with this id.
    OpenPanel(String),
    /// Send this question to the Project Agent.
    Ask(String),
}

/// What a diagram keeps between frames: its layout, where the user has
/// panned and zoomed, and the node they selected.
#[derive(Debug, Clone, Default)]
pub(crate) struct DiagramState {
    /// The source parsed and laid out.
    prepared: Option<Arc<Prepared>>,
    /// Where the user moved the view, or `None` to fit the diagram.
    view: Option<View>,
    /// The selected node, by index, whose details are open.
    selected: Option<usize>,
}

impl DiagramState {
    /// The Mermaid id of the node the user selected, if one is.
    pub(crate) fn selected_node(&self) -> Option<String> {
        let prepared = self.prepared.as_ref()?;
        let (chart, _) = prepared.diagram.as_ref().ok()?;
        chart.nodes.get(self.selected?).map(|node| node.id.clone())
    }
}

/// A source parsed and laid out, and what it was made from.
#[derive(Debug)]
struct Prepared {
    /// A hash of the source.
    source: u64,
    /// A hash of what text measures by: the screen's scale.
    scale: u64,
    /// The flowchart and its layout, or why there is none.
    diagram: Result<(Flowchart, Placed), DiagramError>,
}

/// The shortest a canvas is.
const MIN_HEIGHT: f32 = 300.0;

/// The space around a fitted diagram.
const MARGIN: f32 = 24.0;

/// What the canvas says when the diagram has no nodes.
pub(crate) const EMPTY: &str = "This diagram has no nodes yet.";

/// Draw the diagram `source`, with `details` about its nodes by Mermaid
/// id, keeping what it needs in `state`. `id` tells diagrams in one place
/// apart. Returns what the user asked for, if anything.
pub(crate) fn show(
    ui: &mut Ui,
    id: &str,
    source: &str,
    details: &BTreeMap<String, NodeDetail>,
    state: &mut DiagramState,
) -> Option<DiagramAction> {
    let id = ui.scope_id().with(("polywright-diagram", id));
    let prepared = prepare(ui, source, state);
    match &prepared.diagram {
        Ok((chart, layout)) => draw(ui, id, chart, layout, details, state),
        Err(error) => {
            failed(ui, source, error);
            None
        }
    }
}

/// Draw `source` the way a panel draws its diagram, with the node whose
/// Mermaid id is `selected` selected and its details open: for the
/// screenshot gallery and other previews. Its state lives in `ui`'s
/// memory, and what its actions ask for goes nowhere.
pub fn preview(ui: &mut Ui, source: &str, selected: Option<&str>) {
    let key = ui.scope_id().with("polywright-diagram-preview");
    let mut state: DiagramState = ui.data_mut(|data| data.get_temp(key)).unwrap_or_default();
    let prepared = prepare(ui, source, &mut state);
    if let (Some(wanted), Ok((chart, _))) = (selected, &prepared.diagram) {
        state.selected = chart.node(wanted);
    }
    show(ui, "preview", source, &BTreeMap::new(), &mut state);
    ui.data_mut(|data| data.insert_temp(key, state));
}

/// `source` parsed and laid out, from `state` when nothing it depends on
/// changed. A new source starts over: fitted, nothing selected.
fn prepare(ui: &Ui, source: &str, state: &mut DiagramState) -> Arc<Prepared> {
    let hash = |value: &dyn Fn(&mut DefaultHasher)| {
        let mut hasher = DefaultHasher::new();
        value(&mut hasher);
        hasher.finish()
    };
    let source_hash = hash(&|h| source.hash(h));
    let scale = hash(&|h| ui.ctx().pixels_per_point().to_bits().hash(h));
    if let Some(prepared) = &state.prepared {
        if prepared.source == source_hash && prepared.scale == scale {
            return Arc::clone(prepared);
        }
        if prepared.source != source_hash {
            state.view = None;
            state.selected = None;
        }
    }
    let diagram = polywright_diagram::parse(source).map(|chart| {
        let layout = polywright_diagram::layout(&chart, &|item| card::measure(ui, item));
        (chart, layout)
    });
    let prepared = Arc::new(Prepared {
        source: source_hash,
        scale,
        diagram,
    });
    state.prepared = Some(Arc::clone(&prepared));
    prepared
}

/// The canvas and everything on it.
fn draw(
    ui: &mut Ui,
    id: Id,
    chart: &Flowchart,
    layout: &Placed,
    details: &BTreeMap<String, NodeDetail>,
    state: &mut DiagramState,
) -> Option<DiagramAction> {
    let width = ui.available_width();
    let room = ui.clip_rect().height();
    let height = canvas::height(layout.size, width, room, MARGIN, MIN_HEIGHT);
    let (rect, response) = ui.allocate_exact_size(vec2(width, height), Sense::click_and_drag());
    let summary = format!(
        "Diagram, {} and {}",
        count(chart.nodes.len(), "node"),
        count(chart.edges.len(), "edge")
    );
    response.widget_info(|| WidgetInfo::labeled(Role::Canvas, true, &summary));
    if response.hovered() {
        ui.ctx().set_cursor_icon(CursorIcon::Grab);
    }
    let fit = canvas::fit(rect, layout.size, MARGIN);
    state.view = canvas::navigate(ui, &response, rect, state.view, fit);
    if response.clicked() {
        state.selected = None;
    }
    if state.selected.is_some() && ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
        state.selected = None;
    }
    let transform = Transform::new(rect, state.view.unwrap_or(fit));
    // Nodes take the pointer before anything is painted, so a hovered
    // node's edges can be drawn highlighted beneath it.
    let mut hovered = None;
    let mut focused = None;
    for (index, node) in chart.nodes.iter().enumerate() {
        let screen = transform.rect(layout.nodes[index]);
        let node_response = ui
            .interact(
                screen.intersect(rect),
                id.with(("node", index)),
                Sense::click(),
            )
            .on_hover_cursor(CursorIcon::PointingHand);
        let label = card::name(node);
        node_response.widget_info(|| {
            WidgetInfo::selected(Role::Button, true, state.selected == Some(index), &label)
        });
        if node_response.clicked() {
            state.selected = Some(index);
        }
        if node_response.gained_focus() && !rect.shrink(MARGIN / 2.0).contains_rect(screen) {
            state.view = Some(canvas::center_on(
                transform.view(),
                rect,
                layout.nodes[index],
            ));
        }
        if node_response.hovered() {
            hovered = Some(index);
        }
        if node_response.has_focus() {
            focused = Some(index);
        }
    }
    let transform = Transform::new(rect, state.view.unwrap_or(fit));
    let painter = ui.painter_at(rect);
    let p = colors(ui);
    canvas::background(&painter, rect, transform.view(), p);
    card::frames(ui, &painter, chart, layout, &transform);
    let vertical = chart.direction.is_vertical();
    for (index, edge) in chart.edges.iter().enumerate() {
        let touches = |node: Option<usize>| node.is_some_and(|n| n == edge.from || n == edge.to);
        let emphasis = edge::Emphasis::of(touches(state.selected), touches(hovered));
        let route = &layout.edges[index];
        let line = edge::polyline(&route.points, edge.from == edge.to, vertical, &transform);
        edge::paint(&painter, &line, edge, emphasis, transform.view().zoom, p);
        if let (Some(text), Some(label)) = (&edge.label, route.label) {
            edge::chip(
                ui,
                &painter,
                text,
                transform.rect(label),
                transform.view().zoom,
                emphasis,
            );
        }
    }
    for (index, node) in chart.nodes.iter().enumerate() {
        let look = card::State {
            hovered: hovered == Some(index),
            selected: state.selected == Some(index),
            focused: focused == Some(index),
        };
        let screen = transform.rect(layout.nodes[index]);
        card::paint(ui, &painter, node, screen, transform.view().zoom, look);
    }
    if chart.nodes.is_empty() {
        painter.text(
            rect.center(),
            egui::Align2::CENTER_CENTER,
            EMPTY,
            Text::Callout.font(),
            p.text_tertiary,
        );
    }
    canvas::border(&painter, rect, p);
    canvas::controls(ui, rect, &mut state.view, fit);
    let selected = state.selected?;
    let node = &chart.nodes[selected];
    let detail = details.get(&node.id).cloned().unwrap_or_default();
    let anchor = transform.rect(layout.nodes[selected]);
    match popover::show(ui, id.with("details"), anchor, rect, node, &detail)? {
        popover::Outcome::Close => {
            state.selected = None;
            None
        }
        popover::Outcome::Act(action) => Some(action),
    }
}

/// `number` of `noun`s, such as "1 node" or "3 edges".
fn count(number: usize, noun: &str) -> String {
    let plural = if number == 1 { "" } else { "s" };
    format!("{number} {noun}{plural}")
}

/// A source that doesn't parse: a calm note naming the line, and the
/// source, numbered, under a disclosure with the line marked.
fn failed(ui: &mut Ui, source: &str, error: &DiagramError) {
    let p = colors(ui);
    egui::Frame::NONE
        .fill(p.raised)
        .stroke(Stroke::new(1.0, p.hairline))
        .corner_radius(radius::CARD)
        .inner_margin(Margin::same(space::S16 as i8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal_top(|ui| {
                let (circle, _) = ui.allocate_exact_size(vec2(32.0, 32.0), Sense::hover());
                ui.painter()
                    .circle_filled(circle.center(), 16.0, p.warning_subtle);
                icons::paint(
                    ui.painter(),
                    Rect::from_center_size(circle.center(), vec2(16.0, 16.0)),
                    Icon::Warning,
                    p.warning,
                );
                ui.add_space(space::S4);
                ui.with_layout(Layout::top_down(Align::Min), |ui| {
                    ui.spacing_mut().item_spacing.y = space::S4;
                    let title = format!("This diagram has an error on line {}", error.line);
                    ui.label(Text::BodyStrong.color(title, p.text));
                    ui.add(
                        egui::Label::new(Text::Callout.color(&error.message, p.text_secondary))
                            .wrap(),
                    );
                    ui.add_space(space::S4);
                    disclosure(ui, "Source", |ui| source_block(ui, source, error.line));
                });
            });
        });
}

/// `source`, its lines numbered, with line `marked` tinted.
fn source_block(ui: &mut Ui, source: &str, marked: usize) {
    let p = colors(ui);
    egui::Frame::NONE
        .fill(p.inset)
        .stroke(Stroke::new(1.0, p.hairline))
        .corner_radius(radius::CONTROL)
        .inner_margin(Margin::same(space::S8 as i8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = 0.0;
            for (index, line) in source.lines().enumerate() {
                let number = index + 1;
                let here = number == marked;
                // The tint goes under the text, so its place is kept first.
                let tint = ui.painter().add(Shape::Noop);
                let color = if here { p.text } else { p.text_secondary };
                let row = ui
                    .horizontal(|ui| {
                        ui.label(Text::Mono.color(format!("{number:>3}"), p.text_tertiary));
                        ui.label(Text::Mono.color(line, color));
                    })
                    .response
                    .rect;
                if here {
                    let band = row.expand2(vec2(space::S4, 0.0));
                    ui.painter().set(
                        tint,
                        Shape::rect_filled(band, radius::TAG, p.warning_subtle),
                    );
                }
            }
        });
}

#[cfg(test)]
mod tests;
