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
    let button = match style {
        // The accent itself (the selection's stroke; its fill is a tint
        // for selected text), with text that reads on it.
        ButtonStyle::Primary if enabled => {
            let fill = ui.visuals().selection.stroke.color;
            egui::Button::new(egui::RichText::new(label).color(on(fill))).fill(fill)
        }
        // A disabled primary button is a quiet neutral one: faded, the
        // accent would leave white text on a pale tint nobody can read.
        ButtonStyle::Primary | ButtonStyle::Secondary => egui::Button::new(label),
        ButtonStyle::Plain => egui::Button::new(label).frame(false),
    };
    // A button keeps its label on one line: in a wrapping row it moves to
    // the next line when it doesn't fit, rather than squeezing in.
    let wrap = ui.style().wrap_mode;
    ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
    let response = ui.add_enabled(enabled, button);
    ui.style_mut().wrap_mode = wrap;
    response
}

/// Add `slider`, `width` wide, filled up to
/// its value, on a rail that shows on a card: egui draws the rail in the
/// inactive widget fill, which a raised card shares, so it takes the
/// hairline's color instead.
pub fn slider_on_card(ui: &mut Ui, width: f32, slider: egui::Slider<'_>) -> Response {
    ui.scope(|ui| {
        ui.spacing_mut().slider_width = width;
        let rail = ui.visuals().widgets.noninteractive.bg_stroke.color;
        ui.visuals_mut().widgets.inactive.bg_fill = rail;
        ui.add(slider.trailing_fill(true))
    })
    .inner
}

/// Text that reads on `fill`: near-black on a light fill, white on a dark
/// one.
pub fn on(fill: egui::Color32) -> egui::Color32 {
    let [r, g, b, _] = fill.to_array();
    let luma = 0.299 * f32::from(r) + 0.587 * f32::from(g) + 0.114 * f32::from(b);
    if luma > 160.0 {
        egui::Color32::from_rgb(0x14, 0x14, 0x18)
    } else {
        egui::Color32::WHITE
    }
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

/// A number field or slider; `changed` while the user edits it. With no
/// label, the field alone (a table's cell, whose header names it).
pub fn number(ui: &mut Ui, spec: &NumberSpec<'_>, value: &mut f64) -> Response {
    number_or_unset(ui, spec, value, false)
}

/// [`number`], showing an empty field rather than `value` when `unset`
/// (nothing holds a number yet). Typing a number sets it; a field left
/// empty changes nothing. A slider has no empty look: it rests at `value`.
pub fn number_or_unset(
    ui: &mut Ui,
    spec: &NumberSpec<'_>,
    value: &mut f64,
    unset: bool,
) -> Response {
    let unit = spec.unit.map(|unit| format!(" {unit}")).unwrap_or_default();
    ui.horizontal_wrapped(|ui| {
        let name = (!spec.label.is_empty()).then(|| ui.label(spec.label));
        let response = match (spec.slider, spec.min, spec.max) {
            (true, Some(min), Some(max)) => {
                let rail = rail_width(ui, spec, [min, max, *value], &unit);
                let slider = egui::Slider::new(value, min..=max).suffix(unit);
                let slider = match spec.step.or(spec.integer.then_some(1.0)) {
                    Some(step) => slider.step_by(step),
                    None => slider,
                };
                let slider = match spec.integer {
                    true => slider.fixed_decimals(0),
                    false => slider,
                };
                slider_on_card(ui, rail, slider)
            }
            _ => {
                let low = spec.min.unwrap_or(f64::NEG_INFINITY);
                let high = spec.max.unwrap_or(f64::INFINITY);
                let field = egui::DragValue::new(value)
                    .range(low..=high)
                    .speed(spec.step.unwrap_or(1.0))
                    .suffix(unit);
                let field = match unset {
                    true => field.custom_formatter(|_, _| String::new()),
                    false => field,
                };
                let field = match spec.integer {
                    true => field.fixed_decimals(0),
                    false => field,
                };
                ui.add(field)
            }
        };
        match name {
            Some(name) => response.labelled_by(name.id),
            None => response,
        }
    })
    .inner
}

/// `text`, dimmed, in the middle of the empty field `response` drew, while
/// nobody is typing in it: what holds while it is left empty (a state's
/// frame rate is its sprite's). Live, a sprite's per-state Fps boxes were
/// blank, and nothing said they play at the sprite's 8.
pub fn placeholder(ui: &Ui, response: &Response, text: &str) {
    if response.has_focus() {
        return;
    }
    ui.painter().text(
        response.rect.center(),
        egui::Align2::CENTER_CENTER,
        text,
        egui::TextStyle::Body.resolve(ui.style()),
        ui.visuals().weak_text_color(),
    );
}

/// The shortest a slider's rail gets to leave its number room.
pub const MIN_RAIL: f32 = 40.0;

/// How long a slider's rail is, so the rail and its number (the widest of
/// `values` with `unit`) fit what is left of the row; at most the style's
/// slider width, at least [`MIN_RAIL`] (live run 11's SFX Duration ran
/// its "0.40 seconds" past a narrow column's edge).
fn rail_width(ui: &Ui, spec: &NumberSpec<'_>, values: [f64; 3], unit: &str) -> f32 {
    let decimals = match (spec.integer, spec.step) {
        (true, _) => 0,
        (false, Some(step)) if step > 0.0 => (-step.log10()).ceil().clamp(0.0, 4.0) as usize,
        (false, _) => 2,
    };
    let font = egui::TextStyle::Body.resolve(ui.style());
    let widest = values
        .iter()
        .map(|value| crate::fit::natural(ui, &format!("{value:.decimals$}{unit}"), font.clone()))
        .fold(0.0_f32, f32::max);
    let spacing = ui.spacing();
    // The number's box is never narrower than a control's least width.
    let boxed = (widest + spacing.button_padding.x * 2.0 + 4.0).max(spacing.interact_size.x);
    let number = boxed + spacing.item_spacing.x;
    // What is left of the row, not the row (a wrapping row says its whole
    // width is available).
    let left = ui.available_rect_before_wrap().width();
    (left - number).clamp(MIN_RAIL, spacing.slider_width.max(MIN_RAIL))
}

/// How many lines a multiline text field grows to before it scrolls.
pub const TEXT_ROWS: f32 = 14.0;

/// How many lines tall a box of text is: it starts at `min` and grows
/// with its text to `max`, then scrolls.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Rows {
    /// The lines it shows at least.
    pub min: usize,
    /// The lines it grows to.
    pub max: usize,
}

impl Rows {
    /// What a box of text is when nothing says: four lines, growing to
    /// [`TEXT_ROWS`].
    pub const DEFAULT: Self = Self {
        min: 4,
        max: TEXT_ROWS as usize,
    };
    /// The most lines a box is ever asked to be.
    pub const MOST: u64 = 200;

    /// The rows a component's `rows` option asks for (`{"min": 3, "max":
    /// 12}`, either end left out), each end kept between 1 and
    /// [`Self::MOST`] and the least no more than the most; the default for
    /// an end it leaves out, and for no option at all.
    pub fn of(option: Option<&serde_json::Value>) -> Self {
        let end = |name: &str| {
            let asked = option?.get(name)?.as_u64()?;
            Some(asked.clamp(1, Self::MOST) as usize)
        };
        let min = end("min").unwrap_or(Self::DEFAULT.min);
        let max = end("max").unwrap_or(Self::DEFAULT.max.max(min));
        Self {
            min: min.min(max),
            max,
        }
    }
}

/// A text field; `changed` on every edit, `lost_focus` on commit. Several
/// lines when `multiline`, growing with its text up to a cap
/// ([`Rows::DEFAULT`]).
pub fn text_field(
    ui: &mut Ui,
    id: Id,
    label: &str,
    placeholder: &str,
    multiline: bool,
    text: &mut String,
) -> Response {
    let rows = multiline.then_some(Rows::DEFAULT);
    field(ui, id, (label, placeholder), rows, text, false, None)
}

/// A box of several lines of text, `rows` tall; `changed` on every edit,
/// `lost_focus` on commit.
pub fn text_area(
    ui: &mut Ui,
    id: Id,
    (label, placeholder): (&str, &str),
    rows: Rows,
    text: &mut String,
) -> Response {
    field(ui, id, (label, placeholder), Some(rows), text, false, None)
}

/// What lays out the text of a box in its own colors: given the text and
/// the width to wrap it to.
pub type Painter<'a> =
    dyn FnMut(&Ui, &dyn egui::TextBuffer, f32) -> std::sync::Arc<egui::Galley> + 'a;

/// A box of code, unlabelled, laid out by `painter` (its colors): `rows`
/// tall, or with `fill` the height left in `ui`. Empty, it says
/// `placeholder`.
pub fn code_area(
    ui: &mut Ui,
    id: Id,
    placeholder: &str,
    (rows, fill): (Rows, bool),
    text: &mut String,
    painter: &mut Painter<'_>,
) -> Response {
    field(
        ui,
        id,
        ("", placeholder),
        Some(rows),
        text,
        fill,
        Some(painter),
    )
}

/// A text area, unlabelled, that fills the height left in `ui` (a code
/// editor in its pane), scrolling past it; [`text_field`]'s cap where
/// that is less. Empty, it says `placeholder`.
pub fn text_area_filling(ui: &mut Ui, id: Id, placeholder: &str, text: &mut String) -> Response {
    field(
        ui,
        id,
        ("", placeholder),
        Some(Rows::DEFAULT),
        text,
        true,
        None,
    )
}

/// [`text_field`], several lines when it has `rows`, filling the height
/// left in `ui` when `fill`, and laid out by `painter` when it has one.
fn field(
    ui: &mut Ui,
    id: Id,
    (label, placeholder): (&str, &str),
    rows: Option<Rows>,
    text: &mut String,
    fill: bool,
    painter: Option<&mut Painter<'_>>,
) -> Response {
    let multiline = rows.is_some();
    let rows = rows.unwrap_or(Rows::DEFAULT);
    ui.vertical(|ui| {
        let name = (!label.is_empty()).then(|| ui.label(label));
        let edit = match multiline {
            true => egui::TextEdit::multiline(text).desired_rows(rows.min),
            false => egui::TextEdit::singleline(text),
        };
        let edit = match painter {
            Some(painter) => edit.layouter(painter),
            None => edit,
        };
        let row = ui.text_style_height(&egui::TextStyle::Body);
        let cap = row * rows.max as f32;
        // Filling, it is as tall as what is left, never less than its cap.
        let room = ui.available_height().max(cap);
        let edit = edit
            .id(id)
            .hint_text(placeholder)
            .desired_width(f32::INFINITY);
        let (edit, cap) = match fill {
            true => (edit.min_size(egui::vec2(0.0, room)), room),
            false => (edit, cap),
        };
        let response = match multiline {
            // It grows with its text up to its cap, whatever room it was
            // given (a row of fields gives none), then scrolls.
            true => {
                egui::ScrollArea::vertical()
                    .id_salt(id.with("scroll"))
                    .max_height(cap)
                    .min_scrolled_height(cap)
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
    dropdown(ui, id, label, options, selected, None)
}

/// [`select`], `width` wide: a dropdown in a table's cell keeps to it.
pub fn select_within(
    ui: &mut Ui,
    id: Id,
    options: &[String],
    selected: &mut Option<usize>,
    width: f32,
) -> Response {
    dropdown(ui, id, "", options, selected, Some(width))
}

/// [`select`], `width` wide when given, else as wide as the style says.
fn dropdown(
    ui: &mut Ui,
    id: Id,
    label: &str,
    options: &[String],
    selected: &mut Option<usize>,
    width: Option<f32>,
) -> Response {
    let shown = selected
        .and_then(|at| options.get(at))
        .cloned()
        .unwrap_or_default();
    let mut picked = None;
    let draw = |ui: &mut Ui| {
        let name = (!label.is_empty()).then(|| ui.label(label));
        let combo = egui::ComboBox::from_id_salt(id);
        let combo = match width {
            Some(width) => combo.width(width),
            None => combo,
        };
        let combo = combo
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
/// `changed` when the user flipped one. With no label, the chips alone.
pub fn chips(
    ui: &mut Ui,
    id: Id,
    label: &str,
    options: &[String],
    picked: &mut [bool],
) -> Response {
    let shown = ui.push_id(id, |ui| {
        ui.vertical(|ui| {
            if !label.is_empty() {
                ui.label(label);
            }
            ui.horizontal_wrapped(|ui| {
                let mut flipped = None;
                for (at, option) in options.iter().enumerate() {
                    // Framed whether lit or not, so an unpicked chip still
                    // reads as one to press, not as plain text.
                    let chip = egui::Button::new(option.as_str()).selected(picked[at]);
                    if ui.add(chip).clicked() {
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

/// A row of tabs, each a tab to a reader; `changed` when the user picked
/// one.
pub fn tabs(ui: &mut Ui, id: Id, labels: &[String], selected: &mut usize) -> Response {
    let mut open = Some(*selected);
    let response = segments(ui, id, labels, &mut open, egui::Role::Tab);
    *selected = open.unwrap_or(*selected);
    response
}

/// One of a few `options` as a row of segments to press, all in view,
/// under its `label`; `changed` when the user picked another. None is lit
/// while `selected` is none. Each segment is a radio button to a reader.
pub fn segmented(
    ui: &mut Ui,
    id: Id,
    label: &str,
    options: &[String],
    selected: &mut Option<usize>,
) -> Response {
    ui.vertical(|ui| {
        if !label.is_empty() {
            ui.label(label);
        }
        egui::Frame::NONE
            .fill(ui.visuals().extreme_bg_color)
            .stroke(ui.visuals().widgets.noninteractive.bg_stroke)
            .corner_radius(6)
            .inner_margin(egui::Margin::same(2))
            .show(ui, |ui| {
                segments(ui, id, options, selected, egui::Role::RadioButton)
            })
            .inner
    })
    .inner
}

/// A row of `labels` to press, the `selected` one lit, each a `role` to a
/// reader; `changed` when the user picked another.
fn segments(
    ui: &mut Ui,
    id: Id,
    labels: &[String],
    selected: &mut Option<usize>,
    role: egui::Role,
) -> Response {
    let shown = ui.push_id(id, |ui| {
        // Onto more lines when they don't fit on one.
        ui.horizontal_wrapped(|ui| {
            let mut picked = None;
            for (at, label) in labels.iter().enumerate() {
                let open = *selected == Some(at);
                let tab = ui.selectable_label(open, label);
                tab.widget_info(|| egui::WidgetInfo::selected(role, true, open, label.clone()));
                if tab.clicked() {
                    picked = Some(at);
                }
            }
            picked
        })
    });
    let mut response = shown.response;
    if let Some(at) = shown.inner.inner.filter(|at| Some(*at) != *selected) {
        *selected = Some(at);
        response.mark_changed();
    }
    response
}

/// A busy indicator `side` points square in `color`: a three-quarter ring
/// turning once a second, the same length whenever it is drawn (egui's
/// own grows from nothing, so a still frame can catch it as a speck).
pub fn spinner(ui: &mut Ui, side: f32, color: egui::Color32) -> Response {
    let (rect, response) = ui.allocate_exact_size(egui::vec2(side, side), egui::Sense::hover());
    let turn = ui.input(|input| input.time) as f32 * std::f32::consts::TAU;
    let radius = side / 2.0 - 1.5;
    let points: Vec<egui::Pos2> = (0..=24)
        .map(|at| {
            let angle = turn + at as f32 / 24.0 * std::f32::consts::TAU * 0.75;
            rect.center() + radius * egui::vec2(angle.cos(), angle.sin())
        })
        .collect();
    ui.painter()
        .add(egui::Shape::line(points, egui::Stroke::new(2.0, color)));
    ui.ctx().request_repaint();
    response
}

#[cfg(test)]
mod tests;
