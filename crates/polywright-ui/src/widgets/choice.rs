//! Controls that choose: switches, checkboxes, radio buttons, segmented
//! controls, chips and sliders.
//!
//! ```ignore
//! toggle(ui, &mut prefs.background_chime, "Play a sound when background work finishes");
//! checkbox(ui, &mut share, "Also use this key for specialists");
//! if radio(ui, chosen == 0, "Default", "Use OpenRouter by default").clicked() { .. }
//! segmented(ui, &mut tab, &["Chat", "Tasks"], "Drawer tab");
//! let running = SegmentNote { text: "2 running", tone: Tone::Info, pulsing: true };
//! segmented_with(ui, &mut tab, &[Segment { label: "Tasks", note: Some(running) }], "Tab");
//! if chip(ui, "Electron", chosen == 1, "Preferred stack: Electron").clicked() { .. }
//! slider(ui, &mut prefs.volume, 0.0..=1.0, "Volume");
//! ```

use std::ops::RangeInclusive;

use eframe::egui::{
    Color32, CornerRadius, Key, Rect, Response, Role, Sense, Stroke, StrokeKind, Ui, Vec2,
    WidgetInfo, WidgetText, pos2, vec2,
};

use super::{Size, blend, ease, focus_ring, hand};
use crate::icons::{self, Icon};
use crate::theme::{Text, Tone, Weight, colors, font, motion, radius};

/// The on/off switch's track.
const TRACK: Vec2 = vec2(34.0, 20.0);

/// An iOS-style on/off switch with `label` beside it. Clicking flips `on`.
pub fn toggle(ui: &mut Ui, on: &mut bool, label: &str) -> Response {
    switch_with(ui, on, label, true)
}

/// The same switch with no visible label, for rows that show the label
/// themselves; `name` is what screen readers call it.
pub fn switch(ui: &mut Ui, on: &mut bool, name: &str) -> Response {
    switch_with(ui, on, name, false)
}

fn switch_with(ui: &mut Ui, on: &mut bool, label: &str, show_label: bool) -> Response {
    let p = colors(ui);
    // On one line beside the switch when it fits, else wrapped beside it.
    let room = (ui.available_width() - TRACK.x - 10.0).max(0.0);
    let galley = show_label.then(|| {
        WidgetText::from(Text::Body.rich(label)).into_galley(
            ui,
            Some(eframe::egui::TextWrapMode::Wrap),
            room,
            Text::Body.font(),
        )
    });
    let label_width = galley.as_ref().map_or(0.0, |g| g.size().x + 10.0);
    let label_height = galley.as_ref().map_or(0.0, |g| g.size().y);
    let size = vec2(
        TRACK.x + label_width,
        Size::Small.height().max(label_height),
    );
    let enabled = ui.is_enabled();
    let (rect, mut response) = ui.allocate_exact_size(size, Sense::click());
    if response.clicked() {
        *on = !*on;
        response.mark_changed();
    }
    let state = *on;
    response.widget_info(|| WidgetInfo::selected(Role::Switch, enabled, state, label));
    let how_on = ui
        .ctx()
        .animate_bool_with_time(response.id, state, motion::HOVER);
    let ease = ease(ui, &response);
    let track = Rect::from_center_size(pos2(rect.left() + TRACK.x / 2.0, rect.center().y), TRACK);
    let off = blend(ease, p.border, p.border_strong, p.border_strong);
    let on_color = if enabled {
        p.accent
    } else {
        p.accent.gamma_multiply(0.35)
    };
    let corner = CornerRadius::same(radius::PILL);
    ui.painter()
        .rect_filled(track, corner, off.lerp_to_gamma(on_color, how_on));
    let knob_r = TRACK.y / 2.0 - 2.0;
    let x = eframe::egui::lerp(
        (track.left() + knob_r + 2.0)..=(track.right() - knob_r - 2.0),
        how_on,
    );
    let knob = pos2(x, track.center().y);
    ui.painter()
        .circle_filled(knob + vec2(0.0, 0.5), knob_r + 0.5, p.knob_shadow);
    ui.painter().circle_filled(knob, knob_r, p.knob);
    focus_ring(ui, &response, track, corner);
    if let Some(galley) = galley {
        let color = if enabled { p.text } else { p.text_disabled };
        ui.painter().galley(
            pos2(
                track.right() + 10.0,
                rect.center().y - galley.size().y / 2.0,
            ),
            galley,
            color,
        );
    }
    hand(ui, response)
}

/// A checkbox with `label` beside it. Clicking flips `checked`.
pub fn checkbox(ui: &mut Ui, checked: &mut bool, label: &str) -> Response {
    let p = colors(ui);
    let galley = WidgetText::from(Text::Body.rich(label)).into_galley(
        ui,
        Some(eframe::egui::TextWrapMode::Extend),
        f32::INFINITY,
        Text::Body.font(),
    );
    let box_side = 16.0;
    let size = vec2(box_side + 8.0 + galley.size().x, Size::Small.height());
    let enabled = ui.is_enabled();
    let (rect, mut response) = ui.allocate_exact_size(size, Sense::click());
    if response.clicked() {
        *checked = !*checked;
        response.mark_changed();
    }
    let state = *checked;
    response.widget_info(|| WidgetInfo::selected(Role::CheckBox, enabled, state, label));
    let ease = ease(ui, &response);
    let square = Rect::from_center_size(
        pos2(rect.left() + box_side / 2.0, rect.center().y),
        Vec2::splat(box_side),
    );
    let corner = CornerRadius::same(4);
    if state {
        let fill = if enabled {
            blend(ease, p.accent, p.accent_hover, p.accent_pressed)
        } else {
            p.accent.gamma_multiply(0.35)
        };
        ui.painter().rect_filled(square, corner, fill);
        icons::paint(ui.painter(), square.shrink(2.5), Icon::Check, p.on_accent);
    } else {
        let border = blend(ease, p.border_strong, p.text_tertiary, p.text_tertiary);
        ui.painter().rect(
            square,
            corner,
            p.inset,
            Stroke::new(1.0, border),
            StrokeKind::Inside,
        );
    }
    focus_ring(ui, &response, square, corner);
    let color = if enabled { p.text } else { p.text_disabled };
    ui.painter().galley(
        pos2(
            square.right() + 8.0,
            rect.center().y - galley.size().y / 2.0,
        ),
        galley,
        color,
    );
    hand(ui, response)
}

/// A radio button: one choice of a set, with `label` beside it and `name`
/// for assistive technology. It does not change anything itself: the
/// caller chooses it when the response is clicked.
pub fn radio(ui: &mut Ui, selected: bool, label: &str, name: &str) -> Response {
    let p = colors(ui);
    let galley = WidgetText::from(Text::Callout.rich(label)).into_galley(
        ui,
        Some(eframe::egui::TextWrapMode::Extend),
        f32::INFINITY,
        Text::Callout.font(),
    );
    let side = 16.0;
    let size = vec2(side + 6.0 + galley.size().x, Size::Small.height());
    let enabled = ui.is_enabled();
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    response.widget_info(|| WidgetInfo::selected(Role::RadioButton, enabled, selected, name));
    let ease = ease(ui, &response);
    let center = pos2(rect.left() + side / 2.0, rect.center().y);
    let circle = Rect::from_center_size(center, Vec2::splat(side));
    if selected {
        let fill = match enabled {
            true => blend(ease, p.accent, p.accent_hover, p.accent_pressed),
            false => p.accent.gamma_multiply(0.35),
        };
        ui.painter().circle_filled(center, side / 2.0, fill);
        ui.painter().circle_filled(center, 3.0, p.on_accent);
    } else {
        let border = blend(ease, p.border_strong, p.text_tertiary, p.text_tertiary);
        ui.painter()
            .circle(center, side / 2.0 - 0.5, p.inset, Stroke::new(1.0, border));
    }
    focus_ring(ui, &response, circle, CornerRadius::same(8));
    let color = if enabled {
        p.text_secondary
    } else {
        p.text_disabled
    };
    ui.painter().galley(
        pos2(
            circle.right() + 6.0,
            rect.center().y - galley.size().y / 2.0,
        ),
        galley,
        color,
    );
    hand(ui, response)
}

/// A segmented control: one choice of several, shown side by side in a
/// track, such as Chat | Tasks. Clicking a segment sets `selected` to its
/// index. Each segment is named by its label; the group by `name`.
pub fn segmented(ui: &mut Ui, selected: &mut usize, labels: &[&str], name: &str) -> Response {
    let segments: Vec<Segment<'_>> = labels
        .iter()
        .map(|label| Segment { label, note: None })
        .collect();
    segmented_with(ui, selected, &segments, name)
}

/// One segment of [`segmented_with`]: its label, and a quiet note after it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Segment<'a> {
    /// The label, such as `Tasks`.
    pub label: &'a str,
    /// What it notes, if anything, such as how many tasks are running.
    pub note: Option<SegmentNote<'a>>,
}

/// A segment's note: a small dot in its tone, then a few words. The words
/// take the tone only when it asks for the user (warning or danger);
/// otherwise they stay quiet.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SegmentNote<'a> {
    /// The words, such as `1 running`.
    pub text: &'a str,
    /// The dot's tone.
    pub tone: Tone,
    /// Whether the dot breathes, while something runs.
    pub pulsing: bool,
}

/// The space between a segment's label and its note's dot.
const NOTE_GAP: f32 = 8.0;
/// The note's dot, across.
const NOTE_DOT: f32 = 6.0;
/// The space between the note's dot and its words.
const NOTE_DOT_GAP: f32 = 5.0;

/// [`segmented`] whose segments may carry a note after their label, such as
/// Tasks with a pulsing dot and "1 running". A segment with a note is named
/// its label and note, such as `Tasks, 1 running`, for screen readers and
/// tests.
pub fn segmented_with(
    ui: &mut Ui,
    selected: &mut usize,
    segments: &[Segment<'_>],
    name: &str,
) -> Response {
    let p = colors(ui);
    let pad = 12.0;
    let galley = |ui: &Ui, text: &str, size: f32| {
        WidgetText::from(text).into_galley(
            ui,
            Some(eframe::egui::TextWrapMode::Extend),
            f32::INFINITY,
            font(size, Weight::Medium),
        )
    };
    let galleys: Vec<_> = segments
        .iter()
        .map(|segment| galley(ui, segment.label, 13.0))
        .collect();
    let notes: Vec<_> = segments
        .iter()
        .map(|segment| segment.note.map(|note| (note, galley(ui, note.text, 11.0))))
        .collect();
    let widths: Vec<f32> = galleys
        .iter()
        .zip(&notes)
        .map(|(g, note)| {
            let note = note.as_ref().map_or(0.0, |(_, words)| {
                NOTE_GAP + NOTE_DOT + NOTE_DOT_GAP + words.size().x
            });
            g.size().x + note + 2.0 * pad
        })
        .collect();
    let total = widths.iter().sum::<f32>() + 4.0;
    let (rect, mut group) =
        ui.allocate_exact_size(vec2(total, Size::Small.height()), Sense::hover());
    group.widget_info(|| WidgetInfo::labeled(Role::RadioGroup, true, name));
    let corner = CornerRadius::same(radius::CONTROL);
    ui.painter().rect_filled(rect, corner, p.inset);
    ui.painter().rect_stroke(
        rect,
        corner,
        Stroke::new(1.0, p.hairline),
        StrokeKind::Inside,
    );
    let mut x = rect.left() + 2.0;
    let enabled = ui.is_enabled();
    let parts = galleys.into_iter().zip(notes).zip(widths);
    for (index, ((galley, note), width)) in parts.enumerate() {
        let segment =
            Rect::from_min_size(pos2(x, rect.top() + 2.0), vec2(width, rect.height() - 4.0));
        x += width;
        let id = group.id.with(index);
        let response = ui.interact(segment, id, Sense::click());
        let is_selected = *selected == index;
        let label = match &note {
            Some((note, _)) => format!("{}, {}", segments[index].label, note.text),
            None => segments[index].label.to_string(),
        };
        response
            .widget_info(|| WidgetInfo::selected(Role::RadioButton, enabled, is_selected, &label));
        if response.clicked() && !is_selected {
            *selected = index;
            group.mark_changed();
        }
        let ease = ease(ui, &response);
        let inner = CornerRadius::same(radius::CONTROL - 2);
        if *selected == index {
            ui.painter().rect(
                segment,
                inner,
                p.raised_hover,
                Stroke::new(1.0, p.border),
                StrokeKind::Inside,
            );
        } else {
            let fill = blend(
                ease,
                Color32::TRANSPARENT,
                p.raised.gamma_multiply(0.6),
                p.raised,
            );
            ui.painter().rect_filled(segment, inner, fill);
        }
        focus_ring(ui, &response, segment, inner);
        let color = if *selected == index {
            p.text
        } else {
            p.text_secondary
        };
        let content = width - 2.0 * pad;
        let left = segment.center().x - content / 2.0;
        let top = segment.center().y - galley.size().y / 2.0;
        let after = left + galley.size().x;
        ui.painter().galley(pos2(left, top), galley, color);
        if let Some((note, words)) = note {
            let dot = pos2(after + NOTE_GAP + NOTE_DOT / 2.0, segment.center().y);
            super::indicator::paint_dot(ui, dot, NOTE_DOT / 2.0, note.tone, note.pulsing);
            let tone = match note.tone {
                Tone::Warning | Tone::Danger => p.tone(note.tone),
                _ => p.text_secondary,
            };
            let at = pos2(
                after + NOTE_GAP + NOTE_DOT + NOTE_DOT_GAP,
                segment.center().y - words.size().y / 2.0,
            );
            ui.painter().galley(at, words, tone);
        }
        hand(ui, response);
    }
    group
}

/// A choice chip, such as an option of a question. A selected chip has the
/// accent's tint and outline. `name` is what screen readers call it, so two
/// questions can offer the same label.
pub fn chip(ui: &mut Ui, label: &str, selected: bool, name: &str) -> Response {
    let p = colors(ui);
    let galley = WidgetText::from(label).into_galley(
        ui,
        Some(eframe::egui::TextWrapMode::Extend),
        f32::INFINITY,
        font(13.0, Weight::Medium),
    );
    let size = vec2(galley.size().x + 24.0, Size::Small.height() + 2.0);
    let enabled = ui.is_enabled();
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    response.widget_info(|| WidgetInfo::selected(Role::Button, enabled, selected, name));
    let ease = ease(ui, &response);
    let corner = CornerRadius::same(radius::CONTROL);
    let (fill, border, text) = match (selected, enabled) {
        (true, _) => (p.accent_subtle, p.accent, p.accent_text),
        (false, true) => (
            blend(ease, p.raised, p.raised_hover, p.hairline),
            blend(ease, p.border, p.border_strong, p.border_strong),
            p.text,
        ),
        (false, false) => (p.raised, p.hairline, p.text_disabled),
    };
    ui.painter().rect(
        rect,
        corner,
        fill,
        Stroke::new(1.0, border),
        StrokeKind::Inside,
    );
    focus_ring(ui, &response, rect, corner);
    ui.painter()
        .galley(rect.center() - galley.size() / 2.0, galley, text);
    hand(ui, response)
}

/// A horizontal slider over `range`, named `label` for screen readers (the
/// row it sits in shows the label). Dragging or clicking sets `value`; arrow
/// keys step it by a twentieth of the range.
pub fn slider(ui: &mut Ui, value: &mut f32, range: RangeInclusive<f32>, label: &str) -> Response {
    let p = colors(ui);
    let width = ui.available_width().clamp(160.0, 320.0);
    let enabled = ui.is_enabled();
    let (rect, mut response) =
        ui.allocate_exact_size(vec2(width, Size::Small.height()), Sense::click_and_drag());
    let (low, high) = (*range.start(), *range.end());
    let track = Rect::from_center_size(rect.center(), vec2(rect.width() - 16.0, 4.0));
    if let Some(pointer) = response.interact_pointer_pos() {
        let t = ((pointer.x - track.left()) / track.width()).clamp(0.0, 1.0);
        *value = low + t * (high - low);
        response.mark_changed();
    }
    if response.has_focus() {
        let step = (high - low) / 20.0;
        let delta = ui.input(|input| {
            let right = input.key_pressed(Key::ArrowRight) || input.key_pressed(Key::ArrowUp);
            let left = input.key_pressed(Key::ArrowLeft) || input.key_pressed(Key::ArrowDown);
            f32::from(u8::from(right)) - f32::from(u8::from(left))
        });
        if delta != 0.0 {
            *value = (*value + delta * step).clamp(low, high);
            response.mark_changed();
        }
    }
    let shown = *value;
    response.widget_info(|| WidgetInfo::slider(enabled, f64::from(shown), label));
    let t = ((shown - low) / (high - low).max(f32::EPSILON)).clamp(0.0, 1.0);
    let corner = CornerRadius::same(radius::PILL);
    ui.painter().rect_filled(track, corner, p.border);
    let filled = Rect::from_min_max(
        track.min,
        pos2(track.left() + track.width() * t, track.bottom()),
    );
    let accent = if enabled {
        p.accent
    } else {
        p.accent.gamma_multiply(0.35)
    };
    ui.painter().rect_filled(filled, corner, accent);
    let knob = pos2(filled.right(), track.center().y);
    let ease = ease(ui, &response);
    let knob_r = 8.0 + ease.hover;
    ui.painter()
        .circle_filled(knob + vec2(0.0, 1.0), knob_r + 0.5, p.knob_shadow);
    ui.painter()
        .circle(knob, knob_r, p.knob, Stroke::new(1.0, p.border));
    focus_ring(
        ui,
        &response,
        Rect::from_center_size(knob, Vec2::splat(knob_r * 2.0)),
        corner,
    );
    hand(ui, response)
}
