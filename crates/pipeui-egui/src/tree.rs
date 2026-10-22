//! The tree element: folders and items in neat rows, as a file explorer
//! draws them, in a raised card that scrolls when taller than its room.
//!
//! ```text
//! ┌──────────────────────────────────┐
//! │ ▾ ▭ my-app                       │
//! │ │ ▸ ▭ docs                       │
//! │ │ ▾ ▭ src                        │
//! │ │ │   ▯ main.rs                  │
//! │ │   ▯ README.md                  │
//! └──────────────────────────────────┘
//! ```
//!
//! - **Data:** `value` (tree+json, or a files list whose folders come from
//!   the paths) or else the `source` prop, read once and kept until it
//!   changes. Data that isn't a tree draws a calm note saying why.
//! - **Folds:** each folder starts open as its data or `expand` says (the
//!   `root` row always); what the user opens or closes is kept by id, so it
//!   survives new data and is saved with the panel's UI state.
//! - **Pointer:** a click selects a row (`select`, `click`) and opens or
//!   closes a folder (`toggle`); a double click on an item that opens emits
//!   `open`.
//! - **Keyboard:** once clicked, the tree takes Up and Down (and Home, End)
//!   to move, Right to open a folder or step into it, Left to close it or
//!   step out, and Enter to open or toggle. `select` selects an item from a
//!   pipe and shows it, opening its folders.
//! - **Size:** only the rows in view are laid out, so a tree of thousands
//!   of files costs what a screenful does.

pub(crate) mod icon;
pub(crate) mod model;
pub(crate) mod row;

use std::collections::BTreeMap;
use std::sync::Arc;

use egui::{
    EventFilter, Id, Key, Margin, Modifiers, Role, ScrollArea, Sense, Stroke, Ui, UiBuilder,
    WidgetInfo, vec2,
};
use pipeui_core::payload::Payload;
use pipeui_core::wellknown;
use serde_json::{Value, json};

use crate::controls::Controls;
use crate::decode;
use crate::elements::{Cx, El};
use crate::graph::{count, failed};
use crate::theme::Theme;
use model::Forest;
use row::ROW;

/// The tallest a tree grows before it scrolls, when it names no height.
pub(crate) const MAX_HEIGHT: f32 = 480.0;

/// What an empty tree says.
pub(crate) const EMPTY: &str = "No items";

/// What the note over data that isn't a tree starts with.
pub(crate) const CANT: &str = "This tree can't be drawn";

/// The card's inner margin.
const MARGIN: i8 = 4;

/// The data read, and what it was read from.
#[derive(Debug)]
struct Prepared {
    /// The value's bytes, when it came from `value`.
    data: Option<Arc<[u8]>>,
    /// The `source` prop, when it came from there.
    source: Option<Value>,
    /// The `root` prop.
    root: Option<String>,
    /// The items, or why there are none.
    forest: Result<Forest, String>,
}

impl Prepared {
    /// Whether it was read from exactly these.
    fn fits(&self, payload: Option<&Payload>, source: Option<&Value>, root: Option<&str>) -> bool {
        let same = match (payload, &self.data) {
            (Some(payload), Some(data)) => payload.data == *data,
            (None, None) => self.source.as_ref() == source,
            _ => false,
        };
        same && self.root.as_deref() == root
    }
}

/// What a tree keeps between frames.
#[derive(Debug, Default)]
pub(crate) struct TreeState {
    /// The data read.
    prepared: Option<Arc<Prepared>>,
    /// The folders the user opened (`true`) or closed, by id.
    pub toggled: BTreeMap<String, bool>,
    /// The selected item, by id.
    selected: Option<String>,
    /// The last value on `select`.
    select_seen: Option<Arc<[u8]>>,
    /// An item `select` asked for that the data doesn't have yet.
    wanted: Option<String>,
    /// Whether to scroll the selection into view, once it shows.
    reveal: bool,
    /// How far the rows are scrolled.
    offset: f32,
}

/// What the user did to a row.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Act {
    /// Clicked it.
    Click(usize),
    /// Double clicked it.
    Double(usize),
}

/// A tree of folders and items.
pub(crate) fn tree(ui: &mut Ui, el: &El<'_>, cx: &mut Cx<'_>) {
    let theme = cx.host.theme().clone();
    let mut state = cx.state(el.key).tree.take().unwrap_or_default();
    let prepared = prepare(el, cx, &mut state);
    match &prepared.forest {
        Ok(forest) => {
            wanted(el, cx, forest, &mut state);
            let scene = Scene {
                el,
                id: el.id(),
                forest,
                theme: &theme,
                expand: el.f64("expand").map_or(1, |levels| levels as usize),
            };
            scene.show(ui, cx, &mut state);
        }
        Err(message) => failed(ui, &theme, &format!("{CANT}: {message}")),
    }
    cx.state(el.key).tree = Some(state);
}

/// The data read, from `state` when it hasn't changed.
fn prepare(el: &El<'_>, cx: &Cx<'_>, state: &mut TreeState) -> Arc<Prepared> {
    let payload = cx.value(el.node, "value");
    let source = el.element.prop("source");
    let root = el.str("root");
    if let Some(prepared) = state
        .prepared
        .as_ref()
        .filter(|p| p.fits(payload, source, root))
    {
        return Arc::clone(prepared);
    }
    let value = match payload {
        Some(payload) => payload.as_json().map_err(|error| error.to_string()),
        None => Ok(source.cloned().unwrap_or_else(|| json!({"items": []}))),
    };
    let forest = value
        .and_then(|value| model::read(&value))
        .map(|forest| match root {
            Some(label) => forest.rooted(label),
            None => forest,
        });
    let prepared = Arc::new(Prepared {
        data: payload.map(|payload| Arc::clone(&payload.data)),
        source: source.filter(|_| payload.is_none()).cloned(),
        root: root.map(str::to_owned),
        forest,
    });
    state.prepared = Some(Arc::clone(&prepared));
    prepared
}

/// Take a new value on `select`, and select what it names once the data
/// has it, opening its folders.
fn wanted(el: &El<'_>, cx: &Cx<'_>, forest: &Forest, state: &mut TreeState) {
    if let Some(payload) = cx.value(el.node, "select")
        && state.select_seen.as_ref() != Some(&payload.data)
    {
        state.select_seen = Some(Arc::clone(&payload.data));
        state.wanted = Some(decode::text_of(payload).trim().to_owned());
    }
    let Some(at) = state.wanted.as_deref().and_then(|id| forest.find(id)) else {
        return;
    };
    state.wanted = None;
    for folder in forest.ancestors(at) {
        state.toggled.insert(forest.items[folder].id.clone(), true);
    }
    state.selected = Some(forest.items[at].id.clone());
    state.reveal = true;
}

/// One frame of a tree.
struct Scene<'a> {
    /// The element.
    el: &'a El<'a>,
    /// The element's egui id.
    id: Id,
    /// Its items.
    forest: &'a Forest,
    /// The look.
    theme: &'a Theme,
    /// How many levels show at first.
    expand: usize,
}

impl Scene<'_> {
    /// Whether folder `at` is open.
    fn is_open(&self, state: &TreeState, at: usize) -> bool {
        let id = &self.forest.items[at].id;
        let open = || self.forest.starts_open(at, self.expand);
        state.toggled.get(id).copied().unwrap_or_else(open)
    }

    /// The rows that show.
    fn rows(&self, state: &TreeState) -> Vec<usize> {
        model::rows(self.forest, &|at| self.is_open(state, at))
    }

    /// The selected item's place in `rows`.
    fn cursor(&self, state: &TreeState, rows: &[usize]) -> Option<usize> {
        let at = self.forest.find(state.selected.as_deref()?)?;
        rows.iter().position(|row| *row == at)
    }

    /// Draw the rows in view and handle what the user did.
    fn show(&self, ui: &mut Ui, cx: &mut Cx<'_>, state: &mut TreeState) {
        let focus = self.id.with("focus");
        let focused = ui.memory(|memory| memory.has_focus(focus));
        if focused {
            let filter = EventFilter {
                horizontal_arrows: true,
                vertical_arrows: true,
                ..EventFilter::default()
            };
            ui.memory_mut(|memory| memory.set_focus_lock_filter(focus, filter));
            self.keys(ui, cx, state);
        }
        let rows = self.rows(state);
        let height = match self.el.f64("height") {
            Some(height) => (height as f32 - 2.0 * f32::from(MARGIN)).max(ROW),
            None => (rows.len().max(1) as f32 * ROW).min(MAX_HEIGHT),
        };
        let reveal = self.reveal(state, &rows, height);
        let theme = self.theme;
        let mut acts = Vec::new();
        egui::Frame::NONE
            .fill(theme.raised)
            .stroke(Stroke::new(1.0, theme.hairline))
            .corner_radius(theme.radius)
            .inner_margin(Margin::same(MARGIN))
            .show(ui, |ui| {
                let size = vec2(ui.available_width(), height);
                let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
                let background = ui.interact(rect, focus, Sense::click());
                let summary = format!("Tree, {}", count(rows.len(), "row"));
                background.widget_info(|| WidgetInfo::labeled(Role::Tree, true, &summary));
                if background.clicked() {
                    background.request_focus();
                }
                if rows.is_empty() {
                    let empty = self.el.str("empty").unwrap_or(EMPTY);
                    row::empty(ui, theme, rect, self.id.with("empty"), empty);
                    return;
                }
                let mut inner = ui.new_child(UiBuilder::new().max_rect(rect));
                // Rows sit flush, so each is exactly ROW below the last.
                inner.spacing_mut().item_spacing = vec2(0.0, 0.0);
                let scroll = ScrollArea::vertical()
                    .id_salt(self.id.with("rows"))
                    .auto_shrink([false, false])
                    .max_height(height);
                let scroll = match reveal {
                    Some(offset) => scroll.vertical_scroll_offset(offset),
                    None => scroll,
                };
                let controls = cx.host.controls();
                let output = scroll.show_rows(&mut inner, ROW, rows.len(), |ui, shown| {
                    for at in shown {
                        acts.extend(self.row(ui, controls, state, rows[at], focused));
                    }
                });
                state.offset = output.state.clamped_offset().y;
            });
        for act in acts {
            self.act(ui, cx, state, act, focus);
        }
    }

    /// Where to scroll so the selection shows, when asked to and it does.
    fn reveal(&self, state: &mut TreeState, rows: &[usize], height: f32) -> Option<f32> {
        let at = self.cursor(state, rows);
        let top = at.filter(|_| std::mem::take(&mut state.reveal))? as f32 * ROW;
        Some(state.offset.clamp(top + ROW - height, top))
    }

    /// Row `at`: drawn, labelled for screen readers, and what the user did
    /// to it.
    fn row(
        &self,
        ui: &mut Ui,
        controls: &dyn Controls,
        state: &TreeState,
        at: usize,
        focused: bool,
    ) -> Option<Act> {
        let item = &self.forest.items[at];
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), ROW), Sense::hover());
        let response = ui.interact(rect, self.id.with(("row", &item.id)), Sense::CLICK);
        let selected = state.selected.as_deref() == Some(item.id.as_str());
        let look = row::Look {
            open: item.folder && self.is_open(state, at),
            selected,
            hovered: response.hovered(),
            focused,
            icons: self.forest.icons,
        };
        let cut = row::paint(ui, controls, self.theme, rect, &item.row(), look);
        response.widget_info(|| WidgetInfo::selected(Role::TreeItem, true, selected, &item.label));
        ui.ctx().accesskit_node_builder(response.id, |node| {
            node.set_level(item.depth + 1);
            if item.folder {
                node.set_expanded(look.open);
            }
        });
        let response = match cut {
            true => response.on_hover_text(&item.label),
            false => response,
        };
        match (response.double_clicked(), response.clicked()) {
            (true, _) => Some(Act::Double(at)),
            (false, true) => Some(Act::Click(at)),
            (false, false) => None,
        }
    }

    /// What a click or double click on a row does: a click selects it and
    /// opens or closes a folder; a double click opens what it opens. Both
    /// emit `click` and give the tree the keyboard.
    fn act(&self, ui: &Ui, cx: &mut Cx<'_>, state: &mut TreeState, act: Act, focus: Id) {
        ui.memory_mut(|memory| memory.request_focus(focus));
        let (Act::Click(at) | Act::Double(at)) = act;
        match act {
            Act::Click(_) => {
                self.pick(ui, cx, state, at);
                if self.forest.items[at].folder {
                    self.toggle(cx, state, at);
                }
            }
            Act::Double(_) => {
                self.open(cx, at);
            }
        }
        let hit = json!(self.forest.items[at].id);
        cx.pointer(ui, self.el.node, "click", Some(hit));
    }

    /// The keys the tree takes while it has the keyboard.
    fn keys(&self, ui: &Ui, cx: &mut Cx<'_>, state: &mut TreeState) {
        let rows = self.rows(state);
        let Some(last) = rows.len().checked_sub(1) else {
            return;
        };
        let cursor = self.cursor(state, &rows);
        let key = |key: Key| ui.input_mut(|input| input.consume_key(Modifiers::NONE, key));
        let to = if key(Key::ArrowDown) {
            Some(cursor.map_or(0, |at| (at + 1).min(last)))
        } else if key(Key::ArrowUp) {
            Some(cursor.map_or(0, |at| at.saturating_sub(1)))
        } else if key(Key::Home) {
            Some(0)
        } else if key(Key::End) {
            Some(last)
        } else {
            None
        };
        if let Some(to) = to {
            self.step(ui, cx, state, rows[to]);
            return;
        }
        let Some(at) = cursor.map(|at| rows[at]) else {
            return;
        };
        let item = &self.forest.items[at];
        let open = item.folder && self.is_open(state, at);
        if key(Key::ArrowRight) {
            match (item.folder, open, item.children.first()) {
                (true, false, _) => self.toggle(cx, state, at),
                (true, true, Some(&child)) => self.step(ui, cx, state, child),
                _ => {}
            }
        } else if key(Key::ArrowLeft) {
            match (open, item.parent) {
                (true, _) => self.toggle(cx, state, at),
                (false, Some(parent)) => self.step(ui, cx, state, parent),
                (false, None) => {}
            }
        } else if key(Key::Enter) && !self.open(cx, at) && item.folder {
            self.toggle(cx, state, at);
        }
    }

    /// Move the selection to `at` from the keyboard, and show it.
    fn step(&self, ui: &Ui, cx: &mut Cx<'_>, state: &mut TreeState, at: usize) {
        if state.selected.as_deref() != Some(self.forest.items[at].id.as_str()) {
            self.pick(ui, cx, state, at);
        }
        state.reveal = true;
    }

    /// Select `at` and emit `select`.
    fn pick(&self, ui: &Ui, cx: &mut Cx<'_>, state: &mut TreeState, at: usize) {
        let item = &self.forest.items[at];
        state.selected = Some(item.id.clone());
        let modifiers = ui.input(|input| input.modifiers);
        let value = json!({"id": item.id, "label": item.label, "folder": item.folder});
        let hit = Some(json!(item.id));
        let event = decode::event_valued("select", modifiers, hit, Some(value));
        cx.emit(self.el.node, "select", event);
    }

    /// Open or close folder `at`, keep it, and emit `toggle`.
    fn toggle(&self, cx: &mut Cx<'_>, state: &mut TreeState, at: usize) {
        let id = &self.forest.items[at].id;
        let open = !self.is_open(state, at);
        state.toggled.insert(id.clone(), open);
        let toggle = json!({"id": id, "expanded": open});
        cx.emit(self.el.node, "toggle", Payload::json(&toggle));
    }

    /// Emit what `at` opens, when it opens something. Whether it did.
    fn open(&self, cx: &mut Cx<'_>, at: usize) -> bool {
        let Some(open) = &self.forest.items[at].open else {
            return false;
        };
        let mime = decode::mime(wellknown::OPEN);
        cx.emit(self.el.node, "open", Payload::json_as(mime, open));
        true
    }
}
