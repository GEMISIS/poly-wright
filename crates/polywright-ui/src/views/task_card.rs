//! A specialist task in the conversation: where it stands, how long it has
//! run, what it is waiting for, and the way to its changes.

use std::time::SystemTime;

use eframe::egui::{RichText, Ui};
use polywright_audio::Cue;
use polywright_core::{Command, TaskId};

use super::common::{self, door_badge, status_text, status_tone, tone_color};
use super::{Out, UiState};
use crate::activity::format_elapsed;
use crate::model::tasks::{self, NeedsInput, Tasks};
use crate::widgets;

/// What a task card reads.
pub(crate) struct TaskCard<'a> {
    /// The task.
    pub(crate) task: &'a TaskId,
    /// The specialist, as the conversation announced it.
    pub(crate) specialist: &'a str,
    /// The title, as the conversation announced it.
    pub(crate) title: &'a str,
    /// Every task the shell knows.
    pub(crate) tasks: &'a Tasks,
    /// When the task's result was posted, if it has been.
    pub(crate) finished: Option<SystemTime>,
    /// The time now.
    pub(crate) wall: SystemTime,
}

/// Draw the card for one task.
pub(crate) fn show(ui: &mut Ui, card: &TaskCard<'_>, ui_state: &mut UiState, out: &mut Out<'_>) {
    common::card(ui, &mut |ui| contents(ui, card, ui_state, out));
}

fn contents(ui: &mut Ui, card: &TaskCard<'_>, ui_state: &mut UiState, out: &mut Out<'_>) {
    let record = card.tasks.get(card.task);
    let running = record.is_some_and(|record| {
        !record.status.is_terminal()
            && !matches!(
                record.status,
                polywright_core::TaskStatus::NeedsAttention { .. }
            )
    });
    ui.horizontal(|ui| {
        if running {
            ui.spinner();
        }
        ui.label(RichText::new(format!("{}: {}", card.specialist, card.title)).strong());
    });
    let Some(record) = record else {
        ui.label(RichText::new("Waiting for the task to start...").weak());
        return;
    };
    ui.horizontal_wrapped(|ui| {
        let color = tone_color(ui, status_tone(&record.status));
        ui.label(RichText::new(status_text(&record.status)).color(color));
        if let Some(secs) = common::task_elapsed(record, card.finished, card.wall) {
            ui.label(RichText::new(format_elapsed(secs)).weak());
        }
    });
    if let Some(request) = card.tasks.needs_input.get(card.task) {
        needs_input(ui, card.task, request, card.tasks, ui_state, out);
    }
    if let Some(refusal) = card.tasks.refusals.get(card.task) {
        common::refusal(ui, refusal);
    }
    ui.horizontal(|ui| {
        if record.status.is_terminal() {
            if widgets::button(ui, out.feedback, "View changes").clicked() {
                ui_state.open_changes(card.task, out.outbox);
            }
        } else if card.tasks.cancelling.contains(card.task) {
            ui.label(RichText::new("Cancelling...").weak());
        } else if widgets::button(ui, out.feedback, "Cancel task").clicked() {
            out.outbox.push(Command::CancelTask(card.task.clone()));
        }
    });
}

/// The note field's hint when the request offers options.
pub(crate) const OTHER_OPTION_HINT: &str = "To pick another option, Deny and name it here";

/// What the Approve button says: what it chooses, when the request says.
pub(crate) fn approve_label(choice: Option<&str>) -> String {
    match choice {
        Some(choice) => format!("Approve: {choice}"),
        None => "Approve".to_string(),
    }
}

/// How an option of a request is listed, marked when Approve picks it.
pub(crate) fn option_text(option: &str, approve: Option<&str>) -> String {
    if approve == Some(option) {
        format!("- {option} (Approve picks this)")
    } else {
        format!("- {option}")
    }
}

/// A specialist's request: what it asks, how reversible yes is, the options
/// it offers, an optional note, and Approve (saying what it chooses) or
/// Deny.
fn needs_input(
    ui: &mut Ui,
    task: &TaskId,
    request: &NeedsInput,
    tasks: &Tasks,
    ui_state: &mut UiState,
    out: &mut Out<'_>,
) {
    ui.separator();
    ui.horizontal_wrapped(|ui| {
        ui.label(RichText::new("The specialist asks:").strong());
        door_badge(ui, request.door);
    });
    let ask = tasks::ask(&request.prompt);
    let approve = ask.approve.as_deref();
    if !ask.text.is_empty() {
        ui.label(&ask.text);
    }
    if !ask.options.is_empty() {
        ui.label(RichText::new("Options:").small().weak());
        for option in &ask.options {
            ui.label(option_text(option, approve));
        }
    }
    if tasks.answering.contains(task) {
        ui.label(RichText::new("Answer sent. Waiting for the specialist...").weak());
        return;
    }
    let note = ui_state.task_notes.entry(task.clone()).or_default();
    let hint = if ask.options.is_empty() {
        "Optional note for the specialist"
    } else {
        OTHER_OPTION_HINT
    };
    widgets::text_input(ui, note, "Note (optional)", hint);
    let mut answer = None;
    ui.horizontal(|ui| {
        let label = approve_label(approve);
        if widgets::cue_button(ui, out.feedback, &label, Cue::Confirm).clicked() {
            answer = Some(true);
        }
        if widgets::button(ui, out.feedback, "Deny").clicked() {
            answer = Some(false);
        }
    });
    if let Some(approve) = answer {
        let note = ui_state.task_notes.remove(task).unwrap_or_default();
        let note = note.trim();
        out.outbox.push(Command::AnswerTask {
            task: task.clone(),
            interaction: request.interaction.clone(),
            approve,
            note: (!note.is_empty()).then(|| note.to_string()),
        });
    }
}
