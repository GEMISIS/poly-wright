//! `view.sprite_sheet` and `view.animation`: a sprite's frames as a
//! strip, and played in a loop.
//!
//! Frames come from a collection of frame items (each its own picture,
//! ordered by its `order` field and lasting its `duration_ms`), or from
//! one sheet picture cut into equal frames (`frame_width` by
//! `frame_height`, square frames as tall as the sheet by default). A frame
//! with no duration lasts one tick at the `fps` prop (8 by default).
//!
//! A sheet with a JSON index in its slot (a sprite as its artist writes
//! it: the index, the key pose and the sheet) is read by its part's
//! `sprite_animation@1` spec and nothing else ([`sprite_states`]): cut
//! where the index says, one named state at a time at the index's speed;
//! with more than one state, tabs above pick which plays (the `state`
//! prop first). An index that doesn't hold to its spec, or a part that
//! names no contract, another, or a spec that isn't complete, shows as
//! invalid with its problems ([`states::invalid`]), never guessed at.
//!
//! The state shown and the frame picked are shared by every view of the
//! part on the panel ([`crate::view::FRAMES`]): a tab picked in one picks
//! it in the others, and a cell clicked on the raw sheet
//! (`view.image_canvas`) plays its state here, the animation going to its
//! frame.
//!
//! The strip highlights the selected frame (and, while it plays, the one
//! playing, and the one picked), reports a click on a frame, and with
//! `ctl.sprite_frames` drags to reorder. The animation plays by itself, or with
//! `ctl.transport` follows its playhead. Both report their length for the
//! transport.

use egui::{Rect, Sense, Stroke, TextureId, Ui, pos2, vec2};
use panel_spec::contract::sprite::SpriteSpec;
use panel_spec::contract::{self, Contract, ContractError, ContractRef, FileFacts, Linked};
use panel_spec::slice::{ModelSlice, SliceItem, split_slot};
use serde_json::Value;

use crate::media::contracted::spec_of;
use crate::media::{
    NOT_MADE, aspect, contained, file_name, file_of, is_made, note, picture_size, slot_file, well,
};
use crate::playback::{self, clock};
use crate::states;
use crate::theme::Theme;
use crate::view::{
    ComponentState, FramePick, Props, Timeline, ViewComponent, ViewCx, ViewResponse, frame_key,
    frame_picked, pick_frame,
};
use crate::views::drag_item;

/// What a sprite whose index can't be read says.
pub const INVALID_SPRITE: &str =
    "This sprite can't be played: its index doesn't hold to its contract (sprite_animation@1)";
/// Frames per second when neither a frame nor the `fps` prop says.
pub const DEFAULT_FPS: f64 = 8.0;
/// A strip tile's side.
pub const TILE: f32 = 72.0;
/// The largest an animation is drawn.
pub const STAGE: f32 = 320.0;
/// The least stage an animation asks its pane for.
pub const MIN_STAGE: f32 = 96.0;
/// The smallest an animation filling a short room is drawn: a frame
/// still reads at it.
pub const MIN_FITTED_STAGE: f32 = 32.0;
/// What an animation filling a room leaves under its stage: its caption.
pub const STAGE_UNDER: f32 = 24.0;

/// The side of an animation's stage `width` wide in a room `room` tall:
/// filling the room (`fill`; its controls pinned under it), it shrinks to
/// leave its caption in view, down to [`MIN_FITTED_STAGE`], so it shows
/// whole over its controls however short its pane (live run 13's was
/// cropped to its top 47 points: it kept [`MIN_STAGE`] in less).
pub fn stage_side(width: f32, room: f32, fill: bool) -> f32 {
    let side = width.min(STAGE);
    match fill && room.is_finite() {
        true => side.min((room - STAGE_UNDER).max(MIN_FITTED_STAGE)),
        false => side,
    }
}
/// Where an animation keeps the picked frame it last went to.
const SEEN: &str = "seen";

/// `view.sprite_sheet`.
pub struct SpriteSheet;

/// `view.animation`.
pub struct Animation;

/// One frame of a sprite.
#[derive(Debug, Clone, PartialEq)]
pub struct Frame {
    /// What a click on it reports: the frame item's key, or for a frame of
    /// a sheet `key#index`.
    pub key: String,
    /// The item whose picture it is in.
    pub item: String,
    /// That picture's slot.
    pub slot: String,
    /// Its part of the picture, as texture coordinates.
    pub uv: Rect,
    /// Its shape, width over height.
    pub shape: f32,
    /// How long it shows.
    pub duration_ms: u64,
}

/// The whole of a picture.
fn whole() -> Rect {
    Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0))
}

/// The image part of `item` frames are drawn from.
fn image_slot(item: &SliceItem) -> String {
    item.parts
        .iter()
        .find(|part| {
            part.mime
                .as_deref()
                .is_none_or(|mime| mime.starts_with("image/"))
        })
        .map_or_else(|| "content".to_owned(), |part| part.slot.clone())
}

/// The frames `slice` holds, in play order: of a sheet with an index, the
/// state of `states` ([`sprite_states`]) named `state` (else its first).
pub fn frames_of(
    ui: &Ui,
    cx: &ViewCx<'_>,
    slice: &ModelSlice,
    props: &Props<'_>,
    (states, state): (&[SheetState], Option<&str>),
) -> Vec<Frame> {
    let fps = props
        .f64("fps")
        .filter(|fps| *fps > 0.0)
        .unwrap_or(DEFAULT_FPS);
    let tick = (1000.0 / fps).round().max(1.0) as u64;
    if let ModelSlice::Collection { items } = slice {
        let mut items: Vec<&SliceItem> = items.iter().collect();
        items.sort_by_key(|item| {
            item.fields
                .get("order")
                .and_then(Value::as_i64)
                .unwrap_or(i64::MAX)
        });
        return items
            .into_iter()
            .map(|item| {
                let slot = image_slot(item);
                let shape = picture_size(ui, cx, &item.key, &slot, None)
                    .map_or(1.0, |[w, h]| aspect(vec2(w as f32, h as f32)));
                Frame {
                    key: item.key.clone(),
                    item: item.key.clone(),
                    slot,
                    uv: whole(),
                    shape,
                    duration_ms: item
                        .fields
                        .get("duration_ms")
                        .and_then(Value::as_u64)
                        .unwrap_or(tick),
                }
            })
            .collect();
    }
    let Some((item, part)) = file_of(slice, "image/").filter(|(_, part)| is_made(part)) else {
        return Vec::new();
    };
    let texture = cx.host.image(&item.key, &part.slot, 2048);
    let [width, height] = picture_size(ui, cx, &item.key, &part.slot, texture).unwrap_or([1, 1]);
    let sheet = [width.max(1) as f32, height.max(1) as f32];
    let one = |key: String, [x, y, w, h]: [u32; 4], duration_ms: u64| Frame {
        key,
        item: item.key.clone(),
        slot: part.slot.clone(),
        uv: Rect::from_min_size(
            pos2(x as f32 / sheet[0], y as f32 / sheet[1]),
            vec2(w as f32 / sheet[0], h as f32 / sheet[1]),
        ),
        shape: w.max(1) as f32 / h.max(1) as f32,
        duration_ms,
    };
    // A sheet with an index beside it is cut where the index says, one
    // state at a time; a state kept as files is its files.
    if let Some(at) = pick_state(states, state) {
        let picked = &states[at];
        let tick = picked.fps.map_or(tick, ticks);
        let key = |n: usize| format!("{}#{}-{n}", item.key, picked.name);
        let cells = picked.cells.iter().enumerate();
        let mut frames: Vec<Frame> = cells.map(|(n, cell)| one(key(n), *cell, tick)).collect();
        let (slot, _) = split_slot(&part.slot);
        let pictures = item.pictures(slot);
        for (n, file) in picked.files.iter().enumerate() {
            let found = pictures.iter().find(|(_, part)| file_name(part) == file);
            let Some((address, _)) = found else { continue };
            let shape = picture_size(ui, cx, &item.key, address, None)
                .map_or(1.0, |[w, h]| aspect(vec2(w as f32, h as f32)));
            frames.push(Frame {
                key: key(n),
                item: item.key.clone(),
                slot: address.clone(),
                uv: whole(),
                shape,
                duration_ms: tick,
            });
        }
        return frames;
    }
    let prop = |name: &str, or: u32| {
        props
            .f64(name)
            .filter(|v| *v >= 1.0)
            .map_or(or, |v| v as u32)
    };
    let frame_h = prop("frame_height", height).min(height).max(1);
    let frame_w = prop("frame_width", frame_h).min(width).max(1);
    let (cols, rows) = ((width / frame_w).max(1), (height / frame_h).max(1));
    (0..rows * cols)
        .map(|index| {
            let (col, row) = (index % cols, index / cols);
            let cell = [col * frame_w, row * frame_h, frame_w, frame_h];
            one(format!("{}#{index}", item.key), cell, tick)
        })
        .collect()
}

/// What a sprite with no frames says: that its sheet is not made yet, for
/// one whose slot has no file; else the panel's hint.
fn empty_hint<'a>(cx: &ViewCx<'a>, slice: &ModelSlice) -> &'a str {
    match slot_file(slice, "image/") {
        Some((_, part)) if !is_made(&part) => NOT_MADE,
        _ => cx.empty_hint,
    }
}

/// One frame's length at `fps`, in whole milliseconds, at least one.
fn ticks(fps: f64) -> u64 {
    (1000.0 / fps).round().max(1.0) as u64
}

/// One named state of a sprite's index: its frames' cells, each
/// `[x, y, width, height]` in the sheet's pixels (every frame its spec's
/// frame size), or the files its frames are kept in, and its own speed.
#[derive(Debug, Clone, PartialEq)]
pub struct SheetState {
    /// Its name, such as `idle`.
    pub name: String,
    /// Its frames' cells of the sheet, in play order.
    pub cells: Vec<[u32; 4]>,
    /// Its frames' files' names, in play order, when they are kept as
    /// files.
    pub files: Vec<String>,
    /// Frames per second, when the index says.
    pub fps: Option<f64>,
}

/// The states of the sprite in the slot of `address` (`slot` or
/// `slot#n`) of `item`, read by the part's `sprite_animation@1` spec:
/// `None` when the slot keeps no index and holds to no such contract (a
/// plain sheet), or isn't made; else its states, or every problem when
/// its part names no contract, another, or a spec that isn't complete, or
/// its index doesn't hold to the spec ([`contract::check`], every frame
/// inside the sheet when its size, `sheet`, is known).
pub fn sprite_states(
    item: &SliceItem,
    address: &str,
    sheet: Option<[u32; 2]>,
) -> Option<Result<Vec<SheetState>, Vec<ContractError>>> {
    let (slot, _) = split_slot(address);
    let holds = item
        .specs
        .get(slot)
        .is_some_and(|spec| spec.contract.contract == Contract::SpriteAnimation);
    let made = item
        .parts
        .iter()
        .any(|part| part.slot == slot && is_made(part));
    let index = match item.index(slot) {
        Some(index) => index,
        None if holds && made => {
            let error = ContractError::new("", "the sprite's JSON index", "no index")
                .fix("make the sprite again: its index and its sheet");
            return Some(Err(vec![error]));
        }
        None => return None,
    };
    Some(read_index(item, slot, index, sheet))
}

/// `index`, the sprite in `slot` of `item`, read by its spec.
fn read_index(
    item: &SliceItem,
    slot: &str,
    index: &Value,
    sheet: Option<[u32; 2]>,
) -> Result<Vec<SheetState>, Vec<ContractError>> {
    let spec = spec_of(item, slot, Contract::SpriteAnimation)?;
    let sprite = SpriteSpec::of(spec).ok_or_else(|| {
        vec![
            ContractError::new("", "a sprite_animation@1 spec", "one it can't read")
                .fix("give the sprite's spec its frame size and states"),
        ]
    })?;
    let linked = Linked {
        sheet: sheet.map(|[w, h]| (w, h)),
        ..Linked::default()
    };
    let contract = ContractRef::current(Contract::SpriteAnimation);
    let errors = contract::check(contract, spec, &FileFacts::Json(index.clone()), &linked);
    if !errors.is_empty() {
        return Err(errors);
    }
    let (w, h) = sprite.frame().unwrap_or((1, 1));
    let fps = index["fps"].as_f64();
    let states = index["states"].as_array().map_or(&[][..], Vec::as_slice);
    Ok(states
        .iter()
        .map(|state| {
            let frames = state["frames"].as_array().map_or(&[][..], Vec::as_slice);
            let at = |frame: &Value, side: &str| frame[side].as_u64().map(|v| v as u32);
            SheetState {
                name: state["name"].as_str().unwrap_or_default().to_owned(),
                cells: frames
                    .iter()
                    .filter_map(|frame| Some([at(frame, "x")?, at(frame, "y")?, w, h]))
                    .collect(),
                files: frames
                    .iter()
                    .filter_map(|frame| frame["file"].as_str().map(str::to_owned))
                    .collect(),
                fps: state["fps"].as_f64().or(fps),
            }
        })
        .collect())
}

/// The states of the sprite `slice` shows ([`sprite_states`]), its sheet's
/// size the host's.
fn shown_states(
    ui: &Ui,
    cx: &ViewCx<'_>,
    slice: &ModelSlice,
) -> Option<Result<Vec<SheetState>, Vec<ContractError>>> {
    let (item, part) = file_of(slice, "image/")?;
    let size = is_made(part)
        .then(|| picture_size(ui, cx, &item.key, &part.slot, None))
        .flatten();
    sprite_states(item, &part.slot, size)
}

/// The states `slice` shows, drawing its invalid state when its index
/// can't be read: `None` then, and the view shows nothing else.
fn readable(ui: &mut Ui, cx: &ViewCx<'_>, slice: &ModelSlice) -> Option<Vec<SheetState>> {
    match shown_states(ui, cx, slice) {
        None => Some(Vec::new()),
        Some(Ok(states)) => Some(states),
        Some(Err(errors)) => {
            let invalid = states::Invalid {
                title: INVALID_SPRITE,
                errors: &errors,
                fix: None,
            };
            states::invalid(ui, cx.theme, &invalid);
            None
        }
    }
}

/// Which of `states` plays: the one named `wanted`, else the first.
fn pick_state(states: &[SheetState], wanted: Option<&str>) -> Option<usize> {
    let named = wanted.and_then(|wanted| states.iter().position(|state| state.name == wanted));
    named.or((!states.is_empty()).then_some(0))
}

/// The state shown of a sheet with an index, and the key its picks are
/// shared by ([`frame_key`]).
#[derive(Debug, Clone, PartialEq)]
struct Shown {
    /// The state's name.
    state: String,
    /// The part's key among the panel's picked frames.
    key: String,
    /// The frame picked of it, from 0, when one is.
    frame: Option<usize>,
}

/// The state picker over a sheet whose index names more than one: tabs of
/// the states' names. The state shown is the one picked of the part on
/// the panel (in another view of it, such as a cell clicked on its raw
/// sheet: [`frame_picked`]), else this view's own, else the `state` prop,
/// else the first; picking a tab picks the state for every view of the
/// part, and with nothing picked yet, the state it shows is. `None` when
/// the sheet has no index.
fn state_picker(
    ui: &mut Ui,
    cx: &ViewCx<'_>,
    (slice, states): (&ModelSlice, &[SheetState]),
    props: &Props<'_>,
    state: &mut ComponentState,
) -> Option<Shown> {
    let (item, part) = file_of(slice, "image/")?;
    let key = frame_key(&item.key, &part.slot);
    let shared = frame_picked(state, &key);
    let wanted = shared
        .as_ref()
        .map(|pick| pick.state.as_str())
        .or_else(|| state.get("state").and_then(Value::as_str))
        .or_else(|| props.str("state"));
    let mut at = pick_state(states, wanted)?;
    // What it plays is picked for every view of the part from the start,
    // so the raw sheet rings it before any tab is clicked (live run 8's
    // sheet had no ring on first open).
    if shared.is_none() {
        let playing = FramePick {
            state: states[at].name.clone(),
            frame: None,
        };
        pick_frame(state, &key, &playing);
    }
    let mut frame = shared
        .filter(|pick| pick.state == states[at].name)
        .and_then(|pick| pick.frame);
    if states.len() > 1 {
        let names: Vec<String> = states.iter().map(|state| state.name.clone()).collect();
        if crate::controls::tabs(ui, cx.id.with("state"), &names, &mut at).changed() {
            state["state"] = Value::String(names[at].clone());
            let pick = FramePick {
                state: names[at].clone(),
                frame: None,
            };
            pick_frame(state, &key, &pick);
            frame = None;
        }
        ui.add_space(cx.theme.gap / 2.0);
    }
    Some(Shown {
        state: states[at].name.clone(),
        key,
        frame,
    })
}

/// The frame showing `position_ms` into the loop of `frames`.
pub fn frame_at(frames: &[Frame], position_ms: u64) -> usize {
    let total: u64 = frames.iter().map(|frame| frame.duration_ms).sum();
    let mut at = playback::looped(position_ms, total);
    for (index, frame) in frames.iter().enumerate() {
        if at < frame.duration_ms {
            return index;
        }
        at -= frame.duration_ms;
    }
    0
}

/// How long `frames` run, and one step.
fn timeline(frames: &[Frame]) -> Timeline {
    Timeline {
        duration_ms: frames.iter().map(|frame| frame.duration_ms).sum(),
        step_ms: frames.first().map_or(1, |frame| frame.duration_ms),
    }
}

/// Draw `frame` in `rect`, or its number while it has no picture.
fn draw_frame(ui: &Ui, cx: &ViewCx<'_>, frame: &Frame, index: usize, rect: Rect) {
    let texture: Option<TextureId> =
        cx.host
            .image(&frame.item, &frame.slot, (rect.width() * 2.0) as u32);
    match texture {
        Some(texture) => {
            let at = contained(frame.shape, rect);
            ui.painter()
                .image(texture, at, frame.uv, egui::Color32::WHITE);
        }
        None => {
            ui.painter().text(
                rect.center(),
                egui::Align2::CENTER_CENTER,
                index + 1,
                cx.theme.font(cx.theme.body_size),
                cx.theme.text_tertiary,
            );
        }
    }
}

/// A caption line.
fn caption(ui: &mut Ui, theme: &Theme, text: &str) {
    ui.label(
        egui::RichText::new(text)
            .size(theme.caption_size)
            .color(theme.text_secondary),
    );
}

impl ViewComponent for SpriteSheet {
    fn id(&self) -> &'static str {
        "view.sprite_sheet"
    }

    fn render(
        &self,
        ui: &mut Ui,
        cx: &ViewCx<'_>,
        slice: &ModelSlice,
        props: &Props<'_>,
        state: &mut ComponentState,
    ) -> ViewResponse {
        let mut out = ViewResponse::default();
        if states::stateful(ui, cx.theme, slice, cx.empty_hint) {
            return out;
        }
        let Some(sheet) = readable(ui, cx, slice) else {
            return out;
        };
        let shown = state_picker(ui, cx, (slice, &sheet), props, state);
        let name = shown.as_ref().map(|shown| shown.state.as_str());
        let frames = frames_of(ui, cx, slice, props, (&sheet, name));
        if frames.is_empty() {
            states::empty(ui, cx.theme, empty_hint(cx, slice));
            return out;
        }
        let playing = (cx.needs.transport && cx.playback.playing)
            .then(|| frame_at(&frames, cx.playback.position_ms));
        let chosen = shown.as_ref().and_then(|shown| shown.frame);
        let mut clicked = None;
        let theme = cx.theme;
        ui.horizontal_wrapped(|ui| {
            for (index, frame) in frames.iter().enumerate() {
                let response = ui
                    .vertical(|ui| {
                        let (rect, response) =
                            ui.allocate_exact_size(vec2(TILE, TILE), Sense::click_and_drag());
                        well(ui, theme, rect);
                        draw_frame(ui, cx, frame, index, rect.shrink(4.0));
                        let picked = cx.selected.contains(&frame.key)
                            || playing == Some(index)
                            || chosen == Some(index);
                        if picked {
                            ui.painter().rect_stroke(
                                rect,
                                theme.radius,
                                Stroke::new(2.0, theme.accent),
                                egui::StrokeKind::Outside,
                            );
                        }
                        let name = format!("Frame {}", index + 1);
                        response.widget_info(move || {
                            egui::WidgetInfo::selected(
                                egui::Role::Button,
                                true,
                                picked,
                                name.clone(),
                            )
                        });
                        caption(ui, theme, &format!("{} ms", frame.duration_ms));
                        response
                    })
                    .inner;
                if response.clicked() {
                    out.clicked = Some(frame.key.clone());
                    clicked = Some(index);
                }
                drag_item(ui, cx, state, &frame.key, index, &response, &mut out);
            }
        });
        // A frame clicked of a sheet's state is picked for every view of
        // the part: its cell is ringed on the raw sheet.
        if let (Some(index), Some(shown)) = (clicked, &shown) {
            let pick = FramePick {
                state: shown.state.clone(),
                frame: Some(index),
            };
            pick_frame(state, &shown.key, &pick);
        }
        out.timeline = Some(timeline(&frames));
        out
    }
}

impl ViewComponent for Animation {
    fn id(&self) -> &'static str {
        "view.animation"
    }

    fn render(
        &self,
        ui: &mut Ui,
        cx: &ViewCx<'_>,
        slice: &ModelSlice,
        props: &Props<'_>,
        state: &mut ComponentState,
    ) -> ViewResponse {
        let mut out = ViewResponse::default();
        if states::stateful(ui, cx.theme, slice, cx.empty_hint) {
            return out;
        }
        let Some(sheet) = readable(ui, cx, slice) else {
            return out;
        };
        let top = ui.cursor().top();
        let shown = state_picker(ui, cx, (slice, &sheet), props, state);
        let name = shown.as_ref().map(|shown| shown.state.as_str());
        let frames = frames_of(ui, cx, slice, props, (&sheet, name));
        // What it needs at least over its pane's pinned controls: its
        // states' tabs, the least stage and its caption (live run 13's
        // animation under its sheet was cropped, its transport out of
        // its pane).
        let above = ui.cursor().top() - top;
        crate::view::keep_least_height(ui, cx, above + MIN_STAGE + STAGE_UNDER);
        let side = stage_side(ui.available_width(), ui.available_height(), cx.fill);
        let (rect, response) =
            ui.allocate_exact_size(vec2(ui.available_width(), side), Sense::hover());
        well(ui, cx.theme, rect);
        if frames.is_empty() {
            note(ui, cx.theme, rect, empty_hint(cx, slice));
            return out;
        }
        // On its own it loops by the clock; with a transport it follows
        // the playhead.
        let position = if cx.needs.transport {
            cx.playback.position_ms
        } else {
            let now = ui.input(|input| input.time);
            // Wake for the next frame only, not every display refresh.
            let tick = frames
                .iter()
                .map(|frame| frame.duration_ms)
                .min()
                .unwrap_or(1);
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(tick.max(1)));
            (now * 1000.0) as u64
        };
        // A frame picked in another view of the part (a cell clicked on
        // its raw sheet): with a transport, the playhead goes to it once;
        // on its own, it holds on it until a state's tab is picked.
        let picked = shown
            .as_ref()
            .and_then(|shown| shown.frame)
            .filter(|frame| *frame < frames.len());
        let seen = state.get(SEEN).cloned().unwrap_or(Value::Null);
        let now = picked.map_or(Value::Null, Value::from);
        if seen != now {
            if let (true, Some(frame)) = (cx.needs.transport, picked) {
                out.seek = Some(frames[..frame].iter().map(|f| f.duration_ms).sum());
            }
            state[SEEN] = now;
        }
        let index = match (cx.needs.transport, picked) {
            (false, Some(frame)) => frame,
            _ => frame_at(&frames, position),
        };
        let stage = Rect::from_center_size(rect.center(), vec2(side, side));
        draw_frame(ui, cx, &frames[index], index, stage.shrink(8.0));
        let line = format!("Frame {} of {}", index + 1, frames.len());
        let name = line.clone();
        response
            .widget_info(move || egui::WidgetInfo::labeled(egui::Role::Image, true, name.clone()));
        let timeline = timeline(&frames);
        caption(
            ui,
            cx.theme,
            &format!("{line} · {}", clock(timeline.duration_ms)),
        );
        out.timeline = Some(timeline);
        out
    }
}

#[cfg(test)]
mod tests;
