//! The editing primitives a panel composes into editors: the document
//! elements `raster` (pixels), `animation` (a sprite's states of frames),
//! `tile_grid` (cells over an atlas) and `lanes` (spans in time), and the
//! pickers around them, `swatches`, `segmented` and `layer_list`.
//!
//! A document element edits one document in place. Pointer gestures with
//! the tool it was given, and the ops it is sent, edit it natively: no
//! round trip per pixel or per drag step. Each finished edit (a gesture, or
//! one batch of ops) is one undo step; it emits `change` after each,
//! `save` when saved, and `dirty`, `can_undo` and `can_redo` as they
//! change. Undo lives in the element, as whole-document snapshots, so no
//! document crosses a pipe to be undone. A new document arriving replaces
//! the one being edited unless it has unsaved edits; then the element
//! offers to reload it instead. A document it emitted itself (a save
//! written to a file and read back) is known as its own and changes
//! nothing.

pub(crate) mod anim_doc;
pub(crate) mod animation;
pub(crate) mod atlas;
pub(crate) mod lanes;
pub(crate) mod layer_list;
pub(crate) mod raster;
pub(crate) mod raster_ops;
pub(crate) mod segmented;
pub(crate) mod sheet;
pub(crate) mod spans;
pub(crate) mod swatches;
pub(crate) mod tile_grid;
pub(crate) mod tilemap;
pub(crate) mod view;

use std::collections::VecDeque;

use egui::{Key, Modifiers, PointerButton, Response, Ui};
use pipeui_core::payload::{ContentHash, Payload};
use serde_json::{Value, json};

use crate::controls::{ButtonSpec, ButtonStyle};
use crate::decode;
use crate::elements::{Cx, El};

/// How many edits undo goes back.
pub const HISTORY: usize = 100;
/// How many of its own emitted documents an element remembers, to know
/// them when they come back.
pub const ECHOES: usize = 8;
/// An editing area's height when the element names none.
pub const HEIGHT: f32 = 360.0;

/// What the reload button says.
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

/// What every document element keeps besides its document: its history,
/// whether it has unsaved edits, what it last said about both, and
/// whether its canvas takes focus back.
#[derive(Debug, Clone)]
pub(crate) struct Docket<T> {
    /// Undo and redo.
    pub history: History<T>,
    /// Whether there are unsaved edits.
    pub dirty: bool,
    /// `dirty`, `can_undo` and `can_redo` as last emitted.
    sent: Option<[bool; 3]>,
    /// Whether the canvas takes keyboard focus back next frame.
    pub refocus: bool,
}

impl<T> Default for Docket<T> {
    fn default() -> Self {
        Self {
            history: History::default(),
            dirty: false,
            sent: None,
            refocus: false,
        }
    }
}

impl<T: PartialEq> Docket<T> {
    /// An edit ended: when it changed the document, remember the one
    /// before it. Whether it changed.
    pub fn finish(&mut self, now: &T, before: T) -> bool {
        let changed = *now != before;
        if changed {
            self.history.record(before);
            self.dirty = true;
        }
        changed
    }

    /// Undo (or, when not `undo`, redo) on `now`; whether it changed it.
    pub fn step(&mut self, now: &mut T, undo: bool) -> bool {
        let stepped = match undo {
            true => self.history.undo(now),
            false => self.history.redo(now),
        };
        self.dirty |= stepped;
        stepped
    }

    /// Say `dirty`, `can_undo` and `can_redo` again at the next
    /// [`Docket::emit`], as they are: the element took this state back
    /// from another record's.
    pub fn resend(&mut self) {
        self.sent = None;
    }

    /// A different document is edited from now on.
    pub fn reset(&mut self) {
        self.history.clear();
        self.dirty = false;
    }

    /// Emit `dirty`, `can_undo` and `can_redo`, each when it differs from
    /// what was last emitted.
    pub fn emit(&mut self, cx: &mut Cx<'_>, el: &El<'_>) {
        let now = [self.dirty, self.history.can_undo(), self.history.can_redo()];
        let before = self.sent.replace(now);
        for (at, port) in ["dirty", "can_undo", "can_redo"].into_iter().enumerate() {
            if before.is_none_or(|sent| sent[at] != now[at]) {
                cx.emit(el.node, port, Payload::json(&Value::Bool(now[at])));
            }
        }
    }
}

/// A command every document element answers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Command {
    /// Undo the last edit.
    Undo,
    /// Redo the last undone edit.
    Redo,
    /// Save.
    Save,
}

/// Whether `key` with `modifiers` was pressed this frame while the element
/// has focus; it is consumed.
pub(crate) fn key(ui: &Ui, focused: bool, modifiers: Modifiers, key: Key) -> bool {
    focused && ui.input_mut(|input| input.consume_key(modifiers, key))
}

/// The commands asked for this frame: on the `undo`, `redo` and `save`
/// ports, or, while focused, Cmd/Ctrl+Z (undo), Shift+Cmd/Ctrl+Z or
/// Cmd/Ctrl+Y (redo) and Cmd/Ctrl+S (save).
pub(crate) fn commands(ui: &Ui, cx: &mut Cx<'_>, el: &El<'_>, focused: bool) -> Vec<Command> {
    let mut asked = Vec::new();
    for (port, command) in [
        ("undo", Command::Undo),
        ("redo", Command::Redo),
        ("save", Command::Save),
    ] {
        asked.extend(std::iter::repeat_n(command, fired(cx, el, port)));
    }
    let shifted = Modifiers::COMMAND | Modifiers::SHIFT;
    if key(ui, focused, shifted, Key::Z) || key(ui, focused, Modifiers::COMMAND, Key::Y) {
        asked.push(Command::Redo);
    } else if key(ui, focused, Modifiers::COMMAND, Key::Z) {
        asked.push(Command::Undo);
    } else if key(ui, focused, Modifiers::COMMAND, Key::S) {
        asked.push(Command::Save);
    }
    asked
}

/// Whether the element whose canvas is `id` has keyboard focus. A press
/// elsewhere in the element last frame (`refocus`) hands focus back to the
/// canvas, since the click itself took it away.
pub(crate) fn focus(ui: &Ui, id: egui::Id, refocus: &mut bool) -> bool {
    if std::mem::take(refocus) {
        ui.memory_mut(|memory| memory.request_focus(id));
    }
    ui.memory(|memory| memory.has_focus(id))
}

/// Give an element's canvas keyboard focus when it is pressed, with any
/// button, so its shortcuts reach it.
/// While it has focus, the arrow keys and Escape are its own rather than
/// moving or dropping focus.
pub(crate) fn focus_on_press(ui: &Ui, response: &Response) {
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

/// A small button, drawn as the primary one while `on`; `hint` (its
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
    let response = cx.host.controls().button(ui, &spec);
    match hint.is_empty() {
        true => response.clicked(),
        false => response.on_hover_text(hint).clicked(),
    }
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

/// The line under a canvas: `parts` joined, and the zoom buttons at its
/// end; the zoom asked for.
pub(crate) fn status_line(ui: &mut Ui, cx: &Cx<'_>, parts: &[String]) -> Option<view::Nudge> {
    let theme = cx.host.theme().clone();
    ui.horizontal_wrapped(|ui| {
        let text = egui::RichText::new(parts.join("  |  "))
            .size(theme.caption_size)
            .color(theme.text_secondary);
        ui.label(text);
        view::buttons(ui, cx)
    })
    .inner
}

/// The documents an element emitted lately, to know them when they come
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

    /// Whether `document` is one the element sent.
    pub fn knows(&self, document: &T) -> bool {
        self.sent.contains(document)
    }
}

/// What to do with a document that arrived.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Arrival {
    /// Nothing: it is the one loaded, or the element's own come back.
    Keep,
    /// Load it in place of the one being edited.
    Load,
    /// Offer to reload it: there are unsaved edits.
    Offer,
}

/// What to do with a document that arrived: `new` when it isn't the one
/// loaded, `own` when the element sent it itself, `dirty` while edits are
/// unsaved.
pub(crate) fn arrival(new: bool, own: bool, dirty: bool) -> Arrival {
    match (new && !own, dirty) {
        (false, _) => Arrival::Keep,
        (true, false) => Arrival::Load,
        (true, true) => Arrival::Offer,
    }
}

/// A value port read when it changes: the JSON last seen on it, by hash.
#[derive(Debug, Clone, Default)]
pub(crate) struct Watched {
    /// The hash of the value last taken.
    seen: Option<ContentHash>,
}

impl Watched {
    /// The JSON on `el`'s value `port` when it changed since last asked.
    pub fn changed(&mut self, cx: &Cx<'_>, el: &El<'_>, port: &str) -> Option<Value> {
        let payload = cx.value(el.node, port)?;
        let hash = payload.hash();
        if self.seen == Some(hash) {
            return None;
        }
        self.seen = Some(hash);
        payload.as_json().ok()
    }
}

/// The `WxH` an element's `prop` names, each side within `1..=max`, or
/// `default`.
pub(crate) fn size(el: &El<'_>, prop: &str, default: [usize; 2], max: usize) -> [usize; 2] {
    el.str(prop)
        .and_then(|text| sides(text, max))
        .unwrap_or(default)
}

/// The `WxH` `text` names, each side within `1..=max`.
pub(crate) fn sides(text: &str, max: usize) -> Option<[usize; 2]> {
    text.split_once(['x', 'X'])
        .and_then(|(w, h)| Some([w.trim().parse().ok()?, h.trim().parse().ok()?]))
        .filter(|[w, h]: &[usize; 2]| (1..=max).contains(w) && (1..=max).contains(h))
}

/// An editing area's height: its `height` prop, or [`HEIGHT`].
pub(crate) fn height(el: &El<'_>) -> f32 {
    el.f64("height").map_or(HEIGHT, |height| height as f32)
}

/// The least a canvas shrinks to, to leave room for what is under it.
pub const LEAST_HEIGHT: f32 = 120.0;
/// What a canvas leaves under it: its status line, the zoom buttons and
/// the page's bottom margin.
pub const FOOTER: f32 = 64.0;

/// An editing area's height as drawn at the cursor of `ui`: its `height`,
/// or less when the page has no more room, so the controls under the
/// canvas stay in view (never under [`LEAST_HEIGHT`]).
pub(crate) fn fitted(ui: &Ui, el: &El<'_>) -> f32 {
    let wanted = height(el);
    match crate::page::room_below(ui, ui.cursor().top()) {
        Some(room) => wanted.min((room - FOOTER).max(LEAST_HEIGHT)),
        None => wanted,
    }
}

/// What screen readers call the element: its `label` prop, or `fallback`.
pub(crate) fn label(el: &El<'_>, fallback: &str) -> String {
    el.str("label").unwrap_or(fallback).to_owned()
}

/// Take the signals that arrived on `port` of `el` since the last frame;
/// the rest of its inbox is kept.
fn take(cx: &mut Cx<'_>, el: &El<'_>, port: &str) -> Vec<Payload> {
    let Some(inbox) = el.node.and_then(|node| cx.store.inbox.get_mut(node)) else {
        return Vec::new();
    };
    let (mine, rest): (Vec<_>, Vec<_>) = std::mem::take(inbox)
        .into_iter()
        .partition(|(name, _)| name == port);
    *inbox = rest;
    mine.into_iter()
        .filter_map(|(_, signal)| signal.payload().cloned())
        .collect()
}

/// The signals that arrived on `port` of `el` since the last frame, as
/// JSON.
pub(crate) fn inbox(cx: &mut Cx<'_>, el: &El<'_>, port: &str) -> Vec<Value> {
    take(cx, el, port)
        .iter()
        .filter_map(|payload| payload.as_json().ok())
        .collect()
}

/// How many signals of any type arrived on `port` of `el` since the last
/// frame: a command port a button's click drives.
pub(crate) fn fired(cx: &mut Cx<'_>, el: &El<'_>, port: &str) -> usize {
    take(cx, el, port).len()
}

/// The ops that arrived on `el`'s `ops` port: each signal one batch (an op,
/// or a list of ops), applied as one undo step. An event (a button's
/// click) brings the ops it carries as its value.
pub(crate) fn op_batches(cx: &mut Cx<'_>, el: &El<'_>) -> Vec<Vec<Value>> {
    inbox(cx, el, "ops")
        .into_iter()
        .map(|batch| match batch.get("op") {
            None if batch.get("type").is_some() => batch["value"].clone(),
            _ => batch,
        })
        .map(|batch| match batch {
            Value::Array(ops) => ops,
            op => vec![op],
        })
        .collect()
}

/// What an op names as `key`, as a number.
pub(crate) fn number(op: &Value, key: &str) -> Option<f64> {
    op.get(key).and_then(Value::as_f64)
}

/// What an op names as `key`, as a whole number at least 0.
pub(crate) fn index(op: &Value, key: &str) -> Option<usize> {
    op.get(key).and_then(Value::as_u64).map(|n| n as usize)
}

/// A point `[x, y]` or `{"x", "y"}`, floored to whole cells.
fn pair(value: &Value) -> Option<[i64; 2]> {
    let pair = match value.as_array() {
        Some(pair) => [pair.first()?.as_f64()?, pair.get(1)?.as_f64()?],
        None => [number(value, "x")?, number(value, "y")?],
    };
    Some(pair.map(|v| v.floor() as i64))
}

/// The point an op names as `key`.
pub(crate) fn point(op: &Value, key: &str) -> Option<[i64; 2]> {
    op.get(key).and_then(pair)
}

/// The points an op names: its `points` (or `cells`) list, or its own `x`
/// and `y`.
pub(crate) fn points(op: &Value) -> Vec<[i64; 2]> {
    let listed = ["points", "cells"]
        .into_iter()
        .find_map(|key| op.get(key).and_then(Value::as_array));
    match listed {
        Some(list) => list.iter().filter_map(pair).collect(),
        None => pair(op).into_iter().collect(),
    }
}

/// The area `{"x", "y", "width", "height"}` an op names, or `None`.
pub(crate) fn area(op: &Value) -> Option<[i64; 4]> {
    let read = |key| number(op, key).map(|v| v.floor() as i64);
    Some([read("x")?, read("y")?, read("width")?, read("height")?])
}

/// Which button and where a gesture on a canvas pressed, released or
/// moved: the `pointer` event of `kind` with `hit` (the cell, and what the
/// element adds), when anything listens.
pub(crate) fn pointer(
    ui: &Ui,
    cx: &mut Cx<'_>,
    el: &El<'_>,
    kind: &str,
    button: PointerButton,
    mut hit: Value,
) {
    if !cx.piped(el.node, "pointer") {
        return;
    }
    let name = match button {
        PointerButton::Secondary => "secondary",
        _ => "primary",
    };
    hit["button"] = json!(name);
    let modifiers = ui.input(|input| input.modifiers);
    cx.emit(
        el.node,
        "pointer",
        decode::event(kind, modifiers, Some(hit)),
    );
}
