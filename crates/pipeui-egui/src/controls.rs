//! The interactive widgets every element draws through, so a host keeps its
//! own look, accessibility and feedback. [`RawControls`] draws them with
//! plain egui for standalone use.
//!
//! Each method draws one control and returns its [`Response`]; the element
//! reads `clicked`, `changed` and `lost_focus` from it. A control must
//! label itself for screen readers with the `label` it is given.

use egui::epaint::PathShape;
use egui::{Color32, Id, Painter, Pos2, Rect, Response, Stroke, Ui, vec2};

/// How prominent a button is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ButtonStyle {
    /// The main action.
    Primary,
    /// An ordinary action.
    #[default]
    Secondary,
    /// A destructive action.
    Danger,
    /// No frame, like a link.
    Plain,
}

impl ButtonStyle {
    /// The style a `style` prop names; secondary for anything else.
    pub fn parse(name: Option<&str>) -> Self {
        match name {
            Some("primary") => Self::Primary,
            Some("danger") => Self::Danger,
            Some("plain") => Self::Plain,
            _ => Self::Secondary,
        }
    }
}

/// A button to draw.
#[derive(Debug, Clone, PartialEq)]
pub struct ButtonSpec<'a> {
    /// Its label.
    pub label: &'a str,
    /// How prominent it is.
    pub style: ButtonStyle,
    /// An icon name to show before the label, for hosts with icons.
    pub icon: Option<&'a str>,
    /// Show a spinner; it can't be pressed while busy.
    pub busy: bool,
    /// Whether it can be pressed.
    pub enabled: bool,
}

/// A text field to draw.
#[derive(Debug, Clone, PartialEq)]
pub struct FieldSpec<'a> {
    /// A stable id, so focus survives frames.
    pub id: Id,
    /// What it is called.
    pub label: &'a str,
    /// Shown while empty.
    pub placeholder: &'a str,
    /// Several lines.
    pub multiline: bool,
    /// Hide what is typed.
    pub secret: bool,
    /// The most characters.
    pub max_length: Option<usize>,
}

/// A number field or slider to draw.
#[derive(Debug, Clone, PartialEq)]
pub struct NumberSpec<'a> {
    /// What it is called.
    pub label: &'a str,
    /// The least allowed.
    pub min: Option<f64>,
    /// The most allowed.
    pub max: Option<f64>,
    /// The increment.
    pub step: Option<f64>,
    /// A slider rather than a field (only with both bounds).
    pub slider: bool,
    /// Whole numbers only.
    pub integer: bool,
    /// A unit shown after it.
    pub unit: Option<&'a str>,
}

/// The widgets elements draw through.
pub trait Controls {
    /// A push button; `clicked` is a press.
    fn button(&self, ui: &mut Ui, spec: &ButtonSpec<'_>) -> Response;
    /// An on/off switch; `changed` when flipped.
    fn toggle(&self, ui: &mut Ui, label: &str, on: &mut bool) -> Response;
    /// A number field or slider; `changed` when the user changed it.
    fn number(&self, ui: &mut Ui, spec: &NumberSpec<'_>, value: &mut f64) -> Response;
    /// A text field; `changed` on every edit, `lost_focus` on commit.
    fn text_field(&self, ui: &mut Ui, spec: &FieldSpec<'_>, text: &mut String) -> Response;
    /// A dropdown; `changed` when the user picked an option.
    fn select(
        &self,
        ui: &mut Ui,
        id: Id,
        label: &str,
        options: &[String],
        selected: &mut Option<usize>,
    ) -> Response;
    /// A multi-select: a chip for each of `options`, lit where `picked`;
    /// `changed` when the user flipped one.
    fn chips(
        &self,
        ui: &mut Ui,
        id: Id,
        label: &str,
        options: &[String],
        picked: &mut [bool],
    ) -> Response;
    /// A row of tabs; `changed` when the user picked one.
    fn tabs(&self, ui: &mut Ui, id: Id, labels: &[String], selected: &mut usize) -> Response;
    /// A text link; `clicked` when followed.
    fn link(&self, ui: &mut Ui, text: &str) -> Response;
    /// A popover anchored on `anchor` asking `question`, shown while
    /// `*open`: `Some(true)` when confirmed, `Some(false)` when cancelled
    /// (either closes it), `None` otherwise.
    fn confirm(
        &self,
        ui: &mut Ui,
        anchor: &Response,
        question: &str,
        open: &mut bool,
    ) -> Option<bool>;
    /// Paint the icon `name` in `rect`, in `color`: a tree's
    /// `chevron-right`, `chevron-down`, `folder`, `folder-open` and the file
    /// icons of [`pipeui_core::wellknown::TREE_ICONS`]. [`paint_icon`] by
    /// default, which a host keeps for the names it has no icon for.
    fn icon(&self, painter: &Painter, rect: Rect, name: &str, color: Color32) {
        paint_icon(painter, rect, name, color);
    }
}

/// The icon `name` as plain line art in `rect`, drawn on a 16-point grid:
/// a chevron, a folder, a picture, or (for any other name) a page.
pub fn paint_icon(painter: &Painter, rect: Rect, name: &str, color: Color32) {
    let scale = rect.width().min(rect.height()) / 16.0;
    let origin = rect.center() - vec2(8.0, 8.0) * scale;
    let at = |points: &[(f32, f32)]| -> Vec<Pos2> {
        points
            .iter()
            .map(|&(x, y)| origin + vec2(x, y) * scale)
            .collect()
    };
    let stroke = Stroke::new(1.25 * scale, color);
    match name {
        "chevron-right" => {
            painter.add(PathShape::line(
                at(&[(6.0, 4.0), (10.0, 8.0), (6.0, 12.0)]),
                stroke,
            ));
        }
        "chevron-down" => {
            painter.add(PathShape::line(
                at(&[(4.0, 6.0), (8.0, 10.0), (12.0, 6.0)]),
                stroke,
            ));
        }
        "image" => {
            let frame = Rect::from_min_max(at(&[(2.0, 3.0)])[0], at(&[(14.0, 13.0)])[0]);
            painter.rect_stroke(frame, 2.0 * scale, stroke, egui::StrokeKind::Inside);
            painter.add(PathShape::line(
                at(&[
                    (2.5, 11.5),
                    (6.0, 8.0),
                    (9.0, 11.0),
                    (10.5, 9.5),
                    (13.5, 12.5),
                ]),
                stroke,
            ));
            painter.circle_stroke(at(&[(10.5, 6.0)])[0], 1.0 * scale, stroke);
        }
        "folder" | "folder-open" => {
            let outline = [
                (2.0, 4.0),
                (6.5, 4.0),
                (8.0, 5.5),
                (14.0, 5.5),
                (14.0, 12.5),
                (2.0, 12.5),
            ];
            painter.add(PathShape::closed_line(at(&outline), stroke));
        }
        _ => {
            let page = [
                (4.0, 2.0),
                (9.5, 2.0),
                (12.5, 5.0),
                (12.5, 14.0),
                (4.0, 14.0),
            ];
            painter.add(PathShape::closed_line(at(&page), stroke));
            painter.add(PathShape::line(
                at(&[(9.5, 2.0), (9.5, 5.0), (12.5, 5.0)]),
                stroke,
            ));
        }
    }
}

/// How many lines a multiline field starts at.
const MULTILINE_ROWS: usize = 3;

/// How many lines a multiline field grows to before it scrolls.
const MULTILINE_MAX_ROWS: f32 = 12.0;

/// What the confirm popover's buttons say.
pub const CONFIRM: &str = "Confirm";
/// See [`CONFIRM`].
pub const CANCEL: &str = "Cancel";

/// What screen readers call a dropdown with no label.
pub const CHOICE: &str = "Choice";

/// The controls drawn with plain egui widgets.
#[derive(Debug, Clone, Copy, Default)]
pub struct RawControls;

impl Controls for RawControls {
    fn button(&self, ui: &mut Ui, spec: &ButtonSpec<'_>) -> Response {
        let label = match spec.busy {
            true => format!("{} ...", spec.label),
            false => spec.label.to_owned(),
        };
        let button = egui::Button::new(label).frame(spec.style != ButtonStyle::Plain);
        let button = match spec.style {
            ButtonStyle::Primary => button.fill(ui.visuals().selection.bg_fill),
            ButtonStyle::Danger => button.fill(ui.visuals().error_fg_color),
            ButtonStyle::Secondary | ButtonStyle::Plain => button,
        };
        // A button keeps its label on one line: in a wrapping row it moves
        // to the next line when it doesn't fit, rather than squeezing into
        // what is left of this one.
        let wrap = ui.style().wrap_mode;
        ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
        let response = ui.add_enabled(spec.enabled && !spec.busy, button);
        ui.style_mut().wrap_mode = wrap;
        response
    }

    fn toggle(&self, ui: &mut Ui, label: &str, on: &mut bool) -> Response {
        ui.checkbox(on, label)
    }

    fn number(&self, ui: &mut Ui, spec: &NumberSpec<'_>, value: &mut f64) -> Response {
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
                    let step = spec.step.unwrap_or(1.0);
                    let field = egui::DragValue::new(value)
                        .range(low..=high)
                        .speed(step)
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

    fn text_field(&self, ui: &mut Ui, spec: &FieldSpec<'_>, text: &mut String) -> Response {
        ui.vertical(|ui| {
            let name = ui.label(spec.label);
            let edit = match spec.multiline {
                true => egui::TextEdit::multiline(text).desired_rows(MULTILINE_ROWS),
                false => egui::TextEdit::singleline(text),
            };
            let edit = edit
                .id(spec.id)
                .hint_text(spec.placeholder)
                .password(spec.secret)
                .desired_width(f32::INFINITY);
            let edit = match spec.max_length {
                Some(limit) => edit.char_limit(limit),
                None => edit,
            };
            // Enter is a new line; a multiline field grows with its text up
            // to a cap, then scrolls.
            let response = match spec.multiline {
                true => {
                    let cap = ui.text_style_height(&egui::TextStyle::Body) * MULTILINE_MAX_ROWS;
                    egui::ScrollArea::vertical()
                        .id_salt(spec.id.with("scroll"))
                        .max_height(cap)
                        .auto_shrink([false, true])
                        .show(ui, |ui| ui.add(edit))
                        .inner
                }
                false => ui.add(edit),
            };
            response.labelled_by(name.id)
        })
        .inner
    }

    fn select(
        &self,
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
        // The label above, where it wraps, rather than beside, where a long
        // one would run off the side; beside it in a row, so the row's
        // controls line up.
        let beside = ui.layout().main_dir().is_horizontal();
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
        let mut response = match beside {
            true => ui.horizontal(draw).inner,
            false => ui.vertical(draw).inner,
        };
        if let Some(at) = picked.filter(|at| *selected != Some(*at)) {
            *selected = Some(at);
            response.mark_changed();
        }
        response
    }

    fn chips(
        &self,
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

    fn tabs(&self, ui: &mut Ui, id: Id, labels: &[String], selected: &mut usize) -> Response {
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

    fn link(&self, ui: &mut Ui, text: &str) -> Response {
        ui.link(text)
    }

    fn confirm(
        &self,
        _ui: &mut Ui,
        anchor: &Response,
        question: &str,
        open: &mut bool,
    ) -> Option<bool> {
        let shown = egui::Popup::from_response(anchor)
            .open_bool(open)
            .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
            .show(|ui| {
                ui.label(question);
                ui.horizontal(|ui| {
                    let yes = ui.button(CONFIRM).clicked();
                    let no = ui.button(CANCEL).clicked();
                    (yes, no)
                })
                .inner
            });
        let answer = match shown.map(|shown| shown.inner) {
            Some((true, _)) => Some(true),
            Some((_, true)) => Some(false),
            _ => None,
        };
        if answer.is_some() {
            *open = false;
        }
        answer
    }
}
