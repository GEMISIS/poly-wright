//! Walking the element tree: the drawing context, the renderer for each
//! baseline kind, the click every non-input element emits, and the issue
//! strip above an element with a problem.

use std::collections::{BTreeMap, BTreeSet};

use egui::{Margin, Sense, Stroke, Ui, UiBuilder};
use pipeui_core::doc::Element;
use pipeui_core::engine::ElementEvent;
use pipeui_core::payload::{Payload, Signal};
use pipeui_core::wellknown::SUBJECT_PARAM;
use serde_json::Value;

use crate::controls::{ButtonSpec, ButtonStyle};
use crate::decode;
use crate::host::{Extension, RenderHost};
use crate::view::{ElemState, Store};
use crate::{
    chart, editor, form, graph, inputs, layout, live_view, log, markdown, media, subject, table,
    text, tree,
};

/// What "Ask the agent to fix" says.
pub const ASK_FIX: &str = "Ask the agent to fix";

/// Everything a renderer reads and writes while drawing.
pub(crate) struct Cx<'a> {
    /// The host.
    pub host: &'a mut dyn RenderHost,
    /// Values and UI state.
    pub store: &'a mut Store,
    /// The document's named schemas.
    pub schemas: &'a BTreeMap<String, Value>,
    /// Which other nodes' issues show on each element.
    pub strips: &'a BTreeMap<String, Vec<String>>,
    /// For each node, its emit ports that are piped somewhere.
    pub piped: &'a BTreeMap<String, BTreeSet<String>>,
    /// For each node, its accepted ports that something is piped to.
    pub fed: &'a BTreeMap<String, BTreeSet<String>>,
    /// For each control whose pipes all end in editors, those editors.
    pub bound: &'a BTreeMap<String, BTreeSet<String>>,
    /// What the user did this frame.
    pub events: Vec<ElementEvent>,
}

/// No values: what an element without an id reads.
static NO_VALUES: BTreeMap<String, Signal> = BTreeMap::new();

impl Cx<'_> {
    /// The latest value on `node`'s accepted `port`.
    pub fn value(&self, node: Option<&str>, port: &str) -> Option<&Payload> {
        self.store
            .values
            .get(node?)?
            .get(port)
            .and_then(Signal::payload)
    }

    /// Every latest value on `node`'s accepted ports.
    pub fn values(&self, node: Option<&str>) -> &BTreeMap<String, Signal> {
        node.and_then(|node| self.store.values.get(node))
            .unwrap_or(&NO_VALUES)
    }

    /// Emit `payload` on `node`'s `port` (nothing for an element without an
    /// id: nothing can be piped from it). An editor's `save` names, in its
    /// type, the record the editor has open ([`subject`]).
    pub fn emit(&mut self, node: Option<&str>, port: &str, payload: Payload) {
        if let Some(node) = node {
            let open = self.store.elements.get(node);
            let open = open.and_then(|state| state.subject.as_deref());
            let payload = match (port, open) {
                ("save", Some(key)) => {
                    let mime = payload.mime.with_param(SUBJECT_PARAM, key);
                    Payload::new(mime, payload.data)
                }
                _ => payload,
            };
            self.events.push(ElementEvent {
                node: node.to_owned(),
                port: port.to_owned(),
                signal: payload,
            });
        }
    }

    /// Emit a pointer event of `kind` on `port`, with the modifiers held now
    /// and what was hit.
    pub fn pointer(&mut self, ui: &Ui, node: Option<&str>, port: &str, hit: Option<Value>) {
        let modifiers = ui.input(|input| input.modifiers);
        let kind = port.to_owned();
        self.emit(node, port, decode::event(&kind, modifiers, hit));
    }

    /// Whether `node`'s emit `port` is piped somewhere, so what it emits
    /// reaches something.
    pub fn piped(&self, node: Option<&str>, port: &str) -> bool {
        node.and_then(|node| self.piped.get(node))
            .is_some_and(|ports| ports.contains(port))
    }

    /// Whether something is piped to `node`'s accepted `port`.
    pub fn fed(&self, node: Option<&str>, port: &str) -> bool {
        node.and_then(|node| self.fed.get(node))
            .is_some_and(|ports| ports.contains(port))
    }

    /// Whether `node` is a control that only drives editors with no record
    /// open: it has nothing to act on.
    pub fn idle(&mut self, node: Option<&str>) -> bool {
        let Some(editors) = node.and_then(|node| self.bound.get(node)) else {
            return false;
        };
        let open = |id: &String| {
            self.store
                .elements
                .get(id)
                .is_some_and(|s| s.subject.is_some())
        };
        editors.iter().all(|id| {
            self.fed
                .get(id)
                .is_some_and(|ports| ports.contains("subject"))
                && !open(id)
        })
    }

    /// The UI state of the element at `key`.
    pub fn state(&mut self, key: &str) -> &mut ElemState {
        self.store.element(key)
    }
}

/// The element being drawn.
pub(crate) struct El<'a> {
    /// The element.
    pub element: &'a Element,
    /// Its state key: its id, or its JSON Pointer.
    pub key: &'a str,
    /// Its node id.
    pub node: Option<&'a str>,
    /// Its JSON Pointer in the document.
    pub pointer: &'a str,
}

impl El<'_> {
    /// A prop as a string.
    pub fn str(&self, name: &str) -> Option<&str> {
        decode::prop_str(self.element, name)
    }

    /// A prop as a bool, or `default`.
    pub fn bool(&self, name: &str, default: bool) -> bool {
        decode::prop_bool(self.element, name, default)
    }

    /// A prop as a number.
    pub fn f64(&self, name: &str) -> Option<f64> {
        decode::prop_f64(self.element, name)
    }

    /// An egui id for this element.
    pub fn id(&self) -> egui::Id {
        egui::Id::unique(("pipeui", self.key))
    }
}

/// A renderer.
pub(crate) type Draw = fn(&mut Ui, &El<'_>, &mut Cx<'_>);

/// Whether a renderer leaves the plain `click` to the walker (`Wrap`) or
/// emits its own events (`Own`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Click {
    /// The walker senses clicks on the element and emits `click`.
    Wrap,
    /// The renderer emits its own events.
    Own,
}

/// Every baseline kind's renderer.
pub(crate) const RENDERERS: &[(&str, Draw, Click)] = &[
    ("column", layout::column, Click::Wrap),
    ("row", layout::row, Click::Wrap),
    ("grid", layout::grid, Click::Wrap),
    ("card", layout::card, Click::Wrap),
    ("split", layout::split, Click::Wrap),
    ("scroll", layout::scroll, Click::Wrap),
    ("tabs", layout::tabs, Click::Own),
    ("divider", layout::divider, Click::Wrap),
    ("text", text::text, Click::Wrap),
    ("markdown", markdown::markdown, Click::Wrap),
    ("code", text::code, Click::Wrap),
    ("image", media::image, Click::Own),
    ("video", media::surface, Click::Own),
    ("audio", media::surface, Click::Own),
    ("model3d", media::surface, Click::Own),
    ("table", table::table, Click::Own),
    ("chart", chart::chart, Click::Own),
    ("graph", graph::graph, Click::Own),
    ("tree", tree::tree, Click::Own),
    ("log", log::log, Click::Wrap),
    ("progress", text::progress, Click::Wrap),
    ("badge", text::badge, Click::Wrap),
    ("button", inputs::button, Click::Own),
    ("text_input", inputs::text_input, Click::Own),
    ("number", inputs::number, Click::Own),
    ("toggle", inputs::toggle, Click::Own),
    ("select", inputs::select, Click::Own),
    ("form", form::form, Click::Own),
    ("webview", media::surface, Click::Own),
    ("live_view", live_view::live_view, Click::Own),
    ("raster", editor::raster::raster, Click::Own),
    ("animation", editor::animation::animation, Click::Own),
    ("tile_grid", editor::tile_grid::tile_grid, Click::Own),
    ("lanes", editor::lanes::lanes, Click::Own),
    ("swatches", editor::swatches::swatches, Click::Own),
    ("segmented", editor::segmented::segmented, Click::Own),
    ("layer_list", editor::layer_list::layer_list, Click::Own),
];

/// The renderer for `kind`.
pub(crate) fn renderer(kind: &str) -> Option<(Draw, Click)> {
    RENDERERS
        .iter()
        .find(|(name, _, _)| *name == kind)
        .map(|(_, draw, click)| (*draw, *click))
}

/// The kinds drawn as a stack of parts (a canvas with its controls and
/// status below it, a list with its buttons): in a row they keep a column
/// of their own, so their parts never spread sideways past the panel.
const STACKED: [&str; 7] = [
    "raster",
    "animation",
    "tile_grid",
    "lanes",
    "layer_list",
    "swatches",
    "live_view",
];

/// Draw `element`, at `pointer` in the document, and its issue strips. In
/// a row, a stacked kind, or one with an issue to show above it, gets a
/// column of its own.
pub(crate) fn element(ui: &mut Ui, element: &Element, pointer: &str, cx: &mut Cx<'_>) {
    let key = element.id.clone().unwrap_or_else(|| pointer.to_owned());
    let el = El {
        element,
        key: &key,
        node: element.id.as_deref(),
        pointer,
    };
    let stacked = STACKED.contains(&element.kind.as_str()) || has_strips(&el, cx);
    match ui.layout().is_horizontal() && stacked {
        true => {
            ui.vertical(|ui| draw(ui, &el, cx));
        }
        false => draw(ui, &el, cx),
    }
}

/// Whether an issue shows above `el`: its own, or a node's feeding it.
fn has_strips(el: &El<'_>, cx: &Cx<'_>) -> bool {
    let Some(node) = el.node else {
        return false;
    };
    let fed = cx.strips.get(node).into_iter().flatten();
    std::iter::once(node)
        .chain(fed.map(String::as_str))
        .any(|from| cx.store.issues.contains_key(from))
}

/// Draw `el` with its issue strips above it. An editor bound to a subject
/// with no record open offers nothing to edit.
fn draw(ui: &mut Ui, el: &El<'_>, cx: &mut Cx<'_>) {
    strips(ui, el, cx);
    if closed(el, cx) {
        if std::mem::take(&mut cx.state(el.key).hush) {
            hush(el, cx);
        }
        let theme = cx.host.theme().clone();
        ui.label(egui::RichText::new(subject::NOTHING_OPEN).color(theme.text_tertiary));
        return;
    }
    if cx.idle(el.node) {
        ui.add_enabled_ui(false, |ui| show(ui, el, cx));
    } else {
        show(ui, el, cx);
    }
}

/// Draw `el` with the renderer for its kind.
fn show(ui: &mut Ui, el: &El<'_>, cx: &mut Cx<'_>) {
    match renderer(&el.element.kind) {
        Some((draw, Click::Wrap)) if el.node.is_some() => {
            let builder = UiBuilder::new().id_salt(el.key).sense(Sense::click());
            let response = ui
                .scope_builder(builder, |ui| {
                    // Selectable text would take a piped click for selecting.
                    let piped = cx.piped(el.node, "click");
                    ui.style_mut().interaction.selectable_labels = !piped;
                    draw(ui, el, cx);
                })
                .response;
            if response.clicked() {
                cx.pointer(ui, el.node, "click", None);
            }
        }
        Some((draw, _)) => draw(ui, el, cx),
        None => extension(ui, el, cx),
    }
}

/// Say, for an editor whose record just closed, that there is nothing to
/// save, undo or redo.
fn hush(el: &El<'_>, cx: &mut Cx<'_>) {
    let ports: &[&str] = match el.element.kind.as_str() {
        "form" => &["dirty"],
        _ => &["dirty", "can_undo", "can_redo"],
    };
    for port in ports {
        cx.emit(el.node, port, Payload::json(&Value::Bool(false)));
    }
}

/// Whether `el` is an editor bound to a subject with no record open.
fn closed(el: &El<'_>, cx: &mut Cx<'_>) -> bool {
    subject::EDITORS.contains(&el.element.kind.as_str())
        && cx.fed(el.node, "subject")
        && cx.state(el.key).subject.is_none()
}

/// The pointer of child `index` under `pointer`.
pub(crate) fn child_pointer(pointer: &str, index: usize) -> String {
    format!("{pointer}/children/{index}")
}

/// An element of a kind the baseline doesn't have: the host draws it.
fn extension(ui: &mut Ui, el: &El<'_>, cx: &mut Cx<'_>) {
    let values = cx.values(el.node).clone();
    let emitted = cx.host.extension(
        ui,
        Extension {
            key: el.key,
            element: el.element,
            values: &values,
        },
    );
    for (port, payload) in emitted {
        cx.emit(el.node, &port, payload);
    }
}

/// The issue strips above `el`: its own issue, then those of the nodes
/// feeding it.
fn strips(ui: &mut Ui, el: &El<'_>, cx: &mut Cx<'_>) {
    let Some(node) = el.node else {
        return;
    };
    let mut nodes = vec![node.to_owned()];
    nodes.extend(cx.strips.get(node).cloned().unwrap_or_default());
    for from in nodes {
        let Some(issue) = cx.store.issues.get(&from).cloned() else {
            continue;
        };
        let theme = cx.host.theme().clone();
        let ask = egui::Frame::NONE
            .fill(theme.error.gamma_multiply(0.12))
            .stroke(Stroke::new(1.0, theme.error))
            .corner_radius(theme.radius)
            .inner_margin(Margin::same(8))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.push_id(("pipeui-issue", node, &from), |ui| {
                    let message = match from == node {
                        true => issue.message.clone(),
                        false => format!("{from}: {}", issue.message),
                    };
                    ui.label(egui::RichText::new(message).color(theme.error));
                    if let Some(hint) = &issue.hint {
                        ui.label(egui::RichText::new(hint).color(theme.text_secondary));
                    }
                    let spec = ButtonSpec {
                        label: ASK_FIX,
                        style: ButtonStyle::Secondary,
                        icon: None,
                        busy: false,
                        enabled: true,
                    };
                    cx.host.controls().button(ui, &spec).clicked()
                })
                .inner
            })
            .inner;
        if ask {
            cx.host.ask_fix(&from, &issue);
        }
    }
}
