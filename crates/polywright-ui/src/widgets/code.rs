//! The code editor: a text field for a whole file, with line numbers in a
//! gutter that stays put while the text scrolls sideways, the current
//! line's number brought forward, and the text laid out by its caller
//! (highlighted), cached until the text or what it is highlighted by
//! changes.
//!
//! ```ignore
//! let job = |text: &str| highlight(text);
//! let out = CodeEditor::new(&mut text, id, "App.tsx").layout(&job, salt).show(ui);
//! if let Some(range) = out.cursor { .. }
//! ```
//!
//! Undo and redo (⌘Z, ⇧⌘Z), the clipboard keys and Tab work as in any
//! text field; a right click keeps the selection it lands on, so a context
//! menu can act on it.

use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::sync::Arc;

use eframe::egui::text::{CCursor, CCursorRange, LayoutJob};
use eframe::egui::{
    self, Align, Align2, Frame, Id, Margin, Pos2, Rect, Response, ScrollArea, Stroke, TextBuffer,
    TextEdit, Ui, pos2, vec2,
};

use crate::theme::{Text, Weight, colors, font, radius};

/// The size of code in the editor.
pub const CODE_SIZE: f32 = 13.0;

/// The height of a line of code.
pub const LINE_HEIGHT: f32 = 20.0;

/// The space around the text, inside the gutter.
const PAD: f32 = 12.0;

/// How a [`CodeEditor`] lays its text out: the job for a text, and a salt
/// that changes whenever anything but the text would change the job.
type Layout<'a> = (&'a dyn Fn(&str) -> LayoutJob, u64);

/// A code editor over a file's text, configured before it is shown.
#[must_use = "a code editor does nothing until it is shown"]
pub struct CodeEditor<'a> {
    text: &'a mut dyn TextBuffer,
    id: Id,
    name: &'a str,
    layout: Option<Layout<'a>>,
    reveal: Option<usize>,
}

/// What happened in a [`CodeEditor`] this frame.
pub struct CodeOutput {
    /// The text field.
    pub response: Response,
    /// The selection, or where the cursor is, in characters, kept while
    /// the keyboard is elsewhere; `None` before the field has had one.
    pub cursor: Option<CCursorRange>,
}

impl<'a> CodeEditor<'a> {
    /// An editor over `text` (a `String` to edit, a `&str` to read), its
    /// state kept under `id`, named `name` for screen readers and tests.
    pub fn new(text: &'a mut dyn TextBuffer, id: Id, name: &'a str) -> Self {
        Self {
            text,
            id,
            name,
            layout: None,
            reveal: None,
        }
    }

    /// Lay the text out with `job`, cached until the text or `salt`
    /// changes. Without one the text is plain.
    pub fn layout(mut self, job: &'a dyn Fn(&str) -> LayoutJob, salt: u64) -> Self {
        self.layout = Some((job, salt));
        self
    }

    /// Scroll so the character at `at` is in view, centered.
    pub fn reveal(mut self, at: Option<usize>) -> Self {
        self.reveal = at;
        self
    }

    /// Draw it, filling the space there is.
    pub fn show(self, ui: &mut Ui) -> CodeOutput {
        let p = colors(ui);
        let Self {
            text,
            id,
            name,
            layout,
            reveal,
        } = self;
        let lines = text.as_str().lines().count().max(1);
        let gutter = gutter_width(ui, lines);
        let before = egui::TextEdit::load_state(ui.ctx(), id).and_then(|s| s.cursor.char_range());
        let mut layouter = |ui: &Ui, buffer: &dyn TextBuffer, _wrap: f32| {
            let job = match layout {
                Some((job, salt)) => cached(ui, id, buffer.as_str(), job, salt),
                None => plain(buffer.as_str(), p.text),
            };
            ui.fonts_mut(|fonts| fonts.layout_job(job))
        };
        let shown = Frame::NONE
            .fill(p.inset)
            .stroke(Stroke::new(1.0, p.hairline))
            .corner_radius(radius::CARD)
            .inner_margin(Margin::same(1))
            .show(ui, |ui| {
                ScrollArea::both()
                    .id_salt(id.with("scroll"))
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        let size = ui.available_size();
                        let output = TextEdit::multiline(text)
                            .id(id)
                            .frame(Frame::NONE.inner_margin(Margin {
                                left: (gutter + PAD) as i8,
                                right: PAD as i8,
                                top: (PAD - 2.0) as i8,
                                bottom: PAD as i8,
                            }))
                            .lock_focus(true)
                            .desired_width(f32::INFINITY)
                            .min_size(size)
                            .layouter(&mut layouter)
                            .show(ui);
                        let galley_pos = output.galley_pos;
                        if let Some(at) = reveal {
                            let found = output.galley.pos_from_cursor(CCursor::new(at));
                            let rect = found.translate(galley_pos.to_vec2()).expand(LINE_HEIGHT);
                            ui.scroll_to_rect(rect, Some(Align::Center));
                        }
                        let cursor = output.cursor_range;
                        paint_gutter(ui, &output.galley, galley_pos, gutter, cursor);
                        (output.response.response, output.state)
                    })
                    .inner
            });
        let (response, mut state) = shown.inner;
        let right_click =
            ui.input(|i| i.pointer.secondary_down() || i.pointer.secondary_released());
        let keep = before.filter(|range| !range.is_empty() && right_click && response.hovered());
        if let Some(range) = keep {
            state.cursor.set_char_range(Some(range));
        }
        let cursor = state.cursor.char_range();
        if keep.is_some() {
            state.store(ui.ctx(), id);
        }
        CodeOutput {
            response: response.accessible_name(name),
            cursor,
        }
    }
}

/// The font code is set in.
pub fn code_font() -> egui::FontId {
    font(CODE_SIZE, Weight::Mono)
}

/// `text` as one plain run in `color`, in the code font and line height.
pub fn plain(text: &str, color: egui::Color32) -> LayoutJob {
    let mut job = LayoutJob::default();
    job.append(text, 0.0, format(color));
    job.wrap.max_width = f32::INFINITY;
    job
}

/// How a run of code in `color` is set.
pub fn format(color: egui::Color32) -> egui::TextFormat {
    egui::TextFormat {
        font_id: code_font(),
        color,
        line_height: Some(LINE_HEIGHT),
        valign: Align::Center,
        ..Default::default()
    }
}

/// The job for `text` laid out by `job`, from the cache under `id` when
/// neither the text nor `salt` changed since it was made.
fn cached(ui: &Ui, id: Id, text: &str, job: &dyn Fn(&str) -> LayoutJob, salt: u64) -> LayoutJob {
    let mut hasher = DefaultHasher::new();
    text.hash(&mut hasher);
    salt.hash(&mut hasher);
    let key = hasher.finish();
    let slot = id.with("layout");
    let hit = ui.data(|data| data.get_temp::<(u64, Arc<LayoutJob>)>(slot));
    if let Some((_, job)) = hit.filter(|(seen, _)| *seen == key) {
        return (*job).clone();
    }
    let mut made = job(text);
    made.wrap.max_width = f32::INFINITY;
    ui.data_mut(|data| data.insert_temp(slot, (key, Arc::new(made.clone()))));
    made
}

/// How wide the gutter is for `lines` lines: room for the widest number.
fn gutter_width(ui: &Ui, lines: usize) -> f32 {
    let digits = lines.to_string().len().max(2);
    let mono = Text::MonoSmall.font();
    let digit = ui.fonts_mut(|fonts| fonts.glyph_width(&mono, '0'));
    (digits as f32 * digit + 2.0 * PAD).round()
}

/// Paint the gutter at the left of what the scroll area shows: a band of
/// the editor's own fill with a hairline, and each line's number beside its
/// first row, the line with the cursor in the body color.
fn paint_gutter(
    ui: &Ui,
    galley: &egui::Galley,
    at: Pos2,
    width: f32,
    cursor: Option<CCursorRange>,
) {
    let p = colors(ui);
    let clip = ui.clip_rect();
    let band = Rect::from_min_size(pos2(clip.left(), clip.top()), vec2(width, clip.height()));
    let painter = ui.painter();
    painter.rect_filled(band, 0, p.inset);
    painter.vline(band.right(), band.y_range(), Stroke::new(1.0, p.hairline));
    let current = cursor.map(|range| galley.layout_from_cursor(range.primary).row);
    let mut line = 1;
    let mut starts = true;
    for (index, row) in galley.rows.iter().enumerate() {
        let rect = row.rect().translate(at.to_vec2());
        if starts && rect.bottom() >= clip.top() && rect.top() <= clip.bottom() {
            let here = current.is_some_and(|row| row == index);
            let color = if here {
                p.text_secondary
            } else {
                p.text_tertiary
            };
            painter.text(
                pos2(band.right() - PAD, rect.center().y),
                Align2::RIGHT_CENTER,
                line.to_string(),
                Text::MonoSmall.font(),
                color,
            );
        }
        if row.ends_with_newline {
            line += 1;
        }
        starts = row.ends_with_newline;
    }
}

#[cfg(test)]
mod tests;
