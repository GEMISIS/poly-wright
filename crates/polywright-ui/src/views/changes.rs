//! Changes: every specialist task, waiting ones first, and the selected
//! task's diff, with Apply and Discard each confirmed in plain words.

use std::cmp::Reverse;

use eframe::egui::{self, Align, Layout, Margin, Stroke, Ui, vec2};
use polywright_core::task::{ChangedFile, FileChange, TaskDisposition, TaskRecord};
use polywright_core::{Command, TaskId};

use super::common::{self, status_text, status_tone, tone_color};
use super::{Confirm, Out, UiState};
use crate::diff::{self, DiffLine, LineKind};
use crate::icons::Icon;
use crate::model::tasks::{DiffState, TaskAction, Tasks};
use crate::theme::{Text, colors, radius, space};
use crate::widgets::{self, Button, NavItem, Size, empty_state, nav_row, skeleton, spinner};

/// How wide the task list is, in points.
const LIST_WIDTH: f32 = 300.0;

/// What the page says before there are tasks.
pub(crate) const NO_TASKS: &str = "When a specialist finishes a task, its changes wait here \
    for you to apply or discard.";

/// What applying does, as its confirmation says.
pub(crate) const APPLY_NOTE: &str = "This merges the task's changes into your branch. You can \
    undo it with git.";

/// What discarding does, as its confirmation says.
pub(crate) const DISCARD_NOTE: &str = "This deletes the task's changes. It can't be undone.";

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

/// Draw the Changes page.
pub(crate) fn show(ui: &mut Ui, tasks: &Tasks, ui_state: &mut UiState, out: &mut Out<'_>) {
    if tasks.records.is_empty() {
        if tasks.loading {
            ui.label(Text::Caption.color("Loading tasks…", colors(ui).text_tertiary));
            for _ in 0..3 {
                skeleton(ui, vec2(LIST_WIDTH, 40.0));
                ui.add_space(space::S8);
            }
        } else {
            ui.add_space(space::S32);
            empty_state(ui, Icon::Diff, "No changes to review", NO_TASKS, None);
        }
        return;
    }
    let p = colors(ui);
    egui::Panel::left("polywright-changes-list")
        .resizable(false)
        .exact_size(LIST_WIDTH)
        .frame(egui::Frame::NONE.inner_margin(Margin {
            left: 0,
            right: space::S16 as i8,
            top: 0,
            bottom: 0,
        }))
        .show(ui, |ui| list(ui, tasks, ui_state, out));
    let selected = ui_state.selected_task.clone();
    match selected {
        None => {
            ui.add_space(space::S32);
            ui.vertical_centered(|ui| {
                ui.label(Text::Callout.color("Pick a task to see its changes.", p.text_tertiary));
            });
        }
        Some(task) => match tasks.get(&task) {
            Some(record) => detail(ui, record, tasks, ui_state, out),
            None => {
                ui.label(Text::Callout.color("That task is not listed.", p.text_tertiary));
            }
        },
    }
}

fn list(ui: &mut Ui, tasks: &Tasks, ui_state: &mut UiState, out: &mut Out<'_>) {
    egui::ScrollArea::vertical()
        .id_salt("polywright-task-list")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            for record in ordered(&tasks.records) {
                let selected = ui_state.selected_task.as_ref() == Some(&record.id);
                let item = NavItem {
                    label: &record.title,
                    badge: Some(&record.specialist),
                    selected,
                    ..NavItem::default()
                };
                if nav_row(ui, item).clicked() {
                    ui_state.select_task(&record.id, out.outbox);
                }
                let color = tone_color(ui, status_tone(&record.status));
                ui.horizontal(|ui| {
                    ui.add_space(10.0);
                    ui.label(Text::Caption.color(common::disposition_text(record), color));
                });
                ui.add_space(space::S8);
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
    let p = colors(ui);
    ui.horizontal(|ui| {
        ui.label(Text::Headline.color(&record.title, p.text));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            actions(ui, record, tasks, ui_state, out);
        });
    });
    let color = tone_color(ui, status_tone(&record.status));
    ui.horizontal_wrapped(|ui| {
        ui.label(Text::Mono.color(&record.specialist, p.text_tertiary));
        ui.label(Text::Callout.color(status_text(&record.status), color));
        ui.label(Text::Callout.color(common::disposition_text(record), p.text_secondary));
    });
    if let Some(result) = &record.result {
        ui.add_space(space::S8);
        ui.add(egui::Label::new(Text::Body.color(&result.summary, p.text)).wrap());
        for file in &result.changed_files {
            ui.label(Text::Mono.color(changed_file(file), p.text_secondary));
        }
        for note in &result.notes {
            ui.label(Text::Callout.color(note, p.warning));
        }
        if !can_apply(record) {
            ui.label(Text::Callout.color(NOT_APPLICABLE, p.text_secondary));
        }
    }
    if let Some(refusal) = tasks.action_refusal(&record.id) {
        common::refusal(ui, refusal);
    }
    ui.add_space(space::S12);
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
/// with problems. Drawn right to left.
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
        Some(DiffState::Failed(message)) => {
            let text = format!("Could not read the changes: {message}");
            ui.label(Text::Callout.color(text, p.danger));
            load_button(ui, task, "Try again", out);
        }
        Some(DiffState::Loading) => {
            ui.label(Text::Caption.color("Loading the changes…", p.text_tertiary));
            for _ in 0..6 {
                skeleton(ui, vec2(ui.available_width(), 14.0));
                ui.add_space(space::S8);
            }
        }
        Some(DiffState::Loaded(lines)) if lines.is_empty() => {
            ui.label(Text::Callout.color("No changes.", p.text_tertiary));
        }
        Some(DiffState::Loaded(lines)) => {
            ui.label(Text::Mono.color(diff::stats_text(diff::stats(lines)), p.text_tertiary));
            ui.add_space(space::S4);
            diff_lines(ui, lines);
        }
    }
}

fn load_button(ui: &mut Ui, task: &TaskId, text: &str, out: &mut Out<'_>) {
    if Button::secondary(text).size(Size::Small).show(ui).clicked() {
        out.outbox.push(Command::LoadDiff(task.clone()));
    }
}

/// The diff's lines, mono on the inset background, added and removed lines
/// tinted. Only the rows in view are laid out, so a diff of any size draws
/// in the same time.
fn diff_lines(ui: &mut Ui, lines: &[DiffLine]) {
    let p = colors(ui);
    let row_height = Text::Mono.line_height() + 2.0;
    egui::Frame::NONE
        .fill(p.inset)
        .stroke(Stroke::new(1.0, p.hairline))
        .corner_radius(radius::CONTROL)
        .inner_margin(Margin::symmetric(0, space::S4 as i8))
        .show(ui, |ui| {
            egui::ScrollArea::both()
                .id_salt("polywright-diff")
                .auto_shrink([false, false])
                .show_rows(ui, row_height, lines.len(), |ui, rows| {
                    ui.spacing_mut().item_spacing.y = 0.0;
                    for line in lines.get(rows).unwrap_or_default() {
                        diff_line(ui, line, row_height);
                    }
                });
        });
}

/// One diff line: its tint across the full width, then its text.
fn diff_line(ui: &mut Ui, line: &DiffLine, height: f32) {
    let p = colors(ui);
    let (fill, color) = line_colors(p, line.kind);
    let width = ui.available_width().max(400.0);
    let (rect, response) = ui.allocate_exact_size(vec2(width, height), egui::Sense::hover());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, &line.text));
    if let Some(fill) = fill {
        ui.painter().rect_filled(rect, 0, fill);
    }
    let font = if line.kind == LineKind::File {
        crate::theme::font(12.0, crate::theme::Weight::MonoMedium)
    } else {
        Text::Mono.font()
    };
    ui.painter().text(
        rect.left_center() + vec2(space::S12, 0.0),
        egui::Align2::LEFT_CENTER,
        &line.text,
        font,
        color,
    );
}

/// The background and text colors of a line of `kind`.
pub(crate) fn line_colors(
    p: &crate::theme::Palette,
    kind: LineKind,
) -> (Option<egui::Color32>, egui::Color32) {
    match kind {
        LineKind::File => (Some(p.raised_hover), p.text),
        LineKind::Meta => (None, p.text_tertiary),
        LineKind::Hunk => (Some(p.info_subtle), p.info),
        LineKind::Added => (Some(p.success_subtle), p.text),
        LineKind::Removed => (Some(p.danger_subtle), p.text),
        LineKind::Context => (None, p.text_secondary),
    }
}
