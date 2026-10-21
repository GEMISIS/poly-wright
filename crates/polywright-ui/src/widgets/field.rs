//! Text fields: one line, secret, search, and the multi-line area that
//! grows with what is typed.
//!
//! ```ignore
//! text_field(ui, &mut name, "Name", "Northstar");
//! secret_field(ui, &mut key, "API key", "Paste a key");
//! search_field(ui, &mut query, "Search panels");
//! text_area(ui, &mut brief, "Project brief", "A local-first planning app…", 4, 8);
//! let out = TextArea::new(&mut draft, "Message").placeholder("Ask anything").rows(1, 8)
//!     .submit_on_enter().frameless().show(ui);
//! if out.submitted { .. }
//! ```

use eframe::egui::{
    self, CornerRadius, Frame, InputState, Key, KeyboardShortcut, Margin, Modifiers, Rect,
    Response, Shape, Stroke, StrokeKind, TextEdit, Ui, Vec2, pos2, vec2,
};

use super::{Size, focus_ring};
use crate::icons::{self, Icon};
use crate::theme::{Text, colors, radius};

/// A field's outline: stronger under the pointer, the accent while focused.
fn border(ui: &Ui, response: &Response) -> egui::Color32 {
    let p = colors(ui);
    if response.has_focus() {
        p.accent
    } else if response.hovered() && ui.is_enabled() {
        p.border_strong
    } else {
        p.border
    }
}

/// Paint a one-line field's background into `slot`: inset and outlined.
fn paint_frame(ui: &Ui, slot: egui::layers::ShapeIdx, rect: Rect, response: &Response) {
    let p = colors(ui);
    let corner = CornerRadius::same(radius::CONTROL);
    ui.painter().set(
        slot,
        Shape::Rect(egui::epaint::RectShape::new(
            rect,
            corner,
            p.inset,
            Stroke::new(1.0, border(ui, response)),
            StrokeKind::Inside,
        )),
    );
    focus_ring(ui, response, rect, corner);
}

/// A one-line field: `edit` laid out in a frame `height` points tall,
/// `lead` points of it kept for an icon on the left.
fn one_line(
    ui: &mut Ui,
    edit: TextEdit<'_>,
    (name, placeholder): (&str, &str),
    lead: f32,
    height: f32,
) -> Response {
    let p = colors(ui);
    let width = ui.available_width();
    let size = vec2(width, height);
    let slot = ui.painter().add(Shape::Noop);
    let edit = edit
        .frame(Frame::NONE.inner_margin(Margin {
            left: (12.0 + lead) as i8,
            right: 12,
            top: 0,
            bottom: 0,
        }))
        .min_size(size)
        .desired_width(width)
        .align(egui::Align2::LEFT_CENTER)
        .font(Text::Body.font())
        .text_color(p.text)
        .hint_text(Text::Body.color(placeholder, p.text_tertiary));
    let response = ui.add_sized(size, edit).accessible_name(name);
    paint_frame(ui, slot, response.rect, &response);
    response
}

/// A one-line text field. `name` is what screen readers and tests call it;
/// `placeholder` shows while it is empty.
pub fn text_field(ui: &mut Ui, text: &mut String, name: &str, placeholder: &str) -> Response {
    let regular = Size::Regular.height();
    one_line(
        ui,
        TextEdit::singleline(text),
        (name, placeholder),
        0.0,
        regular,
    )
}

/// A [`text_field`] `height` points tall, for a dense row such as a file
/// being renamed in a tree.
pub fn compact_field(
    ui: &mut Ui,
    text: &mut String,
    (name, placeholder): (&str, &str),
    height: f32,
) -> Response {
    one_line(
        ui,
        TextEdit::singleline(text),
        (name, placeholder),
        0.0,
        height,
    )
}

/// A one-line field whose contents are masked, for a secret such as an API
/// key.
pub fn secret_field(ui: &mut Ui, text: &mut String, name: &str, placeholder: &str) -> Response {
    one_line(
        ui,
        TextEdit::singleline(text).password(true),
        (name, placeholder),
        0.0,
        Size::Regular.height(),
    )
}

/// A one-line search field with a magnifier, named and hinted `name`.
pub fn search_field(ui: &mut Ui, text: &mut String, name: &str) -> Response {
    search_field_sized(ui, text, name, Size::Regular.height())
}

/// A [`search_field`] `height` points tall, for a sidebar's filter.
pub fn search_field_sized(ui: &mut Ui, text: &mut String, name: &str, height: f32) -> Response {
    let response = one_line(ui, TextEdit::singleline(text), (name, name), 22.0, height);
    let icon = Rect::from_center_size(
        pos2(response.rect.left() + 12.0 + 7.0, response.rect.center().y),
        Vec2::splat(14.0),
    );
    icons::paint(ui.painter(), icon, Icon::Search, colors(ui).text_tertiary);
    response
}

/// A multi-line field that grows with its text from `min_rows` to
/// `max_rows` lines, then scrolls.
pub fn text_area(
    ui: &mut Ui,
    text: &mut String,
    name: &str,
    placeholder: &str,
    min_rows: usize,
    max_rows: usize,
) -> Response {
    TextArea::new(text, name)
        .placeholder(placeholder)
        .rows(min_rows, max_rows)
        .show(ui)
        .response
}

/// A multi-line field, configured before it is shown.
#[must_use = "a text area does nothing until it is shown"]
pub struct TextArea<'a> {
    text: &'a mut String,
    name: &'a str,
    placeholder: &'a str,
    min_rows: usize,
    max_rows: usize,
    submit_on_enter: bool,
    framed: bool,
    focus: bool,
}

/// What happened in a [`TextArea`] this frame.
pub struct TextAreaOutput {
    /// The field.
    pub response: Response,
    /// Whether Enter (without Shift) was pressed in it, for a field that
    /// submits on Enter.
    pub submitted: bool,
}

impl<'a> TextArea<'a> {
    /// A field over `text`, named `name`, three to eight lines tall.
    pub fn new(text: &'a mut String, name: &'a str) -> Self {
        Self {
            text,
            name,
            placeholder: "",
            min_rows: 3,
            max_rows: 8,
            submit_on_enter: false,
            framed: true,
            focus: false,
        }
    }

    /// What shows while it is empty.
    pub fn placeholder(mut self, placeholder: &'a str) -> Self {
        self.placeholder = placeholder;
        self
    }

    /// Grow from `min` to `max` lines, then scroll.
    pub fn rows(mut self, min: usize, max: usize) -> Self {
        self.min_rows = min;
        self.max_rows = max.max(min);
        self
    }

    /// Enter submits and Shift+Enter starts a new line, as in a message
    /// composer.
    pub fn submit_on_enter(mut self) -> Self {
        self.submit_on_enter = true;
        self
    }

    /// Draw no frame, for a field inside a card that is its frame.
    pub fn frameless(mut self) -> Self {
        self.framed = false;
        self
    }

    /// Take keyboard focus this frame.
    pub fn focus(mut self, focus: bool) -> Self {
        self.focus = focus;
        self
    }

    /// Draw it.
    pub fn show(self, ui: &mut Ui) -> TextAreaOutput {
        let p = colors(ui);
        let max_height = Text::Body.line_height() * self.max_rows as f32;
        let mut edit = TextEdit::multiline(self.text)
            .frame(Frame::NONE)
            .desired_rows(self.min_rows)
            .desired_width(f32::INFINITY)
            .font(Text::Body.font())
            .text_color(p.text)
            .hint_text(Text::Body.color(self.placeholder, p.text_tertiary));
        if self.submit_on_enter {
            edit = edit.return_key(KeyboardShortcut::new(Modifiers::SHIFT, Key::Enter));
        }
        let name = self.name;
        let field = |ui: &mut Ui| {
            egui::ScrollArea::vertical()
                .id_salt(("polywright-text-area", name))
                .max_height(max_height)
                .auto_shrink([false, true])
                .stick_to_bottom(true)
                .show(ui, |ui| ui.add(edit).accessible_name(name))
                .inner
        };
        let response = if self.framed {
            let corner = CornerRadius::same(radius::CONTROL);
            let mut prepared = Frame::NONE
                .fill(p.inset)
                .corner_radius(corner)
                .inner_margin(Margin::symmetric(12, 8))
                .begin(ui);
            let response = field(&mut prepared.content_ui);
            prepared.frame.stroke = Stroke::new(1.0, border(ui, &response));
            let outer = prepared.end(ui);
            focus_ring(ui, &response, outer.rect, corner);
            response
        } else {
            field(ui)
        };
        if self.focus {
            response.request_focus();
        }
        let submitted =
            self.submit_on_enter && response.has_focus() && ui.input_mut(take_plain_enter);
        TextAreaOutput {
            response,
            submitted,
        }
    }
}

/// Remove every press of Enter without Shift from this frame's input, and
/// report whether there was one.
pub(crate) fn take_plain_enter(input: &mut InputState) -> bool {
    let before = input.events.len();
    input.events.retain(|event| !is_plain_enter(event));
    input.events.len() != before
}

/// Whether `event` is Enter going down without Shift held.
fn is_plain_enter(event: &egui::Event) -> bool {
    matches!(
        event,
        egui::Event::Key {
            key: Key::Enter,
            pressed: true,
            modifiers,
            ..
        } if !modifiers.shift
    )
}
