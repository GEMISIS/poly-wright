//! `lanes`: rows of spans placed in time, to move (across lanes of their
//! kind too), trim, split and snap, with a ruler, a playhead to scrub and
//! play, and zoom.
//!
//! It previews nothing itself: it emits `cue` (the spans under the
//! playhead, and where in each) when the playhead enters or leaves a span,
//! jumps, starts or stops, for a panel to drive its own video, audio and
//! image elements, never once per frame.
//!
//! While focused, Space plays and pauses, S splits the picked span (or
//! the one under the playhead) at the playhead, Delete removes the picked
//! span, the arrow keys move the playhead (with Shift, by a second), Home
//! goes back to the start; Cmd/Ctrl+Z undoes, Shift+Cmd/Ctrl+Z redoes,
//! Cmd/Ctrl+S saves.

use egui::{
    Align2, CursorIcon, Key, Modifiers, Rect, Response, Sense, Stroke, StrokeKind, Ui, pos2, vec2,
};
use pipeui_core::payload::{ContentHash, Payload};
use serde_json::{Value, json};

use super::spans::{Lanes, Span, snap};
use super::view::{self, Nudge};
use super::{
    Arrival, Command, Docket, Echoes, arrival, commands, fired, inbox, index, key, label, number,
    op_batches, reload_bar, status_line,
};
use crate::decode;
use crate::elements::{Cx, El};
use crate::host::placeholder;

/// The lane names' column.
pub const HEADER: f32 = 96.0;
/// The time ruler's height.
pub const RULER: f32 = 22.0;
/// One lane's height.
pub const LANE: f32 = 44.0;
/// A span's trim handle's width.
pub const EDGE: f32 = 6.0;
/// How near, in points, a dragged edge snaps.
pub const SNAP_POINTS: f32 = 8.0;
/// The fewest points per second it zooms out to.
pub const MIN_SCALE: f32 = 2.0;
/// The most points per second it zooms in to.
pub const MAX_SCALE: f32 = 2000.0;
/// How many seconds a fitted view shows at least.
pub const MIN_SPAN: f64 = 10.0;
/// What screen readers call the lanes when the element names nothing.
pub const NAME: &str = "Lanes";
/// The height a document that can't be read leaves.
pub const NOTE_HEIGHT: f32 = 120.0;

/// What a drag does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Mode {
    /// Move a span, across lanes too.
    Move,
    /// Trim a span's beginning.
    In,
    /// Trim a span's end.
    Out,
    /// Move the playhead.
    Scrub,
}

/// A drag in progress.
#[derive(Debug, Clone)]
struct Drag {
    /// The document before it, for undo.
    before: Lanes,
    /// The span it acts on (none for a scrub).
    span: String,
    /// What it does.
    mode: Mode,
    /// Where on the span it was grabbed, in seconds from its start.
    grab: f64,
}

/// One lanes element's state.
#[derive(Debug, Default)]
pub(crate) struct LanesState {
    /// The document being edited.
    lanes: Option<Lanes>,
    /// The value that arrived last.
    loaded: Option<ContentHash>,
    /// Why the value that arrived last isn't a lanes document.
    error: Option<String>,
    /// A changed document waiting for Reload.
    incoming: Option<Lanes>,
    /// History, unsaved edits and focus.
    doc: Docket<Lanes>,
    /// The documents emitted lately.
    echoes: Echoes<Value>,
    /// The playhead, in seconds.
    playhead: f64,
    /// Whether it plays.
    playing: bool,
    /// Points per second, once zoomed.
    scale: Option<f32>,
    /// Points per second last frame.
    shown: f32,
    /// The time at the left edge, in seconds.
    scroll: f64,
    /// The picked span.
    picked: Option<String>,
    /// A drag in progress.
    drag: Option<Drag>,
    /// A zoom asked for under the lanes, for the next frame.
    nudge: Option<Nudge>,
    /// The spans under the playhead when it was last cued.
    cued: Option<Vec<String>>,
    /// Whether to cue again though the spans are the same (the playhead
    /// jumped, or playing started or stopped).
    sync: bool,
}

impl LanesState {
    /// Whether it has edits not saved.
    pub(crate) fn dirty(&self) -> bool {
        self.doc.dirty
    }

    /// Say its dirty and undo state again when next drawn.
    pub(crate) fn resend(&mut self) {
        self.doc.resend();
    }
}

/// Something asked for this frame.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Act {
    Play,
    Split,
    Delete,
    Zoom(Nudge),
    Step(f64),
    Home,
    Deselect,
}

/// Where things are on the lanes.
#[derive(Debug, Clone, Copy)]
struct Geometry {
    /// The area right of the names, ruler included.
    lanes: Rect,
    /// Points per second.
    scale: f32,
    /// The time at the left edge.
    scroll: f64,
}

impl Geometry {
    /// Where `time` is across.
    fn x(&self, time: f64) -> f32 {
        self.lanes.left() + (time - self.scroll) as f32 * self.scale
    }

    /// The time at `x`.
    fn time(&self, x: f32) -> f64 {
        self.scroll + f64::from((x - self.lanes.left()) / self.scale)
    }

    /// The lane at `y`, of `count`.
    fn lane(&self, y: f32, count: usize) -> usize {
        (((y - self.lanes.top() - RULER) / LANE).max(0.0) as usize).min(count - 1)
    }

    /// Lane `lane`'s row.
    fn row(&self, lane: usize) -> Rect {
        let top = self.lanes.top() + RULER + lane as f32 * LANE;
        Rect::from_min_max(
            pos2(self.lanes.left(), top),
            pos2(self.lanes.right(), top + LANE),
        )
    }
}

/// Draw lanes.
pub(crate) fn lanes(ui: &mut Ui, el: &El<'_>, cx: &mut Cx<'_>) {
    let mut state = cx.state(el.key).lanes.take().unwrap_or_default();
    show(ui, el, cx, &mut state);
    cx.state(el.key).lanes = Some(state);
}

/// Draw it with `state`.
fn show(ui: &mut Ui, el: &El<'_>, cx: &mut Cx<'_>, state: &mut LanesState) {
    let mut doc = match load(el, cx, state) {
        Ok(doc) => doc,
        Err(note) => {
            let (id, rect) = ui.allocate_space(vec2(ui.available_width(), NOTE_HEIGHT));
            placeholder(ui, &cx.host.theme().clone(), id, rect, &note);
            return;
        }
    };
    if let Some(incoming) = state.incoming.clone().filter(|_| reload_bar(ui, cx)) {
        replace(state);
        doc = incoming;
    }
    for batch in op_batches(cx, el) {
        let (before, picked) = (doc.clone(), state.picked.clone());
        for op in &batch {
            apply_op(state, &mut doc, op);
        }
        if state.picked != picked {
            let now = state.picked.clone();
            pick(el, cx, state, &doc, now.as_deref());
        }
        finish(el, cx, state, &doc, before);
    }
    for value in inbox(cx, el, "seek") {
        if let Some(time) = value.as_f64() {
            state.playhead = time.max(0.0);
            state.sync = true;
        }
    }
    let area = el.id().with("lanes");
    let focused = super::focus(ui, area, &mut state.doc.refocus);
    for command in commands(ui, cx, el, focused) {
        run(el, cx, state, &mut doc, command);
    }
    let mut acts = Vec::new();
    for (port, act) in [
        ("play", Act::Play),
        ("split", Act::Split),
        ("delete", Act::Delete),
    ] {
        acts.extend(std::iter::repeat_n(act, fired(cx, el, port)));
    }
    acts.extend(keys(ui, focused));
    acts.extend(state.nudge.take().map(Act::Zoom));
    for act in acts {
        apply(el, cx, state, &mut doc, act);
    }
    let response = canvas(ui, el, cx, state, &mut doc, area);
    advance(ui, el, cx, state, &doc);
    let time = format!("{} / {}", clock(state.playhead), clock(doc.duration()));
    let mut parts = vec![time];
    if let Some(span) = state.picked.as_deref().and_then(|id| doc.span(id)) {
        parts.push(format!("{}: {} s", span.label(), round(span.duration)));
    }
    state.nudge = status_line(ui, cx, &parts);
    if state.nudge.is_some() || response.dragged() {
        ui.ctx().request_repaint();
    }
    cue(el, cx, state, &doc);
    state.doc.emit(cx, el);
    state.lanes = Some(doc);
}

/// The document to edit: the one held, the one that arrived, or a blank
/// one; or why there is none.
fn load(el: &El<'_>, cx: &Cx<'_>, state: &mut LanesState) -> Result<Lanes, String> {
    if let Some(payload) = cx.value(el.node, "value") {
        let hash = payload.hash();
        if state.loaded != Some(hash) {
            state.loaded = Some(hash);
            state.error = None;
            let read = payload
                .as_json()
                .map_err(|error| error.to_string())
                .and_then(|value| Lanes::read(&value));
            match read {
                Ok(doc) => arrived(state, doc),
                Err(why) => state.error = Some(why),
            }
        }
    }
    match (state.lanes.take(), &state.error) {
        (Some(doc), _) => Ok(doc),
        (None, Some(why)) => Err(why.clone()),
        (None, None) => Ok(Lanes::blank()),
    }
}

/// A document arrived: load it, offer it, or know it as the element's own.
fn arrived(state: &mut LanesState, doc: Lanes) {
    let own = state.echoes.knows(&doc.json()) || state.lanes.as_ref() == Some(&doc);
    match arrival(true, own, state.doc.dirty) {
        Arrival::Keep => {}
        Arrival::Load => {
            replace(state);
            state.lanes = Some(doc);
        }
        Arrival::Offer => state.incoming = Some(doc),
    }
}

/// A different document is edited from now on: forget the history and the
/// picked span.
fn replace(state: &mut LanesState) {
    state.doc.reset();
    state.incoming = None;
    state.picked = None;
    state.sync = true;
}

/// `seconds` as `m:ss.d`.
pub fn clock(seconds: f64) -> String {
    let tenths = (seconds.max(0.0) * 10.0).round() as u64;
    format!("{}:{:02}.{}", tenths / 600, tenths / 10 % 60, tenths % 10)
}

/// `seconds` to a tenth.
fn round(seconds: f64) -> f64 {
    (seconds * 10.0).round() / 10.0
}

/// What the ruler says at `time` with ticks `step` seconds apart: whole
/// seconds once ticks are a second or more apart.
pub fn tick_label(time: f64, step: f64) -> String {
    let text = clock(time);
    match step >= 1.0 {
        true => text.split('.').next().unwrap_or_default().to_owned(),
        false => text,
    }
}

/// The span a split cuts: the picked one, else the first under the
/// playhead.
fn split_target(state: &LanesState, doc: &Lanes) -> Option<String> {
    state.picked.clone().or_else(|| {
        doc.spans()
            .find(|span| span.covers(state.playhead))
            .map(|span| span.id.clone())
    })
}

/// Apply `op` to `doc`.
fn apply_op(state: &mut LanesState, doc: &mut Lanes, op: &Value) {
    let id = op.get("span").and_then(Value::as_str).unwrap_or_default();
    let lane = op.get("lane").and_then(|lane| doc.lane_named(lane));
    match op.get("op").and_then(Value::as_str).unwrap_or_default() {
        "add" => state.picked = Some(doc.add(op, lane)),
        "move" => {
            if let Some((now, at)) = doc.find(id) {
                let start = number(op, "start").unwrap_or(doc.lanes[now].spans[at].start);
                doc.move_span(id, lane.unwrap_or(now), start);
            }
        }
        "trim" => {
            if let Some(start) = number(op, "start") {
                doc.trim_in(id, start);
            }
            if let Some(end) = number(op, "end") {
                doc.trim_out(id, end);
            }
        }
        "split" => {
            let at = number(op, "at").unwrap_or(state.playhead);
            if let Some(second) = doc.split(id, at) {
                state.picked = Some(second);
            }
        }
        "delete" => doc.remove(id),
        "select" => state.picked = doc.find(id).map(|_| id.to_owned()),
        "lane_add" => {
            let name = op.get("name").and_then(Value::as_str).unwrap_or_default();
            let kind = op.get("kind").and_then(Value::as_str).unwrap_or("any");
            doc.add_lane(name, kind);
        }
        "lane_remove" => {
            let count = doc.lanes.len();
            if let Some(at) = index(op, "index").filter(|at| count > 1 && *at < count) {
                doc.lanes.remove(at);
            }
        }
        _ => {}
    }
    state.picked = state.picked.take().filter(|id| doc.find(id).is_some());
}

/// Undo, redo or save.
fn run(el: &El<'_>, cx: &mut Cx<'_>, state: &mut LanesState, doc: &mut Lanes, command: Command) {
    match command {
        Command::Save => {
            state.doc.dirty = false;
            let value = doc.json();
            cx.emit(el.node, "save", Payload::json(&value));
            state.echoes.sent(value);
        }
        _ => {
            if state.doc.step(doc, command == Command::Undo) {
                changed(el, cx, state, doc);
            }
        }
    }
}

/// The keys pressed while the lanes have focus.
fn keys(ui: &Ui, focused: bool) -> Vec<Act> {
    let none = Modifiers::NONE;
    let mut acts: Vec<Act> = view::keys(ui, focused).map(Act::Zoom).into_iter().collect();
    for (modifiers, code, act) in [
        (none, Key::Space, Act::Play),
        (none, Key::S, Act::Split),
        (none, Key::Delete, Act::Delete),
        (none, Key::Backspace, Act::Delete),
        (none, Key::Escape, Act::Deselect),
        (none, Key::Home, Act::Home),
        (Modifiers::SHIFT, Key::ArrowLeft, Act::Step(-1.0)),
        (Modifiers::SHIFT, Key::ArrowRight, Act::Step(1.0)),
        (none, Key::ArrowLeft, Act::Step(-0.1)),
        (none, Key::ArrowRight, Act::Step(0.1)),
    ] {
        if key(ui, focused, modifiers, code) {
            acts.push(act);
        }
    }
    acts
}

/// Do what was asked.
fn apply(el: &El<'_>, cx: &mut Cx<'_>, state: &mut LanesState, doc: &mut Lanes, act: Act) {
    let before = doc.clone();
    match act {
        Act::Play => {
            state.playing = !state.playing;
            if state.playing && state.playhead >= doc.duration() {
                state.playhead = 0.0;
            }
            state.sync = true;
            if !state.playing {
                time(el, cx, state);
            }
        }
        Act::Split => {
            if let Some(id) = split_target(state, doc) {
                state.picked = doc.split(&id, state.playhead).or(Some(id));
                finish(el, cx, state, doc, before);
            }
        }
        Act::Delete => {
            if let Some(id) = state.picked.clone() {
                doc.remove(&id);
                pick(el, cx, state, doc, None);
                finish(el, cx, state, doc, before);
            }
        }
        Act::Zoom(Nudge::In) => state.scale = Some((state.shown * view::STEP).min(MAX_SCALE)),
        Act::Zoom(Nudge::Out) => state.scale = Some((state.shown / view::STEP).max(MIN_SCALE)),
        Act::Zoom(Nudge::Fit) => {
            state.scale = None;
            state.scroll = 0.0;
        }
        Act::Step(by) => seek(el, cx, state, state.playhead + by),
        Act::Home => seek(el, cx, state, 0.0),
        Act::Deselect => pick(el, cx, state, doc, None),
    }
}

/// Move the playhead to `to` and say so.
fn seek(el: &El<'_>, cx: &mut Cx<'_>, state: &mut LanesState, to: f64) {
    state.playhead = to.max(0.0);
    state.sync = true;
    time(el, cx, state);
}

/// Emit the playhead.
fn time(el: &El<'_>, cx: &mut Cx<'_>, state: &LanesState) {
    cx.emit(el.node, "time", Payload::json(&json!(state.playhead)));
}

/// The document changed: `change` says so.
fn changed(el: &El<'_>, cx: &mut Cx<'_>, state: &mut LanesState, doc: &Lanes) {
    state.picked = state.picked.take().filter(|id| doc.find(id).is_some());
    let value = doc.json();
    cx.emit(el.node, "change", Payload::json(&value));
    state.echoes.sent(value);
}

/// An edit ended: when it changed the document, remember the one before.
fn finish(el: &El<'_>, cx: &mut Cx<'_>, state: &mut LanesState, doc: &Lanes, before: Lanes) {
    if state.doc.finish(doc, before) {
        state.sync = true;
        changed(el, cx, state, doc);
    }
}

/// Pick span `id` (or none) and emit it with its lane.
fn pick(el: &El<'_>, cx: &mut Cx<'_>, state: &mut LanesState, doc: &Lanes, id: Option<&str>) {
    state.picked = id.map(str::to_owned);
    let value = id
        .and_then(|id| doc.find(id))
        .map_or(Value::Null, |(lane, span)| {
            let lane = &doc.lanes[lane];
            json!({"lane": lane.id, "span": lane.spans[span]})
        });
    cx.emit(el.node, "select", Payload::json(&value));
}

/// Move the playhead on while playing; stop at the end.
fn advance(ui: &Ui, el: &El<'_>, cx: &mut Cx<'_>, state: &mut LanesState, doc: &Lanes) {
    if !state.playing {
        return;
    }
    state.playhead += f64::from(ui.input(|input| input.stable_dt));
    let end = doc.duration();
    if state.playhead >= end {
        state.playhead = end;
        state.playing = false;
        state.sync = true;
        time(el, cx, state);
    } else {
        ui.ctx().request_repaint();
    }
}

/// Emit `cue` when the spans under the playhead changed, or it jumped,
/// started or stopped; only when something listens.
fn cue(el: &El<'_>, cx: &mut Cx<'_>, state: &mut LanesState, doc: &Lanes) {
    let scrubbing = state
        .drag
        .as_ref()
        .is_some_and(|drag| drag.mode == Mode::Scrub);
    let under: Vec<(usize, &Span)> = doc
        .lanes
        .iter()
        .enumerate()
        .flat_map(|(lane, l)| l.spans.iter().map(move |span| (lane, span)))
        .filter(|(_, span)| span.covers(state.playhead))
        .collect();
    let ids: Vec<String> = under.iter().map(|(_, span)| span.id.clone()).collect();
    let moved = state.cued.as_ref() != Some(&ids);
    if !(moved || state.sync && !scrubbing) || !cx.piped(el.node, "cue") {
        return;
    }
    state.sync = false;
    state.cued = Some(ids);
    let spans: Vec<Value> = under
        .into_iter()
        .map(|(lane, span)| {
            json!({
                "lane": doc.lanes[lane].id,
                "kind": doc.kind_on(lane, span),
                "span": span,
                "offset": span.from + (state.playhead - span.start),
            })
        })
        .collect();
    let value = json!({"time": state.playhead, "playing": state.playing, "spans": spans});
    cx.emit(el.node, "cue", Payload::json(&value));
}

/// The lanes: the ruler, each lane's spans, and the playhead; dragging a
/// span moves it, its edges trim it, and the ruler and empty lanes move
/// the playhead.
fn canvas(
    ui: &mut Ui,
    el: &El<'_>,
    cx: &mut Cx<'_>,
    state: &mut LanesState,
    doc: &mut Lanes,
    id: egui::Id,
) -> Response {
    let count = doc.lanes.len();
    // As tall as its lanes, or as the element's height when that is taller.
    let tall = (RULER + count as f32 * LANE).max(super::fitted(ui, el));
    let (_, rect) = ui.allocate_space(vec2(ui.available_width(), tall));
    let response = ui.interact(rect, id, Sense::click_and_drag());
    let name = label(el, NAME);
    response.widget_info(move || egui::WidgetInfo::labeled(egui::Role::Canvas, true, name.clone()));
    super::focus_on_press(ui, &response);
    let lanes = Rect::from_min_max(pos2(rect.left() + HEADER, rect.top()), rect.max);
    let geometry = navigate(ui, state, doc, &response, lanes);
    if let Some(pos) = response
        .interact_pointer_pos()
        .filter(|_| response.clicked())
    {
        if state.picked.is_some() {
            pick(el, cx, state, doc, None);
        }
        seek(el, cx, state, geometry.time(pos.x));
    }
    if response.drag_started() {
        state.drag = Some(Drag {
            before: doc.clone(),
            span: String::new(),
            mode: Mode::Scrub,
            grab: 0.0,
        });
    }
    spans(ui, el, cx, state, doc, (&geometry, id));
    drag(ui, el, cx, state, doc, &geometry);
    paint(ui, cx, state, doc, rect, &geometry);
    response
}

/// Zoom and scroll from this frame's input over the lanes; where things
/// are.
fn navigate(
    ui: &Ui,
    state: &mut LanesState,
    doc: &Lanes,
    response: &Response,
    lanes: Rect,
) -> Geometry {
    let fit = ((lanes.width() - 16.0) / doc.duration().max(MIN_SPAN) as f32).max(MIN_SCALE);
    let scale = state.scale.unwrap_or(fit);
    if response.contains_pointer() {
        let (zoom, across) = ui.input(|input| (input.zoom_delta(), input.smooth_scroll_delta.x));
        if zoom != 1.0 {
            state.scale = Some((scale * zoom).clamp(MIN_SCALE, MAX_SCALE));
        }
        state.scroll = (state.scroll - f64::from(across / scale)).max(0.0);
    }
    state.shown = state.scale.unwrap_or(fit);
    Geometry {
        lanes,
        scale: state.shown,
        scroll: state.scroll,
    }
}

/// Each span's body and trim handles, as widgets; a drag on one starts
/// moving or trimming that span.
fn spans(
    ui: &Ui,
    el: &El<'_>,
    cx: &mut Cx<'_>,
    state: &mut LanesState,
    doc: &Lanes,
    (geometry, area): (&Geometry, egui::Id),
) {
    let mut started = None;
    let mut clicked = None;
    for (lane, l) in doc.lanes.iter().enumerate() {
        let row = geometry.row(lane);
        let header = Rect::from_min_max(pos2(row.left() - HEADER, row.top()), row.left_bottom());
        let name = l.name.clone();
        ui.interact(header, el.id().with(("lane", &l.id)), Sense::hover())
            .widget_info(move || egui::WidgetInfo::labeled(egui::Role::Label, true, name.clone()));
        for span in &l.spans {
            let body = span_rect(geometry, row, span);
            let edge = |left: bool| {
                let x = if left {
                    body.left()
                } else {
                    body.right() - EDGE
                };
                Rect::from_min_size(pos2(x, body.top()), vec2(EDGE, body.height()))
            };
            let parts = [
                (body, Mode::Move, span.label().to_owned()),
                (edge(true), Mode::In, format!("Start of {}", span.label())),
                (edge(false), Mode::Out, format!("End of {}", span.label())),
            ];
            for (rect, mode, name) in parts {
                let id = el.id().with(("span", &span.id, mode as u8));
                let response = ui.interact(rect, id, Sense::click_and_drag());
                let cursor = match mode {
                    Mode::Move => CursorIcon::Grab,
                    _ => CursorIcon::ResizeHorizontal,
                };
                let response = response.on_hover_cursor(cursor);
                response.widget_info(move || {
                    egui::WidgetInfo::labeled(egui::Role::Button, true, name.clone())
                });
                if response.drag_started() {
                    let origin = ui.input(|input| input.pointer.press_origin());
                    let grab = origin.map_or(0.0, |pos| geometry.time(pos.x) - span.start);
                    started = Some((span.id.clone(), mode, grab));
                }
                if response.clicked() {
                    clicked = Some(span.id.clone());
                }
            }
        }
    }
    // A span pressed gives the lanes keyboard focus.
    if clicked.is_some() || started.is_some() {
        ui.memory_mut(|memory| memory.request_focus(area));
    }
    if let Some(id) = clicked {
        pick(el, cx, state, doc, Some(&id));
    }
    if let Some((id, mode, grab)) = started {
        pick(el, cx, state, doc, Some(&id));
        state.drag = Some(Drag {
            before: doc.clone(),
            span: id,
            mode,
            grab,
        });
    }
}

/// Where `span` is drawn in lane `row`.
fn span_rect(geometry: &Geometry, row: Rect, span: &Span) -> Rect {
    Rect::from_min_max(
        pos2(geometry.x(span.start), row.top() + 4.0),
        pos2(geometry.x(span.end()), row.bottom() - 4.0),
    )
}

/// Carry the drag in progress on with the pointer; end it on release.
fn drag(
    ui: &Ui,
    el: &El<'_>,
    cx: &mut Cx<'_>,
    state: &mut LanesState,
    doc: &mut Lanes,
    geometry: &Geometry,
) {
    let Some(drag) = state.drag.clone() else {
        return;
    };
    let (pointer, down) =
        ui.input(|input| (input.pointer.interact_pos(), input.pointer.primary_down()));
    let pos = pointer.unwrap_or(geometry.lanes.min);
    let time = geometry.time(pos.x);
    let mut targets = doc.edges(&drag.span);
    targets.extend([0.0, state.playhead]);
    let snapping = cx
        .value(el.node, "snap")
        .map_or_else(|| el.bool("snap", true), decode::bool_of);
    let tolerance = match snapping {
        true => f64::from(SNAP_POINTS / geometry.scale),
        false => 0.0,
    };
    let length = doc.span(&drag.span).map_or(0.0, |span| span.duration);
    match drag.mode {
        Mode::Scrub => state.playhead = time.max(0.0),
        Mode::Move => {
            let start = time - drag.grab;
            let snapped = snap(start, &targets, tolerance);
            let start = match snapped == start {
                true => snap(start + length, &targets, tolerance) - length,
                false => snapped,
            };
            doc.move_span(&drag.span, geometry.lane(pos.y, doc.lanes.len()), start);
        }
        Mode::In => doc.trim_in(&drag.span, snap(time, &targets, tolerance)),
        Mode::Out => doc.trim_out(&drag.span, snap(time, &targets, tolerance)),
    }
    if !down {
        state.drag = None;
        match drag.mode {
            Mode::Scrub => seek(el, cx, state, state.playhead),
            _ => finish(el, cx, state, doc, drag.before),
        }
    }
}

/// Paint the lanes.
fn paint(ui: &Ui, cx: &Cx<'_>, state: &LanesState, doc: &Lanes, rect: Rect, geometry: &Geometry) {
    let theme = cx.host.theme().clone();
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, theme.radius, theme.inset);
    let lanes = geometry.lanes;
    let ruler = Rect::from_min_size(lanes.min, vec2(lanes.width(), RULER));
    painter.rect_filled(ruler, 0.0, theme.raised);
    let step = [0.1, 0.5, 1.0, 2.0, 5.0, 10.0, 30.0, 60.0, 300.0]
        .into_iter()
        .find(|step| *step as f32 * geometry.scale >= 64.0)
        .unwrap_or(600.0);
    let first = (geometry.scroll / step).ceil() as u64;
    let font = theme.font(theme.caption_size);
    for tick in (first..)
        .map(|n| n as f64 * step)
        .take_while(|t| geometry.x(*t) <= lanes.right())
    {
        let x = geometry.x(tick);
        painter.line_segment(
            [pos2(x, ruler.top()), pos2(x, lanes.bottom())],
            Stroke::new(1.0, theme.hairline),
        );
        painter.text(
            pos2(x + 3.0, ruler.center().y),
            Align2::LEFT_CENTER,
            tick_label(tick, step),
            font.clone(),
            theme.text_tertiary,
        );
    }
    let header = Rect::from_min_max(rect.min, pos2(lanes.left(), rect.bottom()));
    let lane_painter = ui.painter_at(lanes);
    for (index, lane) in doc.lanes.iter().enumerate() {
        let row = geometry.row(index);
        let name_at = pos2(header.left() + 8.0, row.center().y);
        let body = theme.font(theme.body_size);
        painter.text(name_at, Align2::LEFT_BOTTOM, &lane.name, body, theme.text);
        let tertiary = theme.text_tertiary;
        painter.text(
            name_at,
            Align2::LEFT_TOP,
            &lane.kind,
            font.clone(),
            tertiary,
        );
        painter.line_segment(
            [
                pos2(rect.left(), row.bottom()),
                pos2(rect.right(), row.bottom()),
            ],
            Stroke::new(1.0, theme.hairline),
        );
        for span in &lane.spans {
            let body = span_rect(geometry, row, span);
            let picked = state.picked.as_deref() == Some(span.id.as_str());
            let stroke = match picked {
                true => Stroke::new(2.0, theme.accent),
                false => Stroke::new(1.0, theme.border),
            };
            let fill = theme.series(index).gamma_multiply(0.55);
            lane_painter.rect(body, 4.0, fill, stroke, StrokeKind::Inside);
            let text_at = pos2(body.left() + EDGE + 2.0, body.center().y);
            lane_painter.with_clip_rect(body.intersect(lanes)).text(
                text_at,
                Align2::LEFT_CENTER,
                span.label(),
                font.clone(),
                theme.text,
            );
        }
    }
    let x = geometry.x(state.playhead);
    if lanes.x_range().contains(x) {
        painter.line_segment(
            [pos2(x, lanes.top()), pos2(x, lanes.bottom())],
            Stroke::new(2.0, theme.accent),
        );
    }
}
