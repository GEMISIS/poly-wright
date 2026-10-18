//! A specialist task in the conversation: where it stands, how long it has
//! run, what it is waiting for, and the way to its changes.

use std::time::SystemTime;

use eframe::egui::{self, Align, Layout, Ui};
use polywright_core::{Command, TaskId};

use super::common::{self, door_badge, status_text, status_tone, tone_color};
use super::{Out, UiState};
use crate::activity::format_elapsed;
use crate::model::tasks::{self, NeedsInput, Tasks};
use crate::theme::{Text, colors, space};
use crate::widgets::{Button, Size, divider, spinner, text_field};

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
    let p = colors(ui);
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
            spinner(ui, 14.0);
        }
        ui.label(Text::BodyStrong.color(card.title, p.text));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.label(Text::Mono.color(card.specialist, p.text_tertiary));
        });
    });
    let Some(record) = record else {
        ui.label(Text::Callout.color("Waiting for the task to start…", p.text_secondary));
        return;
    };
    ui.horizontal_wrapped(|ui| {
        let color = tone_color(ui, status_tone(&record.status));
        ui.label(Text::Callout.color(status_text(&record.status), color));
        if let Some(secs) = common::task_elapsed(record, card.finished, card.wall) {
            ui.label(Text::Mono.color(format_elapsed(secs), p.text_tertiary));
        }
    });
    if let Some(request) = card.tasks.needs_input.get(card.task) {
        needs_input(ui, card.task, request, card.tasks, ui_state, out);
    }
    if let Some(refusal) = card.tasks.refusals.get(card.task) {
        common::refusal(ui, refusal);
    }
    ui.add_space(space::S4);
    ui.horizontal(|ui| {
        if record.status.is_terminal() {
            let review = Button::secondary("View changes")
                .size(Size::Small)
                .trailing_icon(crate::icons::Icon::ArrowRight);
            if review.show(ui).clicked() {
                ui_state.open_changes(card.task, out.outbox);
            }
        } else if card.tasks.cancelling.contains(card.task) {
            ui.label(Text::Caption.color("Cancelling…", p.text_tertiary));
        } else if Button::ghost("Cancel task")
            .size(Size::Small)
            .show(ui)
            .clicked()
        {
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
    let p = colors(ui);
    ui.add_space(space::S4);
    divider(ui);
    ui.add_space(space::S4);
    ui.horizontal_wrapped(|ui| {
        ui.label(Text::BodyStrong.color("The specialist asks:", p.text));
        door_badge(ui, request.door);
    });
    let ask = tasks::ask(&request.prompt);
    let approve = ask.approve.as_deref();
    if !ask.text.is_empty() {
        ui.add(egui::Label::new(Text::Body.color(&ask.text, p.text)).wrap());
    }
    if !ask.options.is_empty() {
        ui.label(Text::Caption.color("Options:", p.text_tertiary));
        for option in &ask.options {
            ui.label(Text::Callout.color(option_text(option, approve), p.text_secondary));
        }
    }
    if tasks.answering.contains(task) {
        let sent = "Answer sent. Waiting for the specialist…";
        ui.label(Text::Callout.color(sent, p.text_secondary));
        return;
    }
    let note = ui_state.task_notes.entry(task.clone()).or_default();
    let hint = if ask.options.is_empty() {
        "Optional note for the specialist"
    } else {
        OTHER_OPTION_HINT
    };
    text_field(ui, note, "Note (optional)", hint);
    let mut answer = None;
    ui.add_space(space::S4);
    ui.horizontal(|ui| {
        let label = approve_label(approve);
        if Button::primary(label).size(Size::Small).show(ui).clicked() {
            answer = Some(true);
        }
        if Button::secondary("Deny")
            .size(Size::Small)
            .show(ui)
            .clicked()
        {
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
