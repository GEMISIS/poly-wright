//! The interactive widgets views and packs draw with, in plain egui: the
//! host's look comes through egui's style and the [`crate::Theme`]. Each
//! draws one control and returns its [`Response`]; the caller reads
//! `clicked`, `changed` and [`settled`] from it. Every control labels
//! itself for screen readers with the label it is given.

use egui::{Id, Response, Ui};

/// How prominent a button is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ButtonStyle {
    /// The main action.
    Primary,
    /// An ordinary action.
    #[default]
    Secondary,
    /// No frame, like a link.
    Plain,
}

/// What screen readers call a dropdown with no label.
pub const CHOICE: &str = "Choice";

/// What screen readers call a text field with neither a label nor a
/// placeholder.
pub const UNNAMED_TEXT: &str = "Text";

/// Whether an edit is finished: focus left the field, or a drag ended.
/// Text, number and slider edits are committed when they settle, never on
/// every keystroke.
pub fn settled(response: &Response) -> bool {
    response.lost_focus() || response.drag_stopped()
}

/// A push button; `clicked` is a press. A disabled one cannot be pressed.
pub fn button(ui: &mut Ui, label: &str, style: ButtonStyle, enabled: bool) -> Response {
    let button = egui::Button::new(label).frame(style != ButtonStyle::Plain);
    let button = match style {
        ButtonStyle::Primary => button.fill(ui.visuals().selection.bg_fill),
        ButtonStyle::Secondary | ButtonStyle::Plain => button,
    };
    // A button keeps its label on one line: in a wrapping row it moves to
    // the next line when it doesn't fit, rather than squeezing in.
    let wrap = ui.style().wrap_mode;
    ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
    let response = ui.add_enabled(enabled, button);
    ui.style_mut().wrap_mode = wrap;
    response
}

/// An on/off switch; `changed` when flipped.
pub fn toggle(ui: &mut Ui, label: &str, on: &mut bool) -> Response {
    ui.checkbox(on, label)
}

/// What a number control needs beyond its value.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct NumberSpec<'a> {
    /// What it is called.
    pub label: &'a str,
    /// The least allowed.
    pub min: Option<f64>,
    /// The most allowed.
    pub max: Option<f64>,
    /// The increment of a slider.
    pub step: Option<f64>,
    /// A slider rather than a field (only with both bounds).
    pub slider: bool,
    /// Whole numbers only.
    pub integer: bool,
    /// A unit shown after it.
    pub unit: Option<&'a str>,
}

/// A number field or slider; `changed` while the user edits it.
pub fn number(ui: &mut Ui, spec: &NumberSpec<'_>, value: &mut f64) -> Response {
    let unit = spec.unit.map(|unit| format!(" {unit}")).unwrap_or_default();
    ui.horizontal_wrapped(|ui| {
        let name = ui.label(spec.label);
        let response = match (spec.slider, spec.min, spec.max) {
            (true, Some(min), Some(max)) => {
                let slider = egui::Slider::new(value, min..=max).suffix(unit);
                let slider = match spec.step.or(spec.integer.then_some(1.0)) {
                    Some(step) => slider.step_by(step),
                    None => slider,
                };
                ui.add(slider)
            }
            _ => {
                let low = spec.min.unwrap_or(f64::NEG_INFINITY);
                let high = spec.max.unwrap_or(f64::INFINITY);
                let field = egui::DragValue::new(value)
                    .range(low..=high)
                    .speed(spec.step.unwrap_or(1.0))
                    .suffix(unit);
                let field = match spec.integer {
                    true => field.fixed_decimals(0),
                    false => field,
                };
                ui.add(field)
            }
        };
        response.labelled_by(name.id)
    })
    .inner
}

/// A text field; `changed` on every edit, `lost_focus` on commit. Several
/// lines when `multiline`, growing with its text up to a cap.
pub fn text_field(
    ui: &mut Ui,
    id: Id,
    label: &str,
    placeholder: &str,
    multiline: bool,
    text: &mut String,
) -> Response {
    ui.vertical(|ui| {
        let name = (!label.is_empty()).then(|| ui.label(label));
        let edit = match multiline {
            true => egui::TextEdit::multiline(text).desired_rows(4),
            false => egui::TextEdit::singleline(text),
        };
        let edit = edit
            .id(id)
            .hint_text(placeholder)
            .desired_width(f32::INFINITY);
        let response = match multiline {
            true => {
                let cap = ui.text_style_height(&egui::TextStyle::Body) * 14.0;
                egui::ScrollArea::vertical()
                    .id_salt(id.with("scroll"))
                    .max_height(cap)
                    .auto_shrink([false, true])
                    .show(ui, |ui| ui.add(edit))
                    .inner
            }
            false => ui.add(edit),
        };
        match name {
            Some(name) => response.labelled_by(name.id),
            None => {
                let text = if placeholder.is_empty() {
                    UNNAMED_TEXT.to_owned()
                } else {
                    placeholder.to_owned()
                };
                response.widget_info(move || {
                    egui::WidgetInfo::labeled(egui::Role::TextInput, true, text.clone())
                });
                response
            }
        }
    })
    .inner
}

/// A dropdown; `changed` when the user picked an option.
pub fn select(
    ui: &mut Ui,
    id: Id,
    label: &str,
    options: &[String],
    selected: &mut Option<usize>,
) -> Response {
    let shown = selected
        .and_then(|at| options.get(at))
        .cloned()
        .unwrap_or_default();
    let mut picked = None;
    let draw = |ui: &mut Ui| {
        let name = (!label.is_empty()).then(|| ui.label(label));
        let combo = egui::ComboBox::from_id_salt(id)
            .selected_text(shown)
            .show_ui(ui, |ui| {
                for (at, option) in options.iter().enumerate() {
                    if ui.selectable_label(*selected == Some(at), option).clicked() {
                        picked = Some(at);
                    }
                }
            })
            .response;
        match name {
            Some(name) => combo.labelled_by(name.id),
            None => {
                let enabled = ui.is_enabled();
                combo.widget_info(|| {
                    egui::WidgetInfo::labeled(egui::Role::ComboBox, enabled, CHOICE)
                });
                combo
            }
        }
    };
    let mut response = ui.vertical(draw).inner;
    if let Some(at) = picked.filter(|at| *selected != Some(*at)) {
        *selected = Some(at);
        response.mark_changed();
    }
    response
}

/// A multi-select: a chip for each of `options`, lit where `picked`;
/// `changed` when the user flipped one.
pub fn chips(
    ui: &mut Ui,
    id: Id,
    label: &str,
    options: &[String],
    picked: &mut [bool],
) -> Response {
    let shown = ui.push_id(id, |ui| {
        ui.vertical(|ui| {
            ui.label(label);
            ui.horizontal_wrapped(|ui| {
                let mut flipped = None;
                for (at, option) in options.iter().enumerate() {
                    if ui.selectable_label(picked[at], option).clicked() {
                        flipped = Some(at);
                    }
                }
                flipped
            })
            .inner
        })
        .inner
    });
    let mut response = shown.response;
    if let Some(at) = shown.inner {
        picked[at] = !picked[at];
        response.mark_changed();
    }
    response
}

/// A row of tabs; `changed` when the user picked one.
pub fn tabs(ui: &mut Ui, id: Id, labels: &[String], selected: &mut usize) -> Response {
    let shown = ui.push_id(id, |ui| {
        // Onto more lines when they don't fit on one.
        ui.horizontal_wrapped(|ui| {
            let mut picked = None;
            for (at, label) in labels.iter().enumerate() {
                if ui.selectable_label(*selected == at, label).clicked() {
                    picked = Some(at);
                }
            }
            picked
        })
    });
    let mut response = shown.response;
    if let Some(at) = shown.inner.inner.filter(|at| at != selected) {
        *selected = at;
        response.mark_changed();
    }
    response
}

#[cfg(test)]
mod tests;
