//! Changes: every specialist task, waiting ones first, and the selected
//! task's diff with two-step Apply and Discard.

use std::cmp::Reverse;

use eframe::egui::{self, RichText, TextStyle, Ui};
use polywright_audio::Cue;
use polywright_core::task::{ChangedFile, FileChange, TaskDisposition, TaskRecord};
use polywright_core::{Command, TaskId};

use super::common::{self, status_text, status_tone, tone_color};
use super::{Confirm, Out, UiState};
use crate::diff::{self, DiffLine, LineKind};
use crate::model::tasks::{DiffState, TaskAction, Tasks};
use crate::theme;
use crate::widgets;

/// How wide the task list is, in points.
const LIST_WIDTH: f32 = 280.0;

/// What the list says before there are tasks.
pub(crate) const NO_TASKS: &str = "No tasks yet. When the Project Agent hands work to a \
    specialist, its changes wait here for your review.";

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

/// Draw the Changes view.
pub(crate) fn show(ui: &mut Ui, tasks: &Tasks, ui_state: &mut UiState, out: &mut Out<'_>) {
    egui::Panel::left("polywright-changes-list")
        .resizable(false)
        .exact_size(LIST_WIDTH)
        .show(ui, |ui| list(ui, tasks, ui_state, out));
    let selected = ui_state.selected_task.clone();
    match selected {
        None => {
            ui.label(RichText::new("Pick a task to see its changes.").weak());
        }
        Some(task) => match tasks.get(&task) {
            Some(record) => detail(ui, record, tasks, ui_state, out),
            None => {
                ui.label(RichText::new("That task is not listed.").weak());
            }
        },
    }
}

fn list(ui: &mut Ui, tasks: &Tasks, ui_state: &mut UiState, out: &mut Out<'_>) {
    ui.heading("Changes");
    if tasks.records.is_empty() {
        let text = if tasks.loading {
            "Loading tasks..."
        } else {
            NO_TASKS
        };
        ui.label(RichText::new(text).weak());
        return;
    }
    egui::ScrollArea::vertical()
        .id_salt("polywright-task-list")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            for record in ordered(&tasks.records) {
                let selected = ui_state.selected_task.as_ref() == Some(&record.id);
                if widgets::selectable(ui, out.feedback, selected, &record.title).clicked() {
                    ui_state.select_task(&record.id, out.outbox);
                }
                let color = tone_color(ui, status_tone(&record.status));
                let line = format!(
                    "{} - {}",
                    record.specialist,
                    common::disposition_text(record)
                );
                ui.label(RichText::new(line).small().color(color));
                ui.add_space(4.0);
            }
        });
}

fn detail(
    ui: &mut Ui,
    record: &TaskRecord,
    tasks: &Tasks,
    ui_state: &mut UiState,
    out: &mut Out<'_>,
) {
    ui.heading(&record.title);
    let color = tone_color(ui, status_tone(&record.status));
    ui.horizontal_wrapped(|ui| {
        ui.label(RichText::new(&record.specialist).weak());
        ui.label(RichText::new(status_text(&record.status)).color(color));
        ui.label(RichText::new(common::disposition_text(record)).weak());
    });
    if let Some(result) = &record.result {
        ui.label(&result.summary);
        for file in &result.changed_files {
            ui.label(RichText::new(changed_file(file)).monospace().small());
        }
        let warn = theme::palette(ui.visuals()).warn;
        for note in &result.notes {
            ui.label(RichText::new(note).color(warn));
        }
    }
    if let Some(refusal) = tasks.action_refusal(&record.id) {
        common::refusal(ui, refusal);
    }
    actions(ui, record, tasks, ui_state, out);
    ui.add_space(6.0);
    diff_pane(ui, &record.id, tasks.diffs.get(&record.id), out);
}

/// A changed file as the summary lists it, such as `M app.js`.
pub(crate) fn changed_file(file: &ChangedFile) -> String {
    let letter = match file.change {
        FileChange::Added => "A",
        FileChange::Modified => "M",
        FileChange::Deleted => "D",
        FileChange::Other => "R",
    };
    format!("{letter} {}", file.path)
}

/// What the Changes view says instead of offering Apply for a task whose
/// result has notes: its changes were not committed whole.
pub(crate) const NOT_APPLICABLE: &str =
    "These changes cannot be applied because of the problems above. You can discard them.";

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
/// with problems.
fn actions(
    ui: &mut Ui,
    record: &TaskRecord,
    tasks: &Tasks,
    ui_state: &mut UiState,
    out: &mut Out<'_>,
) {
    if let Some(action) = tasks.acting.get(&record.id) {
        let text = match action {
            TaskAction::Apply => "Applying the changes...",
            TaskAction::Discard => "Discarding the changes...",
        };
        ui.label(RichText::new(text).weak());
        return;
    }
    if !record.status.is_terminal() || record.disposition != TaskDisposition::Pending {
        return;
    }
    let id = &record.id;
    let confirming = confirming(ui_state.confirm.as_ref(), id);
    ui.horizontal(|ui| match confirming {
        Some(action) => {
            let (text, command) = match action {
                TaskAction::Apply => ("Confirm apply", Command::ApplyTask(id.clone())),
                TaskAction::Discard => ("Confirm discard", Command::DiscardTask(id.clone())),
            };
            if widgets::primary_button(ui, out.feedback, text, Cue::Click).clicked() {
                out.outbox.push(command);
                ui_state.confirm = None;
            }
            if widgets::button(ui, out.feedback, "Cancel").clicked() {
                ui_state.confirm = None;
            }
        }
        None => {
            if !can_apply(record) {
                ui.label(RichText::new(NOT_APPLICABLE).small().weak());
            } else if widgets::button(ui, out.feedback, "Apply...").clicked() {
                ui_state.confirm = Some(Confirm::Apply(id.clone()));
            }
            if widgets::button(ui, out.feedback, "Discard...").clicked() {
                ui_state.confirm = Some(Confirm::Discard(id.clone()));
            }
        }
    });
    if confirming.is_some() {
        let note = "Applying merges the task's branch into your project; discarding deletes it.";
        ui.label(RichText::new(note).small().weak());
    }
}

/// The action on `task` waiting for its confirmation, if any.
pub(crate) fn confirming(confirm: Option<&Confirm>, task: &TaskId) -> Option<TaskAction> {
    match confirm {
        Some(Confirm::Apply(waiting)) if waiting == task => Some(TaskAction::Apply),
        Some(Confirm::Discard(waiting)) if waiting == task => Some(TaskAction::Discard),
        _ => None,
    }
}

/// The diff, or where it is.
fn diff_pane(ui: &mut Ui, task: &TaskId, state: Option<&DiffState>, out: &mut Out<'_>) {
    match state {
        None => load_button(ui, task, "Load changes", out),
        Some(DiffState::Failed(message)) => {
            let bad = theme::palette(ui.visuals()).bad;
            let text = format!("Could not read the changes: {message}");
            ui.label(RichText::new(text).color(bad));
            load_button(ui, task, "Try again", out);
        }
        Some(DiffState::Loading) => {
            ui.label(RichText::new("Loading the changes...").weak());
        }
        Some(DiffState::Loaded(lines)) if lines.is_empty() => {
            ui.label(RichText::new("No changes.").weak());
        }
        Some(DiffState::Loaded(lines)) => {
            ui.label(RichText::new(diff::stats_text(diff::stats(lines))).weak());
            diff_lines(ui, lines);
        }
    }
}

fn load_button(ui: &mut Ui, task: &TaskId, text: &str, out: &mut Out<'_>) {
    if widgets::button(ui, out.feedback, text).clicked() {
        out.outbox.push(Command::LoadDiff(task.clone()));
    }
}

/// The diff's lines, monospace and colored. Only the rows in view are laid
/// out, so a diff of any size draws in the same time.
fn diff_lines(ui: &mut Ui, lines: &[DiffLine]) {
    let row_height = ui.text_style_height(&TextStyle::Monospace);
    egui::Frame::new()
        .fill(ui.visuals().extreme_bg_color)
        .stroke(ui.visuals().widgets.noninteractive.bg_stroke)
        .corner_radius(theme::CORNER_RADIUS)
        .inner_margin(egui::Margin::symmetric(10, 8))
        .show(ui, |ui| {
            egui::ScrollArea::both()
                .id_salt("polywright-diff")
                .auto_shrink([false, false])
                .show_rows(ui, row_height, lines.len(), |ui, rows| {
                    for line in lines.get(rows).unwrap_or_default() {
                        ui.add(egui::Label::new(line_text(ui, line)).extend());
                    }
                });
        });
}

/// How one diff line is drawn.
pub(crate) fn line_text(ui: &Ui, line: &DiffLine) -> RichText {
    let palette = theme::palette(ui.visuals());
    let text = RichText::new(&line.text).monospace();
    match line.kind {
        LineKind::File => text.strong().color(palette.text_strong),
        LineKind::Meta => text.weak(),
        LineKind::Hunk => text.color(palette.accent),
        LineKind::Added => text.color(palette.good),
        LineKind::Removed => text.color(palette.bad),
        LineKind::Context => text,
    }
}
