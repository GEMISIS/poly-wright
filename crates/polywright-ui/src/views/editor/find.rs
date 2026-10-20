//! Find in the editor: ⌘F opens a bar over the file, matches are tinted as
//! the user types, Enter and ⌘G go to the next, Shift and ⇧⌘G to the one
//! before, and Escape or Done closes it.

use std::ops::Range;

use eframe::egui::text::{CCursor, CCursorRange};
use eframe::egui::{self, Align, Key, KeyboardShortcut, Layout, Margin, Modifiers, Stroke, Ui};

use super::{EditorUi, field_id, file_name};
use crate::screens::project::Ctx;
use crate::theme::{Text, colors, radius, space};
use crate::widgets::{Button, Size, search_field};

/// The most matches the bar counts.
pub(crate) const MAX_MATCHES: usize = 10_000;

/// What the bar says when nothing matches.
pub(crate) const NO_RESULTS: &str = "No results";

/// The find bar's state.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Find {
    /// What is being looked for.
    pub(crate) query: String,
    /// The match shown, counting from 0.
    pub(crate) current: usize,
    /// Give the field the keyboard on the next frame.
    focus: bool,
    /// Scroll the editor to this character on the next frame.
    reveal: Option<usize>,
}

/// Open the bar, or bring the keyboard back to it, looking for `selected`
/// when the user had a line's text selected.
pub(crate) fn open(editor: &mut EditorUi, selected: Option<String>) {
    let find = editor.find.get_or_insert_with(Find::default);
    if let Some(selected) = selected {
        find.query = selected;
        find.current = 0;
    }
    find.focus = true;
}

/// The character to scroll the editor to this frame, if the bar moved to
/// a match.
pub(crate) fn take_reveal(editor: &mut EditorUi) -> Option<usize> {
    editor.find.as_mut().and_then(|find| find.reveal.take())
}

/// Where `query` is found in `text`, ignoring the case of ASCII letters,
/// at most [`MAX_MATCHES`] times.
pub(crate) fn matches(text: &str, query: &str) -> Vec<Range<usize>> {
    if query.is_empty() {
        return Vec::new();
    }
    let haystack = text.to_ascii_lowercase();
    let needle = query.to_ascii_lowercase();
    haystack
        .match_indices(&needle)
        .take(MAX_MATCHES)
        .map(|(at, found)| at..at + found.len())
        .collect()
}

/// What the bar says about `count` matches with the one at `current`
/// shown: `2 of 7`, or that there are none.
pub(crate) fn count_text(current: usize, count: usize) -> String {
    match count {
        0 => NO_RESULTS.to_owned(),
        _ => format!("{} of {count}", current.min(count - 1) + 1),
    }
}

/// The match after (or, going `back`, before) `current` of `count`,
/// wrapping around.
pub(crate) fn step(current: usize, count: usize, back: bool) -> usize {
    match (count, back) {
        (0, _) => 0,
        (_, false) => (current + 1) % count,
        (_, true) => (current + count - 1) % count,
    }
}

/// The character index of byte `at` in `text`.
pub(crate) fn char_index(text: &str, at: usize) -> usize {
    text.get(..at).unwrap_or(text).chars().count()
}

/// The bar, while it is open over the file at `path`.
pub(crate) fn bar(ui: &mut Ui, ctx: &mut Ctx<'_>, path: &str) {
    let Some(mut find) = ctx.ui_state.editor.find.take() else {
        return;
    };
    let text = ctx
        .model
        .files
        .get(path)
        .map_or("", |file| file.text.as_str());
    let before = find.query.clone();
    let p = colors(ui);
    let mut close = false;
    let mut moved: Option<bool> = None;
    egui::Frame::NONE
        .fill(p.raised)
        .stroke(Stroke::new(1.0, p.hairline))
        .corner_radius(radius::CARD)
        .inner_margin(Margin::symmetric(space::S8 as i8, space::S8 as i8))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    close |= Button::ghost("Done").size(Size::Small).show(ui).clicked();
                    if Button::ghost("Next").size(Size::Small).show(ui).clicked() {
                        moved = Some(false);
                    }
                    if Button::ghost("Previous")
                        .size(Size::Small)
                        .show(ui)
                        .clicked()
                    {
                        moved = Some(true);
                    }
                    let count = matches(text, &find.query).len();
                    let said = count_text(find.current, count);
                    ui.label(Text::Caption.color(said, p.text_tertiary));
                    ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                        ui.set_max_width(320.0);
                        let name = format!("Find in {}", file_name(path));
                        let field = search_field(ui, &mut find.query, &name);
                        if std::mem::take(&mut find.focus) {
                            field.request_focus();
                        }
                        let entered =
                            field.lost_focus() && ui.input(|input| input.key_pressed(Key::Enter));
                        if entered {
                            moved = Some(ui.input(|input| input.modifiers.shift));
                            field.request_focus();
                        }
                        close |= ui.input(|input| input.key_pressed(Key::Escape));
                    });
                });
            });
        });
    ui.add_space(space::S8);
    let next = KeyboardShortcut::new(Modifiers::COMMAND, Key::G);
    let previous = KeyboardShortcut::new(Modifiers::COMMAND | Modifiers::SHIFT, Key::G);
    if ui.input_mut(|input| input.consume_shortcut(&previous)) {
        moved = Some(true);
    } else if ui.input_mut(|input| input.consume_shortcut(&next)) {
        moved = Some(false);
    }
    if close {
        return;
    }
    let found = matches(text, &find.query);
    let typed = find.query != before;
    if typed {
        find.current = 0;
    }
    if let Some(back) = moved {
        find.current = step(find.current, found.len(), back);
    }
    if (typed || moved.is_some())
        && let Some(range) = found.get(find.current)
    {
        let from = char_index(text, range.start);
        let to = char_index(text, range.end);
        select(ui, path, from, to);
        find.reveal = Some(from);
    }
    ctx.ui_state.editor.find = Some(find);
}

/// Select characters `from` to `to` in the editor of the file at `path`.
pub(crate) fn select(ui: &Ui, path: &str, from: usize, to: usize) {
    let id = field_id(path);
    let mut state = egui::TextEdit::load_state(ui.ctx(), id).unwrap_or_default();
    let range = CCursorRange::two(CCursor::new(from), CCursor::new(to));
    state.cursor.set_char_range(Some(range));
    state.store(ui.ctx(), id);
}

#[cfg(test)]
mod tests;
