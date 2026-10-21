//! `pixel_canvas`: a pixel editor for small pictures, optionally a strip of
//! animation frames.
//!
//! The picture comes from the host already decoded ([`Picture::Pixels`]),
//! and every PNG it emits is encoded on a thread of its own, so the UI
//! thread never decodes or encodes. Tools: pencil (B), eraser (E), fill
//! (G), picker (I), line (L), rectangle (R) and select (M); Cmd/Ctrl+Z
//! undoes, Shift+Cmd/Ctrl+Z redoes, Cmd/Ctrl+S saves; `[` and `]` step
//! through frames, Space plays them, Escape drops the selection and
//! Delete clears it.

use std::sync::Arc;
use std::sync::mpsc::{self, Receiver};

use egui::{
    Align, Color32, ColorImage, CornerRadius, Key, Layout, Modifiers, PointerButton, Pos2, Rect,
    Response, Sense, Stroke, StrokeKind, TextureOptions, Ui, pos2, vec2,
};
use pipeui_core::payload::Payload;
use serde_json::{Value, json};

use super::sheet::{MAX_SIDE, Sheet, hex, parse_hex};
use super::view::{self, Nudge, View};
use super::{
    Arrival, Command, Echoes, History, arrival, button, emit_dirty, height, history_buttons, key,
    label, reload_bar, size,
};
use crate::controls::FieldSpec;
use crate::decode;
use crate::elements::{Cx, El};
use crate::host::{ImageRequest, Picture, placeholder};
use crate::live_view::snapshot::encode;
use crate::live_view::upload::Owned;
use crate::media::{LOADING, file_path, source};

/// A blank canvas's size when the element names none.
pub const BLANK: [usize; 2] = [32, 32];
/// The play preview's speed when the element names none.
pub const FPS: f64 = 8.0;
/// What screen readers call the canvas when the element names nothing.
pub const NAME: &str = "Pixel canvas";
/// A palette swatch's side.
pub const SWATCH: f32 = 18.0;
/// The color field's width.
pub const HEX_WIDTH: f32 = 96.0;
/// The least on-screen size of a pixel at which the grid shows.
pub const GRID_FROM: f32 = 6.0;

/// What the frame buttons say.
pub const PREVIOUS: &str = "Previous frame";
/// See [`PREVIOUS`].
pub const NEXT: &str = "Next frame";
/// See [`PREVIOUS`].
pub const ADD_FRAME: &str = "Add frame";
/// See [`PREVIOUS`].
pub const DELETE_FRAME: &str = "Delete frame";
/// See [`PREVIOUS`].
pub const ONION: &str = "Onion skin";
/// See [`PREVIOUS`].
pub const PLAY: &str = "Play";
/// See [`PREVIOUS`].
pub const STOP: &str = "Stop";
/// What the grid toggle says.
pub const GRID: &str = "Grid";
/// What the current color's control is called.
pub const COLOR: &str = "Color";

/// A drawing tool.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum Tool {
    /// Paint pixels.
    #[default]
    Pencil,
    /// Make pixels transparent.
    Eraser,
    /// Fill an area of one color.
    Fill,
    /// Take the color under the pointer.
    Picker,
    /// A straight line.
    Line,
    /// A rectangle's outline.
    Rect,
    /// Select an area.
    Select,
}

/// Every tool: its label, its key and what it is.
pub(crate) const TOOLS: [(&str, Key, Tool); 7] = [
    ("Pencil", Key::B, Tool::Pencil),
    ("Eraser", Key::E, Tool::Eraser),
    ("Fill", Key::G, Tool::Fill),
    ("Picker", Key::I, Tool::Picker),
    ("Line", Key::L, Tool::Line),
    ("Rectangle", Key::R, Tool::Rect),
    ("Select", Key::M, Tool::Select),
];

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

/// One pixel canvas's state.
#[derive(Debug, Default)]
pub(crate) struct PixelState {
    /// The picture being edited.
    sheet: Option<Sheet>,
    /// The picture that arrived last, as decoded.
    loaded: Option<Arc<ColorImage>>,
    /// Whether a changed picture waits for Reload.
    offered: bool,
    /// Undo and redo.
    history: History<Sheet>,
    /// The pictures emitted lately.
    echoes: Echoes<Vec<Color32>>,
    /// The tool in hand.
    tool: Tool,
    /// The color field's draft, while it has focus.
    hex: Option<String>,
    /// The color in hand, once picked.
    color: Option<Color32>,
    /// The frame shown.
    frame: usize,
    /// Whether the frame before shows faintly under this one.
    onion: bool,
    /// When playing started, while it plays.
    playing: Option<f64>,
    /// Whether the grid shows, once toggled.
    grid: Option<bool>,
    /// The view, once zoomed or panned.
    view: Option<View>,
    /// A drag in progress.
    drag: Option<Drag>,
    /// The selected area, `[x, y, w, h]`.
    selection: Option<[usize; 4]>,
    /// Whether the canvas takes keyboard focus back next frame.
    refocus: bool,
    /// Whether there are unsaved edits.
    dirty: bool,
    /// The `dirty` last emitted.
    sent_dirty: Option<bool>,
    /// The picture's texture, and whether it is out of date.
    texture: Option<Owned>,
    /// Whether the texture needs drawing again.
    stale: bool,
    /// PNGs being encoded.
    encoding: Vec<Encoding>,
}

/// Something the user asked for this frame.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Act {
    Tool(Tool),
    Command(Command),
    Nudge(Nudge),
    Grid,
    Onion,
    Play,
    Step(isize),
    AddFrame,
    DeleteFrame,
    Deselect,
    Clear,
    Color(Color32),
}

/// Draw a pixel canvas.
pub(crate) fn pixel_canvas(ui: &mut Ui, el: &El<'_>, cx: &mut Cx<'_>) {
    let mut state = cx.state(el.key).pixel.take().unwrap_or_default();
    show(ui, el, cx, &mut state);
    cx.state(el.key).pixel = Some(state);
}

/// Draw it with `state`.
fn show(ui: &mut Ui, el: &El<'_>, cx: &mut Cx<'_>, state: &mut PixelState) {
    let frames = el.f64("frames").map_or(1, |frames| frames as usize);
    state.grid.get_or_insert(el.bool("grid", true));
    let mut sheet = match load(ui, el, cx, state, frames) {
        Ok(sheet) => sheet,
        Err(note) => {
            let (id, rect) = ui.allocate_space(vec2(ui.available_width(), height(el)));
            placeholder(ui, &cx.host.theme().clone(), id, rect, &note);
            return;
        }
    };
    let canvas_id = el.id().with("canvas");
    let focused = super::focus(ui, canvas_id, &mut state.refocus);
    let palette = palette(el, cx, &sheet);
    state
        .color
        .get_or_insert(palette.first().copied().unwrap_or(Color32::BLACK));
    let mut acts = toolbar(ui, cx, state, &sheet);
    acts.extend(swatches(ui, el, cx, state, &palette));
    let offer = state.loaded.clone().filter(|_| state.offered);
    if let Some(image) = offer.filter(|_| reload_bar(ui, cx)) {
        sheet = replace(state, &image, frames);
    }
    // A press on the toolbar took focus from the canvas; it gets it back next
    // frame.
    if !acts.is_empty() {
        state.refocus = true;
        ui.ctx().request_repaint();
    }
    acts.extend(keys(ui, focused));
    let nudge = acts.iter().find_map(|act| match act {
        Act::Nudge(nudge) => Some(*nudge),
        _ => None,
    });
    for act in acts {
        apply(ui, el, cx, state, &mut sheet, act);
    }
    let (response, view) = canvas(ui, el, cx, state, &mut sheet, canvas_id, nudge);
    status(ui, cx, state, &sheet, &response, &view);
    emit_dirty(cx, el, state.dirty, &mut state.sent_dirty);
    if let Some(started) = state.playing {
        let fps = el.f64("fps").unwrap_or(FPS);
        let now = ui.input(|input| input.time);
        let steps = ((now - started) * fps) as usize;
        state.frame = (state.frame + steps) % sheet.frames.len();
        state.playing = Some(started + steps as f64 / fps);
        ui.ctx().request_repaint_after_secs((1.0 / fps) as f32);
    }
    poll(ui, el, cx, state);
    state.sheet = Some(sheet);
}

/// The picture to edit: the one held, the one that arrived, or a blank
/// one; or why there is none yet.
fn load(
    ui: &Ui,
    el: &El<'_>,
    cx: &mut Cx<'_>,
    state: &mut PixelState,
    frames: usize,
) -> Result<Sheet, String> {
    let port = cx.value(el.node, "src").cloned();
    let file = file_path(port.as_ref());
    let blank = || Sheet::blank(size(el, "size", BLANK, MAX_SIDE), frames);
    let Some(source) = source(port.as_ref(), file.as_deref(), el.str("src")) else {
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

/// A decoded picture arrived: load it, offer it, or know it as the
/// canvas's own.
fn arrived(state: &mut PixelState, image: &Arc<ColorImage>, frames: usize) {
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
    match arrival(new, own, state.dirty) {
        Arrival::Keep => {}
        Arrival::Load => state.sheet = Some(replace(state, image, frames)),
        Arrival::Offer => state.offered = true,
    }
}

/// Edit `image` from now on: what to edit, its history and selection
/// forgotten.
fn replace(state: &mut PixelState, image: &ColorImage, frames: usize) -> Sheet {
    state.history.clear();
    state.frame = 0;
    state.selection = None;
    state.dirty = false;
    state.offered = false;
    state.stale = true;
    Sheet::from_strip(image, frames)
}

/// The colors to offer: the palette port's, the prop's, or the picture's.
fn palette(el: &El<'_>, cx: &Cx<'_>, sheet: &Sheet) -> Vec<Color32> {
    let given = cx
        .value(el.node, "palette")
        .and_then(|payload| payload.as_json().ok())
        .or_else(|| el.element.props.get("palette").cloned());
    match given.as_ref().and_then(Value::as_array) {
        Some(list) => list
            .iter()
            .filter_map(Value::as_str)
            .filter_map(parse_hex)
            .collect(),
        None => sheet.colors(),
    }
}

/// The tools, history, zoom and frame buttons; what was pressed.
fn toolbar(ui: &mut Ui, cx: &Cx<'_>, state: &PixelState, sheet: &Sheet) -> Vec<Act> {
    let mut acts = Vec::new();
    ui.horizontal_wrapped(|ui| {
        for (name, key, tool) in TOOLS {
            if button(ui, cx, name, key.name(), state.tool == tool, true) {
                acts.push(Act::Tool(tool));
            }
        }
    });
    ui.horizontal_wrapped(|ui| {
        let (undo, redo) = (state.history.can_undo(), state.history.can_redo());
        acts.extend(history_buttons(ui, cx, undo, redo, state.dirty).map(Act::Command));
        acts.extend(view::buttons(ui, cx).map(Act::Nudge));
        if button(ui, cx, GRID, "", state.grid.unwrap_or(true), true) {
            acts.push(Act::Grid);
        }
        // One frame: a picture, until a frame is added.
        let animated = sheet.frames.len() > 1 || state.playing.is_some();
        if !animated && button(ui, cx, ADD_FRAME, "", false, true) {
            acts.push(Act::AddFrame);
        }
    });
    if sheet.frames.len() > 1 || state.playing.is_some() {
        ui.horizontal_wrapped(|ui| {
            let shown = format!("Frame {} of {}", state.frame + 1, sheet.frames.len());
            let playing = state.playing.is_some();
            let buttons = [
                (PREVIOUS, "[", false, Act::Step(-1)),
                (NEXT, "]", false, Act::Step(1)),
                (ADD_FRAME, "", false, Act::AddFrame),
                (DELETE_FRAME, "", false, Act::DeleteFrame),
                (ONION, "", state.onion, Act::Onion),
                (
                    if playing { STOP } else { PLAY },
                    "Space",
                    playing,
                    Act::Play,
                ),
            ];
            ui.label(shown);
            for (name, hint, on, act) in buttons {
                if button(ui, cx, name, hint, on, true) {
                    acts.push(act);
                }
            }
        });
    }
    acts
}

/// The palette's swatches and the color in hand; a color picked.
fn swatches(
    ui: &mut Ui,
    el: &El<'_>,
    cx: &Cx<'_>,
    state: &mut PixelState,
    palette: &[Color32],
) -> Vec<Act> {
    let theme = cx.host.theme().clone();
    let current = ink(state);
    let mut acts = Vec::new();
    ui.horizontal_wrapped(|ui| {
        let mut text = state.hex.take().unwrap_or_else(|| hex(current));
        let spec = FieldSpec {
            id: el.id().with("hex"),
            label: COLOR,
            placeholder: "#rrggbb",
            multiline: false,
            secret: false,
            max_length: Some(9),
        };
        let layout = Layout::top_down(Align::Min);
        let response = ui
            .allocate_ui_with_layout(vec2(HEX_WIDTH, 0.0), layout, |ui| {
                cx.host.controls().text_field(ui, &spec, &mut text)
            })
            .inner;
        // A draft lives while the field has focus; a valid color is taken
        // when it loses it (Enter, or a click elsewhere).
        if response.lost_focus() {
            acts.extend(parse_hex(&text).map(Act::Color));
        } else if response.has_focus() {
            state.hex = Some(text);
        }
        for swatch in palette {
            let (rect, response) = ui.allocate_exact_size(vec2(SWATCH, SWATCH), Sense::click());
            let stroke = match *swatch == current {
                true => Stroke::new(2.0, theme.accent),
                false => Stroke::new(1.0, theme.hairline),
            };
            ui.painter().rect(
                rect,
                CornerRadius::same(3),
                *swatch,
                stroke,
                StrokeKind::Inside,
            );
            let name = format!("{COLOR} {}", hex(*swatch));
            response.widget_info(move || {
                egui::WidgetInfo::labeled(egui::Role::Button, true, name.clone())
            });
            if response.clicked() {
                acts.push(Act::Color(*swatch));
            }
        }
    });
    acts
}

/// The color in hand.
fn ink(state: &PixelState) -> Color32 {
    state.color.unwrap_or(Color32::BLACK)
}

/// The keys pressed while the canvas has focus.
fn keys(ui: &Ui, focused: bool) -> Vec<Act> {
    let none = Modifiers::NONE;
    let mut acts: Vec<Act> = super::shortcut(ui, focused)
        .map(Act::Command)
        .into_iter()
        .collect();
    acts.extend(
        TOOLS.iter().filter_map(|(_, code, tool)| {
            key(ui, focused, none, *code).then_some(Act::Tool(*tool))
        }),
    );
    acts.extend(view::keys(ui, focused).map(Act::Nudge));
    for (code, act) in [
        (Key::Escape, Act::Deselect),
        (Key::Delete, Act::Clear),
        (Key::Backspace, Act::Clear),
        (Key::OpenBracket, Act::Step(-1)),
        (Key::CloseBracket, Act::Step(1)),
        (Key::Space, Act::Play),
    ] {
        if key(ui, focused, none, code) {
            acts.push(act);
        }
    }
    acts
}

/// Do what the user asked.
fn apply(
    ui: &Ui,
    el: &El<'_>,
    cx: &mut Cx<'_>,
    state: &mut PixelState,
    sheet: &mut Sheet,
    act: Act,
) {
    let count = sheet.frames.len();
    match act {
        Act::Tool(tool) => state.tool = tool,
        Act::Command(Command::Undo) => {
            if state.history.undo(sheet) {
                edited(state, sheet);
            }
        }
        Act::Command(Command::Redo) => {
            if state.history.redo(sheet) {
                edited(state, sheet);
            }
        }
        Act::Command(Command::Save) => {
            state.dirty = false;
            send(state, sheet, "save");
        }
        Act::Nudge(_) => {}
        Act::Grid => state.grid = Some(!state.grid.unwrap_or(true)),
        Act::Onion => state.onion = !state.onion,
        Act::Play => {
            state.playing = match state.playing {
                Some(_) => None,
                None => Some(ui.input(|input| input.time)),
            }
        }
        Act::Step(by) => {
            state.frame = (state.frame as isize + by).rem_euclid(count as isize) as usize;
        }
        Act::AddFrame => {
            let before = sheet.clone();
            state.frame = sheet.add_frame(state.frame);
            finish(state, sheet, before);
        }
        Act::DeleteFrame => {
            let before = sheet.clone();
            state.frame = sheet.remove_frame(state.frame);
            finish(state, sheet, before);
        }
        Act::Deselect => select(el, cx, state, None),
        Act::Clear => {
            if let Some(area) = state.selection {
                let before = sheet.clone();
                sheet.clear(state.frame, area);
                finish(state, sheet, before);
            }
        }
        Act::Color(color) => {
            state.color = Some(color);
            if state.tool == Tool::Eraser {
                state.tool = Tool::Pencil;
            }
        }
    }
}

/// The picture changed through undo or redo.
fn edited(state: &mut PixelState, sheet: &Sheet) {
    state.dirty = true;
    state.stale = true;
    state.frame = state.frame.min(sheet.frames.len() - 1);
    send(state, sheet, "change");
}

/// An edit ended: when it changed the picture, remember the picture before
/// it and emit the new one.
fn finish(state: &mut PixelState, sheet: &Sheet, before: Sheet) {
    if *sheet != before {
        state.history.record(before);
        edited(state, sheet);
    }
}

/// Encode the picture as PNG on its own thread, for `port`.
fn send(state: &mut PixelState, sheet: &Sheet, port: &'static str) {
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
fn poll(ui: &Ui, el: &El<'_>, cx: &mut Cx<'_>, state: &mut PixelState) {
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
fn select(el: &El<'_>, cx: &mut Cx<'_>, state: &mut PixelState, area: Option<[usize; 4]>) {
    state.selection = area;
    let value = area.map_or(
        Value::Null,
        |[x, y, w, h]| json!({"x": x, "y": y, "width": w, "height": h, "frame": state.frame}),
    );
    cx.emit(el.node, "selection", Payload::json(&value));
}

/// The canvas: the picture zoomed and panned, with the grid, the onion
/// skin, the selection and the drag in progress; the tools act on it.
fn canvas(
    ui: &mut Ui,
    el: &El<'_>,
    cx: &mut Cx<'_>,
    state: &mut PixelState,
    sheet: &mut Sheet,
    id: egui::Id,
    nudge: Option<Nudge>,
) -> (Response, View) {
    let (_, rect) = ui.allocate_space(view::canvas_size(ui, height(el)));
    let response = ui.interact(rect, id, Sense::click_and_drag());
    let name = label(el, NAME);
    response.widget_info(move || egui::WidgetInfo::labeled(egui::Role::Canvas, true, name.clone()));
    super::focus_on_press(ui, &response);
    let grid = vec2(sheet.width as f32, sheet.height as f32);
    let fit = View::fit(rect, grid);
    state.view = view::navigate(ui, &response, rect, state.view, fit, nudge);
    let view = state.view.unwrap_or(fit);
    tools(ui, el, cx, state, sheet, &response, &view);
    paint(ui, el, cx, state, sheet, &response, &view);
    (response, view)
}

/// What the tool in hand does with this frame's pointer on the canvas.
fn tools(
    ui: &Ui,
    el: &El<'_>,
    cx: &mut Cx<'_>,
    state: &mut PixelState,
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
        begin(el, cx, state, sheet, at);
    }
    let held = response.dragged_by(PointerButton::Primary) || clicked;
    if let Some(pos) = response.interact_pointer_pos().filter(|_| held) {
        extend(state, sheet, view::clamped(view, rect, pos, size));
    }
    if clicked || response.drag_stopped_by(PointerButton::Primary) {
        end(el, cx, state, sheet);
    }
}

/// The tool in hand starts at `at`.
fn begin(el: &El<'_>, cx: &mut Cx<'_>, state: &mut PixelState, sheet: &mut Sheet, at: [usize; 2]) {
    let before = sheet.clone();
    let frame = state.frame;
    match state.tool {
        Tool::Fill => {
            sheet.fill(frame, at, ink(state));
            finish(state, sheet, before);
            return;
        }
        Tool::Picker => {
            state.color = Some(sheet.get(frame, at));
            state.tool = Tool::Pencil;
            return;
        }
        Tool::Pencil => sheet.set(frame, at, ink(state)),
        Tool::Eraser => sheet.set(frame, at, Color32::TRANSPARENT),
        Tool::Line | Tool::Rect => {}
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
fn extend(state: &mut PixelState, sheet: &mut Sheet, at: [usize; 2]) {
    let color = match state.tool {
        Tool::Eraser => Color32::TRANSPARENT,
        _ => ink(state),
    };
    let paints = matches!(state.tool, Tool::Pencil | Tool::Eraser);
    if let Some(drag) = &mut state.drag {
        if paints {
            sheet.line(state.frame, drag.last, at, color);
            state.stale = true;
        }
        drag.last = at;
    }
}

/// The drag ended.
fn end(el: &El<'_>, cx: &mut Cx<'_>, state: &mut PixelState, sheet: &mut Sheet) {
    let Some(drag) = state.drag.take() else {
        return;
    };
    let (frame, color) = (state.frame, ink(state));
    match state.tool {
        Tool::Line => sheet.line(frame, drag.anchor, drag.last, color),
        Tool::Rect => {
            for at in Sheet::outline(drag.anchor, drag.last) {
                sheet.set(frame, at, color);
            }
        }
        Tool::Select => select(el, cx, state, Some(view::span(drag.anchor, drag.last))),
        _ => {}
    }
    finish(state, sheet, drag.before);
}

/// Paint the canvas.
fn paint(
    ui: &Ui,
    el: &El<'_>,
    cx: &Cx<'_>,
    state: &mut PixelState,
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
    if state.stale || state.texture.is_none() {
        let name = format!("pipeui-pixels-{}", el.key);
        let image = sheet.strip();
        state.texture = Some(Owned(ui.ctx().load_texture(
            name,
            image,
            TextureOptions::NEAREST,
        )));
        state.stale = false;
    }
    let frames = sheet.frames.len() as f32;
    let uv = |frame: usize| {
        let left = frame as f32 / frames;
        Rect::from_min_max(pos2(left, 0.0), pos2(left + 1.0 / frames, 1.0))
    };
    let onion = state.frame.checked_sub(1).filter(|_| state.onion);
    let layers = [
        (onion, Color32::from_white_alpha(90)),
        (Some(state.frame), Color32::WHITE),
    ];
    for (frame, tint) in layers {
        if let (Some(frame), Some(texture)) = (frame, &state.texture) {
            painter.image(texture.0.id(), content, uv(frame), tint);
        }
    }
    let size = [sheet.width, sheet.height];
    if state.grid.unwrap_or(true) {
        let line = Stroke::new(1.0, theme.hairline.gamma_multiply(0.6));
        for ends in view::grid_lines(view, rect, size, GRID_FROM) {
            painter.line_segment(ends, line);
        }
    }
    let cell = |[x, y]: [usize; 2]| {
        let min = pos2(x as f32, y as f32);
        view.rect(rect, min, min + vec2(1.0, 1.0))
    };
    if let Some(drag) = &state.drag {
        let cells = match state.tool {
            Tool::Line => view::line(drag.anchor, drag.last),
            Tool::Rect => Sheet::outline(drag.anchor, drag.last),
            _ => Vec::new(),
        };
        for at in cells {
            painter.rect_filled(cell(at), 0.0, ink(state));
        }
    }
    let marquee = match (&state.drag, state.tool) {
        (Some(drag), Tool::Select) => Some(view::span(drag.anchor, drag.last)),
        _ => state.selection,
    };
    if let Some([x, y, w, h]) = marquee {
        let area = cell([x, y]).union(cell([x + w - 1, y + h - 1]));
        painter.rect_stroke(
            area,
            0.0,
            Stroke::new(1.5, theme.accent),
            StrokeKind::Outside,
        );
    }
    if let Some(at) = response
        .hover_pos()
        .and_then(|pos| view::cell(view, rect, pos, size))
    {
        painter.rect_stroke(
            cell(at),
            0.0,
            Stroke::new(1.0, theme.accent),
            StrokeKind::Inside,
        );
    }
}

/// The line under the canvas: the picture's size, the pixel under the
/// pointer and the selection.
fn status(
    ui: &mut Ui,
    cx: &Cx<'_>,
    state: &PixelState,
    sheet: &Sheet,
    response: &Response,
    view: &View,
) {
    let theme = cx.host.theme();
    let size = [sheet.width, sheet.height];
    let mut parts = vec![format!("{} x {} px", sheet.width, sheet.height)];
    if let Some([x, y]) = response
        .hover_pos()
        .and_then(|pos| view::cell(view, response.rect, pos, size))
    {
        parts.push(format!("x {x}, y {y}"));
    }
    if let Some([_, _, w, h]) = state.selection {
        parts.push(format!("selection {w} x {h}"));
    }
    let text = egui::RichText::new(parts.join("  |  "))
        .size(theme.caption_size)
        .color(theme.text_secondary);
    ui.label(text);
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
