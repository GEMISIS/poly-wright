//! Changes: every specialist task in a list on the left, waiting ones
//! first, and the selected task's changes on the right: its summary, the
//! files it touched, Apply and Discard (each confirmed in plain words), and
//! the diff.
//!
//! The diff reads like a code review tool's: each file under a header bar
//! with its own counts, hunks marked, old and new line numbers in a gutter,
//! added lines tinted mint and removed lines red, all in mono on the inset
//! surface. Only the rows in view are laid out, so a diff of any size draws
//! in the same time.

use std::cmp::Reverse;

use eframe::egui::{self, Align, Align2, Layout, Margin, Rect, Stroke, Ui, pos2, vec2};
use polywright_core::task::{ChangedFile, FileChange, TaskDisposition, TaskRecord};
use polywright_core::{Command, TaskId, TaskStatus};

use super::common::{self, status_text};
use super::{Confirm, Out, UiState};
use crate::diff::{self, DiffLine, LineKind};
use crate::icons::{self, Icon};
use crate::model::tasks::{DiffState, TaskAction, Tasks};
use crate::theme::{Palette, Text, Tone, Weight, colors, font, radius, space};
use crate::widgets::{
    self, Button, CardOpts, Size, card, empty_state, skeleton, spinner, status_dot, tag,
};

/// How wide the task list is, in points.
const LIST_WIDTH: f32 = 300.0;

/// What the page says before there are tasks.
pub(crate) const NO_TASKS: &str = "When a specialist finishes a task, its changes wait here \
    for you to apply or discard.";

/// What the right pane says before a task is picked.
pub(crate) const PICK_TASK: &str = "Pick a task on the left to see what it changed.";

/// What applying does, as its confirmation says.
pub(crate) const APPLY_NOTE: &str = "This merges the task's changes into your branch. You can \
    undo it with git.";

/// What discarding does, as its confirmation says.
pub(crate) const DISCARD_NOTE: &str = "This deletes the task's changes. It can't be undone.";

/// What a diff that could not be read says first.
pub(crate) const DIFF_FAILED: &str = "These changes couldn’t be loaded.";

/// The tasks in the order the list shows them: finished ones whose changes
/// wait for a decision first, then those still running, then those already
/// applied or discarded, newest first within each.
pub(crate) fn ordered(tasks: &[TaskRecord]) -> Vec<&TaskRecord> {
    let mut ordered: Vec<&TaskRecord> = tasks.iter().collect();
    ordered.sort_by_key(|record| (rank(record), Reverse(record.created_at)));
    ordered
}

/// Where a task falls in the list: 0 waits for review, 1 is running, 2 is
/// decided.
fn rank(record: &TaskRecord) -> u8 {
    match record.disposition {
        TaskDisposition::Pending if record.status.is_terminal() => 0,
        TaskDisposition::Pending => 1,
        TaskDisposition::Applied | TaskDisposition::Discarded => 2,
    }
}

/// Where a task stands as its row in the list says it, with its tone: a
/// failure first, then what is left to do about its changes.
pub(crate) fn row_state(record: &TaskRecord) -> (&'static str, Tone) {
    match (&record.status, record.disposition) {
        (TaskStatus::Failed { .. }, _) => ("Failed", Tone::Danger),
        (TaskStatus::Cancelled, _) => ("Cancelled", Tone::Neutral),
        (TaskStatus::NeedsAttention { .. }, _) => ("Needs your input", Tone::Warning),
        (status, _) if !status.is_terminal() => ("Working", Tone::Info),
        (_, disposition) => {
            let tone = match disposition {
                TaskDisposition::Pending => Tone::Warning,
                TaskDisposition::Applied => Tone::Success,
                TaskDisposition::Discarded => Tone::Neutral,
            };
            (common::disposition_text(record), tone)
        }
    }
}

/// Draw the Changes page.
pub(crate) fn show(ui: &mut Ui, tasks: &Tasks, ui_state: &mut UiState, out: &mut Out<'_>) {
    if tasks.records.is_empty() {
        if tasks.loading {
            ui.label(Text::Caption.color("Loading tasks…", colors(ui).text_tertiary));
            ui.add_space(space::S8);
            for _ in 0..3 {
                skeleton(ui, vec2(LIST_WIDTH, 64.0));
                ui.add_space(space::S8);
            }
        } else {
            ui.add_space(space::S32);
            empty_state(ui, Icon::Diff, "No changes to review", NO_TASKS, None);
        }
        return;
    }
    egui::Panel::left("polywright-changes-list")
        .resizable(false)
        .exact_size(LIST_WIDTH)
        .show_separator_line(false)
        .frame(egui::Frame::NONE.inner_margin(Margin {
            left: 0,
            right: space::S20 as i8,
            top: 0,
            bottom: 0,
        }))
        .show(ui, |ui| list(ui, tasks, ui_state, out));
    let selected = ui_state.selected_task.clone();
    match selected.as_ref().and_then(|task| tasks.get(task)) {
        Some(record) => detail(ui, record, tasks, ui_state, out),
        None => {
            ui.add_space(space::S48);
            empty_state(ui, Icon::Diff, "Select a task", PICK_TASK, None);
        }
    }
}

fn list(ui: &mut Ui, tasks: &Tasks, ui_state: &mut UiState, out: &mut Out<'_>) {
    egui::ScrollArea::vertical()
        .id_salt("polywright-task-list")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = space::S8;
            for record in ordered(&tasks.records) {
                let selected = ui_state.selected_task.as_ref() == Some(&record.id);
                if task_row(ui, record, selected).clicked() {
                    ui_state.select_task(&record.id, out.outbox);
                }
            }
        });
}

/// One task in the list: its title, its specialist, and where it stands.
fn task_row(ui: &mut Ui, record: &TaskRecord, selected: bool) -> egui::Response {
    let opts = CardOpts {
        interactive: true,
        padding: space::S12,
        name: &record.title,
        ..CardOpts::default()
    };
    let response = card(ui, opts, |ui| {
        let p = colors(ui);
        ui.spacing_mut().item_spacing.y = space::S4;
        ui.add(egui::Label::new(Text::BodyStrong.color(&record.title, p.text)).truncate());
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = space::S8;
            ui.label(Text::Mono.color(&record.specialist, p.text_tertiary));
            state_words(ui, row_state(record));
        });
    });
    if selected {
        let accent = colors(ui).accent;
        ui.painter().rect_stroke(
            response.rect,
            radius::CARD,
            Stroke::new(1.5, accent),
            egui::StrokeKind::Inside,
        );
    }
    response
}

/// A state in words after a dot, or after an x for a failure.
fn state_words(ui: &mut Ui, (words, tone): (&str, Tone)) {
    let p = colors(ui);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = space::S4;
        if tone == Tone::Danger {
            icons::show(ui, Icon::Close, 12.0, p.danger);
        } else {
            status_dot(ui, tone, tone == Tone::Info);
        }
        ui.label(Text::Caption.color(words, p.tone(tone)));
    });
}

fn detail(
    ui: &mut Ui,
    record: &TaskRecord,
    tasks: &Tasks,
    ui_state: &mut UiState,
    out: &mut Out<'_>,
) {
    let p = colors(ui);
    ui.horizontal_top(|ui| {
        ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
            ui.spacing_mut().item_spacing.x = space::S8;
            actions(ui, record, tasks, ui_state, out);
            ui.with_layout(Layout::top_down(Align::Min), |ui| {
                ui.add(egui::Label::new(Text::Headline.color(&record.title, p.text)).wrap());
                ui.add_space(space::S4);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = space::S8;
                    tag(ui, &record.specialist, Tone::Neutral);
                    state_words(ui, row_state(record));
                    if !record.status.is_terminal() {
                        let words = status_text(&record.status);
                        ui.label(Text::Caption.color(words, p.text_tertiary));
                    }
                });
            });
        });
    });
    if let Some(result) = &record.result {
        ui.add_space(space::S12);
        ui.add(egui::Label::new(Text::Body.color(&result.summary, p.text_secondary)).wrap());
        if !result.changed_files.is_empty() {
            ui.add_space(space::S8);
            for file in &result.changed_files {
                changed_file_row(ui, file);
            }
        }
        for note in &result.notes {
            ui.add_space(space::S4);
            ui.horizontal_top(|ui| {
                icons::show(ui, Icon::Warning, 14.0, p.warning);
                ui.add(egui::Label::new(Text::Callout.color(note, p.text)).wrap());
            });
        }
        if !can_apply(record) {
            ui.add_space(space::S4);
            ui.add(egui::Label::new(Text::Callout.color(NOT_APPLICABLE, p.text_secondary)).wrap());
        }
    }
    if let Some(refusal) = tasks.action_refusal(&record.id) {
        ui.add_space(space::S8);
        common::refusal(ui, refusal);
    }
    ui.add_space(space::S16);
    diff_pane(ui, &record.id, tasks.diffs.get(&record.id), out);
}

/// A changed file as the summary lists it, such as `M app.js`.
pub(crate) fn changed_file(file: &ChangedFile) -> String {
    format!("{} {}", change_letter(file.change).0, file.path)
}

/// The letter a change is marked with, and its tone.
pub(crate) fn change_letter(change: FileChange) -> (&'static str, Tone) {
    match change {
        FileChange::Added => ("A", Tone::Success),
        FileChange::Modified => ("M", Tone::Info),
        FileChange::Deleted => ("D", Tone::Danger),
        FileChange::Other => ("R", Tone::Neutral),
    }
}

/// One changed file: its letter in a small tinted square, then its path,
/// which opens the file in the editor unless the task removed it.
fn changed_file_row(ui: &mut Ui, file: &ChangedFile) {
    let p = colors(ui);
    let (letter, tone) = change_letter(file.change);
    let opens = file.change != FileChange::Deleted;
    let sense = if opens {
        egui::Sense::click()
    } else {
        egui::Sense::hover()
    };
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), 22.0), sense);
    let text = changed_file(file);
    let role = if opens {
        egui::Role::Link
    } else {
        egui::Role::Label
    };
    response.widget_info(|| egui::WidgetInfo::labeled(role, true, &text));
    if response.clicked() {
        super::editor::open_later(ui.ctx(), &file.path);
    }
    let path_color = if opens && crate::widgets::hand(ui, response).hovered() {
        p.accent_text
    } else {
        p.text_secondary
    };
    let badge = Rect::from_min_size(pos2(rect.left(), rect.center().y - 8.0), vec2(16.0, 16.0));
    ui.painter()
        .rect_filled(badge, radius::TAG / 2, p.tone_subtle(tone));
    ui.painter().text(
        badge.center(),
        Align2::CENTER_CENTER,
        letter,
        font(10.0, Weight::MonoMedium),
        p.tone(tone),
    );
    ui.painter().text(
        pos2(badge.right() + space::S8, rect.center().y),
        Align2::LEFT_CENTER,
        &file.path,
        Text::Mono.font(),
        path_color,
    );
}

/// What the page says instead of offering Apply for a task whose result
/// has notes: its changes were not committed whole.
pub(crate) const NOT_APPLICABLE: &str =
    "These changes can't be applied because of the problems above. You can discard them.";

/// Whether a task's changes can be applied: not when collecting its result
/// ran into problems, which its notes list.
pub(crate) fn can_apply(record: &TaskRecord) -> bool {
    record
        .result
        .as_ref()
        .is_none_or(|result| result.notes.is_empty())
}

/// Apply and Discard, each confirmed before it is sent, for a finished task
/// whose changes wait for a decision. Apply is not offered for changes
/// with problems. Laid out right to left.
fn actions(
    ui: &mut Ui,
    record: &TaskRecord,
    tasks: &Tasks,
    ui_state: &mut UiState,
    out: &mut Out<'_>,
) {
    let p = colors(ui);
    if let Some(action) = tasks.acting.get(&record.id) {
        let text = match action {
            TaskAction::Apply => "Applying the changes…",
            TaskAction::Discard => "Discarding the changes…",
        };
        ui.label(Text::Callout.color(text, p.text_secondary));
        spinner(ui, 14.0);
        return;
    }
    if !record.status.is_terminal() || record.disposition != TaskDisposition::Pending {
        return;
    }
    let id = &record.id;
    if can_apply(record) {
        let apply = Button::primary("Apply changes").size(Size::Small).show(ui);
        let step = Confirm::Apply(id.clone());
        confirmed(
            ui_state,
            out,
            &apply,
            step,
            APPLY,
            Command::ApplyTask(id.clone()),
        );
    }
    let discard = Button::destructive("Discard").size(Size::Small).show(ui);
    let step = Confirm::Discard(id.clone());
    confirmed(
        ui_state,
        out,
        &discard,
        step,
        DISCARD,
        Command::DiscardTask(id.clone()),
    );
}

/// How Apply is confirmed.
pub(crate) const APPLY: widgets::Confirm<'static> = widgets::Confirm {
    title: "Apply these changes?",
    body: APPLY_NOTE,
    confirm: "Apply",
    destructive: false,
};

/// How Discard is confirmed.
pub(crate) const DISCARD: widgets::Confirm<'static> = widgets::Confirm {
    title: "Discard these changes?",
    body: DISCARD_NOTE,
    confirm: "Discard changes",
    destructive: true,
};

/// Open `step`'s confirmation, which asks `ask`, when `button` is clicked,
/// and send `command` once it is confirmed.
fn confirmed(
    ui_state: &mut UiState,
    out: &mut Out<'_>,
    button: &egui::Response,
    step: Confirm,
    ask: widgets::Confirm<'_>,
    command: Command,
) {
    if button.clicked() {
        ui_state.confirm = Some(step.clone());
    }
    let mut open = ui_state.confirm.as_ref() == Some(&step);
    let was_open = open;
    if widgets::confirm_popover(button, &mut open, ask) == Some(true) {
        out.outbox.push(command);
    }
    if was_open && !open {
        ui_state.confirm = None;
    }
}

/// The diff, or where it is.
fn diff_pane(ui: &mut Ui, task: &TaskId, state: Option<&DiffState>, out: &mut Out<'_>) {
    let p = colors(ui);
    match state {
        None => load_button(ui, task, "Load changes", out),
        Some(DiffState::Failed(message)) => diff_failed(ui, task, message, out),
        Some(DiffState::Loading) => {
            ui.label(Text::Caption.color("Loading the changes…", p.text_tertiary));
            ui.add_space(space::S8);
            for _ in 0..6 {
                skeleton(ui, vec2(ui.available_width(), 14.0));
                ui.add_space(space::S8);
            }
        }
        Some(DiffState::Loaded(lines)) if lines.is_empty() => {
            ui.label(Text::Callout.color("This task changed no files.", p.text_tertiary));
        }
        Some(DiffState::Loaded(lines)) => {
            let stats = diff::stats(lines);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = space::S8;
                ui.label(Text::Mono.color(diff::files_text(stats), p.text_tertiary));
                ui.label(Text::Mono.color(format!("+{}", stats.added), p.success));
                ui.label(Text::Mono.color(format!("−{}", stats.removed), p.danger));
            });
            ui.add_space(space::S8);
            diff_lines(ui, lines);
        }
    }
}

/// A diff that could not be read: what happened, the reason under
/// Details, and Try again.
fn diff_failed(ui: &mut Ui, task: &TaskId, message: &str, out: &mut Out<'_>) {
    let p = colors(ui);
    egui::Frame::NONE
        .fill(p.danger_subtle)
        .corner_radius(radius::CARD)
        .inner_margin(Margin::same(space::S16 as i8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal_top(|ui| {
                icons::show(ui, Icon::Close, 16.0, p.danger);
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = space::S4;
                    ui.label(Text::BodyStrong.color(DIFF_FAILED, p.text));
                    let text = format!("Could not read the changes: {message}");
                    ui.add(egui::Label::new(Text::Callout.color(text, p.text_secondary)).wrap());
                    ui.add_space(space::S4);
                    load_button(ui, task, "Try again", out);
                });
            });
        });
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

/// The diff's rows, mono on the inset background.
pub(crate) fn diff_lines(ui: &mut Ui, lines: &[DiffLine]) {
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
    egui::Frame::NONE
        .fill(p.inset)
        .stroke(Stroke::new(1.0, p.hairline))
        .corner_radius(radius::CARD)
        .inner_margin(Margin::same(1))
        .show(ui, |ui| {
            egui::ScrollArea::both()
                .id_salt("polywright-diff")
                .auto_shrink([false, false])
                .show_rows(ui, ROW_HEIGHT, rows.len(), |ui, visible| {
                    ui.spacing_mut().item_spacing.y = 0.0;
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
