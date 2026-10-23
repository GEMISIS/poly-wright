//! [`PanelView`]: one panel's element tree, the latest value on each
//! element port, each element's UI state, and the issues to show, drawn
//! into a `Ui` every frame.

use std::collections::{BTreeMap, BTreeSet};

use egui::Ui;
use pipeui_core::compile::{Compiled, NodeKind};
use pipeui_core::diag::Diagnostic;
use pipeui_core::doc::Element;
use pipeui_core::engine::{ElementEvent, NodeState, Update};
use pipeui_core::payload::Signal;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::decode::prop_bool;
use crate::editor::animation::AnimationState;
use crate::editor::lanes::LanesState;
use crate::editor::layer_list::LayerListState;
use crate::editor::raster::RasterState;
use crate::editor::segmented::SegmentedState;
use crate::editor::swatches::SwatchState;
use crate::editor::tile_grid::GridState;
use crate::elements::{self, Cx};
use crate::form::FormState;
use crate::graph::GraphState;
use crate::host::RenderHost;
use crate::live_view::{self, AppState};
use crate::log::LogBuffer;
use crate::subject::{self, Parked};
use crate::tree::TreeState;

/// The most events and chunks kept for a web surface that is not on
/// screen; older ones are dropped.
pub const INBOX_CAP: usize = 1024;

/// One element's UI state: what the user did that no port carries.
#[derive(Debug, Default)]
pub(crate) struct ElemState {
    /// A tabs element's selected tab, when the user picked one.
    pub tab: Option<usize>,
    /// A card's fold, when the user changed it.
    pub collapsed: Option<bool>,
    /// A split's first-pane share, when the user dragged it.
    pub ratio: Option<f32>,
    /// A text input's text, when the user edited it since the last value.
    pub text: Option<String>,
    /// A number's value, when the user changed it since the last value.
    pub number: Option<f64>,
    /// A toggle's state, when the user flipped it since the last value.
    pub toggle: Option<bool>,
    /// A select's value, when the user picked one since the last value.
    pub choice: Option<Value>,
    /// A table's sort: the column and whether descending.
    pub sort: Option<(usize, bool)>,
    /// A table's picked row, by its index in the data.
    pub row: Option<usize>,
    /// A table's picked row, by its key, when its rows are keyed.
    pub row_key: Option<String>,
    /// How many keyed rows a table's user picked.
    pub picks: u64,
    /// Whether a button's confirm popover is open.
    pub confirm_open: bool,
    /// A log's lines.
    pub log: Option<LogBuffer>,
    /// A form's edits.
    pub form: Option<FormState>,
    /// The items a form's pickers list, from its `items` port.
    pub form_items: crate::form::Pickable,
    /// A graph's layout, view, selection and edits in progress.
    pub graph: Option<Box<GraphState>>,
    /// A tree's data, folds, selection and scroll.
    pub tree: Option<Box<TreeState>>,
    /// An app view's frame, input and ports.
    pub app: Option<Box<AppState>>,
    /// A raster's picture, tool and history.
    pub raster: Option<Box<RasterState>>,
    /// A tile grid's map, tool and history.
    pub grid: Option<Box<GridState>>,
    /// A lanes element's document, playhead and history.
    pub lanes: Option<Box<LanesState>>,
    /// An animation's document, canvas and history.
    pub animation: Option<Box<AnimationState>>,
    /// A palette's colors and pick.
    pub swatches: Option<Box<SwatchState>>,
    /// A segmented control's choice.
    pub segmented: Option<Box<SegmentedState>>,
    /// A layer list's layers, pick and rename.
    pub layers: Option<Box<LayerListState>>,
    /// The record an editor's state is for: its subject's key, when one is
    /// open ([`crate::subject`]).
    pub subject: Option<String>,
    /// Other records' editor states, by key, the latest last.
    pub parked: Vec<(String, Parked)>,
    /// Whether an editor whose record just closed has yet to say it has
    /// nothing to save or undo.
    pub hush: bool,
}

/// What a host saves to restore a panel's UI as the user left it: tabs,
/// folds, split positions, sorts, and drafts (never a secret field's), a
/// form's by the record they edit.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct UiState {
    /// By element key: its id, or its JSON Pointer in the tree.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub elements: BTreeMap<String, SavedElement>,
}

/// One element's saved UI state.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct SavedElement {
    /// The selected tab.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tab: Option<usize>,
    /// The card's fold.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub collapsed: Option<bool>,
    /// The split's first-pane share.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ratio: Option<f32>,
    /// A text input's draft.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub draft: Option<String>,
    /// A number's (or slider's) value.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub number: Option<f64>,
    /// A table's sort: `[column, descending]`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sort: Option<(usize, bool)>,
    /// A form's drafts, secret fields left out, by the record each edits:
    /// its subject's key, or "" for a form with no subject. A draft saved
    /// under no key at all (as `form`, by an older version) is dropped
    /// when read: which record it was for can't be told.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub forms: BTreeMap<String, Value>,
    /// A tree's folders the user opened (`true`) or closed, by id.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub folders: BTreeMap<String, bool>,
}

/// An element node's kind and props, for applying updates when it is not
/// drawn.
#[derive(Debug, Clone)]
pub(crate) struct NodeInfo {
    /// Its catalog kind.
    pub kind: String,
    /// Its props.
    pub props: Map<String, Value>,
}

/// Everything that changes while a panel is shown.
#[derive(Debug, Default)]
pub(crate) struct Store {
    /// The latest value on each accepted value port: node, then port.
    pub values: BTreeMap<String, BTreeMap<String, Signal>>,
    /// Events and chunks for web surfaces and extensions, by node.
    pub inbox: BTreeMap<String, Vec<(String, Signal)>>,
    /// UI state by element key.
    pub elements: BTreeMap<String, ElemState>,
    /// The issue on each node.
    pub issues: BTreeMap<String, Diagnostic>,
    /// Each node's state, for a Pipeline drawer.
    pub states: BTreeMap<String, NodeState>,
}

impl Store {
    /// The state of the element at `key`, made on first use.
    pub fn element(&mut self, key: &str) -> &mut ElemState {
        self.elements.entry(key.to_owned()).or_default()
    }
}

/// One panel, ready to draw.
#[derive(Debug)]
pub struct PanelView {
    /// The element tree.
    root: Element,
    /// The document's named schemas, for forms.
    schemas: BTreeMap<String, Value>,
    /// For each element id, the other nodes whose issues show on it.
    strips: BTreeMap<String, Vec<String>>,
    /// Every element node by id.
    nodes: BTreeMap<String, NodeInfo>,
    /// For each node, its emit ports that are piped somewhere.
    piped: BTreeMap<String, BTreeSet<String>>,
    /// For each node, its accepted ports that something is piped to.
    fed: BTreeMap<String, BTreeSet<String>>,
    /// For each element whose pipes all end in editors, those editors.
    bound: BTreeMap<String, BTreeSet<String>>,
    /// What changes.
    store: Store,
}

impl PanelView {
    /// A view of `compiled`'s element tree.
    pub fn new(compiled: &Compiled) -> Self {
        let mut view = Self {
            root: compiled.doc.ui.clone(),
            schemas: BTreeMap::new(),
            strips: BTreeMap::new(),
            nodes: BTreeMap::new(),
            piped: BTreeMap::new(),
            fed: BTreeMap::new(),
            bound: BTreeMap::new(),
            store: Store::default(),
        };
        view.layout(compiled);
        view
    }

    /// Take a changed document, keeping values and UI state for the
    /// elements that remain.
    pub fn reload(&mut self, compiled: &Compiled) {
        self.layout(compiled);
        let mut keys = BTreeSet::new();
        self.root.walk("/ui", &mut |at, element| {
            keys.insert(element.id.clone().unwrap_or_else(|| at.to_owned()));
        });
        self.store.elements.retain(|key, _| keys.contains(key));
        let nodes = &self.nodes;
        self.store.values.retain(|node, _| nodes.contains_key(node));
    }

    /// Read the tree, schemas, issue routing and piped ports from
    /// `compiled`.
    fn layout(&mut self, compiled: &Compiled) {
        self.root = compiled.doc.ui.clone();
        self.schemas = compiled.doc.schemas.clone();
        let mut nodes = BTreeMap::new();
        let mut order = Vec::new();
        self.root.walk("/ui", &mut |_, element| {
            if let Some(id) = &element.id {
                let info = NodeInfo {
                    kind: element.kind.clone(),
                    props: element.props.clone(),
                };
                nodes.insert(id.clone(), info);
                order.push(id.clone());
            }
        });
        self.nodes = nodes;
        self.strips = strips(compiled, &self.nodes, &order);
        self.piped = BTreeMap::new();
        self.fed = BTreeMap::new();
        for edge in &compiled.edges {
            self.piped
                .entry(edge.from.node.clone())
                .or_default()
                .insert(edge.from.port.clone());
            self.fed
                .entry(edge.to.node.clone())
                .or_default()
                .insert(edge.to.port.clone());
        }
        self.bound = bound(compiled, &self.nodes);
    }

    /// Apply what the driver presented.
    pub fn apply(&mut self, updates: Vec<Update>) {
        for update in updates {
            match update {
                Update::Port { node, port, signal } => self.deliver(node, port, signal),
                Update::Issue { node, issue } => match issue {
                    Some(issue) => {
                        self.store.issues.insert(node, issue);
                    }
                    None => {
                        self.store.issues.remove(&node);
                    }
                },
                Update::State { node, state } => {
                    self.store.states.insert(node, state);
                }
            }
        }
    }

    /// Deliver one signal to an element port.
    fn deliver(&mut self, node: String, port: String, signal: Signal) {
        let kind = self.nodes.get(&node).map(|info| info.kind.as_str());
        let is_form = kind == Some("form");
        match (&signal, kind) {
            (Signal::Value(payload), _) => {
                if port == "subject" {
                    subject::arrived(self.store.element(&node), payload);
                }
                self.received(&node, &port);
                if port == "items" && is_form {
                    crate::form::take_items(&mut self.store.element(&node).form_items, payload);
                }
                self.store
                    .values
                    .entry(node)
                    .or_default()
                    .insert(port, signal);
            }
            (_, Some("log")) => {
                let max = self
                    .nodes
                    .get(&node)
                    .and_then(|info| info.props.get("max_lines"))
                    .and_then(Value::as_u64);
                let state = self.store.element(&node);
                state
                    .log
                    .get_or_insert_with(|| LogBuffer::new(max))
                    .apply(&port, &signal);
            }
            _ => {
                let inbox = self.store.inbox.entry(node).or_default();
                inbox.push((port, signal));
                if inbox.len() > INBOX_CAP {
                    inbox.remove(0);
                }
            }
        }
    }

    /// A new value reached `node.port`: the port wins over the user's
    /// earlier local edit. A form's subject is its value too.
    fn received(&mut self, node: &str, port: &str) {
        let Some(info) = self.nodes.get(node) else {
            return;
        };
        let state = self.store.element(node);
        match (info.kind.as_str(), port) {
            ("tabs", "selected") => state.tab = None,
            ("text_input", "value") => state.text = None,
            ("number", "value") => state.number = None,
            ("toggle", "value") => state.toggle = None,
            ("select", "value") => state.choice = None,
            ("form", "value" | "subject") => {
                if let Some(form) = &mut state.form {
                    form.received_value();
                }
            }
            ("form", "conflict") => state.form.get_or_insert_with(FormState::default).conflict(),
            _ => {}
        }
    }

    /// Draw the panel: the host's approval strip, then the element tree.
    /// Returns what the user did, as element events for the driver.
    pub fn show(&mut self, ui: &mut Ui, host: &mut dyn RenderHost) -> Vec<ElementEvent> {
        host.approvals(ui);
        let mut cx = Cx {
            host,
            store: &mut self.store,
            schemas: &self.schemas,
            strips: &self.strips,
            piped: &self.piped,
            fed: &self.fed,
            bound: &self.bound,
            events: Vec::new(),
        };
        // A panel's text can be selected and copied, whatever the host's
        // style says of its own labels.
        let was = ui.style().interaction.selectable_labels;
        ui.style_mut().interaction.selectable_labels = true;
        elements::element(ui, &self.root, "/ui", &mut cx);
        ui.style_mut().interaction.selectable_labels = was;
        live_view::sweep(&mut cx, Some(ui.ctx().cumulative_pass_nr()));
        cx.events
    }

    /// The host stopped drawing this panel (its tab was switched away, its
    /// window hidden): tell every live app view's app it is hidden, as
    /// [`PanelView::show`] does for a view it no longer draws. Returns the
    /// events to send, as `show` does.
    pub fn hidden(&mut self, host: &mut dyn RenderHost) -> Vec<ElementEvent> {
        let mut cx = Cx {
            host,
            store: &mut self.store,
            schemas: &self.schemas,
            strips: &self.strips,
            piped: &self.piped,
            fed: &self.fed,
            bound: &self.bound,
            events: Vec::new(),
        };
        live_view::sweep(&mut cx, None);
        cx.events
    }

    /// The UI state to save.
    pub fn ui_state(&self) -> UiState {
        let mut saved = BTreeMap::new();
        for (key, state) in &self.store.elements {
            let secret = self
                .nodes
                .get(key)
                .is_some_and(|info| info.props.get("secret") == Some(&Value::Bool(true)));
            let element = SavedElement {
                tab: state.tab,
                collapsed: state.collapsed,
                ratio: state.ratio,
                draft: state.text.clone().filter(|_| !secret),
                number: state.number,
                sort: state.sort,
                forms: drafts(state),
                folders: state
                    .tree
                    .as_ref()
                    .map(|tree| tree.toggled.clone())
                    .unwrap_or_default(),
            };
            if element != SavedElement::default() {
                saved.insert(key.clone(), element);
            }
        }
        UiState { elements: saved }
    }

    /// Restore saved UI state.
    pub fn restore(&mut self, saved: UiState) {
        for (key, element) in saved.elements {
            let state = self.store.element(&key);
            state.tab = element.tab;
            state.collapsed = element.collapsed;
            state.ratio = element.ratio;
            state.text = element.draft;
            state.number = element.number;
            state.sort = element.sort;
            // Each draft goes to its record: the open one's (or, by "", a
            // form with none) at once, the others' parked; one by "" for a
            // form with a record open is for none.
            for (subject, draft) in element.forms {
                let form = Some(FormState::restored(draft));
                let open = state.subject.clone().unwrap_or_default();
                match (subject == open, subject.is_empty()) {
                    (true, _) => state.form = form,
                    (false, true) => {}
                    (false, false) => state.park(
                        subject,
                        Parked {
                            form,
                            ..Parked::default()
                        },
                    ),
                }
            }
            if !element.folders.is_empty() {
                state.tree.get_or_insert_default().toggled = element.folders;
            }
        }
    }

    /// Each node's state, for a Pipeline drawer.
    pub fn node_states(&self) -> &BTreeMap<String, NodeState> {
        &self.store.states
    }

    /// The issue on each node.
    pub fn issues(&self) -> &BTreeMap<String, Diagnostic> {
        &self.store.issues
    }

    /// The element tree.
    pub fn root(&self) -> &Element {
        &self.root
    }

    /// Whether any element in the panel is a web surface that wants the
    /// rest of the height (`fill`).
    pub fn fills(&self) -> bool {
        let mut fills = false;
        self.root.walk("/ui", &mut |_, element| {
            fills |= prop_bool(element, "fill", false);
        });
        fills
    }
}

/// A form's drafts to save, by the record each edits ("" for none): the
/// open record's, and those of the records parked.
fn drafts(state: &ElemState) -> BTreeMap<String, Value> {
    let open = state.form.as_ref().and_then(FormState::saved);
    let open = open.map(|draft| (state.subject.clone().unwrap_or_default(), draft));
    let parked = state.parked.iter().filter_map(|(key, parked)| {
        let draft = parked.form.as_ref().and_then(FormState::saved)?;
        Some((key.clone(), draft))
    });
    open.into_iter().chain(parked).collect()
}

/// For each control (an element of [`CONTROLS`]) whose every pipe ends in
/// an editor element ([`crate::subject::EDITORS`]), those editors: with
/// none of them open, the control has nothing to drive.
fn bound(
    compiled: &Compiled,
    nodes: &BTreeMap<String, NodeInfo>,
) -> BTreeMap<String, BTreeSet<String>> {
    let is = |id: &str, kinds: &[&str]| {
        nodes
            .get(id)
            .is_some_and(|n| kinds.contains(&n.kind.as_str()))
    };
    let mut ends: BTreeMap<String, Vec<&str>> = BTreeMap::new();
    for edge in &compiled.edges {
        if is(&edge.from.node, &CONTROLS) {
            ends.entry(edge.from.node.clone())
                .or_default()
                .push(&edge.to.node);
        }
    }
    ends.into_iter()
        .filter(|(_, to)| to.iter().all(|id| is(id, &crate::subject::EDITORS)))
        .map(|(from, to)| (from, to.into_iter().map(str::to_owned).collect()))
        .collect()
}

/// The kinds of element a user works an editor with.
const CONTROLS: [&str; 7] = [
    "button",
    "segmented",
    "toggle",
    "select",
    "number",
    "swatches",
    "text_input",
];

/// For each element, the non-element nodes upstream of it whose issues show
/// on it: each node that reaches it through other non-element nodes shows
/// on the first such element in `order` (the document's), so one issue
/// reads once in a panel, however many elements the node feeds.
fn strips(
    compiled: &Compiled,
    elements: &BTreeMap<String, NodeInfo>,
    order: &[String],
) -> BTreeMap<String, Vec<String>> {
    let mut next: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    for edge in &compiled.edges {
        next.entry(edge.from.node.as_str())
            .or_default()
            .push(edge.to.node.as_str());
    }
    let rank = |element: &str| {
        order
            .iter()
            .position(|id| id == element)
            .unwrap_or(usize::MAX)
    };
    let mut out: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for (id, node) in &compiled.nodes {
        if matches!(node.kind, NodeKind::Element { .. }) {
            continue;
        }
        let mut seen = BTreeSet::new();
        let mut stack = vec![id.as_str()];
        let mut reached: Vec<&str> = Vec::new();
        while let Some(at) = stack.pop() {
            for to in next.get(at).into_iter().flatten() {
                if !seen.insert(*to) {
                    continue;
                }
                if elements.contains_key(*to) {
                    reached.push(to);
                } else {
                    stack.push(to);
                }
            }
        }
        if let Some(first) = reached.into_iter().min_by_key(|element| rank(element)) {
            out.entry(first.to_owned()).or_default().push(id.clone());
        }
    }
    out
}

#[cfg(test)]
mod tests;
