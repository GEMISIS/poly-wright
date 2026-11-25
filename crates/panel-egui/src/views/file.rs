//! `view.file`: any file, for a type no other view shows.
//!
//! What the file is called (the `label` prop, else its slot as words),
//! then its name, its type and its size on one quiet line; and for a text
//! file (plain text, a CSV, JSON, YAML, TOML) its first lines in mono
//! beneath, [`MAX_LINES`] at most, saying so when there are more. A slot
//! with no file yet says [`NOT_MADE`], as the media views do. It shows,
//! and offers to open the file in the app that reads it ([`OPEN`]): a
//! press is reported for the host to act on, and nothing is opened
//! without one. A file is made by its agent's button. As a part of an
//! item's area
//! ([`panel_spec::catalog::SECTION`]) it leaves what it is called to the
//! area, which says it over every part alike.

use egui::{Margin, Stroke, Ui};
use panel_spec::catalog::SECTION;
use panel_spec::schema::humanize;
use panel_spec::slice::{ModelSlice, SlicePart, split_slot};

use crate::controls::{self, ButtonStyle};
use crate::media::{NOT_MADE, file_name, is_made, slot_file};
use crate::states;
use crate::theme::Theme;
use crate::view::{ComponentState, Props, ViewComponent, ViewCx, ViewResponse};
use crate::views::table::human_size;

/// The most lines of a text file shown.
pub const MAX_LINES: usize = 40;

/// The most characters of a line shown.
pub const MAX_COLUMNS: usize = 200;

/// What a file whose type isn't known says for it.
pub const UNKNOWN_TYPE: &str = "unknown type";

/// The button that opens a file in the app its type opens with.
pub const OPEN: &str = "Open";

/// What the Open button says on hover.
pub const OPEN_TIP: &str = "Open this file in the app for its type";

/// `view.file`.
pub struct FileView;

/// The [`OPEN`] button of `part`'s file, when the file is in the project:
/// a press is reported in `out` for the host to open it.
pub fn open_button(ui: &mut Ui, part: &SlicePart, out: &mut ViewResponse) {
    let Some(path) = part.path.as_deref() else {
        return;
    };
    let button = controls::button(ui, OPEN, ButtonStyle::Secondary, true);
    if button.on_hover_text(OPEN_TIP).clicked() {
        out.open_file = Some(path.to_owned());
    }
}

/// What the line under a file's label says of `part`: its name, its type
/// and, when it is known, its size.
pub fn facts(part: &SlicePart) -> String {
    let mime = part.mime.as_deref().unwrap_or(UNKNOWN_TYPE);
    let size = part.size.map(human_size);
    let said = [
        Some(file_name(part).to_owned()),
        Some(mime.to_owned()),
        size,
    ];
    said.into_iter().flatten().collect::<Vec<_>>().join(" · ")
}

/// `line`, cut to [`MAX_COLUMNS`] characters with an ellipsis when it is
/// longer.
fn shortened(line: &str) -> String {
    let mut letters = line.chars();
    let kept: String = letters.by_ref().take(MAX_COLUMNS).collect();
    match letters.next() {
        Some(_) => format!("{kept}…"),
        None => kept,
    }
}

/// The first lines of `part`'s text, [`MAX_LINES`] at most, and whether
/// the file has more than they show; `None` for a part that carries no
/// text ([`SlicePart::head`]) or an empty one. A last line the slice cut
/// short is left out, unless it is the only one.
pub fn first_lines(part: &SlicePart) -> Option<(String, bool)> {
    let head = part.head.as_deref()?;
    let whole = part.size.is_none_or(|size| size <= head.len() as u64);
    let mut lines: Vec<String> = head.lines().map(shortened).collect();
    if !whole && lines.len() > 1 {
        lines.pop();
    }
    let more = !whole || lines.len() > MAX_LINES;
    lines.truncate(MAX_LINES);
    (!lines.is_empty()).then(|| (lines.join("\n"), more))
}

/// What is said under the first lines of a file that has more.
pub fn cut_note(shown: usize) -> String {
    match shown {
        1 => "The first line; the file has more".to_owned(),
        n => format!("The first {n} lines; the file has more"),
    }
}

/// `text` in mono on the inset background, wrapped to the room.
fn mono_well(ui: &mut Ui, theme: &Theme, text: &str) {
    egui::Frame::NONE
        .fill(theme.inset)
        .stroke(Stroke::new(1.0, theme.hairline))
        .corner_radius(theme.radius)
        .inner_margin(Margin::same(10))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            let text = egui::RichText::new(text)
                .font(theme.mono())
                .color(theme.text);
            ui.add(egui::Label::new(text).wrap());
        });
}

/// What a made file is, under what it is called: its [`facts`], its
/// [`OPEN`] button, and its first lines when it is text.
pub fn about(ui: &mut Ui, theme: &Theme, part: &SlicePart, out: &mut ViewResponse) {
    let quiet = |text: String| {
        egui::RichText::new(text)
            .size(theme.caption_size)
            .color(theme.text_tertiary)
    };
    ui.add(egui::Label::new(quiet(facts(part))).wrap());
    open_button(ui, part, out);
    if let Some((lines, more)) = first_lines(part) {
        ui.add_space(theme.gap / 2.0);
        mono_well(ui, theme, &lines);
        if more {
            ui.label(quiet(cut_note(lines.lines().count())));
        }
    }
}

impl ViewComponent for FileView {
    fn id(&self) -> &'static str {
        "view.file"
    }

    fn render(
        &self,
        ui: &mut Ui,
        cx: &ViewCx<'_>,
        slice: &ModelSlice,
        props: &Props<'_>,
        _state: &mut ComponentState,
    ) -> ViewResponse {
        if states::stateful(ui, cx.theme, slice, cx.empty_hint) {
            return ViewResponse::default();
        }
        let Some((_, part)) = slot_file(slice, "") else {
            states::unsupported(ui, cx.theme, self.id(), slice);
            return ViewResponse::default();
        };
        let theme = cx.theme;
        let quiet = |text: String| {
            egui::RichText::new(text)
                .size(theme.caption_size)
                .color(theme.text_tertiary)
        };
        let label = props
            .str("label")
            .map_or_else(|| humanize(split_slot(&part.slot).0), str::to_owned);
        let mut out = ViewResponse::default();
        ui.vertical(|ui| {
            ui.set_width(ui.available_width());
            // As a part of an item's area it is called so over it, as
            // every part is.
            if props.str(SECTION).is_none() {
                ui.label(egui::RichText::new(label).color(theme.text).strong());
            }
            if !is_made(&part) {
                ui.label(quiet(NOT_MADE.to_owned()));
                return;
            }
            about(ui, theme, &part, &mut out);
        });
        out
    }
}

#[cfg(test)]
mod tests;
