//! pipeui's controls drawn with PolyWright's widgets ([`PipeControls`]), so
//! a pipeui panel looks, sounds (it doesn't) and reads to a screen reader
//! like the rest of the shell; and [`dropdown`], the one control pipeui
//! needs that the shell had no widget for.

use eframe::egui::{Color32, Id, Painter, Popup, Rect, Response, ScrollArea, Sense, Ui};
use pipeui_egui::{ButtonSpec, ButtonStyle, Controls, FieldSpec, NumberSpec};

use super::button::{Button, icon_button, link};
use super::choice::{chip, segmented, slider, toggle};
use super::field::{TextArea, secret_field, text_field};
use super::menu::{Confirm, confirm_popover};
use super::{Size, menu_item};
use crate::icons::{self, Icon};
use crate::theme::{Text, colors, space};

/// What a pipeui confirm popover's button says.
pub const CONFIRM: &str = "Confirm";

/// The shell's icon for a pipeui control's icon name, such as a graph's
/// zoom buttons' `plus`, `minus` and `fit`, and a tree's chevrons, folders
/// and files (every `file-*` kind is the shell's file, tinted by pipeui).
pub(crate) fn icon_named(name: &str) -> Option<Icon> {
    match name {
        "plus" => Some(Icon::Plus),
        "minus" => Some(Icon::Minus),
        "fit" => Some(Icon::Fit),
        "chevron-right" => Some(Icon::ChevronRight),
        "chevron-down" => Some(Icon::ChevronDown),
        "folder" | "folder-open" => Some(Icon::Folder),
        "file" => Some(Icon::File),
        _ if name.starts_with("file-") => Some(Icon::File),
        _ => None,
    }
}

/// The shell's widgets as pipeui's controls.
#[derive(Debug, Clone, Copy, Default)]
pub struct PipeControls;

impl Controls for PipeControls {
    fn button(&self, ui: &mut Ui, spec: &ButtonSpec<'_>) -> Response {
        let icon = spec.icon.and_then(icon_named);
        if let (Some(icon), ButtonStyle::Plain) = (icon, spec.style) {
            let enabled = spec.enabled && !spec.busy;
            return ui
                .add_enabled_ui(enabled, |ui| icon_button(ui, icon, spec.label))
                .inner;
        }
        let button = match spec.style {
            ButtonStyle::Primary => Button::primary(spec.label),
            ButtonStyle::Secondary => Button::secondary(spec.label),
            ButtonStyle::Danger => Button::destructive(spec.label),
            ButtonStyle::Plain => Button::ghost(spec.label),
        };
        let button = match icon {
            Some(icon) => button.icon(icon),
            None => button,
        };
        button
            .size(Size::Small)
            .fit()
            .loading(spec.busy)
            .enabled(spec.enabled && !spec.busy)
            .show(ui)
    }

    fn toggle(&self, ui: &mut Ui, label: &str, on: &mut bool) -> Response {
        toggle(ui, on, label)
    }

    fn number(&self, ui: &mut Ui, spec: &NumberSpec<'_>, value: &mut f64) -> Response {
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = space::S4;
            label(ui, spec.label);
            match (spec.slider, spec.min, spec.max) {
                (true, Some(min), Some(max)) => number_slider(ui, spec, (min, max), value),
                _ => number_field(ui, spec, value),
            }
        })
        .inner
    }

    fn text_field(&self, ui: &mut Ui, spec: &FieldSpec<'_>, text: &mut String) -> Response {
        ui.push_id(spec.id, |ui| {
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = space::S4;
                label(ui, spec.label);
                let name = named(spec.label, "Text");
                let mut response = match (spec.multiline, spec.secret) {
                    (_, true) => secret_field(ui, text, name, spec.placeholder),
                    (true, false) => {
                        TextArea::new(text, name)
                            .placeholder(spec.placeholder)
                            .rows(3, 10)
                            .show(ui)
                            .response
                    }
                    (false, false) => text_field(ui, text, name, spec.placeholder),
                };
                if let Some(max) = spec.max_length
                    && text.chars().count() > max
                {
                    *text = text.chars().take(max).collect();
                    response.mark_changed();
                }
                response
            })
            .inner
        })
        .inner
    }

    fn select(
        &self,
        ui: &mut Ui,
        id: Id,
        label_text: &str,
        options: &[String],
        selected: &mut Option<usize>,
    ) -> Response {
        // Beside its label in a row, so the row's controls line up; above
        // it elsewhere, where a long label wraps.
        let beside = ui.layout().main_dir().is_horizontal();
        ui.push_id(id, |ui| {
            let draw = |ui: &mut Ui| {
                ui.spacing_mut().item_spacing.y = space::S4;
                label(ui, label_text);
                dropdown(ui, named(label_text, "Choice"), options, selected)
            };
            match beside {
                true => ui.horizontal(draw).inner,
                false => ui.vertical(draw).inner,
            }
        })
        .inner
    }

    fn chips(
        &self,
        ui: &mut Ui,
        id: Id,
        label_text: &str,
        options: &[String],
        picked: &mut [bool],
    ) -> Response {
        ui.push_id(id, |ui| {
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = space::S4;
                label(ui, label_text);
                let mut flipped = None;
                let mut response = ui
                    .horizontal_wrapped(|ui| {
                        for (at, option) in options.iter().enumerate() {
                            if chip(ui, option, picked[at], option).clicked() {
                                flipped = Some(at);
                            }
                        }
                    })
                    .response;
                if let Some(at) = flipped {
                    picked[at] = !picked[at];
                    response.mark_changed();
                }
                response
            })
            .inner
        })
        .inner
    }

    fn tabs(&self, ui: &mut Ui, id: Id, labels: &[String], selected: &mut usize) -> Response {
        let labels: Vec<&str> = labels.iter().map(String::as_str).collect();
        // A strip longer than the panel is wide scrolls sideways inside
        // itself, fading at the edge it continues past.
        ui.push_id(id, |ui| {
            ScrollArea::horizontal()
                .id_salt("polywright-pipe-tabs")
                .auto_shrink([true, true])
                .show(ui, |ui| segmented(ui, selected, &labels, "Tabs"))
                .inner
        })
        .inner
    }

    fn link(&self, ui: &mut Ui, text: &str) -> Response {
        link(ui, text)
    }

    fn confirm(
        &self,
        _ui: &mut Ui,
        anchor: &Response,
        question: &str,
        open: &mut bool,
    ) -> Option<bool> {
        let confirm = Confirm {
            title: question,
            body: "",
            confirm: CONFIRM,
            destructive: false,
        };
        confirm_popover(anchor, open, confirm)
    }

    fn icon(&self, painter: &Painter, rect: Rect, name: &str, color: Color32) {
        match icon_named(name) {
            Some(icon) => icons::paint(painter, rect, icon, color),
            None => pipeui_egui::paint_icon(painter, rect, name, color),
        }
    }
}

/// What a control is called for screen readers: its `label`, or
/// `fallback` when it has none.
fn named<'a>(label: &'a str, fallback: &'a str) -> &'a str {
    match label.is_empty() {
        true => fallback,
        false => label,
    }
}

/// A control's label above it, quiet, when it has one.
fn label(ui: &mut Ui, text: &str) {
    if !text.is_empty() {
        ui.label(Text::Callout.color(text, colors(ui).text_secondary));
    }
}

/// `value` snapped to `spec`'s step from its least, within its bounds,
/// whole when it asks for whole numbers.
pub(crate) fn snap(spec: &NumberSpec<'_>, value: f64) -> f64 {
    let low = spec.min.unwrap_or(f64::NEG_INFINITY);
    let high = spec.max.unwrap_or(f64::INFINITY);
    let step = spec.step.or(spec.integer.then_some(1.0));
    let stepped = match step.filter(|step| *step > 0.0) {
        Some(step) => {
            let from = spec.min.unwrap_or(0.0);
            from + ((value - from) / step).round() * step
        }
        None => value,
    };
    stepped.clamp(low, high)
}

/// A slider between `bounds`, changed only when the snapped value moves.
fn number_slider(
    ui: &mut Ui,
    spec: &NumberSpec<'_>,
    bounds: (f64, f64),
    value: &mut f64,
) -> Response {
    let mut at = *value as f32;
    let range = bounds.0 as f32..=bounds.1 as f32;
    let mut response = ui
        .horizontal_wrapped(|ui| {
            let response = slider(ui, &mut at, range, named(spec.label, "Number"));
            let shown = format!("{}{}", number_text(snap(spec, f64::from(at))), unit(spec));
            ui.label(Text::Mono.color(shown, colors(ui).text_secondary));
            response
        })
        .inner;
    let snapped = snap(spec, f64::from(at));
    if (snapped - *value).abs() > 1e-9 {
        *value = snapped;
        response.mark_changed();
    } else {
        response = without_change(ui, &response);
    }
    response
}

/// A number typed into a field, taken when the field loses focus or Enter
/// is pressed: changed only then, and only when it reads as a different
/// number. What is typed is kept while the field has focus.
fn number_field(ui: &mut Ui, spec: &NumberSpec<'_>, value: &mut f64) -> Response {
    let id = ui.scope_id().with(("polywright-pipe-number", spec.label));
    let mut text = ui
        .data(|data| data.get_temp::<String>(id))
        .unwrap_or_else(|| number_text(*value));
    let label = named(spec.label, "Number");
    let name = match spec.unit {
        Some(unit) => format!("{label} ({unit})"),
        None => label.to_owned(),
    };
    let field = text_field(ui, &mut text, &name, "");
    let mut response = without_change(ui, &field);
    if field.has_focus() {
        ui.data_mut(|data| data.insert_temp(id, text.clone()));
    } else {
        ui.data_mut(|data| data.remove::<String>(id));
    }
    let typed = text
        .trim()
        .parse::<f64>()
        .ok()
        .map(|typed| snap(spec, typed));
    if let Some(typed) = typed.filter(|typed| field.lost_focus() && (typed - *value).abs() > 1e-9) {
        *value = typed;
        response.mark_changed();
    }
    response
}

/// A response over `response`'s rectangle that reports no change, for a
/// control whose own response changes before its value does.
fn without_change(ui: &mut Ui, response: &Response) -> Response {
    ui.interact(response.rect, response.id.with("value"), Sense::hover())
}

/// `value` as typed: whole numbers without a fraction.
pub(crate) fn number_text(value: f64) -> String {
    match pipeui_egui::number_json(value) {
        serde_json::Value::Number(number) => number.to_string(),
        other => other.to_string(),
    }
}

/// `spec`'s unit after a space, or nothing.
fn unit(spec: &NumberSpec<'_>) -> String {
    spec.unit.map(|unit| format!(" {unit}")).unwrap_or_default()
}

/// A dropdown named `name`: a button showing the option `selected`, which
/// opens a menu of `options`. Changed the frame the user picks a different
/// one.
pub fn dropdown(
    ui: &mut Ui,
    name: &str,
    options: &[String],
    selected: &mut Option<usize>,
) -> Response {
    let shown = selected
        .and_then(|at| options.get(at))
        .map_or("Choose...", String::as_str);
    let button = Button::secondary(shown)
        .trailing_icon(Icon::ChevronDown)
        .size(Size::Small)
        .name(name)
        .value(shown)
        .show(ui);
    let mut picked = None;
    Popup::menu(&button).show(|ui| {
        ui.set_min_width(button.rect.width().max(160.0));
        for (at, option) in options.iter().enumerate() {
            if menu_item(ui, None, option, false).clicked() {
                picked = Some(at);
            }
        }
    });
    let mut response = without_change(ui, &button);
    if let Some(at) = picked.filter(|at| *selected != Some(*at)) {
        *selected = Some(at);
        response.mark_changed();
    }
    response
}
