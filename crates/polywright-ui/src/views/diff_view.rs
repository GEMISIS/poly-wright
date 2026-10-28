//! A diff, drawn the way a code review tool draws one: each file under a
//! header bar with its own counts, hunks marked, old and new line numbers
//! in a gutter, added lines tinted mint and removed lines red, all in mono
//! on the inset surface. Only the rows in view are laid out, so a diff of
//! any size draws in the same time. History shows a task's changes with
//! it, and the conflict sheet its Compare.

use eframe::egui::{self, Align2, Margin, Rect, Stroke, Ui, pos2, vec2};
use polywright_core::{Command, TaskId};

use super::Out;
use crate::diff::{self, DiffLine, LineKind};
use crate::icons::{self, Icon};
use crate::model::tasks::DiffState;
use crate::theme::{Palette, Text, Tone, Weight, colors, font, radius, space};
use crate::widgets::{Banner, Button, Size, banner, skeleton};

/// What a diff that could not be read says first.
pub(crate) const DIFF_FAILED: &str = "These changes couldn’t be loaded.";

/// What a diff with no files says.
pub(crate) const NO_FILES: &str = "This task changed no files.";

/// The diff of `task`, or where it is: a way to load it, its skeleton while
/// it loads, why it could not be read, or the counts and the lines.
pub(crate) fn pane(ui: &mut Ui, task: &TaskId, state: Option<&DiffState>, out: &mut Out<'_>) {
    let p = colors(ui);
    match state {
        None => load_button(ui, task, "Load changes", out),
        Some(DiffState::Failed(message)) => failed(ui, task, message, out),
        Some(DiffState::Loading) => {
            ui.label(Text::Caption.color("Loading the changes…", p.text_tertiary));
            ui.add_space(space::S8);
            for _ in 0..6 {
                skeleton(ui, vec2(ui.available_width(), 14.0));
                ui.add_space(space::S8);
            }
        }
        Some(DiffState::Loaded(lines)) if lines.is_empty() => {
            ui.label(Text::Callout.color(NO_FILES, p.text_tertiary));
        }
        Some(DiffState::Loaded(lines)) => {
            counts(ui, lines);
            ui.add_space(space::S8);
            lines_view(ui, lines, "polywright-diff", f32::INFINITY);
        }
    }
}

/// How many files and lines `lines` change, in mono: "2 files changed +4
/// −1".
pub(crate) fn counts(ui: &mut Ui, lines: &[DiffLine]) {
    let p = colors(ui);
    let stats = diff::stats(lines);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = space::S8;
        ui.label(Text::Mono.color(diff::files_text(stats), p.text_tertiary));
        ui.label(Text::Mono.color(format!("+{}", stats.added), p.success));
        ui.label(Text::Mono.color(format!("−{}", stats.removed), p.danger));
    });
}

/// A diff that could not be read: a calm banner saying so, the reason
/// behind Details, and Try again.
fn failed(ui: &mut Ui, task: &TaskId, message: &str, out: &mut Out<'_>) {
    banner(
        ui,
        Banner::new(Tone::Danger, DIFF_FAILED).details(Some(message)),
    );
    ui.add_space(space::S8);
    load_button(ui, task, "Try again", out);
}

fn load_button(ui: &mut Ui, task: &TaskId, text: &str, out: &mut Out<'_>) {
    if Button::secondary(text).size(Size::Small).show(ui).clicked() {
        out.outbox.push(Command::LoadDiff(task.clone()));
    }
}

/// One row of the diff as it is drawn.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Row<'a> {
    /// Space before a file, after the first.
    Gap,
    /// A file's header bar: its path, what happened to it, and its counts.
    File {
        /// The file's path.
        path: &'a str,
        /// `new`, `deleted` or `renamed`, when the file was.
        note: Option<&'static str>,
        /// Lines added in it.
        added: usize,
        /// Lines removed from it.
        removed: usize,
    },
    /// A hunk header.
    Hunk(&'a str),
    /// A changed or kept line, with its old and new line numbers.
    Line {
        /// Added, removed or context.
        kind: LineKind,
        /// Its number before the change.
        old: Option<u32>,
        /// Its number after it.
        new: Option<u32>,
        /// Its text, without the leading `+`, `-` or space.
        text: &'a str,
    },
}

/// Where a hunk header `@@ -a,b +c,d @@` starts on each side.
pub(crate) fn hunk_starts(header: &str) -> (u32, u32) {
    let mut parts = header.split_whitespace().skip(1);
    let mut start = |prefix: char| {
        parts
            .next()
            .and_then(|part| part.strip_prefix(prefix))
            .and_then(|part| part.split(',').next())
            .and_then(|number| number.parse().ok())
            .unwrap_or(1)
    };
    let old = start('-');
    let new = start('+');
    (old, new)
}

/// What the meta lines after a file's header say happened to it.
fn file_note(meta: &str) -> Option<&'static str> {
    if meta.starts_with("new file") {
        Some("new")
    } else if meta.starts_with("deleted file") {
        Some("deleted")
    } else if meta.starts_with("rename from") {
        Some("renamed")
    } else if meta.starts_with("Binary files") {
        Some("binary")
    } else {
        None
    }
}

/// The diff's lines as rows to draw: a header bar per file with its counts
/// (its other header lines folded into a note), hunk headers, and every
/// line numbered on both sides.
pub(crate) fn rows(lines: &[DiffLine]) -> Vec<Row<'_>> {
    let mut rows = Vec::with_capacity(lines.len());
    let mut file: Option<usize> = None;
    let (mut old, mut new) = (0, 0);
    for line in lines {
        match line.kind {
            LineKind::File => {
                if file.is_some() {
                    rows.push(Row::Gap);
                }
                file = Some(rows.len());
                rows.push(Row::File {
                    path: &line.text,
                    note: None,
                    added: 0,
                    removed: 0,
                });
            }
            LineKind::Meta => {
                if let (Some(at), Some(found)) = (file, file_note(&line.text))
                    && let Some(Row::File { note, .. }) = rows.get_mut(at)
                {
                    *note = Some(found);
                }
            }
            LineKind::Hunk => {
                (old, new) = hunk_starts(&line.text);
                rows.push(Row::Hunk(&line.text));
            }
            kind => {
                let text = line.text.get(1..).unwrap_or_default();
                let (before, after) = match kind {
                    LineKind::Added => (None, Some(new)),
                    LineKind::Removed => (Some(old), None),
                    _ => (Some(old), Some(new)),
                };
                old += u32::from(before.is_some());
                new += u32::from(after.is_some());
                if let Some(Row::File { added, removed, .. }) = file.and_then(|at| rows.get_mut(at))
                {
                    *added += usize::from(kind == LineKind::Added);
                    *removed += usize::from(kind == LineKind::Removed);
                }
                rows.push(Row::Line {
                    kind,
                    old: before,
                    new: after,
                    text,
                });
            }
        }
    }
    rows
}

/// How tall each row of the diff is.
const ROW_HEIGHT: f32 = 22.0;

/// How wide each line-number column is.
const GUTTER: f32 = 44.0;

/// The diff's rows, mono on the inset background, scrolling under the id
/// `salt`, at most `max_height` tall.
pub(crate) fn lines_view(ui: &mut Ui, lines: &[DiffLine], salt: &str, max_height: f32) {
    let p = colors(ui);
    let rows = rows(lines);
    let mono = Text::Mono.font();
    let char_width = ui.ctx().fonts_mut(|fonts| fonts.glyph_width(&mono, '0'));
    let longest = rows
        .iter()
        .map(|row| match row {
            Row::Line { text, .. } => text.chars().count(),
            Row::Hunk(text) | Row::File { path: text, .. } => text.chars().count(),
            Row::Gap => 0,
        })
        .max()
        .unwrap_or(0);
    let content = GUTTER * 2.0 + 24.0 + longest as f32 * char_width + space::S24;
    // A diff with a height limit, such as Compare's, is as tall as its rows
    // up to it; the page's fills the room it has.
    let tall = match max_height.is_finite() {
        true => (rows.len() as f32 * ROW_HEIGHT).min(max_height),
        false => 0.0,
    };
    egui::Frame::NONE
        .fill(p.inset)
        .stroke(Stroke::new(1.0, p.hairline))
        .corner_radius(radius::CARD)
        .inner_margin(Margin::same(1))
        .show(ui, |ui| {
            // Rows sit flush, and the scroll area counts them by the spacing
            // it is given here, not the spacing inside: a gap left here
            // makes it think the rows taller than they are and stop drawing
            // them short of the bottom.
            ui.spacing_mut().item_spacing.y = 0.0;
            egui::ScrollArea::both()
                .id_salt(salt)
                .max_height(max_height)
                .min_scrolled_height(tall)
                .auto_shrink([false, max_height.is_finite()])
                .show_rows(ui, ROW_HEIGHT, rows.len(), |ui, visible| {
                    let width = ui.available_width().max(content);
                    for row in rows.get(visible).unwrap_or_default() {
                        diff_row(ui, row, width);
                    }
                });
        });
}

/// Draw one row of the diff, `width` wide.
fn diff_row(ui: &mut Ui, row: &Row<'_>, width: f32) {
    let p = colors(ui);
    let (rect, response) = ui.allocate_exact_size(vec2(width, ROW_HEIGHT), egui::Sense::hover());
    let said = match row {
        Row::Gap => String::new(),
        Row::File { path, .. } => (*path).to_string(),
        Row::Hunk(text) => (*text).to_string(),
        Row::Line { kind, text, .. } => format!("{}{text}", ascii_marker(*kind)),
    };
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, &said));
    let painter = ui.painter();
    let mono = Text::Mono.font();
    match row {
        Row::Gap => {}
        Row::File {
            path,
            note,
            added,
            removed,
        } => {
            painter.rect_filled(rect, 0, p.raised);
            painter.hline(
                rect.x_range(),
                rect.bottom() - 0.5,
                Stroke::new(1.0, p.hairline),
            );
            let icon =
                Rect::from_center_size(pos2(rect.left() + 18.0, rect.center().y), vec2(14.0, 14.0));
            icons::paint(painter, icon, Icon::Diff, p.text_tertiary);
            let at = pos2(rect.left() + 34.0, rect.center().y);
            let path_rect = painter.text(
                at,
                Align2::LEFT_CENTER,
                *path,
                font(12.0, Weight::MonoMedium),
                p.text,
            );
            if let Some(note) = note {
                let at = pos2(path_rect.right() + space::S8, rect.center().y);
                let small = Text::MonoSmall.font();
                painter.text(at, Align2::LEFT_CENTER, *note, small, p.text_tertiary);
            }
            let counts = painter.text(
                pos2(rect.right() - space::S12, rect.center().y),
                Align2::RIGHT_CENTER,
                format!("−{removed}"),
                Text::MonoSmall.font(),
                p.danger,
            );
            painter.text(
                pos2(counts.left() - space::S8, rect.center().y),
                Align2::RIGHT_CENTER,
                format!("+{added}"),
                Text::MonoSmall.font(),
                p.success,
            );
        }
        Row::Hunk(text) => {
            painter.rect_filled(rect, 0, p.info_subtle);
            painter.text(
                pos2(rect.left() + GUTTER * 2.0 + space::S8, rect.center().y),
                Align2::LEFT_CENTER,
                *text,
                mono,
                p.info,
            );
        }
        Row::Line {
            kind,
            old,
            new,
            text,
        } => {
            let (fill, mark, color) = line_colors(p, *kind);
            if let Some(fill) = fill {
                painter.rect_filled(rect, 0, fill);
            }
            let gutter = Rect::from_min_size(rect.min, vec2(GUTTER * 2.0, ROW_HEIGHT));
            painter.vline(gutter.right(), rect.y_range(), Stroke::new(1.0, p.hairline));
            for (column, number) in [old, new].into_iter().enumerate() {
                if let Some(number) = number {
                    painter.text(
                        pos2(
                            rect.left() + GUTTER * (column as f32 + 1.0) - space::S8,
                            rect.center().y,
                        ),
                        Align2::RIGHT_CENTER,
                        number.to_string(),
                        Text::MonoSmall.font(),
                        p.text_tertiary,
                    );
                }
            }
            let x = gutter.right() + space::S8;
            painter.text(
                pos2(x, rect.center().y),
                Align2::LEFT_CENTER,
                marker(*kind),
                mono.clone(),
                mark,
            );
            painter.text(
                pos2(x + 16.0, rect.center().y),
                Align2::LEFT_CENTER,
                *text,
                mono,
                color,
            );
        }
    }
}

/// The mark a line of `kind` starts with in the diff's own text, as
/// screen readers read it.
fn ascii_marker(kind: LineKind) -> &'static str {
    match kind {
        LineKind::Added => "+",
        LineKind::Removed => "-",
        _ => " ",
    }
}

/// The mark a line of `kind` is drawn with.
fn marker(kind: LineKind) -> &'static str {
    match kind {
        LineKind::Added => "+",
        LineKind::Removed => "−",
        _ => " ",
    }
}

/// The background, mark and text colors of a line of `kind`.
pub(crate) fn line_colors(
    p: &Palette,
    kind: LineKind,
) -> (Option<egui::Color32>, egui::Color32, egui::Color32) {
    match kind {
        LineKind::Added => (Some(p.success_subtle), p.success, p.text),
        LineKind::Removed => (Some(p.danger_subtle), p.danger, p.text),
        _ => (None, p.text_tertiary, p.text_secondary),
    }
}
