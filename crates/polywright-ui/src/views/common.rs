//! Pieces several views share: cards, badges, and the words and colors for
//! task states and decisions.

use std::time::SystemTime;

use eframe::egui::{self, Color32, Margin, RichText, Stroke, Ui};
use polywright_core::TaskStatus;
use polywright_core::decision::{DecidedBy, DecisionCategory, DecisionStatus, Door};
use polywright_core::task::{TaskDisposition, TaskRecord};

use crate::activity::Tone;
use crate::theme;

/// Draw `add` inside a softly filled, outlined card.
pub(crate) fn card(ui: &mut Ui, add: &mut dyn FnMut(&mut Ui)) {
    egui::Frame::new()
        .fill(ui.visuals().faint_bg_color)
        .stroke(ui.visuals().widgets.noninteractive.bg_stroke)
        .corner_radius(theme::CORNER_RADIUS)
        .inner_margin(Margin::symmetric(12, 10))
        .show(ui, |ui| add(ui));
}

/// A small outlined label, such as `One-way door`.
pub(crate) fn badge(ui: &mut Ui, text: &str, color: Color32) {
    egui::Frame::new()
        .stroke(Stroke::new(1.0, color))
        .corner_radius(4)
        .inner_margin(Margin::symmetric(6, 1))
        .show(ui, |ui| {
            ui.label(RichText::new(text).small().color(color));
        });
}

/// Why a command was refused, said where it was given, in the color of
/// failure.
pub(crate) fn refusal(ui: &mut Ui, text: &str) {
    let bad = theme::palette(ui.visuals()).bad;
    ui.label(RichText::new(text).color(bad));
}

/// The badge for how reversible a decision is.
pub(crate) fn door_badge(ui: &mut Ui, door: Door) {
    let palette = theme::palette(ui.visuals());
    match door {
        Door::OneWay => badge(ui, "One-way door", palette.warn),
        Door::TwoWay => badge(ui, "Two-way door", palette.text_weak),
    }
}

/// The color text in `tone` is drawn in.
pub(crate) fn tone_color(ui: &Ui, tone: Tone) -> Color32 {
    let palette = theme::palette(ui.visuals());
    match tone {
        Tone::Neutral => ui.visuals().text_color(),
        Tone::Agent => palette.accent,
        Tone::Warn => palette.warn,
        Tone::Good => palette.good,
        Tone::Bad => palette.bad,
    }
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

/// How a task's state is colored: agents at work in the accent.
pub(crate) fn status_tone(status: &TaskStatus) -> Tone {
    match status {
        TaskStatus::Queued | TaskStatus::Starting | TaskStatus::Running { .. } => Tone::Agent,
        TaskStatus::NeedsAttention { .. } => Tone::Warn,
        TaskStatus::Succeeded => Tone::Good,
        TaskStatus::Failed { .. } => Tone::Bad,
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
        DecisionStatus::Pending => ("Pending", Tone::Warn),
        DecisionStatus::Accepted => ("Accepted", Tone::Good),
        DecisionStatus::Rejected => ("Rejected", Tone::Bad),
        DecisionStatus::Superseded => ("Superseded", Tone::Neutral),
    }
}

#[cfg(test)]
mod tests;
