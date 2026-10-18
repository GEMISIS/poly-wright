//! Every interactive control in the shell.
//!
//! Controls are built only through this module, so each one acknowledges
//! input the same way and in the same frame:
//!
//! - hover and press visuals (egui's, tuned by the theme);
//! - a pointing-hand cursor on hover;
//! - a short accent pulse after it fires, whether a click, a key or a
//!   keyboard shortcut fired it;
//! - a sound cue, queued in a [`Feedback`] that the shell plays at the end of
//!   the frame unless sound is muted.
//!
//! Labels must be ASCII: the shell ships only egui's default fonts.

use std::ops::RangeInclusive;

use eframe::egui::{
    self, CursorIcon, KeyboardShortcut, ModifierNames, Response, RichText, Role, Sense, Stroke,
    StrokeKind, Ui, WidgetInfo, collapsing_header::CollapsingState,
};
use polywright_audio::Cue;

use crate::theme;

/// How long the post-click pulse takes to fade, in seconds.
pub const PULSE_SECS: f32 = 0.3;

/// How thick the post-click pulse's ring is, in points. No other outline in
/// the theme is this thick, so the ring is easy to tell apart.
pub const PULSE_WIDTH: f32 = 2.0;

/// The sound cues queued during one frame.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Feedback {
    cues: Vec<Cue>,
}

impl Feedback {
    /// Queue `cue` to play at the end of the frame.
    pub fn push(&mut self, cue: Cue) {
        self.cues.push(cue);
    }

    /// The cues queued so far, oldest first.
    pub fn cues(&self) -> &[Cue] {
        &self.cues
    }

    /// Remove and return every queued cue.
    pub fn take(&mut self) -> Vec<Cue> {
        std::mem::take(&mut self.cues)
    }
}

/// A push button that clicks when pressed.
pub fn button(ui: &mut Ui, feedback: &mut Feedback, text: &str) -> Response {
    cue_button(ui, feedback, text, Cue::Click)
}

/// A push button that plays `cue` instead of a click, such as the debug
/// window's buttons for auditioning each cue.
pub fn cue_button(ui: &mut Ui, feedback: &mut Feedback, text: &str, cue: Cue) -> Response {
    let response = ui.add(egui::Button::new(text));
    let fired = response.clicked();
    acknowledge(ui, feedback, response, cue, fired)
}

/// A button that shows whether it is the current choice, such as an entry in
/// the Views list.
pub fn selectable(ui: &mut Ui, feedback: &mut Feedback, selected: bool, text: &str) -> Response {
    let response = ui.add(egui::Button::selectable(selected, text));
    let fired = response.clicked();
    acknowledge(ui, feedback, response, Cue::Click, fired)
}

/// A compact toolbar button that shows `icon` (short ASCII text, such as
/// `60%`, styled as the caller likes) with no frame until hovered. `name`
/// says what it does: it is the tooltip and the name screen readers and tests
/// find it by, while `icon`'s text is its accessible value.
pub fn icon_button(ui: &mut Ui, feedback: &mut Feedback, icon: RichText, name: &str) -> Response {
    let value = icon.text().to_string();
    let response = ui.add(egui::Button::new(icon).frame_when_inactive(false));
    let enabled = ui.is_enabled();
    response.widget_info(|| WidgetInfo {
        current_text_value: Some(value.clone()),
        ..WidgetInfo::labeled(Role::Button, enabled, name)
    });
    let response = response.on_hover_text(name);
    let fired = response.clicked();
    acknowledge(ui, feedback, response, Cue::Click, fired)
}

/// An on/off switch labelled `text`. Clicking flips `on` and plays the
/// matching toggle cue.
pub fn toggle(ui: &mut Ui, feedback: &mut Feedback, on: &mut bool, text: &str) -> Response {
    switch(ui, feedback, on, text, false)
}

/// An on/off switch labelled `text` that any of `shortcuts` flips too.
///
/// A shortcut acts exactly like a click, wherever the pointer is: it flips
/// `on`, plays the matching toggle cue and pulses the switch. The tooltip
/// names the shortcuts, so they can be discovered. Use
/// [`egui::Modifiers::COMMAND`] for Cmd on macOS and Ctrl elsewhere.
pub fn shortcut_toggle(
    ui: &mut Ui,
    feedback: &mut Feedback,
    on: &mut bool,
    text: &str,
    shortcuts: &[KeyboardShortcut],
) -> Response {
    let pressed = ui.input_mut(|input| {
        shortcuts
            .iter()
            .any(|shortcut| input.consume_shortcut(shortcut))
    });
    let keys = shortcut_text(shortcuts, ui.ctx().os().is_mac());
    switch(ui, feedback, on, text, pressed).on_hover_text(format!("Shortcut: {keys}"))
}

/// `shortcuts` in words, such as `F12 or Ctrl+Shift+D`, spelled the way the
/// platform does (`Shift+Cmd+D` on a Mac) and always in ASCII.
pub(crate) fn shortcut_text(shortcuts: &[KeyboardShortcut], is_mac: bool) -> String {
    shortcuts
        .iter()
        .map(|shortcut| shortcut.format(&ModifierNames::NAMES, is_mac))
        .collect::<Vec<_>>()
        .join(" or ")
}

/// The on/off switch behind [`toggle`] and [`shortcut_toggle`]: a click, or
/// `pressed`, flips it.
fn switch(
    ui: &mut Ui,
    feedback: &mut Feedback,
    on: &mut bool,
    text: &str,
    pressed: bool,
) -> Response {
    let spacing = ui.spacing();
    let gap = spacing.item_spacing.x;
    let track_height = (spacing.interact_size.y * 0.75).round();
    let track = egui::vec2((track_height * 1.75).round(), track_height);
    let padding_y = spacing.button_padding.y;
    let min_height = spacing.interact_size.y;
    let galley = egui::WidgetText::from(text).into_galley(
        ui,
        Some(egui::TextWrapMode::Extend),
        f32::INFINITY,
        egui::TextStyle::Button,
    );
    // As tall as a button with the same text, so a row of mixed controls
    // lines up.
    let size = egui::vec2(
        track.x + gap + galley.size().x,
        min_height.max(galley.size().y + 2.0 * padding_y),
    );
    let (rect, mut response) = ui.allocate_exact_size(size, Sense::click());
    let fired = response.clicked() || pressed;
    if fired {
        *on = !*on;
        response.mark_changed();
    }
    let state = *on;
    let enabled = ui.is_enabled();
    response.widget_info(|| WidgetInfo::selected(Role::Switch, enabled, state, text));

    let how_on = ui.ctx().animate_bool_responsive(response.id, state);
    let palette = theme::palette(ui.visuals());
    let visuals = ui.style().interact(&response);
    let track_rect = egui::Rect::from_center_size(
        egui::pos2(rect.left() + track.x / 2.0, rect.center().y),
        track,
    );
    let radius = track.y / 2.0;
    let painter = ui.painter();
    painter.rect(
        track_rect,
        radius,
        palette.track_off.lerp_to_gamma(palette.accent, how_on),
        visuals.bg_stroke,
        StrokeKind::Inside,
    );
    let knob_x = egui::lerp(
        (track_rect.left() + radius)..=(track_rect.right() - radius),
        how_on,
    );
    painter.circle_filled(
        egui::pos2(knob_x, track_rect.center().y),
        radius - 3.0 + visuals.expansion,
        palette.knob,
    );
    let text_pos = egui::pos2(
        track_rect.right() + gap,
        rect.center().y - galley.size().y / 2.0,
    );
    painter.galley(text_pos, galley, visuals.text_color());

    let cue = if state { Cue::ToggleOn } else { Cue::ToggleOff };
    acknowledge(ui, feedback, response, cue, fired)
}

/// A horizontal slider labelled `text`. It clicks once for each change the
/// user makes, at the value they chose, so a volume slider previews the
/// volume it was set to: a drag or a click clicks when the pointer lets go,
/// never while it moves, and an arrow key or a screen reader's step clicks
/// at once.
pub fn slider(
    ui: &mut Ui,
    feedback: &mut Feedback,
    value: &mut f32,
    range: RangeInclusive<f32>,
    text: &str,
) -> Response {
    let response = ui.add(egui::Slider::new(value, range).text(text).show_value(false));
    // A slider is dragged from the moment the pointer presses it, so a
    // change while it is not dragged came from the keyboard or a screen
    // reader.
    let fired = response.drag_stopped() || (response.changed() && !response.dragged());
    acknowledge(ui, feedback, response, Cue::Click, fired)
}

/// A collapsing section headed `text`. Clicking the header opens or closes
/// it, playing the matching toggle cue and pulsing the header, and
/// `add_body` draws the contents while it is open.
pub fn collapsing(
    ui: &mut Ui,
    feedback: &mut Feedback,
    text: &str,
    add_body: &mut dyn FnMut(&mut Ui),
) -> Response {
    let response = egui::CollapsingHeader::new(text)
        .show(ui, add_body)
        .header_response;
    let fired = response.clicked();
    // The header keeps whether it is open under its own id, already flipped
    // by this frame's click.
    let open = CollapsingState::load_with_default_open(ui.ctx(), response.id, false).is_open();
    let cue = if open { Cue::ToggleOn } else { Cue::ToggleOff };
    acknowledge(ui, feedback, response, cue, fired)
}

/// The acknowledgement every control shares: the pulse, the cue, and the
/// pointing hand.
fn acknowledge(
    ui: &Ui,
    feedback: &mut Feedback,
    response: Response,
    cue: Cue,
    fired: bool,
) -> Response {
    pulse(ui, &response, fired);
    if fired {
        feedback.push(cue);
    }
    response.on_hover_cursor(CursorIcon::PointingHand)
}

/// Paint the fading accent ring that follows a click. It starts at full
/// strength on the frame the control fires and fades over [`PULSE_SECS`],
/// growing slightly as it goes.
fn pulse(ui: &Ui, response: &Response, fired: bool) {
    let ctx = ui.ctx();
    let id = response.id.with("polywright-pulse");
    let strength = if fired {
        ctx.request_repaint();
        ctx.animate_value_with_time(id, 1.0, 0.0)
    } else {
        ctx.animate_value_with_time(id, 0.0, PULSE_SECS)
    };
    if strength > 0.0 {
        let accent = theme::palette(ui.visuals()).accent;
        let grow = 1.0 + 3.0 * (1.0 - strength);
        ui.painter().rect_stroke(
            response.rect.expand(grow),
            ui.visuals().widgets.inactive.corner_radius,
            Stroke::new(PULSE_WIDTH, accent.gamma_multiply(strength)),
            StrokeKind::Outside,
        );
    }
}

#[cfg(test)]
pub(crate) mod tests;
