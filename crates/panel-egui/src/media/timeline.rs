//! `view.lanes` and `view.audio`: things in time, with a playhead.
//!
//! Lanes show clips on named lanes over a ruler: clip items (their
//! `lane`, `start_ms` and `duration_ms` or `end_ms` fields), or one item's
//! `clips` list of the same. Audio shows a sound's waveform (from the
//! host, [`crate::ViewHost::waveform`]) and its length.
//!
//! Both draw the playhead and the selected time range. A click on a clip
//! reports it; with `ctl.arrange` a clip drags along its lane and reports
//! its new start. With `ctl.select_region` a drag on the timeline selects
//! a time range; with `ctl.transport` a click there moves the playhead.
//! Both report their length for the transport.

use egui::{PointerButton, Rect, Response, Sense, Stroke, Ui, pos2, vec2};
use panel_spec::slice::{ModelSlice, Region};
use serde_json::{Value, json};

use crate::media::{NOT_MADE, file_name, is_made, note, slot_file, well};
use crate::playback::clock;
use crate::states;
use crate::view::{
    ComponentState, FieldEdit, Props, Timeline, ViewComponent, ViewCx, ViewResponse,
};
use crate::views::item_title;

/// A lane's height.
pub const LANE: f32 = 28.0;
/// The lane names' column.
pub const LABELS: f32 = 96.0;
/// The ruler's height.
pub const RULER: f32 = 18.0;
/// A waveform's height.
pub const WAVE: f32 = 96.0;
/// The shortest a waveform is drawn: a strip filling a short room keeps
/// its waveform down to this.
pub const MIN_WAVE: f32 = 48.0;
/// What a waveform filling a room leaves under it: its caption.
pub const WAVE_UNDER: f32 = 24.0;

/// The height of a sound's waveform in a room `room` tall: filling it
/// (`fill`; its controls pinned under it), it shrinks to leave its caption
/// in view, down to [`MIN_WAVE`]; else [`WAVE`].
pub fn wave_height(room: f32, fill: bool) -> f32 {
    match fill && room.is_finite() {
        true => (room - WAVE_UNDER).clamp(MIN_WAVE, WAVE),
        false => WAVE,
    }
}
/// The shortest timeline drawn.
pub const MIN_DURATION: u64 = 1_000;
/// Where clips snap when dragged.
pub const SNAP_MS: f64 = 10.0;
/// What a waveform says before the host has analyzed it.
pub const NO_WAVE: &str = "Waveform not ready";

/// `view.lanes`.
pub struct Lanes;

/// `view.audio`.
pub struct Audio;

/// One clip on a lane.
#[derive(Debug, Clone, PartialEq)]
pub struct Clip {
    /// What a click on it reports: the clip item's key, or `key#index`
    /// for one of an item's clips.
    pub key: String,
    /// The item that holds it.
    pub item: String,
    /// The JSON Pointer of its start field in that item.
    pub start_path: String,
    /// Its lane.
    pub lane: String,
    /// Where it starts.
    pub start_ms: u64,
    /// How long it runs.
    pub duration_ms: u64,
    /// What it says.
    pub title: String,
}

/// A clip from its fields.
fn clip(
    fields: &serde_json::Map<String, Value>,
    key: String,
    item: &str,
    start_path: String,
    title: String,
) -> Clip {
    let number = |name: &str| fields.get(name).and_then(Value::as_u64);
    let start_ms = number("start_ms").unwrap_or(0);
    let duration_ms = number("duration_ms")
        .or_else(|| number("end_ms").map(|end| end.saturating_sub(start_ms)))
        .unwrap_or(MIN_DURATION);
    Clip {
        key,
        item: item.to_owned(),
        start_path,
        lane: fields
            .get("lane")
            .and_then(Value::as_str)
            .unwrap_or("Lane 1")
            .to_owned(),
        start_ms,
        duration_ms,
        title,
    }
}

/// The clips `slice` holds.
pub fn clips_of(slice: &ModelSlice) -> Option<Vec<Clip>> {
    match slice {
        ModelSlice::Collection { items } => Some(
            items
                .iter()
                .map(|item| {
                    clip(
                        &item.fields,
                        item.key.clone(),
                        &item.key,
                        "/start_ms".into(),
                        item_title(item),
                    )
                })
                .collect(),
        ),
        ModelSlice::Item { item } => Some(
            item.fields
                .get("clips")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .enumerate()
                .filter_map(|(at, value)| {
                    let fields = value.as_object()?;
                    let title = fields
                        .get("title")
                        .and_then(Value::as_str)
                        .map_or_else(|| format!("Clip {}", at + 1), str::to_owned);
                    Some(clip(
                        fields,
                        format!("{}#{at}", item.key),
                        &item.key,
                        format!("/clips/{at}/start_ms"),
                        title,
                    ))
                })
                .collect(),
        ),
        _ => None,
    }
}

/// A stretch of time laid across a rect.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Span {
    /// Where it is drawn.
    pub rect: Rect,
    /// How long it is.
    pub duration_ms: u64,
}

impl Span {
    /// The x of `ms`.
    pub fn x(&self, ms: u64) -> f32 {
        self.rect.left() + ms as f32 / self.duration_ms.max(1) as f32 * self.rect.width()
    }

    /// The time under `x`, on the span.
    pub fn ms(&self, x: f32) -> u64 {
        let share = ((x - self.rect.left()) / self.rect.width().max(1.0)).clamp(0.0, 1.0);
        (f64::from(share) * self.duration_ms as f64).round() as u64
    }
}

/// Draw the selected time range and the playhead over `span`.
pub(crate) fn overlays(ui: &Ui, cx: &ViewCx<'_>, span: &Span, top: f32) {
    let painter = ui.painter();
    let column = |x0: f32, x1: f32| Rect::from_x_y_ranges(x0..=x1, top..=span.rect.bottom());
    if let Some(Region::TimeRange { start_ms, end_ms }) = cx.region {
        let picked = column(span.x(*start_ms), span.x(*end_ms));
        painter.rect_filled(picked, 0.0, cx.theme.accent.gamma_multiply(0.15));
    }
    let at = span.x(cx.playback.position_ms.min(span.duration_ms));
    painter.vline(
        at,
        top..=span.rect.bottom(),
        Stroke::new(2.0, cx.theme.accent),
    );
}

/// Follow a drag (a time range) or a click (a seek) on `span`.
pub(crate) fn gestures(
    ui: &Ui,
    cx: &ViewCx<'_>,
    response: &Response,
    span: &Span,
    out: &mut ViewResponse,
) {
    let at = response.interact_pointer_pos();
    let key = cx.id.with("time");
    if cx.needs.region {
        if let Some(at) = at.filter(|_| response.drag_started_by(PointerButton::Primary)) {
            ui.ctx()
                .data_mut(|data| data.insert_temp(key, span.ms(at.x)));
        }
        let start = ui.ctx().data(|data| data.get_temp::<u64>(key));
        if let (Some(start), Some(at)) = (start, at)
            && response.drag_stopped_by(PointerButton::Primary)
        {
            let end = span.ms(at.x);
            ui.ctx().data_mut(|data| data.remove::<u64>(key));
            out.region = (end != start).then(|| Region::TimeRange {
                start_ms: start.min(end),
                end_ms: start.max(end),
            });
        }
    }
    if cx.needs.transport
        && let Some(at) = at.filter(|_| response.clicked())
    {
        out.seek = Some(span.ms(at.x));
    }
}

/// The least space between two of the ruler's labels.
pub const LABEL_GAP: f32 = 6.0;

/// A ruler of seconds across `span`, at `top`.
fn ruler(ui: &Ui, cx: &ViewCx<'_>, span: &Span, top: f32) {
    let step = [100, 250, 500, 1_000, 2_000, 5_000, 10_000, 30_000, 60_000]
        .into_iter()
        .find(|step| span.duration_ms / step <= 10)
        .unwrap_or(60_000);
    let painter = ui.painter();
    let font = cx.theme.font(cx.theme.caption_size * 0.85);
    let end = span.x(span.duration_ms);
    // Where the last label drawn ends: one that would touch it is left
    // out (its tick stays).
    let mut taken = f32::NEG_INFINITY;
    for tick in (0..=span.duration_ms).step_by(step as usize) {
        let x = span.x(tick);
        painter.vline(
            x,
            top + RULER * 0.6..=top + RULER,
            Stroke::new(1.0, cx.theme.hairline),
        );
        let text = clock(tick);
        let wide = painter
            .layout_no_wrap(text.clone(), font.clone(), cx.theme.text_tertiary)
            .size()
            .x;
        // A label that would run past the end sits left of its tick.
        let (at, align, left) = match x + 2.0 + wide > end {
            true => (pos2(x - 2.0, top), egui::Align2::RIGHT_TOP, x - 2.0 - wide),
            false => (pos2(x + 2.0, top), egui::Align2::LEFT_TOP, x + 2.0),
        };
        if left < taken + LABEL_GAP {
            continue;
        }
        taken = left + wide;
        painter.text(at, align, text, font.clone(), cx.theme.text_tertiary);
    }
}

impl ViewComponent for Lanes {
    fn id(&self) -> &'static str {
        "view.lanes"
    }

    fn render(
        &self,
        ui: &mut Ui,
        cx: &ViewCx<'_>,
        slice: &ModelSlice,
        _props: &Props<'_>,
        _state: &mut ComponentState,
    ) -> ViewResponse {
        let mut out = ViewResponse::default();
        if states::stateful(ui, cx.theme, slice, cx.empty_hint) {
            return out;
        }
        let Some(clips) = clips_of(slice) else {
            states::unsupported(ui, cx.theme, self.id(), slice);
            return out;
        };
        if clips.is_empty() {
            states::empty(ui, cx.theme, cx.empty_hint);
            return out;
        }
        let mut lanes: Vec<&str> = Vec::new();
        for clip in &clips {
            if !lanes.contains(&clip.lane.as_str()) {
                lanes.push(&clip.lane);
            }
        }
        let duration_ms = clips
            .iter()
            .map(|clip| clip.start_ms + clip.duration_ms)
            .max()
            .unwrap_or(0)
            .max(MIN_DURATION);
        let theme = cx.theme;
        let width = ui.available_width();
        let height = RULER + lanes.len() as f32 * LANE;
        let (rect, response) = ui.allocate_exact_size(vec2(width, height), Sense::click_and_drag());
        well(ui, theme, rect);
        let span = Span {
            rect: Rect::from_min_max(pos2(rect.left() + LABELS, rect.top()), rect.max),
            duration_ms,
        };
        ruler(ui, cx, &span, rect.top());
        for (row, lane) in lanes.iter().enumerate() {
            let y = rect.top() + RULER + row as f32 * LANE;
            ui.painter().text(
                pos2(rect.left() + 8.0, y + LANE / 2.0),
                egui::Align2::LEFT_CENTER,
                lane,
                theme.font(theme.caption_size),
                theme.text_secondary,
            );
        }
        let drag_key = cx.id.with("clip drag");
        for (at, clip) in clips.iter().enumerate() {
            let row = lanes
                .iter()
                .position(|lane| *lane == clip.lane)
                .unwrap_or(0);
            let y = rect.top() + RULER + row as f32 * LANE;
            let mut bar = Rect::from_x_y_ranges(
                span.x(clip.start_ms)
                    ..=span
                        .x(clip.start_ms + clip.duration_ms)
                        .max(span.x(clip.start_ms) + 4.0),
                y + 3.0..=y + LANE - 3.0,
            );
            let hit = ui.interact(bar, cx.id.with(("clip", at)), Sense::click_and_drag());
            if cx.needs.reorder && hit.dragged_by(PointerButton::Primary) {
                let moved = ui
                    .ctx()
                    .data(|data| data.get_temp::<f32>(drag_key))
                    .unwrap_or(0.0)
                    + hit.drag_delta().x;
                ui.ctx().data_mut(|data| data.insert_temp(drag_key, moved));
                bar = bar.translate(vec2(moved, 0.0));
            }
            if cx.needs.reorder && hit.drag_stopped_by(PointerButton::Primary) {
                let moved = ui
                    .ctx()
                    .data(|data| data.get_temp::<f32>(drag_key))
                    .unwrap_or(0.0);
                ui.ctx().data_mut(|data| data.remove::<f32>(drag_key));
                let start = span.ms(span.x(clip.start_ms) + moved) as f64;
                out.placed = Some(FieldEdit {
                    item: clip.item.clone(),
                    path: clip.start_path.clone(),
                    value: json!(((start / SNAP_MS).round() * SNAP_MS) as u64),
                });
            }
            let picked = cx.selected.contains(&clip.key);
            let fill = theme.series(row);
            ui.painter().rect_filled(
                bar,
                4.0,
                fill.gamma_multiply(if picked { 0.9 } else { 0.55 }),
            );
            if picked {
                ui.painter().rect_stroke(
                    bar,
                    4.0,
                    Stroke::new(2.0, theme.accent),
                    egui::StrokeKind::Outside,
                );
            }
            ui.painter().with_clip_rect(bar).text(
                bar.left_center() + vec2(6.0, 0.0),
                egui::Align2::LEFT_CENTER,
                &clip.title,
                theme.font(theme.caption_size),
                theme.text,
            );
            let name = clip.title.clone();
            hit.widget_info(move || {
                egui::WidgetInfo::selected(egui::Role::Button, true, picked, name.clone())
            });
            if hit.clicked() {
                out.clicked = Some(clip.key.clone());
            }
        }
        overlays(ui, cx, &span, rect.top() + RULER);
        gestures(ui, cx, &response, &span, &mut out);
        out.timeline = Some(Timeline {
            duration_ms,
            step_ms: 100,
        });
        out
    }
}

/// A waveform (or a line while there is none) across `rect`.
fn waveform(ui: &mut Ui, cx: &ViewCx<'_>, rect: Rect, peaks: Option<&[f32]>) {
    let painter = ui.painter();
    let middle = rect.center().y;
    let Some(peaks) = peaks.filter(|peaks| !peaks.is_empty()) else {
        painter.hline(rect.x_range(), middle, Stroke::new(1.0, cx.theme.hairline));
        note(ui, cx.theme, rect, NO_WAVE);
        return;
    };
    let step = rect.width() / peaks.len() as f32;
    for (at, peak) in peaks.iter().enumerate() {
        let x = rect.left() + (at as f32 + 0.5) * step;
        let half = peak.clamp(0.0, 1.0) * (rect.height() / 2.0 - 4.0) + 0.5;
        painter.vline(
            x,
            middle - half..=middle + half,
            Stroke::new((step * 0.6).max(1.0), cx.theme.info),
        );
    }
}

/// A sound or video's timeline strip `height` tall: its waveform when
/// there is one, the playhead, the selected range, and the gestures.
pub(crate) fn strip(
    ui: &mut Ui,
    cx: &ViewCx<'_>,
    (item, slot): (&str, &str),
    duration_ms: u64,
    height: f32,
    out: &mut ViewResponse,
) {
    let (rect, response) =
        ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::click_and_drag());
    well(ui, cx.theme, rect);
    let buckets = (rect.width() / 3.0).max(1.0) as usize;
    let peaks = (height >= MIN_WAVE)
        .then(|| cx.host.waveform(item, slot, buckets))
        .flatten();
    if height >= MIN_WAVE {
        waveform(ui, cx, rect, peaks.as_deref());
    }
    let span = Span {
        rect,
        duration_ms: duration_ms.max(1),
    };
    overlays(ui, cx, &span, rect.top());
    gestures(ui, cx, &response, &span, out);
    let name = format!("Timeline, {}", clock(duration_ms));
    response.widget_info(move || egui::WidgetInfo::labeled(egui::Role::Slider, true, name.clone()));
    out.timeline = Some(Timeline {
        duration_ms,
        step_ms: 100,
    });
}

/// How long the file in `slot` of `item` runs: the host's word, else its
/// `duration_ms` field.
pub(crate) fn duration_of(cx: &ViewCx<'_>, item: &panel_spec::slice::SliceItem, slot: &str) -> u64 {
    cx.host
        .duration_ms(&item.key, slot)
        .or_else(|| item.fields.get("duration_ms").and_then(Value::as_u64))
        .unwrap_or(0)
}

impl ViewComponent for Audio {
    fn id(&self) -> &'static str {
        "view.audio"
    }

    fn render(
        &self,
        ui: &mut Ui,
        cx: &ViewCx<'_>,
        slice: &ModelSlice,
        _props: &Props<'_>,
        _state: &mut ComponentState,
    ) -> ViewResponse {
        let mut out = ViewResponse::default();
        if states::stateful(ui, cx.theme, slice, cx.empty_hint) {
            return out;
        }
        let Some((item, part)) = slot_file(slice, "audio/") else {
            states::unsupported(ui, cx.theme, self.id(), slice);
            return out;
        };
        let part = part.as_ref();
        if !is_made(part) {
            let (rect, _) =
                ui.allocate_exact_size(vec2(ui.available_width(), WAVE), Sense::hover());
            well(ui, cx.theme, rect);
            note(ui, cx.theme, rect, NOT_MADE);
            return out;
        }
        let duration = duration_of(cx, item, &part.slot);
        let height = wave_height(ui.available_height(), cx.fill);
        strip(ui, cx, (&item.key, &part.slot), duration, height, &mut out);
        ui.label(
            egui::RichText::new(format!(
                "{} · {} / {}",
                file_name(part),
                clock(cx.playback.position_ms.min(duration)),
                clock(duration)
            ))
            .size(cx.theme.caption_size)
            .color(cx.theme.text_secondary),
        );
        out
    }
}

#[cfg(test)]
mod tests;
