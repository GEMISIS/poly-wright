//! `raster`: a grid of pixels to edit, optionally a strip of animation
//! frames.
//!
//! The picture comes from the host already decoded ([`Picture::Pixels`]),
//! and every PNG it emits is encoded on a thread of its own, so the UI
//! thread never decodes or encodes. Its gestures do what the tool it was
//! given does ([`Brush`]) and its `ops` port takes edits
//! ([`super::raster_ops`]); the tools, colors and buttons are other
//! elements piped to it. While focused, Cmd/Ctrl+Z undoes,
//! Shift+Cmd/Ctrl+Z redoes, Cmd/Ctrl+S saves, `[` and `]` step through
//! frames, Space plays them, Escape drops the selection and Delete clears
//! it.

use std::sync::Arc;
use std::sync::mpsc::{self, Receiver};

use egui::{
    Color32, ColorImage, Key, Modifiers, PointerButton, Pos2, Rect, Response, Sense, Stroke,
    StrokeKind, TextureId, TextureOptions, Ui, pos2, vec2,
};
use pipeui_core::payload::Payload;
use serde_json::{Value, json};

use super::raster_ops::{self, Brush, Cursor, Tool, brush};
use super::sheet::{MAX_SIDE, Sheet, hex, parse_hex};
use super::view::{self, Nudge, View};
use super::{
    Arrival, Command, Docket, Echoes, Watched, arrival, commands, fired, height, key, label,
    op_batches, pointer, reload_bar, size, status_line,
};
use crate::decode;
use crate::elements::{Cx, El};
use crate::host::{ImageRequest, Picture, placeholder};
use crate::live_view::snapshot::encode;
use crate::live_view::upload::Owned;
use crate::media::{LOADING, file_path, source};

/// A blank picture's size when the element names none.
pub const BLANK: [usize; 2] = [32, 32];
/// The play preview's speed when the element names none.
pub const FPS: f64 = 8.0;
/// What screen readers call the canvas when the element names nothing.
pub const NAME: &str = "Pixels";
/// The least on-screen size of a pixel at which the grid shows.
pub const GRID_FROM: f32 = 6.0;
/// A frame's thumbnail in the strip, in points.
pub const THUMB: f32 = 40.0;

/// A drag in progress.
#[derive(Debug, Clone)]
struct Drag {
    /// The picture before it, for undo.
    before: Sheet,
    /// Where it started.
    anchor: [usize; 2],
    /// Where it is now.
    last: [usize; 2],
}

/// A PNG being encoded for a port.
#[derive(Debug)]
struct Encoding {
    /// `change` or `save`.
    port: &'static str,
    /// The PNG, when done.
    done: Receiver<Vec<u8>>,
    /// The pixels encoded, to know them when they come back.
    pixels: Vec<Color32>,
}

/// One raster's state.
#[derive(Debug, Default)]
pub(crate) struct RasterState {
    /// The picture being edited.
    sheet: Option<Sheet>,
    /// The picture that arrived last, as decoded.
    loaded: Option<Arc<ColorImage>>,
    /// The file the `src` port named last.
    source: Option<String>,
    /// Whether a changed picture waits for Reload.
    offered: bool,
    /// History, unsaved edits and focus.
    doc: Docket<Sheet>,
    /// The pictures emitted lately.
    echoes: Echoes<Vec<Color32>>,
    /// The tool in hand, once given.
    brush: Option<Brush>,
    /// The `tool` port.
    tool_port: Watched,
    /// The color in hand, once given or picked.
    color: Option<Color32>,
    /// The `color` port.
    color_port: Watched,
    /// The frame shown and the selection.
    cursor: Cursor,
    /// When playing started, while it plays.
    playing: Option<f64>,
    /// The view, once zoomed or panned.
    view: Option<View>,
    /// A zoom asked for under the canvas, for the next frame.
    nudge: Option<Nudge>,
    /// A drag in progress.
    drag: Option<Drag>,
    /// The picture's texture.
    texture: Option<Owned>,
    /// Whether the texture needs drawing again.
    stale: bool,
    /// PNGs being encoded.
    encoding: Vec<Encoding>,
    /// Whether another element holds its picture and history
    /// ([`embedded`]).
    embedded: bool,
}

impl RasterState {
    /// Whether it has edits not saved.
    pub(crate) fn dirty(&self) -> bool {
        self.doc.dirty
    }

    /// Say its dirty and undo state again when next drawn.
    pub(crate) fn resend(&mut self) {
        self.doc.resend();
    }

    /// Hand its canvas keyboard focus next frame (a press elsewhere in the
    /// element took it).
    pub(crate) fn refocus(&mut self) {
        self.doc.refocus = true;
    }

    /// Whether a gesture is in progress on its canvas.
    pub(crate) fn dragging(&self) -> bool {
        self.drag.is_some()
    }
}

/// What an embedded raster hands back after drawing.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Held {
    /// The frames, with this frame's gesture applied.
    pub sheet: Sheet,
    /// The frame shown.
    pub frame: usize,
    /// Whether Space asked to play.
    pub play: bool,
}

/// Something asked for with a key this frame.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Act {
    Play,
    Step(isize),
    Deselect,
    Clear,
}

/// Draw a raster.
pub(crate) fn raster(ui: &mut Ui, el: &El<'_>, cx: &mut Cx<'_>) {
    let mut state = cx.state(el.key).raster.take().unwrap_or_default();
    show(ui, el, cx, &mut state);
    cx.state(el.key).raster = Some(state);
}

/// Draw it with `state`.
fn show(ui: &mut Ui, el: &El<'_>, cx: &mut Cx<'_>, state: &mut RasterState) {
    let frames = el.f64("frames").map_or(1, |frames| frames as usize);
    let mut sheet = match load(ui, el, cx, state, frames) {
        Ok(sheet) => sheet,
        Err(note) => {
            let (id, rect) = ui.allocate_space(vec2(ui.available_width(), height(el)));
            placeholder(ui, &cx.host.theme().clone(), id, rect, &note);
            return;
        }
    };
    let canvas_id = el.id().with("canvas");
    let focused = super::focus(ui, canvas_id, &mut state.doc.refocus);
    take_tool(el, cx, state);
    let offer = state.loaded.clone().filter(|_| state.offered);
    if let Some(image) = offer.filter(|_| reload_bar(ui, cx)) {
        sheet = replace(state, &image, frames);
    }
    for command in commands(ui, cx, el, focused) {
        run(state, &mut sheet, command);
    }
    for batch in op_batches(cx, el) {
        let before = sheet.clone();
        let frame = state.cursor.frame;
        state.cursor.frame = paint_ops(el, cx, state, &mut sheet, (frame, &batch));
        finish(state, &sheet, before);
    }
    if fired(cx, el, "play") > 0 {
        toggle_play(ui, state);
    }
    let strip = el.bool("strip", false) && sheet.frames.len() > 1;
    let height = super::fitted(ui, el);
    if surface(
        ui,
        el,
        cx,
        state,
        &mut sheet,
        (canvas_id, focused, height, strip),
    ) {
        toggle_play(ui, state);
    }
    advance(ui, el, state, &sheet);
    state.doc.emit(cx, el);
    poll(ui, el, cx, state);
    state.sheet = Some(sheet);
}

/// Draw a raster another element embeds (`animation`), on `sheet` showing
/// `frame`, its canvas `height` points tall. It draws, paints and answers
/// keys as a raster does, but the element holds the picture and its
/// history: it runs no undo, redo or save, emits no change, save, dirty
/// or undo state, and encodes nothing. What it hands back is the sheet
/// with this frame's gesture applied and the frame shown.
pub(crate) fn embedded(
    ui: &mut Ui,
    el: &El<'_>,
    cx: &mut Cx<'_>,
    state: &mut RasterState,
    (mut sheet, frame, height): (Sheet, usize, f32),
) -> Held {
    state.embedded = true;
    state.stale |= state.sheet.as_ref() != Some(&sheet);
    state.cursor.frame = frame.min(sheet.frames.len() - 1);
    let canvas_id = el.id().with("canvas");
    let focused = super::focus(ui, canvas_id, &mut state.doc.refocus);
    take_tool(el, cx, state);
    let play = surface(
        ui,
        el,
        cx,
        state,
        &mut sheet,
        (canvas_id, focused, height, false),
    );
    state.sheet = Some(sheet.clone());
    Held {
        sheet,
        frame: state.cursor.frame,
        play,
    }
}

/// Apply the pixel ops `ops` to `sheet` with `frame` shown (each on the
/// frame it names, else that one), with the tool and color in hand; the
/// frame shown after them.
pub(crate) fn paint_ops(
    el: &El<'_>,
    cx: &mut Cx<'_>,
    state: &mut RasterState,
    sheet: &mut Sheet,
    (frame, ops): (usize, &[Value]),
) -> usize {
    take_tool(el, cx, state);
    state.cursor.frame = frame;
    let ink = ink(state);
    for op in ops {
        raster_ops::apply(sheet, &mut state.cursor, op, ink);
    }
    if std::mem::take(&mut state.cursor.selected) {
        emit_selection(el, cx, state);
    }
    state.stale = true;
    state.cursor.frame
}

/// The canvas, the keys pressed on it, the strip under it when `strip`
/// and the status line; whether Space asked to play.
fn surface(
    ui: &mut Ui,
    el: &El<'_>,
    cx: &mut Cx<'_>,
    state: &mut RasterState,
    sheet: &mut Sheet,
    (canvas_id, focused, height, strip): (egui::Id, bool, f32, bool),
) -> bool {
    let mut play = false;
    for act in keys(ui, focused) {
        play |= apply(el, cx, state, sheet, act);
    }
    let nudge = state.nudge.take().or(view::keys(ui, focused));
    let (response, view) = canvas(ui, el, cx, state, sheet, (canvas_id, nudge, height));
    if strip {
        self::strip(ui, el, cx, state, sheet);
    }
    state.nudge = status(ui, cx, state, sheet, &response, &view);
    if state.nudge.is_some() {
        ui.ctx().request_repaint();
    }
    state.cursor.frame = state.cursor.frame.min(sheet.frames.len() - 1);
    play
}

/// Take the tool and color from their ports when they change, or from the
/// props at first.
fn take_tool(el: &El<'_>, cx: &Cx<'_>, state: &mut RasterState) {
    if let Some(value) = state.tool_port.changed(cx, el, "tool") {
        state.brush = Some(brush(&value));
    }
    let given = state.color_port.changed(cx, el, "color");
    if let Some(color) = given.as_ref().and_then(Value::as_str).and_then(parse_hex) {
        state.color = Some(color);
        if state.brush.is_some_and(|brush| brush.tool == Tool::Eraser) {
            state.brush = Some(Brush::default());
        }
    }
    if state.brush.is_none() {
        state.brush = Some(
            el.str("tool")
                .map_or_else(Brush::default, |tool| brush(&json!(tool))),
        );
    }
    if state.color.is_none() {
        state.color = Some(
            el.str("color")
                .and_then(parse_hex)
                .unwrap_or(Color32::BLACK),
        );
    }
}

/// The tool in hand.
fn tool(state: &RasterState) -> Brush {
    state.brush.unwrap_or_default()
}

/// The color the tool in hand paints.
fn ink(state: &RasterState) -> Color32 {
    let brush = tool(state);
    brush.color.or(state.color).unwrap_or(Color32::BLACK)
}

/// The picture to edit: the one held, the one that arrived, or a blank
/// one; or why there is none yet.
fn load(
    ui: &Ui,
    el: &El<'_>,
    cx: &mut Cx<'_>,
    state: &mut RasterState,
    frames: usize,
) -> Result<Sheet, String> {
    let port = cx.value(el.node, "src").cloned();
    let file = file_path(port.as_ref());
    let blank = || Sheet::blank(size(el, "size", BLANK, MAX_SIDE), frames);
    if let Some(path) = &file {
        moved(state, path);
    }
    // A file reference with no path is a picture not made yet.
    let named = file.as_deref().filter(|path| !path.is_empty());
    let none = file.is_some() && named.is_none();
    let found = source(port.as_ref(), named, el.str("src")).filter(|_| !none);
    let Some(source) = found else {
        return Ok(state.sheet.take().unwrap_or_else(blank));
    };
    let request = ImageRequest {
        node: el.node,
        source,
        pixels: true,
    };
    let picture = cx.host.image(ui.ctx(), &request);
    if let Picture::Pixels(image) = &picture {
        arrived(state, image, frames);
    }
    if let Some(sheet) = state.sheet.take() {
        return Ok(sheet);
    }
    match picture {
        Picture::Missing => Ok(blank()),
        Picture::Failed(why) => Err(why),
        _ => Err(LOADING.to_owned()),
    }
}

/// The `src` port now names the file at `path`: another file than the
/// one it named (a picture of another item) is edited afresh, its history
/// and selection forgotten, never the last one's pixels under its name.
/// A picture not made yet (an empty path) that is saved and so gets a
/// file stays as it is.
fn moved(state: &mut RasterState, path: &str) {
    let other = state
        .source
        .as_deref()
        .is_some_and(|was| !was.is_empty() && was != path);
    if other {
        state.sheet = None;
        state.loaded = None;
        state.offered = false;
        state.doc.reset();
        state.cursor = Cursor::default();
        state.stale = true;
    }
    state.source = Some(path.to_owned());
}

/// A decoded picture arrived: load it, offer it, or know it as the
/// raster's own.
fn arrived(state: &mut RasterState, image: &Arc<ColorImage>, frames: usize) {
    let new = !state
        .loaded
        .as_ref()
        .is_some_and(|had| Arc::ptr_eq(had, image));
    let own = new
        && (state.echoes.knows(&image.pixels)
            || state
                .sheet
                .as_ref()
                .is_some_and(|sheet| sheet.strip().pixels == image.pixels));
    state.loaded = Some(image.clone());
    match arrival(new, own, state.doc.dirty) {
        Arrival::Keep => {}
        Arrival::Load => state.sheet = Some(replace(state, image, frames)),
        Arrival::Offer => state.offered = true,
    }
}

/// Edit `image` from now on: what to edit, its history and selection
/// forgotten.
fn replace(state: &mut RasterState, image: &ColorImage, frames: usize) -> Sheet {
    state.doc.reset();
    state.cursor = Cursor::default();
    state.offered = false;
    state.stale = true;
    Sheet::from_strip(image, frames)
}

/// Undo, redo or save.
fn run(state: &mut RasterState, sheet: &mut Sheet, command: Command) {
    match command {
        Command::Save => {
            state.doc.dirty = false;
            send(state, sheet, "save");
        }
        _ => {
            if state.doc.step(sheet, command == Command::Undo) {
                edited(state, sheet);
            }
        }
    }
}

/// The keys pressed while the canvas has focus.
fn keys(ui: &Ui, focused: bool) -> Vec<Act> {
    let none = Modifiers::NONE;
    [
        (Key::Escape, Act::Deselect),
        (Key::Delete, Act::Clear),
        (Key::Backspace, Act::Clear),
        (Key::OpenBracket, Act::Step(-1)),
        (Key::CloseBracket, Act::Step(1)),
        (Key::Space, Act::Play),
    ]
    .into_iter()
    .filter(|(code, _)| key(ui, focused, none, *code))
    .map(|(_, act)| act)
    .collect()
}

/// Do what a key asked; whether it asked to play, which is the caller's.
fn apply(
    el: &El<'_>,
    cx: &mut Cx<'_>,
    state: &mut RasterState,
    sheet: &mut Sheet,
    act: Act,
) -> bool {
    let count = sheet.frames.len() as isize;
    match act {
        Act::Play => return true,
        Act::Step(by) => {
            state.cursor.frame = (state.cursor.frame as isize + by).rem_euclid(count) as usize;
        }
        Act::Deselect => select(el, cx, state, None),
        Act::Clear => {
            if let Some(area) = state.cursor.selection {
                let before = sheet.clone();
                sheet.paint(state.cursor.frame, area, Color32::TRANSPARENT);
                state.stale = true;
                finish(state, sheet, before);
            }
        }
    }
    false
}

/// Start or stop playing the frames.
fn toggle_play(ui: &Ui, state: &mut RasterState) {
    state.playing = match state.playing {
        Some(_) => None,
        None => Some(ui.input(|input| input.time)),
    };
}

/// Step through the frames while playing.
fn advance(ui: &Ui, el: &El<'_>, state: &mut RasterState, sheet: &Sheet) {
    let Some(started) = state.playing else {
        return;
    };
    let fps = el.f64("fps").unwrap_or(FPS);
    let now = ui.input(|input| input.time);
    let steps = ((now - started) * fps) as usize;
    state.cursor.frame = (state.cursor.frame + steps) % sheet.frames.len();
    state.playing = Some(started + steps as f64 / fps);
    ui.ctx().request_repaint_after_secs((1.0 / fps) as f32);
}

/// The picture changed through an edit, undo or redo.
fn edited(state: &mut RasterState, sheet: &Sheet) {
    state.stale = true;
    state.cursor.frame = state.cursor.frame.min(sheet.frames.len() - 1);
    send(state, sheet, "change");
}

/// An edit ended: when it changed the picture, remember the picture before
/// it and emit the new one. An embedded raster's holder does that.
fn finish(state: &mut RasterState, sheet: &Sheet, before: Sheet) {
    if !state.embedded && state.doc.finish(sheet, before) {
        edited(state, sheet);
    }
}

/// Encode the picture as PNG on its own thread, for `port`.
fn send(state: &mut RasterState, sheet: &Sheet, port: &'static str) {
    let size = [sheet.width * sheet.frames.len(), sheet.height];
    let rgba = sheet.rgba();
    let (done, answer) = mpsc::channel();
    std::thread::spawn(move || done.send(encode(size, &rgba).unwrap_or_default()));
    state.encoding.push(Encoding {
        port,
        done: answer,
        pixels: sheet.strip().pixels,
    });
}

/// Emit every PNG that finished encoding; while any was in flight, draw
/// again soon to look for the rest.
fn poll(ui: &Ui, el: &El<'_>, cx: &mut Cx<'_>, state: &mut RasterState) {
    if state.encoding.is_empty() {
        return;
    }
    ui.ctx().request_repaint_after_secs(0.01);
    let (done, waiting) = finished(std::mem::take(&mut state.encoding));
    for (encoding, png) in done {
        let payload = Payload::new(decode::mime("image/png"), png.into());
        cx.emit(el.node, encoding.port, payload);
        state.echoes.sent(encoding.pixels);
    }
    state.encoding = waiting;
}

/// The encodings that are done, each with its PNG, and those still going.
fn finished(encodings: Vec<Encoding>) -> (Vec<(Encoding, Vec<u8>)>, Vec<Encoding>) {
    let mut done = Vec::new();
    let mut waiting = Vec::new();
    for encoding in encodings {
        match encoding.done.try_recv() {
            Ok(png) => done.push((encoding, png)),
            Err(_) => waiting.push(encoding),
        }
    }
    (done, waiting)
}

/// Select `area` (or nothing) and emit it.
fn select(el: &El<'_>, cx: &mut Cx<'_>, state: &mut RasterState, area: Option<[usize; 4]>) {
    state.cursor.selection = area;
    emit_selection(el, cx, state);
}

/// Emit the selection.
fn emit_selection(el: &El<'_>, cx: &mut Cx<'_>, state: &RasterState) {
    let frame = state.cursor.frame;
    let value = state.cursor.selection.map_or(
        Value::Null,
        |[x, y, w, h]| json!({"x": x, "y": y, "width": w, "height": h, "frame": frame}),
    );
    cx.emit(el.node, "selection", Payload::json(&value));
}

/// The canvas: the picture zoomed and panned, with the grid, the onion
/// skin, the selection and the drag in progress; the tool acts on it.
fn canvas(
    ui: &mut Ui,
    el: &El<'_>,
    cx: &mut Cx<'_>,
    state: &mut RasterState,
    sheet: &mut Sheet,
    (id, nudge, height): (egui::Id, Option<Nudge>, f32),
) -> (Response, View) {
    let (_, rect) = ui.allocate_space(view::canvas_size(ui, height));
    let response = ui.interact(rect, id, Sense::click_and_drag());
    let name = label(el, NAME);
    response.widget_info(move || egui::WidgetInfo::labeled(egui::Role::Canvas, true, name.clone()));
    super::focus_on_press(ui, &response);
    let grid = vec2(sheet.width as f32, sheet.height as f32);
    let fit = View::fit(rect, grid);
    state.view = view::navigate(ui, &response, rect, state.view, fit, nudge);
    let view = state.view.unwrap_or(fit);
    gestures(ui, el, cx, state, sheet, &response, &view);
    paint(ui, el, cx, state, sheet, &response, &view);
    (response, view)
}

/// What the tool in hand does with this frame's pointer on the canvas.
fn gestures(
    ui: &Ui,
    el: &El<'_>,
    cx: &mut Cx<'_>,
    state: &mut RasterState,
    sheet: &mut Sheet,
    response: &Response,
    view: &View,
) {
    let (rect, size) = (response.rect, [sheet.width, sheet.height]);
    let clicked = response.clicked();
    let started = response.drag_started_by(PointerButton::Primary);
    let origin = match started {
        true => ui.input(|input| input.pointer.press_origin()),
        false => response.interact_pointer_pos(),
    };
    let at = origin.and_then(|pos| view::cell(view, rect, pos, size));
    if let Some(at) = at.filter(|_| clicked || started) {
        begin(ui, el, cx, state, sheet, at);
    }
    let held = response.dragged_by(PointerButton::Primary) || clicked;
    if let Some(pos) = response.interact_pointer_pos().filter(|_| held) {
        extend(
            ui,
            el,
            cx,
            state,
            sheet,
            view::clamped(view, rect, pos, size),
        );
    }
    if clicked || response.drag_stopped_by(PointerButton::Primary) {
        end(ui, el, cx, state, sheet);
    }
    let pressed = response
        .interact_pointer_pos()
        .filter(|_| response.secondary_clicked());
    if let Some(at) = pressed.and_then(|pos| view::cell(view, rect, pos, size)) {
        let hit = hit(state, at);
        pointer(ui, cx, el, "click", PointerButton::Secondary, hit);
    }
}

/// What a pointer event says was hit: the pixel and the frame.
fn hit(state: &RasterState, [x, y]: [usize; 2]) -> Value {
    json!({"x": x, "y": y, "frame": state.cursor.frame})
}

/// The tool in hand starts at `at`.
fn begin(
    ui: &Ui,
    el: &El<'_>,
    cx: &mut Cx<'_>,
    state: &mut RasterState,
    sheet: &mut Sheet,
    at: [usize; 2],
) {
    pointer(ui, cx, el, "down", PointerButton::Primary, hit(state, at));
    let before = sheet.clone();
    let (frame, brush, ink) = (state.cursor.frame, tool(state), ink(state));
    match brush.tool {
        Tool::Fill => sheet.fill(frame, at, ink, brush.tolerance),
        Tool::Picker => {
            let color = sheet.get(frame, at);
            state.color = Some(color);
            cx.emit(el.node, "color", Payload::json(&json!(hex(color))));
        }
        Tool::Pencil => sheet.set(frame, at, ink),
        Tool::Eraser => sheet.set(frame, at, Color32::TRANSPARENT),
        Tool::Line | Tool::Rect | Tool::None => {}
        Tool::Select => select(el, cx, state, None),
    }
    state.stale = true;
    state.drag = Some(Drag {
        before,
        anchor: at,
        last: at,
    });
}

/// The drag moved to `at`.
fn extend(
    ui: &Ui,
    el: &El<'_>,
    cx: &mut Cx<'_>,
    state: &mut RasterState,
    sheet: &mut Sheet,
    at: [usize; 2],
) {
    let brush = tool(state);
    let color = match brush.tool {
        Tool::Eraser => Color32::TRANSPARENT,
        _ => ink(state),
    };
    let paints = matches!(brush.tool, Tool::Pencil | Tool::Eraser);
    let frame = state.cursor.frame;
    let hit = hit(state, at);
    let Some(drag) = &mut state.drag else {
        return;
    };
    if drag.last == at {
        return;
    }
    if paints {
        sheet.line(frame, drag.last, at, color);
        state.stale = true;
    }
    drag.last = at;
    pointer(ui, cx, el, "drag", PointerButton::Primary, hit);
}

/// The drag ended.
fn end(ui: &Ui, el: &El<'_>, cx: &mut Cx<'_>, state: &mut RasterState, sheet: &mut Sheet) {
    let Some(drag) = state.drag.take() else {
        return;
    };
    let (frame, brush, color) = (state.cursor.frame, tool(state), ink(state));
    match brush.tool {
        Tool::Line => sheet.line(frame, drag.anchor, drag.last, color),
        Tool::Rect if brush.filled => sheet.paint(frame, view::span(drag.anchor, drag.last), color),
        Tool::Rect => {
            for at in Sheet::outline(drag.anchor, drag.last) {
                sheet.set(frame, at, color);
            }
        }
        Tool::Select => select(el, cx, state, Some(view::span(drag.anchor, drag.last))),
        _ => {}
    }
    state.stale = true;
    pointer(
        ui,
        cx,
        el,
        "up",
        PointerButton::Primary,
        hit(state, drag.last),
    );
    finish(state, sheet, drag.before);
}

/// Paint the canvas.
fn paint(
    ui: &Ui,
    el: &El<'_>,
    cx: &Cx<'_>,
    state: &mut RasterState,
    sheet: &Sheet,
    response: &Response,
    view: &View,
) {
    let (theme, rect) = (cx.host.theme().clone(), response.rect);
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, theme.radius, theme.inset);
    let content = view.rect(
        rect,
        Pos2::ZERO,
        pos2(sheet.width as f32, sheet.height as f32),
    );
    let border = Stroke::new(1.0, theme.border);
    painter.rect(content, 0.0, theme.raised, border, StrokeKind::Outside);
    let texture = texture(ui, el, state, sheet);
    let onion = cx
        .value(el.node, "onion")
        .map_or_else(|| el.bool("onion", false), decode::bool_of);
    let frame = state.cursor.frame;
    let layers = [
        (
            frame.checked_sub(1).filter(|_| onion),
            Color32::from_white_alpha(90),
        ),
        (Some(frame), Color32::WHITE),
    ];
    for (frame, tint) in layers {
        if let Some(frame) = frame {
            painter.image(texture, content, uv(sheet, frame), tint);
        }
    }
    let size = [sheet.width, sheet.height];
    if el.bool("grid", true) {
        let line = Stroke::new(1.0, theme.hairline.gamma_multiply(0.6));
        for ends in view::grid_lines(view, rect, size, GRID_FROM) {
            painter.line_segment(ends, line);
        }
    }
    let cell = |[x, y]: [usize; 2]| {
        let min = pos2(x as f32, y as f32);
        view.rect(rect, min, min + vec2(1.0, 1.0))
    };
    let brush = tool(state);
    if let Some(drag) = &state.drag {
        let cells = match brush.tool {
            Tool::Line => view::line(drag.anchor, drag.last),
            Tool::Rect => Sheet::outline(drag.anchor, drag.last),
            _ => Vec::new(),
        };
        for at in cells {
            painter.rect_filled(cell(at), 0.0, ink(state));
        }
    }
    let marquee = match (&state.drag, brush.tool) {
        (Some(drag), Tool::Select) => Some(view::span(drag.anchor, drag.last)),
        _ => state.cursor.selection,
    };
    if let Some([x, y, w, h]) = marquee {
        let area = cell([x, y]).union(cell([x + w - 1, y + h - 1]));
        let stroke = Stroke::new(1.5, theme.accent);
        painter.rect_stroke(area, 0.0, stroke, StrokeKind::Outside);
    }
    if let Some(at) = response
        .hover_pos()
        .and_then(|pos| view::cell(view, rect, pos, size))
    {
        let stroke = Stroke::new(1.0, theme.accent);
        painter.rect_stroke(cell(at), 0.0, stroke, StrokeKind::Inside);
    }
}

/// The picture's texture, uploaded again when it changed.
fn texture(ui: &Ui, el: &El<'_>, state: &mut RasterState, sheet: &Sheet) -> TextureId {
    match &state.texture {
        Some(texture) if !state.stale => texture.0.id(),
        _ => {
            let name = format!("pipeui-raster-{}", el.key);
            let image = sheet.strip();
            let options = TextureOptions::NEAREST;
            let handle = crate::texture::load(ui.ctx(), name, image, options);
            let id = handle.id();
            state.texture = Some(Owned(handle));
            state.stale = false;
            id
        }
    }
}

/// Where frame `frame` is in the strip's texture.
pub(crate) fn uv(sheet: &Sheet, frame: usize) -> Rect {
    let frames = sheet.frames.len() as f32;
    let left = frame as f32 / frames;
    Rect::from_min_max(pos2(left, 0.0), pos2(left + 1.0 / frames, 1.0))
}

/// The frames as thumbnails under the canvas; a click shows that frame.
fn strip(ui: &mut Ui, el: &El<'_>, cx: &Cx<'_>, state: &mut RasterState, sheet: &Sheet) {
    let theme = cx.host.theme().clone();
    let texture = texture(ui, el, state, sheet);
    let shape = sheet.width as f32 / sheet.height.max(1) as f32;
    ui.horizontal_wrapped(|ui| {
        for frame in 0..sheet.frames.len() {
            let (rect, response) = ui.allocate_exact_size(vec2(THUMB, THUMB), Sense::click());
            ui.painter().rect_filled(rect, 3.0, theme.inset);
            let at = crate::media::contained(shape, rect.shrink(3.0));
            let white = Color32::WHITE;
            ui.painter().image(texture, at, uv(sheet, frame), white);
            let stroke = match frame == state.cursor.frame {
                true => Stroke::new(2.0, theme.accent),
                false => Stroke::new(1.0, theme.hairline),
            };
            ui.painter()
                .rect_stroke(rect, 3.0, stroke, StrokeKind::Inside);
            let name = format!("Frame {}", frame + 1);
            response.widget_info(move || {
                egui::WidgetInfo::labeled(egui::Role::Button, true, name.clone())
            });
            if response.clicked() {
                state.cursor.frame = frame;
                state.doc.refocus = true;
            }
        }
    });
}

/// The line under the canvas: the picture's size, the frame, the pixel
/// under the pointer and the selection; the zoom asked for.
fn status(
    ui: &mut Ui,
    cx: &Cx<'_>,
    state: &RasterState,
    sheet: &Sheet,
    response: &Response,
    view: &View,
) -> Option<Nudge> {
    let size = [sheet.width, sheet.height];
    let mut parts = vec![format!("{} x {} px", sheet.width, sheet.height)];
    if sheet.frames.len() > 1 {
        let frame = state.cursor.frame + 1;
        parts.push(format!("frame {frame} of {}", sheet.frames.len()));
    }
    if let Some([x, y]) = response
        .hover_pos()
        .and_then(|pos| view::cell(view, response.rect, pos, size))
    {
        parts.push(format!("x {x}, y {y}"));
    }
    if let Some([_, _, w, h]) = state.cursor.selection {
        parts.push(format!("selection {w} x {h}"));
    }
    status_line(ui, cx, &parts)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_encoding_waits_until_its_png_arrives() {
        let (send, done) = mpsc::channel();
        let encoding = Encoding {
            port: "save",
            done,
            pixels: Vec::new(),
        };
        let (finished_now, waiting) = finished(vec![encoding]);
        assert!(finished_now.is_empty());
        send.send(vec![1]).unwrap();
        let (finished_now, waiting) = finished(waiting);
        assert_eq!(finished_now[0].1, [1]);
        assert!(waiting.is_empty());
    }
}
