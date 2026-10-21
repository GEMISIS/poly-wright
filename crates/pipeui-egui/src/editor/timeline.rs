//! `timeline`: tracks of clips to move, trim, split and reorder, with
//! snapping, a playhead and a play preview.
//!
//! The preview shows the clip under the playhead on the top video or
//! picture track through the host's own `video` surface (or the picture),
//! and the audio track's clip through an `audio` surface below it, seeking
//! each as the playhead enters a clip. It plays clips one after another;
//! it doesn't mix or composite them.
//!
//! Space plays and pauses, S splits the picked clip (or the one under the
//! playhead) at the playhead, Delete removes the picked clip, the arrow
//! keys move the playhead (with Shift, by a second), Home goes back to the
//! start; Cmd/Ctrl+Z undoes, Shift+Cmd/Ctrl+Z redoes, Cmd/Ctrl+S saves.

use std::collections::BTreeMap;

use egui::{
    Align2, CursorIcon, Key, Modifiers, Pos2, Rect, Response, Sense, Stroke, StrokeKind, Ui, pos2,
    vec2,
};
use pipeui_core::doc::Element;
use pipeui_core::payload::{ContentHash, Payload, Signal};
use pipeui_core::wellknown::FILE_REF;
use serde_json::{Map, Value, json};

use super::edits::{Clip, EditList, snap};
use super::view::{self, Nudge};
use super::{
    Arrival, Command, Echoes, History, arrival, button, emit_dirty, history_buttons, inbox, key,
    label, reload_bar,
};
use crate::decode;
use crate::elements::{Cx, El};
use crate::host::{ImageRequest, ImageSource, Surface, placeholder};
use crate::media::{LOADING, contained};

/// The track names' column.
pub const HEADER: f32 = 96.0;
/// The time ruler's height.
pub const RULER: f32 = 22.0;
/// One track's height.
pub const LANE: f32 = 44.0;
/// A clip's trim handle's width.
pub const EDGE: f32 = 6.0;
/// The preview's height.
pub const PREVIEW: f32 = 180.0;
/// The audio preview's height.
pub const AUDIO: f32 = 48.0;
/// How near, in points, a dragged edge snaps.
pub const SNAP_POINTS: f32 = 8.0;
/// The fewest points per second the timeline zooms out to.
pub const MIN_SCALE: f32 = 2.0;
/// The most points per second it zooms in to.
pub const MAX_SCALE: f32 = 2000.0;
/// How many seconds a fitted timeline shows at least.
pub const MIN_SPAN: f64 = 10.0;

/// What the timeline's buttons say.
pub const PLAY: &str = "Play";
/// See [`PLAY`].
pub const PAUSE: &str = "Pause";
/// See [`PLAY`].
pub const SPLIT: &str = "Split";
/// See [`PLAY`].
pub const DELETE: &str = "Delete clip";
/// See [`PLAY`].
pub const SNAP: &str = "Snap";
/// What screen readers call the tracks when the element names nothing.
pub const NAME: &str = "Timeline";
/// What the preview says with nothing under the playhead.
pub const NOTHING: &str = "Nothing at the playhead";

/// What a drag does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Mode {
    /// Move a clip, across tracks too.
    Move,
    /// Trim a clip's beginning.
    In,
    /// Trim a clip's end.
    Out,
    /// Move the playhead.
    Scrub,
}

/// A drag in progress.
#[derive(Debug, Clone)]
struct Drag {
    /// The list before it, for undo.
    before: EditList,
    /// The clip it acts on (none for a scrub).
    clip: String,
    /// What it does.
    mode: Mode,
    /// Where on the clip it was grabbed, in seconds from its start.
    grab: f64,
}

/// One timeline's state.
#[derive(Debug, Default)]
pub(crate) struct TimelineState {
    /// The list being edited.
    list: Option<EditList>,
    /// The value that arrived last.
    loaded: Option<ContentHash>,
    /// Why the value that arrived last isn't an edit list.
    error: Option<String>,
    /// A changed list waiting for Reload.
    incoming: Option<EditList>,
    /// Undo and redo.
    history: History<EditList>,
    /// The lists emitted lately.
    echoes: Echoes<Value>,
    /// The playhead, in seconds.
    playhead: f64,
    /// Whether it plays.
    playing: bool,
    /// Whether clips snap, once toggled.
    snap: Option<bool>,
    /// Points per second, once zoomed.
    scale: Option<f32>,
    /// Points per second last frame.
    shown: f32,
    /// The time at the left edge, in seconds.
    scroll: f64,
    /// The picked clip.
    picked: Option<String>,
    /// A drag in progress.
    drag: Option<Drag>,
    /// Whether the canvas takes keyboard focus back next frame.
    refocus: bool,
    /// Whether there are unsaved edits.
    dirty: bool,
    /// The `dirty` last emitted.
    sent_dirty: Option<bool>,
    /// The clip each preview (picture, sound) is cued to.
    cues: [Option<String>; 2],
    /// Whether the previews should seek again (the playhead jumped, or
    /// playing started or stopped).
    sync: bool,
}

/// Something the user asked for this frame.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Act {
    Command(Command),
    Play,
    Split,
    Delete,
    Snap,
    Zoom(Nudge),
    Step(f64),
    Home,
    Deselect,
}

/// Where things are on the tracks.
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

    /// The track at `y`, of `count`.
    fn lane(&self, y: f32, count: usize) -> usize {
        (((y - self.lanes.top() - RULER) / LANE).max(0.0) as usize).min(count - 1)
    }

    /// Track `lane`'s row.
    fn row(&self, lane: usize) -> Rect {
        let top = self.lanes.top() + RULER + lane as f32 * LANE;
        Rect::from_min_max(
            pos2(self.lanes.left(), top),
            pos2(self.lanes.right(), top + LANE),
        )
    }
}

/// Draw a timeline.
pub(crate) fn timeline(ui: &mut Ui, el: &El<'_>, cx: &mut Cx<'_>) {
    let mut state = cx.state(el.key).timeline.take().unwrap_or_default();
    show(ui, el, cx, &mut state);
    cx.state(el.key).timeline = Some(state);
}

/// Draw it with `state`.
fn show(ui: &mut Ui, el: &El<'_>, cx: &mut Cx<'_>, state: &mut TimelineState) {
    let mut list = match load(el, cx, state) {
        Ok(list) => list,
        Err(note) => {
            let (id, rect) = ui.allocate_space(vec2(ui.available_width(), PREVIEW));
            placeholder(ui, &cx.host.theme().clone(), id, rect, &note);
            return;
        }
    };
    state.snap.get_or_insert(el.bool("snap", true));
    for value in inbox(cx, el, "add") {
        let before = list.clone();
        if let Some(id) = list.add(&value) {
            state.picked = Some(id);
            finish(el, cx, state, &list, before);
        }
    }
    for value in inbox(cx, el, "seek") {
        if let Some(time) = value.as_f64() {
            state.playhead = time.max(0.0);
            state.sync = true;
        }
    }
    let area = el.id().with("tracks");
    let focused = super::focus(ui, area, &mut state.refocus);
    let mut acts = toolbar(ui, cx, state, &list);
    if let Some(incoming) = state.incoming.clone().filter(|_| reload_bar(ui, cx)) {
        replace(state);
        list = incoming;
    }
    // A press on the toolbar took focus from the tracks; they get it back
    // next frame.
    if !acts.is_empty() {
        state.refocus = true;
        ui.ctx().request_repaint();
    }
    acts.extend(keys(ui, focused));
    for act in acts {
        apply(el, cx, state, &mut list, act);
    }
    if el.bool("preview", true) {
        preview(ui, el, cx, state, &list);
    }
    tracks(ui, el, cx, state, &mut list, area);
    advance(ui, el, cx, state, &list);
    emit_dirty(cx, el, state.dirty, &mut state.sent_dirty);
    state.list = Some(list);
}

/// The list to edit: the one held, the one that arrived, or a blank one;
/// or why there is none.
fn load(el: &El<'_>, cx: &Cx<'_>, state: &mut TimelineState) -> Result<EditList, String> {
    if let Some(payload) = cx.value(el.node, "value") {
        let hash = payload.hash();
        if state.loaded != Some(hash) {
            state.loaded = Some(hash);
            state.error = None;
            let read = payload
                .as_json()
                .map_err(|error| error.to_string())
                .and_then(|value| EditList::read(&value));
            match read {
                Ok(list) => arrived(state, list),
                Err(why) => state.error = Some(why),
            }
        }
    }
    match (state.list.take(), &state.error) {
        (Some(list), _) => Ok(list),
        (None, Some(why)) => Err(why.clone()),
        (None, None) => Ok(EditList::blank()),
    }
}

/// A list arrived: load it, offer it, or know it as the editor's own.
fn arrived(state: &mut TimelineState, list: EditList) {
    let own = state.echoes.knows(&list.json()) || state.list.as_ref() == Some(&list);
    match arrival(true, own, state.dirty) {
        Arrival::Keep => {}
        Arrival::Load => {
            replace(state);
            state.list = Some(list);
        }
        Arrival::Offer => state.incoming = Some(list),
    }
}

/// A different list is edited from now on: forget the history and the
/// picked clip.
fn replace(state: &mut TimelineState) {
    state.history.clear();
    state.incoming = None;
    state.picked = None;
    state.dirty = false;
    state.sync = true;
}

/// `seconds` as `m:ss.d`.
pub fn clock(seconds: f64) -> String {
    let tenths = (seconds.max(0.0) * 10.0).round() as u64;
    format!("{}:{:02}.{}", tenths / 600, tenths / 10 % 60, tenths % 10)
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

/// The clip a split cuts: the picked one, else the first under the
/// playhead.
fn split_target(state: &TimelineState, list: &EditList) -> Option<String> {
    state.picked.clone().or_else(|| {
        list.clips()
            .find(|clip| clip.covers(state.playhead))
            .map(|clip| clip.id.clone())
    })
}

/// The transport, editing, history and zoom buttons; what was pressed.
fn toolbar(ui: &mut Ui, cx: &Cx<'_>, state: &TimelineState, list: &EditList) -> Vec<Act> {
    let mut acts = Vec::new();
    ui.horizontal_wrapped(|ui| {
        let play = if state.playing { PAUSE } else { PLAY };
        let picked = state.picked.is_some();
        let target = split_target(state, list).is_some();
        let buttons = [
            (play, "Space", state.playing, true, Act::Play),
            (SPLIT, "S", false, target, Act::Split),
            (DELETE, "Delete", false, picked, Act::Delete),
            (SNAP, "", state.snap.unwrap_or(true), true, Act::Snap),
        ];
        for (name, hint, on, enabled, act) in buttons {
            if button(ui, cx, name, hint, on, enabled) {
                acts.push(act);
            }
        }
        let time = format!("{} / {}", clock(state.playhead), clock(list.duration()));
        ui.label(egui::RichText::new(time).font(cx.host.theme().mono()));
    });
    ui.horizontal_wrapped(|ui| {
        let (undo, redo) = (state.history.can_undo(), state.history.can_redo());
        acts.extend(history_buttons(ui, cx, undo, redo, state.dirty).map(Act::Command));
        acts.extend(view::buttons(ui, cx).map(Act::Zoom));
    });
    acts
}

/// The keys pressed while the tracks have focus.
fn keys(ui: &Ui, focused: bool) -> Vec<Act> {
    let none = Modifiers::NONE;
    let mut acts: Vec<Act> = super::shortcut(ui, focused)
        .map(Act::Command)
        .into_iter()
        .collect();
    acts.extend(view::keys(ui, focused).map(Act::Zoom));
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

/// Do what the user asked.
fn apply(el: &El<'_>, cx: &mut Cx<'_>, state: &mut TimelineState, list: &mut EditList, act: Act) {
    let before = list.clone();
    match act {
        Act::Command(Command::Undo) => {
            if state.history.undo(list) {
                changed(el, cx, state, list);
            }
        }
        Act::Command(Command::Redo) => {
            if state.history.redo(list) {
                changed(el, cx, state, list);
            }
        }
        Act::Command(Command::Save) => {
            state.dirty = false;
            let value = list.json();
            cx.emit(el.node, "save", Payload::json(&value));
            state.echoes.sent(value);
        }
        Act::Play => {
            state.playing = !state.playing;
            if state.playing && state.playhead >= list.duration() {
                state.playhead = 0.0;
            }
            state.sync = true;
            if !state.playing {
                time(el, cx, state);
            }
        }
        Act::Split => {
            if let Some(id) = split_target(state, list) {
                state.picked = list.split(&id, state.playhead).or(Some(id));
                finish(el, cx, state, list, before);
            }
        }
        Act::Delete => {
            if let Some(id) = state.picked.clone() {
                list.remove(&id);
                pick(el, cx, state, list, None);
                finish(el, cx, state, list, before);
            }
        }
        Act::Snap => state.snap = Some(!state.snap.unwrap_or(true)),
        Act::Zoom(Nudge::In) => state.scale = Some((state.shown * view::STEP).min(MAX_SCALE)),
        Act::Zoom(Nudge::Out) => state.scale = Some((state.shown / view::STEP).max(MIN_SCALE)),
        Act::Zoom(Nudge::Fit) => {
            state.scale = None;
            state.scroll = 0.0;
        }
        Act::Step(by) => seek(el, cx, state, state.playhead + by),
        Act::Home => seek(el, cx, state, 0.0),
        Act::Deselect => pick(el, cx, state, list, None),
    }
}

/// Move the playhead to `to` and say so.
fn seek(el: &El<'_>, cx: &mut Cx<'_>, state: &mut TimelineState, to: f64) {
    state.playhead = to.max(0.0);
    state.sync = true;
    time(el, cx, state);
}

/// Emit the playhead.
fn time(el: &El<'_>, cx: &mut Cx<'_>, state: &TimelineState) {
    cx.emit(el.node, "time", Payload::json(&json!(state.playhead)));
}

/// The list changed: it has unsaved edits, and `change` says so.
fn changed(el: &El<'_>, cx: &mut Cx<'_>, state: &mut TimelineState, list: &EditList) {
    state.dirty = true;
    state.picked = state.picked.take().filter(|id| list.find(id).is_some());
    let value = list.json();
    cx.emit(el.node, "change", Payload::json(&value));
    state.echoes.sent(value);
}

/// An edit ended: when it changed the list, remember the list before it.
fn finish(
    el: &El<'_>,
    cx: &mut Cx<'_>,
    state: &mut TimelineState,
    list: &EditList,
    before: EditList,
) {
    if *list != before {
        state.history.record(before);
        changed(el, cx, state, list);
    }
}

/// Pick clip `id` (or none) and emit it with its track.
fn pick(
    el: &El<'_>,
    cx: &mut Cx<'_>,
    state: &mut TimelineState,
    list: &EditList,
    id: Option<&str>,
) {
    state.picked = id.map(str::to_owned);
    let value = id
        .and_then(|id| list.find(id))
        .map_or(Value::Null, |(track, clip)| {
            let track = &list.tracks[track];
            json!({"track": track.id, "clip": track.clips[clip]})
        });
    cx.emit(el.node, "select", Payload::json(&value));
}

/// Move the playhead on while playing; stop at the end.
fn advance(ui: &Ui, el: &El<'_>, cx: &mut Cx<'_>, state: &mut TimelineState, list: &EditList) {
    if !state.playing {
        return;
    }
    state.playhead += f64::from(ui.input(|input| input.stable_dt));
    let end = list.duration();
    if state.playhead >= end {
        state.playhead = end;
        state.playing = false;
        state.sync = true;
        time(el, cx, state);
    } else {
        ui.ctx().request_repaint();
    }
}

/// The first clip under `time` on any track whose kind is one of `kinds`,
/// with its kind.
fn under<'a>(list: &'a EditList, time: f64, kinds: &[&str]) -> Option<(&'a Clip, &'static str)> {
    list.tracks.iter().enumerate().find_map(|(track, t)| {
        t.clips
            .iter()
            .find(|clip| clip.covers(time))
            .map(|clip| (clip, list.kind(track, clip)))
            .filter(|(_, kind)| kinds.contains(kind))
    })
}

/// The preview: the picture or video under the playhead, and the sound
/// under it below.
fn preview(ui: &mut Ui, el: &El<'_>, cx: &mut Cx<'_>, state: &mut TimelineState, list: &EditList) {
    let width = ui.available_width();
    let (_, rect) = ui.allocate_space(vec2(width, PREVIEW));
    let visual = under(list, state.playhead, &["video", "image", "any"]);
    lane(ui, el, cx, state, (0, visual, rect));
    match under(list, state.playhead, &["audio"]) {
        Some(sound) => {
            let (_, strip) = ui.allocate_space(vec2(width, AUDIO));
            lane(ui, el, cx, state, (1, Some(sound), strip));
        }
        None => state.cues[1] = None,
    }
    state.sync = false;
}

/// One preview lane: which (0 for pictures, 1 for sound), its clip and
/// where it goes.
type Lane<'a> = (usize, Option<(&'a Clip, &'static str)>, Rect);

/// Show preview lane `index`'s clip in `rect`.
fn lane(
    ui: &mut Ui,
    el: &El<'_>,
    cx: &mut Cx<'_>,
    state: &mut TimelineState,
    (index, clip, rect): Lane<'_>,
) {
    let theme = cx.host.theme().clone();
    let id = el.id().with(("preview", index));
    let Some((clip, kind)) = clip else {
        state.cues[index] = None;
        placeholder(ui, &theme, id, rect, NOTHING);
        return;
    };
    match kind {
        "video" | "audio" => surface(ui, el, cx, state, (index, clip, kind, rect)),
        "image" => {
            state.cues[index] = Some(clip.id.clone());
            let request = ImageRequest {
                node: el.node,
                source: ImageSource::Path(&clip.src),
                pixels: false,
            };
            match cx.host.image(ui.ctx(), &request).ready() {
                Some((texture, size)) => {
                    ui.painter().rect_filled(rect, theme.radius, theme.inset);
                    let at = contained(size.x / size.y.max(1.0), rect);
                    let full = Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0));
                    ui.painter().image(texture, at, full, egui::Color32::WHITE);
                }
                None => {
                    placeholder(ui, &theme, id, rect, LOADING);
                }
            }
        }
        _ => {
            state.cues[index] = Some(clip.id.clone());
            placeholder(ui, &theme, id, rect, clip.label());
        }
    }
}

/// A video or audio clip in the host's own surface, cued to the playhead.
fn surface(
    ui: &mut Ui,
    el: &El<'_>,
    cx: &mut Cx<'_>,
    state: &mut TimelineState,
    (index, clip, kind, rect): (usize, &Clip, &'static str, Rect),
) {
    let cued = state.cues[index].as_deref() == Some(clip.id.as_str());
    let mut inbox = Vec::new();
    if !cued || state.sync {
        let at = clip.from + (state.playhead - clip.start);
        inbox.push(("seek".to_owned(), Signal::Event(Payload::json(&json!(at)))));
        let verb = if state.playing { "play" } else { "pause" };
        inbox.push((verb.to_owned(), Signal::Event(Payload::json(&Value::Null))));
    }
    state.cues[index] = Some(clip.id.clone());
    let element = Element {
        kind: kind.to_owned(),
        id: None,
        children: Vec::new(),
        ports: None,
        props: Map::from_iter([("src".to_owned(), Value::String(clip.src.clone()))]),
    };
    let file = Payload::json_as(decode::mime(FILE_REF), &json!({"path": clip.src}));
    let values = BTreeMap::from([("src".to_owned(), Signal::Value(file))]);
    let key = format!("{}/preview/{index}", el.key);
    cx.host.surface(
        ui,
        Surface {
            key: &key,
            node: None,
            kind,
            rect,
            element: &element,
            values: &values,
            inbox,
        },
    );
}

/// The tracks: the ruler, each track's clips, and the playhead; dragging a
/// clip moves it, its edges trim it, and the ruler and empty lanes move
/// the playhead.
fn tracks(
    ui: &mut Ui,
    el: &El<'_>,
    cx: &mut Cx<'_>,
    state: &mut TimelineState,
    list: &mut EditList,
    id: egui::Id,
) {
    let count = list.tracks.len();
    // As tall as its tracks, or as the rest of the editing area when that is
    // taller.
    let preview = match el.bool("preview", true) {
        true => PREVIEW,
        false => 0.0,
    };
    let tall = (RULER + count as f32 * LANE).max(super::height(el) - preview);
    let (_, rect) = ui.allocate_space(vec2(ui.available_width(), tall));
    let response = ui.interact(rect, id, Sense::click_and_drag());
    let name = label(el, NAME);
    response.widget_info(move || egui::WidgetInfo::labeled(egui::Role::Canvas, true, name.clone()));
    super::focus_on_press(ui, &response);
    let lanes = Rect::from_min_max(pos2(rect.left() + HEADER, rect.top()), rect.max);
    let geometry = navigate(ui, state, list, &response, lanes);
    if let Some(pos) = response
        .interact_pointer_pos()
        .filter(|_| response.clicked())
    {
        if state.picked.is_some() {
            pick(el, cx, state, list, None);
        }
        seek(el, cx, state, geometry.time(pos.x));
    }
    if response.drag_started() {
        state.drag = Some(Drag {
            before: list.clone(),
            clip: String::new(),
            mode: Mode::Scrub,
            grab: 0.0,
        });
    }
    clips(ui, el, cx, state, list, (&geometry, id));
    drag(ui, el, cx, state, list, &geometry);
    paint(ui, cx, state, list, rect, &geometry);
}

/// Zoom and scroll from this frame's input over the tracks; where things
/// are.
fn navigate(
    ui: &Ui,
    state: &mut TimelineState,
    list: &EditList,
    response: &Response,
    lanes: Rect,
) -> Geometry {
    let fit = ((lanes.width() - 16.0) / list.duration().max(MIN_SPAN) as f32).max(MIN_SCALE);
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

/// Each clip's body and trim handles, as widgets; a drag on one starts
/// moving or trimming that clip.
fn clips(
    ui: &Ui,
    el: &El<'_>,
    cx: &mut Cx<'_>,
    state: &mut TimelineState,
    list: &EditList,
    (geometry, area): (&Geometry, egui::Id),
) {
    let mut started = None;
    let mut clicked = None;
    for (track, t) in list.tracks.iter().enumerate() {
        let row = geometry.row(track);
        let header = Rect::from_min_max(pos2(row.left() - HEADER, row.top()), row.left_bottom());
        let name = t.name.clone();
        ui.interact(header, el.id().with(("track", &t.id)), Sense::hover())
            .widget_info(move || egui::WidgetInfo::labeled(egui::Role::Label, true, name.clone()));
        for clip in &t.clips {
            let body = clip_rect(geometry, row, clip);
            let edge = |left: bool| {
                let x = if left {
                    body.left()
                } else {
                    body.right() - EDGE
                };
                Rect::from_min_size(pos2(x, body.top()), vec2(EDGE, body.height()))
            };
            let parts = [
                (body, Mode::Move, format!("Clip {}", clip.label())),
                (edge(true), Mode::In, format!("Start of {}", clip.label())),
                (edge(false), Mode::Out, format!("End of {}", clip.label())),
            ];
            for (rect, mode, name) in parts {
                let id = el.id().with(("clip", &clip.id, mode as u8));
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
                    let grab = origin.map_or(0.0, |pos| geometry.time(pos.x) - clip.start);
                    started = Some((clip.id.clone(), mode, grab));
                }
                if response.clicked() {
                    clicked = Some(clip.id.clone());
                }
            }
        }
    }
    // A clip pressed gives the tracks keyboard focus.
    if clicked.is_some() || started.is_some() {
        ui.memory_mut(|memory| memory.request_focus(area));
    }
    if let Some(id) = clicked {
        pick(el, cx, state, list, Some(&id));
    }
    if let Some((id, mode, grab)) = started {
        pick(el, cx, state, list, Some(&id));
        state.drag = Some(Drag {
            before: list.clone(),
            clip: id,
            mode,
            grab,
        });
    }
}

/// Where `clip` is drawn in track `row`.
fn clip_rect(geometry: &Geometry, row: Rect, clip: &Clip) -> Rect {
    Rect::from_min_max(
        pos2(geometry.x(clip.start), row.top() + 4.0),
        pos2(geometry.x(clip.end()), row.bottom() - 4.0),
    )
}

/// Carry the drag in progress on with the pointer; end it on release.
fn drag(
    ui: &Ui,
    el: &El<'_>,
    cx: &mut Cx<'_>,
    state: &mut TimelineState,
    list: &mut EditList,
    geometry: &Geometry,
) {
    let Some(drag) = state.drag.clone() else {
        return;
    };
    let (pointer, down) =
        ui.input(|input| (input.pointer.interact_pos(), input.pointer.primary_down()));
    {
        let pos = pointer.unwrap_or(geometry.lanes.min);
        let time = geometry.time(pos.x);
        let mut targets = list.edges(&drag.clip);
        targets.extend([0.0, state.playhead]);
        let tolerance = match state.snap.unwrap_or(true) {
            true => f64::from(SNAP_POINTS / geometry.scale),
            false => 0.0,
        };
        let length = list.clip(&drag.clip).map_or(0.0, Clip::length);
        match drag.mode {
            Mode::Scrub => {
                state.playhead = time.max(0.0);
                state.sync = true;
            }
            Mode::Move => {
                let start = time - drag.grab;
                let snapped = snap(start, &targets, tolerance);
                let start = match snapped == start {
                    true => snap(start + length, &targets, tolerance) - length,
                    false => snapped,
                };
                list.move_clip(&drag.clip, geometry.lane(pos.y, list.tracks.len()), start);
            }
            Mode::In => list.trim_in(&drag.clip, snap(time, &targets, tolerance)),
            Mode::Out => list.trim_out(&drag.clip, snap(time, &targets, tolerance)),
        }
    }
    if !down {
        state.drag = None;
        match drag.mode {
            Mode::Scrub => time(el, cx, state),
            _ => finish(el, cx, state, list, drag.before),
        }
    }
}

/// Paint the tracks.
fn paint(
    ui: &Ui,
    cx: &Cx<'_>,
    state: &TimelineState,
    list: &EditList,
    rect: Rect,
    geometry: &Geometry,
) {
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
    for (index, track) in list.tracks.iter().enumerate() {
        let row = geometry.row(index);
        let name_at = pos2(header.left() + 8.0, row.center().y);
        painter.text(
            name_at,
            Align2::LEFT_BOTTOM,
            &track.name,
            theme.font(theme.body_size),
            theme.text,
        );
        painter.text(
            name_at,
            Align2::LEFT_TOP,
            &track.kind,
            font.clone(),
            theme.text_tertiary,
        );
        painter.line_segment(
            [
                pos2(rect.left(), row.bottom()),
                pos2(rect.right(), row.bottom()),
            ],
            Stroke::new(1.0, theme.hairline),
        );
        for clip in &track.clips {
            let body = clip_rect(geometry, row, clip);
            let picked = state.picked.as_deref() == Some(clip.id.as_str());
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
                clip.label(),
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
