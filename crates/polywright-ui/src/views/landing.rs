//! Where a task's changes stand, in words, and the ways to act on them,
//! which its card and the History page share.
//!
//! A finished task's changes land in the project on their own. Its card
//! then reads "Landed · 4 files", with Undo and See changes; "Resolving 1
//! conflict…" while the conflict resolver works; "1 file needs you" with
//! Decide, which opens the conflict sheet, when it could not settle one;
//! "Stopped" for a task the user stopped; and for a task that failed, See
//! what it did and Land anyway. Undo and Land anyway each ask first.

use eframe::egui::{self, Response, Ui};
use polywright_core::task::{TaskDisposition, TaskRecord};
use polywright_core::{Command, TaskId, TaskStatus};

use super::conflict::Sheet;
use super::{Asked, Confirm, Out, UiState};
use crate::model::tasks::{TaskAction, Tasks};
use crate::theme::{Text, Tone, colors};
use crate::widgets::{self, Button, Size, disclosure, link, spinner};

/// Where a task's changes stand.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Standing {
    /// It is still working.
    Working,
    /// It finished, and its changes are landing.
    Landing,
    /// Its changes landed: this many files.
    Landed(usize),
    /// It finished without changing a file.
    NoFiles,
    /// The conflict resolver is settling this many files.
    Resolving(usize),
    /// This many files the resolver could not settle wait for the user.
    NeedsYou(usize),
    /// Its landing was undone.
    Undone,
    /// The user stopped it: nothing it did reached the project.
    Stopped,
    /// It failed, and what it did waits in its workspace.
    Failed,
    /// It finished, but its changes could not land.
    Problem,
    /// Round 4: its branch was merged.
    Applied,
    /// Round 4: its branch was thrown away.
    Discarded,
}

/// Where `record`'s changes stand.
pub(crate) fn standing(record: &TaskRecord) -> Standing {
    let unresolved = record
        .open_conflicts()
        .iter()
        .filter(|conflict| conflict.unresolved.is_some())
        .count();
    let problem = record
        .landing
        .as_ref()
        .is_some_and(|landing| landing.problem.is_some());
    match (record.disposition, &record.status) {
        (TaskDisposition::Landed, _) if record.landed_files() == 0 => Standing::NoFiles,
        (TaskDisposition::Landed, _) => Standing::Landed(record.landed_files()),
        (TaskDisposition::Resolving, _) => Standing::Resolving(record.open_conflicts().len()),
        (TaskDisposition::NeedsYou, _) => Standing::NeedsYou(unresolved),
        (TaskDisposition::Undone, _) => Standing::Undone,
        (TaskDisposition::Applied, _) => Standing::Applied,
        (TaskDisposition::Discarded, TaskStatus::Cancelled)
        | (TaskDisposition::Pending, TaskStatus::Cancelled) => Standing::Stopped,
        (TaskDisposition::Discarded, _) => Standing::Discarded,
        (TaskDisposition::Pending, TaskStatus::Failed { .. }) => Standing::Failed,
        (TaskDisposition::Pending, TaskStatus::Succeeded) if problem => Standing::Problem,
        (TaskDisposition::Pending, TaskStatus::Succeeded) => Standing::Landing,
        (TaskDisposition::Pending, _) => Standing::Working,
    }
}

/// `count` of a thing, such as "1 file" or "3 files".
pub(crate) fn counted(count: usize, one: &str, many: &str) -> String {
    match count {
        1 => format!("1 {one}"),
        count => format!("{count} {many}"),
    }
}

/// Where the changes stand, in words, with the tone they are shown in.
pub(crate) fn words(standing: Standing) -> (String, Tone) {
    match standing {
        Standing::Working => ("Working".to_string(), Tone::Info),
        Standing::Landing => ("Landing the changes…".to_string(), Tone::Info),
        Standing::Landed(files) => (
            format!("Landed · {}", counted(files, "file", "files")),
            Tone::Success,
        ),
        Standing::NoFiles => ("Done · no files changed".to_string(), Tone::Success),
        Standing::Resolving(files) => (
            format!("Resolving {}…", counted(files, "conflict", "conflicts")),
            Tone::Info,
        ),
        Standing::NeedsYou(1) => ("1 file needs you".to_string(), Tone::Warning),
        Standing::NeedsYou(files) => (format!("{files} files need you"), Tone::Warning),
        Standing::Undone => ("Undone".to_string(), Tone::Neutral),
        Standing::Stopped => ("Stopped".to_string(), Tone::Neutral),
        Standing::Failed | Standing::Problem => ("Didn't land".to_string(), Tone::Danger),
        Standing::Applied => ("Changes applied".to_string(), Tone::Success),
        Standing::Discarded => ("Changes discarded".to_string(), Tone::Neutral),
    }
}

/// Where a finished task stands in a list's row, with its tone: a failure
/// first, then where its changes stand.
pub(crate) fn row_state(record: &TaskRecord) -> (String, Tone) {
    match &record.status {
        TaskStatus::Failed { .. } => ("Failed".to_string(), Tone::Danger),
        _ => words(standing(record)),
    }
}

/// What a stopped task's card says under its "Stopped" pill.
pub(crate) const STOPPED_NOTE: &str = "Nothing it did reached your project.";

/// What Undo's button says: an ellipsis, since it asks first.
pub(crate) const UNDO_BUTTON: &str = "Undo…";

/// What Undo's confirmation's button says.
pub(crate) const UNDO: &str = "Undo";

/// What Undo does, as its confirmation says.
pub(crate) const UNDO_NOTE: &str =
    "Its files go back as they were before it. Edits made since are kept.";

/// What Land anyway's button says: an ellipsis, since it asks first.
pub(crate) const LAND_ANYWAY_BUTTON: &str = "Land anyway…";

/// What Land anyway's confirmation's button says.
pub(crate) const LAND_ANYWAY: &str = "Land anyway";

/// What landing a task that did not finish does, as its confirmation says.
pub(crate) const LAND_NOTE: &str = "It didn't finish, so its changes may be incomplete.";

/// What the button that lands a task whose landing went wrong says.
pub(crate) const TRY_AGAIN: &str = "Try again";

/// What the button to a task's changes says.
pub(crate) const SEE_CHANGES: &str = "See changes";

/// What the way to a failed task's changes says.
pub(crate) const SEE_WHAT_IT_DID: &str = "See what it did";

/// What the button that opens the conflict sheet says.
pub(crate) const DECIDE: &str = "Decide";

/// How Undo is confirmed for the task called `title`.
pub(crate) fn undo_title(title: &str) -> String {
    format!("Undo “{title}”?")
}

/// How Land anyway is confirmed for the task called `title`.
pub(crate) fn land_title(title: &str) -> String {
    format!("Land what “{title}” did?")
}

/// What a task the user acted on shows until the worker answers: its
/// action in words, with a spinner. Returns whether it showed.
pub(crate) fn acting(ui: &mut Ui, task: &TaskId, tasks: &Tasks) -> bool {
    let Some(action) = tasks.acting.get(task) else {
        return false;
    };
    let p = colors(ui);
    let text = match action {
        TaskAction::Undo => "Undoing…",
        TaskAction::Land => "Landing…",
        TaskAction::Resolve => "Settling the file…",
    };
    spinner(ui, 12.0);
    ui.label(Text::Callout.color(text, p.text_secondary));
    true
}

/// Undo, confirmed first, for the task `record` asked from `asked`.
pub(crate) fn undo(
    ui: &mut Ui,
    record: &TaskRecord,
    asked: Asked,
    ui_state: &mut UiState,
    out: &mut Out<'_>,
) {
    let button = Button::secondary(UNDO_BUTTON).size(Size::Small).show(ui);
    let title = undo_title(&record.title);
    let ask = widgets::Confirm {
        title: &title,
        body: UNDO_NOTE,
        confirm: UNDO,
        destructive: false,
    };
    let step = Confirm::Undo(record.id.clone(), asked);
    confirmed(
        ui_state,
        out,
        &button,
        step,
        ask,
        Command::UndoTask(record.id.clone()),
    );
}

/// Land anyway, confirmed first, for the failed task `record`.
pub(crate) fn land_anyway(
    ui: &mut Ui,
    record: &TaskRecord,
    asked: Asked,
    ui_state: &mut UiState,
    out: &mut Out<'_>,
) {
    let button = Button::secondary(LAND_ANYWAY_BUTTON)
        .size(Size::Small)
        .show(ui);
    let title = land_title(&record.title);
    let ask = widgets::Confirm {
        title: &title,
        body: LAND_NOTE,
        confirm: LAND_ANYWAY,
        destructive: false,
    };
    let step = Confirm::LandAnyway(record.id.clone(), asked);
    confirmed(
        ui_state,
        out,
        &button,
        step,
        ask,
        Command::LandTask(record.id.clone()),
    );
}

/// Try again, for a task whose changes could not land.
pub(crate) fn try_again(ui: &mut Ui, record: &TaskRecord, out: &mut Out<'_>) {
    if Button::secondary(TRY_AGAIN)
        .size(Size::Small)
        .show(ui)
        .clicked()
    {
        out.outbox.push(Command::LandTask(record.id.clone()));
    }
}

/// Decide, which opens the conflict sheet on `record`.
pub(crate) fn decide(ui: &mut Ui, record: &TaskRecord, ui_state: &mut UiState) {
    if Button::primary(DECIDE).size(Size::Small).show(ui).clicked() {
        ui_state.conflict = Some(Sheet::on(&record.id));
    }
}

/// Why `record`'s changes could not land, in a plain sentence, with the
/// detail behind Details.
pub(crate) fn problem(ui: &mut Ui, record: &TaskRecord) {
    let p = colors(ui);
    let landing = record.landing.clone().unwrap_or_default();
    let problem = landing.problem.unwrap_or_default();
    ui.add(egui::Label::new(Text::Callout.color(problem, p.text_secondary)).wrap());
    if let Some(details) = &landing.details {
        disclosure(ui, "Details", |ui| {
            let text = Text::Mono.color(details, p.text_tertiary);
            ui.add(egui::Label::new(text).wrap());
        });
    }
}

/// Open `step`'s confirmation, which asks `ask`, when `button` is clicked,
/// and send `command` once it is confirmed.
pub(crate) fn confirmed(
    ui_state: &mut UiState,
    out: &mut Out<'_>,
    button: &Response,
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

/// The words of `standing`, in its tone.
pub(crate) fn standing_label(ui: &mut Ui, standing: Standing) {
    let p = colors(ui);
    let (words, tone) = words(standing);
    ui.label(Text::Callout.color(words, p.tone(tone)));
}

/// A finished task's line on its card: where its changes stand and what
/// can be done about them, or nothing while it works.
pub(crate) fn card_line(
    ui: &mut Ui,
    record: &TaskRecord,
    tasks: &Tasks,
    ui_state: &mut UiState,
    out: &mut Out<'_>,
) {
    let standing = standing(record);
    if standing == Standing::Working {
        return;
    }
    if standing == Standing::Problem {
        problem(ui, record);
    }
    ui.horizontal(|ui| {
        if acting(ui, &record.id, tasks) {
            return;
        }
        if matches!(standing, Standing::Landing | Standing::Resolving(_)) {
            spinner(ui, 12.0);
        }
        match standing {
            // The pill says it failed, and the line above says why.
            Standing::Failed => {}
            // The pill says it stopped.
            Standing::Stopped => {
                let p = colors(ui);
                ui.label(Text::Callout.color(STOPPED_NOTE, p.text_secondary));
            }
            _ => standing_label(ui, standing),
        }
        actions(ui, record, standing, ui_state, out);
    });
    // What stayed behind as generated in the task's copy.
    let left_out = record
        .landing
        .as_ref()
        .and_then(|landing| landing.left_out.as_deref());
    if let Some(note) = left_out {
        let p = colors(ui);
        ui.add(egui::Label::new(Text::Caption.color(note, p.text_tertiary)).wrap());
    }
}

/// The ways to act on a task's changes, from its card, after its words.
fn actions(
    ui: &mut Ui,
    record: &TaskRecord,
    standing: Standing,
    ui_state: &mut UiState,
    out: &mut Out<'_>,
) {
    let see = |ui: &mut Ui, ui_state: &mut UiState, out: &mut Out<'_>, text: &str| {
        if link(ui, text).clicked() {
            ui_state.open_history(&record.id, out.outbox);
        }
    };
    match standing {
        Standing::Landed(_) => {
            see(ui, ui_state, out, SEE_CHANGES);
            undo(ui, record, Asked::Card, ui_state, out);
        }
        Standing::Undone | Standing::Applied | Standing::Discarded => {
            see(ui, ui_state, out, SEE_CHANGES);
        }
        Standing::NeedsYou(_) => decide(ui, record, ui_state),
        Standing::Failed => {
            see(ui, ui_state, out, SEE_WHAT_IT_DID);
            land_anyway(ui, record, Asked::Card, ui_state, out);
        }
        Standing::Problem => try_again(ui, record, out),
        Standing::Working
        | Standing::Landing
        | Standing::NoFiles
        | Standing::Resolving(_)
        | Standing::Stopped => {}
    }
}

#[cfg(test)]
mod tests;
