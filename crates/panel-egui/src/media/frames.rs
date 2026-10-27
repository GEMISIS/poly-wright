//! `view.sprite_sheet` and `view.animation`: a sprite's frames as a
//! strip, and played in a loop.
//!
//! Frames come from a collection of frame items (each its own picture,
//! ordered by its `order` field and lasting its `duration_ms`), or from
//! one sheet picture cut into equal frames (`frame_width` by
//! `frame_height`, square frames as tall as the sheet by default). A frame
//! with no duration lasts one tick at the `fps` prop (8 by default).
//!
//! The strip highlights the selected frame (and, while it plays, the one
//! playing), reports a click on a frame, and with `ctl.sprite_frames`
//! drags to reorder. The animation plays by itself, or with
//! `ctl.transport` follows its playhead. Both report their length for the
//! transport.

use egui::{Rect, Sense, Stroke, TextureId, Ui, pos2, vec2};
use panel_spec::slice::{ModelSlice, SliceItem};
use serde_json::Value;

use crate::media::{aspect, contained, file_of, is_made, note, picture_size, well};
use crate::playback::{self, clock};
use crate::states;
use crate::theme::Theme;
use crate::view::{ComponentState, Props, Timeline, ViewComponent, ViewCx, ViewResponse};
use crate::views::drag_item;

/// Frames per second when neither a frame nor the `fps` prop says.
pub const DEFAULT_FPS: f64 = 8.0;
/// A strip tile's side.
pub const TILE: f32 = 72.0;
/// The largest an animation is drawn.
pub const STAGE: f32 = 320.0;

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

/// The frames `slice` holds, in play order.
pub fn frames_of(ui: &Ui, cx: &ViewCx<'_>, slice: &ModelSlice, props: &Props<'_>) -> Vec<Frame> {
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
    let prop = |name: &str, or: u32| {
        props
            .f64(name)
            .filter(|v| *v >= 1.0)
            .map_or(or, |v| v as u32)
    };
    let frame_h = prop("frame_height", height).min(height).max(1);
    let frame_w = prop("frame_width", frame_h).min(width).max(1);
    let (cols, rows) = ((width / frame_w).max(1), (height / frame_h).max(1));
    let share = vec2(
        frame_w as f32 / width as f32,
        frame_h as f32 / height as f32,
    );
    (0..rows * cols)
        .map(|index| {
            let (col, row) = ((index % cols) as f32, (index / cols) as f32);
            Frame {
                key: format!("{}#{index}", item.key),
                item: item.key.clone(),
                slot: part.slot.clone(),
                uv: Rect::from_min_size(pos2(col * share.x, row * share.y), share),
                shape: frame_w as f32 / frame_h as f32,
                duration_ms: tick,
            }
        })
        .collect()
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
        let frames = frames_of(ui, cx, slice, props);
        if frames.is_empty() {
            states::empty(ui, cx.theme, cx.empty_hint);
            return out;
        }
        let playing = (cx.needs.transport && cx.playback.playing)
            .then(|| frame_at(&frames, cx.playback.position_ms));
        let theme = cx.theme;
        ui.horizontal_wrapped(|ui| {
            for (index, frame) in frames.iter().enumerate() {
                let response = ui
                    .vertical(|ui| {
                        let (rect, response) =
                            ui.allocate_exact_size(vec2(TILE, TILE), Sense::click_and_drag());
                        well(ui, theme, rect);
                        draw_frame(ui, cx, frame, index, rect.shrink(4.0));
                        let picked = cx.selected.contains(&frame.key) || playing == Some(index);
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
                }
                drag_item(ui, cx, state, &frame.key, index, &response, &mut out);
            }
        });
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
        _state: &mut ComponentState,
    ) -> ViewResponse {
        let mut out = ViewResponse::default();
        if states::stateful(ui, cx.theme, slice, cx.empty_hint) {
            return out;
        }
        let frames = frames_of(ui, cx, slice, props);
        let side = ui.available_width().min(STAGE);
        let (rect, response) =
            ui.allocate_exact_size(vec2(ui.available_width(), side), Sense::hover());
        well(ui, cx.theme, rect);
        if frames.is_empty() {
            note(ui, cx.theme, rect, cx.empty_hint);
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
        let index = frame_at(&frames, position);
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
