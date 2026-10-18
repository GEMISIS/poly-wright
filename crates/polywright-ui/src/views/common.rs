//! Pieces several views share: cards, tags, and the words and colors for
//! task states and decisions.

use std::time::SystemTime;

use eframe::egui::{self, Ui};
use polywright_core::TaskStatus;
use polywright_core::decision::{DecidedBy, DecisionCategory, DecisionStatus, Door};
use polywright_core::task::{TaskDisposition, TaskRecord};

use crate::theme::{Text, Tone, colors};
use crate::widgets::{CardOpts, tag};

/// Draw `add` inside a card with comfortable padding.
pub(crate) fn card(ui: &mut Ui, add: &mut dyn FnMut(&mut Ui)) {
    crate::widgets::card(ui, CardOpts::default(), |ui| add(ui));
}

/// Why a command was refused, said where it was given, in the color of
/// failure.
pub(crate) fn refusal(ui: &mut Ui, text: &str) {
    ui.add(egui::Label::new(Text::Callout.color(text, colors(ui).danger)).wrap());
}

/// The tag for how reversible a decision is: a one-way door in the warning
/// tint.
pub(crate) fn door_badge(ui: &mut Ui, door: Door) {
    match door {
        Door::OneWay => tag(ui, "one-way door", Tone::Warning),
        Door::TwoWay => tag(ui, "two-way door", Tone::Neutral),
    };
}

/// The color text in `tone` is drawn in.
pub(crate) fn tone_color(ui: &Ui, tone: Tone) -> egui::Color32 {
    colors(ui).tone(tone)
}

/// Where a task stands, in words.
pub(crate) fn status_text(status: &TaskStatus) -> String {
    match status {
        TaskStatus::Queued => "Queued".to_string(),
        TaskStatus::Starting => "Starting".to_string(),
        TaskStatus::Running { stage: Some(stage) } => format!("Running: {stage}"),
        TaskStatus::Running { stage: None } => "Running".to_string(),
        TaskStatus::NeedsAttention { reason } => {
            let first = reason.lines().next().unwrap_or_default();
            format!("Needs your input: {first}")
        }
        TaskStatus::Succeeded => "Succeeded".to_string(),
        TaskStatus::Failed { message } => format!("Failed: {message}"),
        TaskStatus::Cancelled => "Cancelled".to_string(),
    }
}

/// How a task's state is colored. Work in progress reads as information:
/// the accent and the danger red sit close, so words about running work
/// are never red.
pub(crate) fn status_tone(status: &TaskStatus) -> Tone {
    match status {
        TaskStatus::Queued | TaskStatus::Starting | TaskStatus::Running { .. } => Tone::Info,
        TaskStatus::NeedsAttention { .. } => Tone::Warning,
        TaskStatus::Succeeded => Tone::Success,
        TaskStatus::Failed { .. } => Tone::Danger,
        TaskStatus::Cancelled => Tone::Neutral,
    }
}

/// What happened to a task's changes, in words.
pub(crate) fn disposition_text(record: &TaskRecord) -> &'static str {
    match record.disposition {
        TaskDisposition::Pending if record.status.is_terminal() => "Waiting for your review",
        TaskDisposition::Pending => "In progress",
        TaskDisposition::Applied => "Applied",
        TaskDisposition::Discarded => "Discarded",
    }
}

/// How long a task has run, or ran, in seconds: from its creation to `wall`
/// while it runs, or to `finished` once it has ended. `None` for an ended
/// task whose finish time is not known.
pub(crate) fn task_elapsed(
    record: &TaskRecord,
    finished: Option<SystemTime>,
    wall: SystemTime,
) -> Option<f64> {
    let started = SystemTime::from(record.created_at);
    let end = if record.status.is_terminal() {
        finished?
    } else {
        wall
    };
    Some(
        end.duration_since(started)
            .unwrap_or_default()
            .as_secs_f64(),
    )
}

/// A decision's category, in words.
pub(crate) fn category_label(category: DecisionCategory) -> &'static str {
    match category {
        DecisionCategory::Product => "Product",
        DecisionCategory::Design => "Design",
        DecisionCategory::Code => "Code",
        DecisionCategory::Testing => "Testing",
        DecisionCategory::Dependencies => "Dependencies",
        DecisionCategory::Architecture => "Architecture",
        DecisionCategory::Data => "Data",
        DecisionCategory::Destructive => "Destructive",
        DecisionCategory::External => "External",
        DecisionCategory::Spending => "Spending",
        DecisionCategory::Security => "Security",
        DecisionCategory::Licensing => "Licensing",
        DecisionCategory::Environment => "Environment",
        DecisionCategory::Other => "Other",
    }
}

/// Who made a decision, in words.
pub(crate) fn decided_by_label(by: DecidedBy) -> &'static str {
    match by {
        DecidedBy::User => "Decided by you",
        DecidedBy::Agent => "Assumed by the Project Agent",
    }
}

/// Where a decision stands, in words, with its tone.
pub(crate) fn decision_status(status: DecisionStatus) -> (&'static str, Tone) {
    match status {
        DecisionStatus::Pending => ("Pending", Tone::Warning),
        DecisionStatus::Accepted => ("Accepted", Tone::Success),
        DecisionStatus::Rejected => ("Rejected", Tone::Danger),
        DecisionStatus::Superseded => ("Superseded", Tone::Neutral),
    }
}

#[cfg(test)]
mod tests;
