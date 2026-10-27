//! `animation`: a sprite animation's states (idle, walk, ...), each an
//! ordered run of equal frames played at a speed, edited in one element: a
//! list of the states, a looping preview of the one shown, a strip of its
//! frames, and the frame shown painted on an embedded raster
//! ([`raster::embedded`]), so every raster tool, op and key works on it.
//!
//! One history covers pixel and structure edits: a finished gesture, a
//! button or one batch of ops is one undo step. Its document arrives on
//! `value` ([`super::anim_doc`]); each edit emits the bundle on `change`,
//! and a save on `save`: the states and a sheet PNG (base64), encoded off
//! the UI thread. While the canvas has focus, Cmd/Ctrl+Z undoes,
//! Shift+Cmd/Ctrl+Z redoes, Cmd/Ctrl+S saves and Space plays the preview.

use std::sync::mpsc::{self, Receiver};

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use egui::{
    Align2, Color32, Key, Rect, Response, Sense, Stroke, StrokeKind, TextureId, TextureOptions, Ui,
    vec2,
};
use pipeui_core::payload::{ContentHash, Payload};
use serde_json::{Value, json};

use super::anim_doc::{Animation, Blank, Clip, Pick, Pictures, Plan, Shared, speed};
use super::raster::{self, BLANK, FPS, Held, RasterState, uv};
use super::sheet::{MAX_SIDE, Sheet};
use super::{
    Arrival, Command, Docket, Echoes, FOOTER, LEAST_HEIGHT, arrival, button, commands, fired,
    op_batches, reload_bar, size,
};
use crate::controls::{FieldSpec, NumberSpec};
use crate::decode::prop_strings;
use crate::elements::{Cx, El};
use crate::host::{ImageRequest, ImageSource, Picture, placeholder};
use crate::live_view::snapshot::encode;
use crate::live_view::upload::Owned;
use crate::media::{LOADING, contained};

/// At least this wide, the states and preview sit beside the canvas.
pub const WIDE: f32 = 640.0;
/// The width of the column beside the canvas.
pub const SIDE: f32 = 228.0;
/// The canvas and the frame strip's height when the element names none.
pub const HEIGHT: f32 = 520.0;
/// A state's row in the list, in points.
pub const ROW: f32 = 34.0;
/// The preview's least side, in points.
pub const LEAST_PREVIEW: f32 = 96.0;
/// What the preview leaves under it: its Play and speed rows.
pub const CONTROLS: f32 = 72.0;
/// A frame's thumbnail in the strip, in points.
pub const THUMB: f32 = 48.0;
/// The key pose's side, in points.
pub const KEY_SIDE: f32 = 56.0;
/// What a new document's one state is called when the element names none.
pub const IDLE: &str = "idle";

/// What the heading over the states says.
pub const STATES: &str = "States";
/// What the buttons say.
pub const ADD_STATE: &str = "Add";
/// See [`ADD_STATE`].
pub const RENAME: &str = "Rename";
/// See [`ADD_STATE`].
pub const REMOVE_STATE: &str = "Remove";
/// See [`ADD_STATE`].
pub const DONE: &str = "Done";
/// See [`ADD_STATE`].
pub const CANCEL: &str = "Cancel";
/// See [`ADD_STATE`].
pub const PLAY: &str = "Play";
/// See [`ADD_STATE`].
pub const PAUSE: &str = "Pause";
/// See [`ADD_STATE`].
pub const ADD_FRAME: &str = "Add frame";
/// See [`ADD_STATE`].
pub const DUPLICATE: &str = "Duplicate";
/// See [`ADD_STATE`].
pub const REMOVE_FRAME: &str = "Remove frame";
/// See [`ADD_STATE`].
pub const EARLIER: &str = "Move earlier";
/// See [`ADD_STATE`].
pub const LATER: &str = "Move later";
/// What the rename field is called.
pub const NAME_FIELD: &str = "State name";
/// What a refused name says.
pub const REFUSED: &str = "Pick a new name: letters, digits, - and _.";
/// What the speed field is called.
pub const SPEED: &str = "Speed";
/// What the preview is called.
pub const PREVIEW: &str = "Preview";
/// What the key pose is called.
pub const KEY_POSE: &str = "Key pose";

/// A bundle being encoded for a port.
#[derive(Debug)]
struct Encoding {
    /// `change` or `save`.
    port: &'static str,
    /// The bundle but its sheet.
    meta: Value,
    /// The sheet PNG as base64, when done.
    done: Receiver<String>,
}

/// The value and pictures a document was last built from.
#[derive(Debug, Clone, PartialEq)]
struct Loaded {
    hash: ContentHash,
    pictures: Pictures,
}

/// A state being renamed.
#[derive(Debug, Clone, PartialEq)]
struct Rename {
    /// The name so far.
    draft: String,
    /// Whether the field takes focus next frame.
    focus: bool,
    /// Whether the last name tried was refused.
    refused: bool,
}

/// One animation's state.
#[derive(Debug, Default)]
pub(crate) struct AnimationState {
    /// The document being edited.
    doc: Option<Animation>,
    /// The value last read, by hash, and what it said.
    plan: Option<(ContentHash, Result<Plan, String>)>,
    /// What the document was last built from.
    loaded: Option<Loaded>,
    /// A changed document waiting for Reload.
    incoming: Option<Animation>,
    /// History, unsaved edits and focus.
    docket: Docket<Animation>,
    /// The documents emitted lately.
    echoes: Echoes<Animation>,
    /// The state and frame shown.
    pick: Pick,
    /// The canvas the frame is painted on.
    raster: RasterState,
    /// The shown state's frames while a gesture is in progress.
    working: Option<Sheet>,
    /// A rename in progress.
    renaming: Option<Rename>,
    /// The speed being edited, until the field lets go.
    fps_draft: Option<f64>,
    /// When the preview's frame started, while it plays.
    playing: Option<f64>,
    /// The preview's frame while it plays.
    shown: usize,
    /// Each state's frames as a texture.
    textures: Vec<Owned>,
    /// Whether the textures need making again.
    stale: bool,
    /// Bundles being encoded.
    encoding: Vec<Encoding>,
    /// The `state` value last emitted.
    sent: Option<Value>,
    /// How tall the frame strip was last drawn.
    strip_height: f32,
    /// Whether the document is the props' blank, no value loaded yet.
    blank: bool,
}

impl AnimationState {
    /// Whether it has edits not saved.
    pub(crate) fn dirty(&self) -> bool {
        self.docket.dirty
    }

    /// Say its dirty, undo and shown state again when next drawn.
    pub(crate) fn resend(&mut self) {
        self.docket.resend();
        self.sent = None;
    }
}

/// Draw an animation.
pub(crate) fn animation(ui: &mut Ui, el: &El<'_>, cx: &mut Cx<'_>) {
    let mut state = cx.state(el.key).animation.take().unwrap_or_default();
    show(ui, el, cx, &mut state);
    cx.state(el.key).animation = Some(state);
}

/// Draw it with `state`.
fn show(ui: &mut Ui, el: &El<'_>, cx: &mut Cx<'_>, state: &mut AnimationState) {
    let mut doc = match load(ui, el, cx, state) {
        Ok(doc) => doc,
        Err(note) => {
            let (id, rect) = ui.allocate_space(vec2(ui.available_width(), LEAST_HEIGHT));
            placeholder(ui, &cx.host.theme().clone(), id, rect, &note);
            return;
        }
    };
    if let Some(incoming) = state.incoming.clone().filter(|_| reload_bar(ui, cx)) {
        replace(state);
        doc = incoming;
    }
    doc.clamp(&mut state.pick);
    let focused = ui.memory(|memory| memory.has_focus(el.id().with("canvas")));
    for command in commands(ui, cx, el, focused) {
        run(state, &mut doc, command);
    }
    for batch in op_batches(cx, el) {
        edit(el, cx, state, &mut doc, &batch);
    }
    if fired(cx, el, "play") > 0 {
        toggle(ui, state);
    }
    let mut ops = Vec::new();
    let held = layout(ui, el, cx, state, &doc, &mut ops);
    if held.play {
        toggle(ui, state);
    }
    commit(state, &mut doc, held);
    if !ops.is_empty() {
        edit(el, cx, state, &mut doc, &ops);
        state.raster.refocus();
        ui.ctx().request_repaint();
    }
    advance(ui, state, &doc);
    let shown = json!({"state": doc.clips[state.pick.clip].name, "frame": state.pick.frame});
    if state.sent.as_ref() != Some(&shown) {
        cx.emit(el.node, "state", Payload::json(&shown));
        state.sent = Some(shown);
    }
    state.docket.emit(cx, el);
    poll(ui, el, cx, state);
    state.doc = Some(doc);
}

/// What a new document has: the element's `frame_size`, `fps` and
/// `states`.
fn blank(el: &El<'_>) -> Blank {
    let names = prop_strings(el.element, "states");
    Blank {
        size: size(el, "frame_size", BLANK, MAX_SIDE),
        fps: el.element.prop("fps").and_then(speed).unwrap_or(FPS as u32),
        names: match names.is_empty() {
            true => vec![IDLE.to_owned()],
            false => names,
        },
    }
}

/// The document to edit: the one held, the one that arrived once its
/// pictures are decoded, or a blank one; or why there is none yet.
fn load(
    ui: &Ui,
    el: &El<'_>,
    cx: &mut Cx<'_>,
    state: &mut AnimationState,
) -> Result<Animation, String> {
    let blank = blank(el);
    if let Some(payload) = cx.value(el.node, "value").cloned() {
        let hash = payload.hash();
        if state.plan.as_ref().map(|(seen, _)| *seen) != Some(hash) {
            let read = payload
                .as_json()
                .map_err(|error| error.to_string())
                .and_then(|value| Plan::read(&value, &blank));
            state.plan = Some((hash, read));
        }
    }
    let mut waiting = false;
    if let Some((hash, Ok(plan))) = state.plan.clone() {
        let mut pictures = Pictures::new();
        for path in plan.paths() {
            let request = ImageRequest {
                node: el.node,
                source: ImageSource::Path(&path),
                pixels: true,
            };
            match cx.host.image(ui.ctx(), &request) {
                Picture::Pixels(image) => pictures.insert(path, Some(Shared(image))),
                Picture::Missing | Picture::Failed(_) => pictures.insert(path, None),
                _ => {
                    waiting = true;
                    None
                }
            };
        }
        let loaded = Loaded { hash, pictures };
        if !waiting && state.loaded.as_ref() != Some(&loaded) {
            arrived(state, plan.build(&loaded.pictures));
            state.loaded = Some(loaded);
        }
    }
    let why = match &state.plan {
        Some((_, Err(why))) => Some(why.clone()),
        _ => None,
    };
    // Nothing unsaved is lost: a document that doesn't read says why, and
    // the props' blank gives way while the value's pictures load.
    if !state.docket.dirty && (why.is_some() || (waiting && state.blank)) {
        state.doc = None;
        state.loaded = None;
    }
    match (state.doc.take(), why, waiting) {
        (Some(doc), _, _) => Ok(doc),
        (None, Some(why), _) => Err(why),
        (None, None, true) => Err(LOADING.to_owned()),
        (None, None, false) => {
            state.blank = true;
            Ok(Plan::blank(&blank).build(&Pictures::new()))
        }
    }
}

/// A document arrived: load it, offer it, or know it as the element's
/// own.
fn arrived(state: &mut AnimationState, doc: Animation) {
    let own = state.echoes.knows(&doc) || state.doc.as_ref() == Some(&doc);
    match arrival(true, own, state.docket.dirty) {
        Arrival::Keep => {}
        Arrival::Load => {
            replace(state);
            state.doc = Some(doc);
        }
        Arrival::Offer => state.incoming = Some(doc),
    }
}

/// A different document is edited from now on: forget the history.
fn replace(state: &mut AnimationState) {
    state.blank = false;
    state.docket.reset();
    state.incoming = None;
    state.working = None;
    state.stale = true;
}

/// Undo, redo or save.
fn run(state: &mut AnimationState, doc: &mut Animation, command: Command) {
    match command {
        Command::Save => {
            state.docket.dirty = false;
            send(state, doc, "save");
        }
        _ => {
            if state.docket.step(doc, command == Command::Undo) {
                state.working = None;
                doc.clamp(&mut state.pick);
                changed(state, doc);
            }
        }
    }
}

/// Apply one batch of ops, structure and pixel ones, as one undo step.
fn edit(
    el: &El<'_>,
    cx: &mut Cx<'_>,
    state: &mut AnimationState,
    doc: &mut Animation,
    batch: &[Value],
) {
    let before = doc.clone();
    state.working = None;
    for op in batch {
        if !doc.apply(&mut state.pick, op) {
            let sheet = &mut doc.clips[state.pick.clip].sheet;
            let ops = (state.pick.frame, std::slice::from_ref(op));
            state.pick.frame = raster::paint_ops(el, cx, &mut state.raster, sheet, ops);
            doc.clamp(&mut state.pick);
        }
    }
    finish(state, doc, before);
}

/// Take what the canvas painted: while a gesture goes on, hold it; once it
/// ends, a change is one undo step.
fn commit(state: &mut AnimationState, doc: &mut Animation, held: Held) {
    state.pick.frame = held.frame;
    let clip = state.pick.clip;
    if state.raster.dragging() {
        state.working = Some(held.sheet);
        return;
    }
    state.working = None;
    if held.sheet != doc.clips[clip].sheet {
        let before = doc.clone();
        doc.clips[clip].sheet = held.sheet;
        finish(state, doc, before);
    }
}

/// An edit ended: when it changed the document, remember the one before
/// it and emit the new one.
fn finish(state: &mut AnimationState, doc: &Animation, before: Animation) {
    if state.docket.finish(doc, before) {
        changed(state, doc);
    }
}

/// The document changed through an edit, undo or redo.
fn changed(state: &mut AnimationState, doc: &Animation) {
    state.stale = true;
    send(state, doc, "change");
}

/// Encode the bundle's sheet as PNG and base64 on its own thread, for
/// `port`.
fn send(state: &mut AnimationState, doc: &Animation, port: &'static str) {
    let (size, rgba) = doc.compose();
    let (done, answer) = mpsc::channel();
    std::thread::spawn(move || done.send(STANDARD.encode(encode(size, &rgba).unwrap_or_default())));
    state.encoding.push(Encoding {
        port,
        meta: doc.meta(),
        done: answer,
    });
    state.echoes.sent(doc.clone());
}

/// Emit every bundle that finished encoding; while any was in flight, draw
/// again soon to look for the rest.
fn poll(ui: &Ui, el: &El<'_>, cx: &mut Cx<'_>, state: &mut AnimationState) {
    if state.encoding.is_empty() {
        return;
    }
    ui.ctx().request_repaint_after_secs(0.01);
    let (done, waiting) = finished(std::mem::take(&mut state.encoding));
    for (encoding, sheet) in done {
        let mut bundle = encoding.meta;
        bundle["sheet"] = json!(sheet);
        cx.emit(el.node, encoding.port, Payload::json(&bundle));
    }
    state.encoding = waiting;
}

/// The encodings that are done, each with its sheet, and those still
/// going.
fn finished(encodings: Vec<Encoding>) -> (Vec<(Encoding, String)>, Vec<Encoding>) {
    let mut done = Vec::new();
    let mut waiting = Vec::new();
    for encoding in encodings {
        match encoding.done.try_recv() {
            Ok(sheet) => done.push((encoding, sheet)),
            Err(_) => waiting.push(encoding),
        }
    }
    (done, waiting)
}

/// Start or stop the preview, from the frame shown.
fn toggle(ui: &Ui, state: &mut AnimationState) {
    state.shown = state.pick.frame;
    state.playing = match state.playing {
        Some(_) => None,
        None => Some(ui.input(|input| input.time)),
    };
}

/// Step the preview on while it plays; a state that doesn't loop stops on
/// its last frame.
fn advance(ui: &Ui, state: &mut AnimationState, doc: &Animation) {
    let Some(started) = state.playing else {
        return;
    };
    let clip = &doc.clips[state.pick.clip];
    let (fps, count) = (f64::from(clip.fps), clip.sheet.frames.len());
    let steps = ((ui.input(|input| input.time) - started) * fps) as usize;
    let next = state.shown + steps;
    if clip.looped || next < count {
        state.shown = next % count;
        state.playing = Some(started + steps as f64 / fps);
        ui.ctx().request_repaint_after_secs((1.0 / fps) as f32);
    } else {
        state.shown = count - 1;
        state.playing = None;
    }
}

/// The frame the preview shows: the one playing, else the one edited.
fn previewed(state: &AnimationState, clip: &Clip) -> usize {
    match state.playing {
        Some(_) => state.shown.min(clip.sheet.frames.len() - 1),
        None => state.pick.frame,
    }
}

/// Each state's frames as a texture, made again when they changed.
fn textures(ui: &Ui, el: &El<'_>, state: &mut AnimationState, doc: &Animation) -> Vec<TextureId> {
    if state.stale || state.textures.len() != doc.clips.len() {
        let made = doc.clips.iter().enumerate().map(|(at, clip)| {
            let name = format!("pipeui-animation-{}-{at}", el.key);
            let strip = clip.sheet.strip();
            Owned(crate::texture::load(
                ui.ctx(),
                name,
                strip,
                TextureOptions::NEAREST,
            ))
        });
        state.textures = made.collect();
        state.stale = false;
    }
    state
        .textures
        .iter()
        .map(|texture| texture.0.id())
        .collect()
}

/// The parts, side by side when there is room, else stacked: the states
/// and preview, then the canvas and the frame strip. The ops the user's
/// presses asked for go to `ops`; what the canvas painted comes back.
fn layout(
    ui: &mut Ui,
    el: &El<'_>,
    cx: &mut Cx<'_>,
    state: &mut AnimationState,
    doc: &Animation,
    ops: &mut Vec<Value>,
) -> Held {
    let gap = cx.host.theme().group_gap;
    let textures = textures(ui, el, state, doc);
    // Where the page ends, found out here: inside a row, a column's room
    // is not the page's.
    let top = ui.cursor().top();
    let bottom = crate::page::room_below(ui, top).map(|room| top + room);
    if ui.available_width() < WIDE {
        ui.vertical(|ui| side(ui, el, cx, state, (doc, &textures, None), ops));
        ui.add_space(gap);
        return main(ui, el, cx, state, (doc, &textures, bottom), ops);
    }
    ui.horizontal_top(|ui| {
        ui.vertical(|ui| {
            ui.set_width(SIDE);
            side(ui, el, cx, state, (doc, &textures, bottom), ops);
        });
        ui.add_space(gap);
        ui.vertical(|ui| main(ui, el, cx, state, (doc, &textures, bottom), ops))
            .inner
    })
    .inner
}

/// A small heading over a part.
fn heading(ui: &mut Ui, cx: &Cx<'_>, text: &str) {
    let theme = cx.host.theme();
    let text = egui::RichText::new(text)
        .size(theme.caption_size)
        .color(theme.text_secondary)
        .strong();
    ui.label(text);
}

/// The states and their buttons, then the preview, as big as fits above
/// `bottom` when it is known.
fn side(
    ui: &mut Ui,
    el: &El<'_>,
    cx: &mut Cx<'_>,
    state: &mut AnimationState,
    (doc, textures, bottom): (&Animation, &[TextureId], Option<f32>),
    ops: &mut Vec<Value>,
) {
    let theme = cx.host.theme().clone();
    heading(ui, cx, STATES);
    ui.spacing_mut().item_spacing.y = theme.label_gap;
    for (at, clip) in doc.clips.iter().enumerate() {
        if row(ui, cx, clip, at == state.pick.clip).clicked() {
            ops.push(json!({"op": "state_select", "state": at}));
        }
    }
    ui.add_space(theme.label_gap);
    match state.renaming.take() {
        Some(draft) => rename(ui, (el, cx), state, (doc, draft), ops),
        None => {
            ui.horizontal_wrapped(|ui| {
                if button(ui, cx, ADD_STATE, "Add a state", false, true) {
                    ops.push(json!({"op": "state_add"}));
                }
                if button(ui, cx, RENAME, "Rename the state", false, true) {
                    state.renaming = Some(Rename {
                        draft: doc.clips[state.pick.clip].name.clone(),
                        focus: true,
                        refused: false,
                    });
                }
                if button(
                    ui,
                    cx,
                    REMOVE_STATE,
                    "Remove the state",
                    false,
                    doc.clips.len() > 1,
                ) {
                    ops.push(json!({"op": "state_remove"}));
                }
            });
        }
    }
    ui.add_space(theme.section_gap);
    heading(ui, cx, PREVIEW);
    // The key pose sits beside the preview, which takes what is left.
    let key = key_path(state);
    let beside = key.as_ref().map_or(0.0, |_| KEY_SIDE + theme.gap);
    let across = ui.available_width() - beside;
    let top = ui.cursor().top();
    let free = bottom.map_or(SIDE, |bottom| bottom - top - CONTROLS);
    let most = across.min(free).max(LEAST_PREVIEW);
    ui.horizontal_top(|ui| {
        picture(ui, cx, state, (doc, textures, most));
        key_pose(ui, el, cx, key);
    });
    controls(ui, cx, state, doc, ops);
}

/// The key pose the document names.
fn key_path(state: &AnimationState) -> Option<String> {
    match &state.plan {
        Some((_, Ok(plan))) => plan.key.clone(),
        _ => None,
    }
}

/// A state's row: its name, frames and speed; lit while shown.
fn row(ui: &mut Ui, cx: &Cx<'_>, clip: &Clip, selected: bool) -> Response {
    let theme = cx.host.theme().clone();
    let size = vec2(ui.available_width(), ROW);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    let painter = ui.painter();
    let fill = match (selected, response.hovered()) {
        (true, _) => theme.accent.gamma_multiply(0.18),
        (false, true) => theme.raised_hover,
        (false, false) => theme.raised,
    };
    let stroke = match selected {
        true => Stroke::new(1.0, theme.accent),
        false => Stroke::new(1.0, theme.hairline),
    };
    painter.rect(rect, theme.radius, fill, stroke, StrokeKind::Inside);
    let inset = vec2(10.0, 0.0);
    let body = theme.font(theme.body_size);
    painter.text(
        rect.left_center() + inset,
        Align2::LEFT_CENTER,
        &clip.name,
        body,
        theme.text,
    );
    let count = clip.sheet.frames.len();
    let unit = match count {
        1 => "frame",
        _ => "frames",
    };
    let detail = format!("{count} {unit}, {} fps", clip.fps);
    let caption = theme.font(theme.caption_size);
    let color = theme.text_secondary;
    painter.text(
        rect.right_center() - inset,
        Align2::RIGHT_CENTER,
        detail,
        caption,
        color,
    );
    let name = clip.name.clone();
    response.widget_info(move || {
        egui::WidgetInfo::selected(egui::Role::Button, true, selected, name.clone())
    });
    response
}

/// The field renaming the shown state, and its buttons. Enter or Done
/// keeps a usable name; Escape or Cancel drops it.
fn rename(
    ui: &mut Ui,
    (el, cx): (&El<'_>, &Cx<'_>),
    state: &mut AnimationState,
    (doc, mut draft): (&Animation, Rename),
    ops: &mut Vec<Value>,
) {
    let theme = cx.host.theme().clone();
    let spec = FieldSpec {
        id: el.id().with("rename"),
        label: NAME_FIELD,
        placeholder: "",
        multiline: false,
        secret: false,
        max_length: Some(40),
    };
    let response = cx.host.controls().text_field(ui, &spec, &mut draft.draft);
    if std::mem::take(&mut draft.focus) {
        response.request_focus();
    }
    let left = response.lost_focus();
    let entered = left && ui.input(|input| input.key_pressed(Key::Enter));
    let escaped = left && ui.input(|input| input.key_pressed(Key::Escape));
    if draft.refused {
        let note = egui::RichText::new(REFUSED)
            .size(theme.caption_size)
            .color(theme.warn);
        ui.label(note);
    }
    let (done, cancel) = ui
        .horizontal_wrapped(|ui| {
            let done = button(ui, cx, DONE, "Enter", true, true);
            (done, button(ui, cx, CANCEL, "Escape", false, true))
        })
        .inner;
    if cancel || escaped {
        state.raster.refocus();
        return;
    }
    if done || entered {
        match doc.usable(&draft.draft, state.pick.clip) {
            Some(name) => {
                ops.push(json!({"op": "state_rename", "name": name}));
                return;
            }
            None => draft.refused = true,
        }
    }
    state.renaming = Some(draft);
}

/// The shown state playing, or its frame shown, at most `most` points
/// square.
fn picture(
    ui: &mut Ui,
    cx: &Cx<'_>,
    state: &AnimationState,
    (doc, textures, most): (&Animation, &[TextureId], f32),
) {
    let theme = cx.host.theme().clone();
    let clip = &doc.clips[state.pick.clip];
    let frame = previewed(state, clip);
    let side = SIDE.min(most);
    let (rect, response) = ui.allocate_exact_size(vec2(side, side), Sense::hover());
    let painter = ui.painter();
    painter.rect_filled(rect, theme.radius, theme.inset);
    let shape = clip.sheet.width as f32 / clip.sheet.height as f32;
    let at = contained(shape, rect.shrink(12.0));
    painter.rect_filled(at, 0.0, theme.raised);
    let texture = textures[state.pick.clip];
    painter.image(texture, at, uv(&clip.sheet, frame), Color32::WHITE);
    let name = format!("{PREVIEW}: {}", clip.name);
    response.widget_info(move || egui::WidgetInfo::labeled(egui::Role::Image, true, name.clone()));
}

/// Under the preview: the frame it shows, Play or Pause, and the speed.
fn controls(
    ui: &mut Ui,
    cx: &Cx<'_>,
    state: &mut AnimationState,
    doc: &Animation,
    ops: &mut Vec<Value>,
) {
    let theme = cx.host.theme().clone();
    let clip = &doc.clips[state.pick.clip];
    let frame = previewed(state, clip);
    let count = clip.sheet.frames.len();
    ui.horizontal(|ui| {
        let playing = state.playing.is_some();
        let label = if playing { PAUSE } else { PLAY };
        if button(ui, cx, label, "Space", playing, true) {
            toggle(ui, state);
        }
        let place = format!("Frame {} of {count}", frame + 1);
        ui.label(egui::RichText::new(place).color(theme.text_secondary));
    });
    let spec = NumberSpec {
        label: SPEED,
        min: Some(1.0),
        max: Some(f64::from(super::anim_doc::MAX_FPS)),
        step: Some(1.0),
        slider: false,
        integer: true,
        unit: Some("fps"),
    };
    let mut fps = state.fps_draft.unwrap_or(f64::from(clip.fps));
    let response = cx.host.controls().number(ui, &spec, &mut fps);
    if response.changed() {
        state.fps_draft = Some(fps);
    }
    let busy = response.dragged() || response.has_focus();
    if let Some(fps) = state.fps_draft.filter(|_| !busy) {
        state.fps_draft = None;
        ops.push(json!({"op": "fps", "fps": fps}));
    }
}

/// The key pose at `key`, small and captioned, once it is decoded.
fn key_pose(ui: &mut Ui, el: &El<'_>, cx: &mut Cx<'_>, key: Option<String>) {
    let Some(path) = key else {
        return;
    };
    let request = ImageRequest {
        node: el.node,
        source: ImageSource::Path(&path),
        pixels: false,
    };
    let Some((texture, texture_size)) = cx.host.image(ui.ctx(), &request).ready() else {
        return;
    };
    let theme = cx.host.theme().clone();
    let caption = theme.caption_size + theme.label_gap * 2.0;
    let size = vec2(KEY_SIDE, KEY_SIDE + caption);
    let (whole, response) = ui.allocate_exact_size(size, Sense::hover());
    let rect = Rect::from_min_size(whole.min, vec2(KEY_SIDE, KEY_SIDE));
    let painter = ui.painter();
    painter.rect_filled(rect, theme.radius, theme.inset);
    let shape = texture_size.x / texture_size.y.max(1.0);
    let at = contained(shape, rect.shrink(4.0));
    let uv = Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0));
    painter.image(texture, at, uv, Color32::WHITE);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Image, true, KEY_POSE));
    // Painted, not a label: the picture already says what it is.
    let font = theme.font(theme.caption_size);
    let under = whole.center_bottom();
    let color = theme.text_secondary;
    painter.text(under, Align2::CENTER_BOTTOM, KEY_POSE, font, color);
}

/// The canvas painting the frame shown, then the frame strip.
fn main(
    ui: &mut Ui,
    el: &El<'_>,
    cx: &mut Cx<'_>,
    state: &mut AnimationState,
    (doc, textures, bottom): (&Animation, &[TextureId], Option<f32>),
    ops: &mut Vec<Value>,
) -> Held {
    let clip = &doc.clips[state.pick.clip];
    let sheet = state.working.take().unwrap_or_else(|| clip.sheet.clone());
    let wanted = el.f64("height").map_or(HEIGHT, |height| height as f32);
    let top = ui.cursor().top();
    let room = bottom.map_or(wanted, |bottom| wanted.min(bottom - top - FOOTER));
    let height = (room - state.strip_height).max(LEAST_HEIGHT);
    let canvas = (sheet, state.pick.frame, height);
    let held = raster::embedded(ui, el, cx, &mut state.raster, canvas);
    let under = ui.cursor().top();
    strip(ui, cx, (clip, textures[state.pick.clip]), held.frame, ops);
    let measured = ui.cursor().top() - under;
    if (measured - state.strip_height).abs() > 0.5 {
        state.strip_height = measured;
        ui.ctx().request_repaint();
    }
    held
}

/// The shown state's frames as thumbnails (a click shows one), and the
/// buttons that add, copy, remove and move the frame shown.
fn strip(
    ui: &mut Ui,
    cx: &Cx<'_>,
    (clip, texture): (&Clip, TextureId),
    frame: usize,
    ops: &mut Vec<Value>,
) {
    let theme = cx.host.theme().clone();
    let count = clip.sheet.frames.len();
    let shape = clip.sheet.width as f32 / clip.sheet.height as f32;
    ui.add_space(theme.label_gap);
    ui.horizontal_wrapped(|ui| {
        for at in 0..count {
            let (rect, response) = ui.allocate_exact_size(vec2(THUMB, THUMB), Sense::click());
            let painter = ui.painter();
            let fill = match response.hovered() {
                true => theme.raised_hover,
                false => theme.inset,
            };
            painter.rect_filled(rect, 4.0, fill);
            let inside = contained(shape, rect.shrink(5.0));
            painter.image(texture, inside, uv(&clip.sheet, at), Color32::WHITE);
            let stroke = match at == frame {
                true => Stroke::new(2.0, theme.accent),
                false => Stroke::new(1.0, theme.hairline),
            };
            painter.rect_stroke(rect, 4.0, stroke, StrokeKind::Inside);
            let number = theme.font(theme.caption_size * 0.85);
            let corner = rect.right_bottom() - vec2(4.0, 2.0);
            let ink = theme.text_tertiary;
            painter.text(corner, Align2::RIGHT_BOTTOM, at + 1, number, ink);
            let name = format!("Frame {}", at + 1);
            response.widget_info(move || {
                egui::WidgetInfo::selected(egui::Role::Button, true, at == frame, name.clone())
            });
            if response.clicked() {
                ops.push(json!({"op": "frame_select", "frame": at}));
            }
        }
    });
    ui.add_space(theme.label_gap);
    ui.horizontal_wrapped(|ui| {
        for (label, hint, enabled, op) in [
            (
                ADD_FRAME,
                "A blank frame after this one",
                true,
                json!({"op": "frame_add"}),
            ),
            (
                DUPLICATE,
                "A copy after this one",
                true,
                json!({"op": "frame_duplicate"}),
            ),
            (REMOVE_FRAME, "", count > 1, json!({"op": "frame_remove"})),
            (
                EARLIER,
                "",
                frame > 0,
                json!({"op": "frame_move", "to": frame.saturating_sub(1)}),
            ),
            (
                LATER,
                "",
                frame + 1 < count,
                json!({"op": "frame_move", "to": frame + 1}),
            ),
        ] {
            if button(ui, cx, label, hint, false, enabled) {
                ops.push(op);
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_encoding_waits_until_its_sheet_arrives() {
        let (send, done) = mpsc::channel();
        let encoding = Encoding {
            port: "save",
            meta: json!({}),
            done,
        };
        let (finished_now, waiting) = finished(vec![encoding]);
        assert!(finished_now.is_empty());
        send.send("sheet".to_owned()).unwrap();
        let (finished_now, waiting) = finished(waiting);
        assert_eq!(finished_now[0].1, "sheet");
        assert!(waiting.is_empty());
    }
}
