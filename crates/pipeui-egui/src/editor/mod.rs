//! The native editors, `pixel_canvas`, `tile_map` and `timeline`, and what
//! they share: undo history, keyboard commands, toolbar buttons, a zoomable
//! view, the bar offering a reload, and telling an outside change from the
//! editor's own saved work coming back.
//!
//! Each edits one document in place and emits `change` after each finished
//! edit, `save` when the user saves and `dirty` while edits are unsaved. A
//! new document arriving replaces the one being edited unless it has
//! unsaved edits; then the editor offers to reload it instead. A document
//! the editor emitted itself (a save written to a file and read back) is
//! known as its own and changes nothing.

pub(crate) mod edits;
pub(crate) mod pixel;
pub(crate) mod sheet;
pub(crate) mod tilemap;
pub(crate) mod tiles;
pub(crate) mod timeline;
pub(crate) mod view;

use std::collections::VecDeque;

use egui::{Key, Modifiers, Ui};
use pipeui_core::payload::Payload;
use serde_json::Value;

use crate::controls::{ButtonSpec, ButtonStyle};
use crate::elements::{Cx, El};

/// How many edits undo goes back.
pub const HISTORY: usize = 100;
/// How many of its own emitted documents an editor remembers, to know them
/// when they come back.
pub const ECHOES: usize = 8;
/// An editing area's height when the element names none.
pub const HEIGHT: f32 = 360.0;

/// What the common buttons say.
pub const UNDO: &str = "Undo";
/// See [`UNDO`].
pub const REDO: &str = "Redo";
/// See [`UNDO`].
pub const SAVE: &str = "Save";
/// See [`UNDO`].
pub const RELOAD: &str = "Reload";
/// What the bar offering a reload says.
pub const CHANGED: &str = "Changed outside this editor; your edits are kept until you reload.";

/// Undo and redo, as whole snapshots of the document.
#[derive(Debug, Clone)]
pub(crate) struct History<T> {
    /// Earlier documents, the latest last.
    undo: Vec<T>,
    /// Undone documents, the latest undone last.
    redo: Vec<T>,
}

impl<T> Default for History<T> {
    fn default() -> Self {
        Self {
            undo: Vec::new(),
            redo: Vec::new(),
        }
    }
}

impl<T> History<T> {
    /// Remember `before`, the document before an edit; redo is forgotten.
    pub fn record(&mut self, before: T) {
        self.undo.push(before);
        if self.undo.len() > HISTORY {
            self.undo.remove(0);
        }
        self.redo.clear();
    }

    /// Step back: `now` becomes the document before the last edit. Whether
    /// there was one.
    pub fn undo(&mut self, now: &mut T) -> bool {
        step(&mut self.undo, &mut self.redo, now)
    }

    /// Step forward again after an undo. Whether there was one.
    pub fn redo(&mut self, now: &mut T) -> bool {
        step(&mut self.redo, &mut self.undo, now)
    }

    /// Whether undo would do anything.
    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    /// Whether redo would do anything.
    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    /// Forget everything (a different document was loaded).
    pub fn clear(&mut self) {
        self.undo.clear();
        self.redo.clear();
    }
}

/// Swap `now` with the last of `from`, keeping `now` on `to`.
fn step<T>(from: &mut Vec<T>, to: &mut Vec<T>, now: &mut T) -> bool {
    let Some(other) = from.pop() else {
        return false;
    };
    to.push(std::mem::replace(now, other));
    true
}

/// A command every editor answers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Command {
    /// Undo the last edit.
    Undo,
    /// Redo the last undone edit.
    Redo,
    /// Save.
    Save,
}

/// Whether `key` with `modifiers` was pressed this frame while the editor
/// has focus; it is consumed.
pub(crate) fn key(ui: &Ui, focused: bool, modifiers: Modifiers, key: Key) -> bool {
    focused && ui.input_mut(|input| input.consume_key(modifiers, key))
}

/// The common command pressed this frame while focused: Cmd/Ctrl+Z undoes,
/// Shift+Cmd/Ctrl+Z or Cmd/Ctrl+Y redoes, Cmd/Ctrl+S saves.
pub(crate) fn shortcut(ui: &Ui, focused: bool) -> Option<Command> {
    let shifted = Modifiers::COMMAND | Modifiers::SHIFT;
    if key(ui, focused, shifted, Key::Z) || key(ui, focused, Modifiers::COMMAND, Key::Y) {
        Some(Command::Redo)
    } else if key(ui, focused, Modifiers::COMMAND, Key::Z) {
        Some(Command::Undo)
    } else if key(ui, focused, Modifiers::COMMAND, Key::S) {
        Some(Command::Save)
    } else {
        None
    }
}

/// Whether the editor whose canvas is `id` has keyboard focus. A press on
/// its toolbar last frame (`refocus`) hands focus back to the canvas, since
/// the click itself took it away.
pub(crate) fn focus(ui: &Ui, id: egui::Id, refocus: &mut bool) -> bool {
    if std::mem::take(refocus) {
        ui.memory_mut(|memory| memory.request_focus(id));
    }
    ui.memory(|memory| memory.has_focus(id))
}

/// Give an editor's canvas keyboard focus when it is pressed, with any
/// button, so its shortcuts reach it.
/// While it has focus, the arrow keys and Escape are its own rather than
/// moving or dropping focus.
pub(crate) fn focus_on_press(ui: &Ui, response: &egui::Response) {
    if response.clicked() || response.secondary_clicked() || response.drag_started() {
        response.request_focus();
    }
    if response.has_focus() {
        let filter = egui::EventFilter {
            tab: false,
            horizontal_arrows: true,
            vertical_arrows: true,
            escape: true,
        };
        ui.memory_mut(|memory| memory.set_focus_lock_filter(response.id, filter));
    }
}

/// A toolbar button, drawn as the primary one while `on`; `hint` (its
/// shortcut) shows on hover. Whether it was pressed.
pub(crate) fn button(
    ui: &mut Ui,
    cx: &Cx<'_>,
    label: &str,
    hint: &str,
    on: bool,
    enabled: bool,
) -> bool {
    let style = match on {
        true => ButtonStyle::Primary,
        false => ButtonStyle::Secondary,
    };
    let spec = ButtonSpec {
        label,
        style,
        icon: None,
        busy: false,
        enabled,
    };
    cx.host
        .controls()
        .button(ui, &spec)
        .on_hover_text(hint)
        .clicked()
}

/// Undo, redo and save, after an editor's own tools; the command pressed.
pub(crate) fn history_buttons(
    ui: &mut Ui,
    cx: &Cx<'_>,
    undo: bool,
    redo: bool,
    dirty: bool,
) -> Option<Command> {
    let pressed = [
        (UNDO, "Cmd/Ctrl+Z", false, undo, Command::Undo),
        (REDO, "Shift+Cmd/Ctrl+Z", false, redo, Command::Redo),
        (SAVE, "Cmd/Ctrl+S", dirty, true, Command::Save),
    ]
    .into_iter()
    .filter(|(label, hint, on, enabled, _)| button(ui, cx, label, hint, *on, *enabled))
    .map(|(.., command)| command)
    .collect::<Vec<_>>();
    pressed.first().copied()
}

/// The bar offering to reload a document that changed outside while there
/// are unsaved edits; whether Reload was pressed.
pub(crate) fn reload_bar(ui: &mut Ui, cx: &Cx<'_>) -> bool {
    let theme = cx.host.theme().clone();
    ui.horizontal_wrapped(|ui| {
        ui.label(egui::RichText::new(CHANGED).color(theme.warn));
        button(ui, cx, RELOAD, "", false, true)
    })
    .inner
}

/// The documents an editor emitted lately, to know them when they come
/// back (a save written to a file and read again).
#[derive(Debug, Clone)]
pub(crate) struct Echoes<T> {
    /// The latest last.
    sent: VecDeque<T>,
}

impl<T> Default for Echoes<T> {
    fn default() -> Self {
        Self {
            sent: VecDeque::new(),
        }
    }
}

impl<T: PartialEq> Echoes<T> {
    /// Remember `document` as sent.
    pub fn sent(&mut self, document: T) {
        self.sent.push_back(document);
        if self.sent.len() > ECHOES {
            self.sent.pop_front();
        }
    }

    /// Whether `document` is one the editor sent.
    pub fn knows(&self, document: &T) -> bool {
        self.sent.contains(document)
    }
}

/// What to do with a document that arrived.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Arrival {
    /// Nothing: it is the one loaded, or the editor's own come back.
    Keep,
    /// Load it in place of the one being edited.
    Load,
    /// Offer to reload it: there are unsaved edits.
    Offer,
}

/// What to do with a document that arrived: `new` when it isn't the one
/// loaded, `own` when the editor sent it itself, `dirty` while edits are
/// unsaved.
pub(crate) fn arrival(new: bool, own: bool, dirty: bool) -> Arrival {
    match (new && !own, dirty) {
        (false, _) => Arrival::Keep,
        (true, false) => Arrival::Load,
        (true, true) => Arrival::Offer,
    }
}

/// The `WxH` an element's `prop` names, each side within `1..=max`, or
/// `default`.
pub(crate) fn size(el: &El<'_>, prop: &str, default: [usize; 2], max: usize) -> [usize; 2] {
    el.str(prop)
        .and_then(|text| text.split_once(['x', 'X']))
        .and_then(|(w, h)| Some([w.trim().parse().ok()?, h.trim().parse().ok()?]))
        .filter(|[w, h]: &[usize; 2]| (1..=max).contains(w) && (1..=max).contains(h))
        .unwrap_or(default)
}

/// An editing area's height: its `height` prop, or [`HEIGHT`].
pub(crate) fn height(el: &El<'_>) -> f32 {
    el.f64("height").map_or(HEIGHT, |height| height as f32)
}

/// What screen readers call the editor: its `label` prop, or `fallback`.
pub(crate) fn label(el: &El<'_>, fallback: &str) -> String {
    el.str("label").unwrap_or(fallback).to_owned()
}

/// Emit `dirty` when it differs from what was last emitted.
pub(crate) fn emit_dirty(cx: &mut Cx<'_>, el: &El<'_>, dirty: bool, sent: &mut Option<bool>) {
    if *sent != Some(dirty) {
        *sent = Some(dirty);
        cx.emit(el.node, "dirty", Payload::json(&Value::Bool(dirty)));
    }
}

/// The signals that arrived on `port` of `el` since the last frame, as
/// JSON; the rest of its inbox is kept.
pub(crate) fn inbox(cx: &mut Cx<'_>, el: &El<'_>, port: &str) -> Vec<Value> {
    let Some(inbox) = el.node.and_then(|node| cx.store.inbox.get_mut(node)) else {
        return Vec::new();
    };
    let (mine, rest): (Vec<_>, Vec<_>) = std::mem::take(inbox)
        .into_iter()
        .partition(|(name, _)| name == port);
    *inbox = rest;
    mine.into_iter()
        .filter_map(|(_, signal)| signal.payload().and_then(|p| p.as_json().ok()))
        .collect()
}
