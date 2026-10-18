//! The status bar: what the Project Agent and its specialists are doing,
//! the shell's own background work, and the version. Clicking the summary
//! opens the activity popover, where running work can be cancelled.

use eframe::egui::{self, Align, Layout, Margin, PopupCloseBehavior, Ui};
use polywright_core::{ActivityKind, Command};

use super::Ctx;
use crate::activity::{self, Activities, Tracked};
use crate::format::truncate_end;
use crate::model::Model;
use crate::theme::{Text, Tone, colors, shell, space};
use crate::widgets::{Button, Size, spinner, status_dot};

/// The most characters of an activity's label the bar shows; the full
/// label is in the popover.
pub(crate) const ACTIVITY_CHARS: usize = 40;

/// This build's version.
pub(crate) const VERSION: &str = env!("CARGO_PKG_VERSION");

/// What the summary button is called.
pub(crate) const SUMMARY_NAME: &str = "Project activity";

/// The status bar's summary, and its tone: the Project Agent thinking,
/// specialists working, how the latest work ended while it lingers, or
/// that the Project Agent is ready.
pub(crate) fn summary(model: &Model) -> (String, Tone) {
    let activities = &model.activities;
    let agents = activities.agents_running();
    if model.conversation.turn.is_some() {
        return ("Project Agent thinking…".to_string(), Tone::Accent);
    }
    if agents > 0 {
        let noun = if agents == 1 { "task" } else { "tasks" };
        return (format!("{agents} {noun} running"), Tone::Accent);
    }
    match activities.latest_finished() {
        Some((item, finished)) => {
            let label = truncate_end(&item.label, ACTIVITY_CHARS);
            let word = activity::outcome_word(&finished.outcome);
            (format!("{word}: {label}"), item.tone())
        }
        None => ("Project Agent ready".to_string(), Tone::Success),
    }
}

/// The shell's own background work running now, such as a scan, by label.
pub(crate) fn background(activities: &Activities) -> Option<String> {
    let running: Vec<&Tracked> = activities
        .items()
        .iter()
        .filter(|item| item.finished.is_none() && item.kind == ActivityKind::Background)
        .collect();
    match running.as_slice() {
        [] => None,
        [one] => Some(format!("{}…", truncate_end(&one.label, ACTIVITY_CHARS))),
        many => Some(format!("{} background jobs…", many.len())),
    }
}

/// Draw the status bar.
pub(crate) fn show(ui: &mut Ui, ctx: &mut Ctx<'_>) {
    let p = colors(ui);
    let frame = egui::Frame::NONE
        .fill(p.canvas)
        .inner_margin(Margin::symmetric(space::S12 as i8, 0));
    egui::Panel::bottom("polywright-status-bar")
        .frame(frame)
        .exact_size(shell::STATUS_BAR)
        .show(ui, |ui| {
            ui.horizontal_centered(|ui| contents(ui, ctx));
        });
}

fn contents(ui: &mut Ui, ctx: &mut Ctx<'_>) {
    let p = colors(ui);
    ui.spacing_mut().item_spacing.x = space::S8;
    ui.label(Text::Label.color("Project activity", p.text_tertiary));
    let (text, tone) = summary(ctx.model);
    let working = tone == Tone::Accent;
    status_dot(ui, tone, working);
    let button = Button::ghost(text.clone())
        .size(Size::Small)
        .name(SUMMARY_NAME)
        .value(text)
        .show(ui);
    egui::Popup::from_toggle_button_response(&button)
        .close_behavior(PopupCloseBehavior::CloseOnClickOutside)
        .width(340.0)
        .show(|ui| activity_list(ui, ctx));
    if let Some(work) = background(&ctx.model.activities) {
        ui.add_space(space::S8);
        spinner(ui, 12.0);
        ui.label(Text::Caption.color(work, p.text_tertiary));
    }
    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
        ui.label(Text::MonoSmall.color(format!("v{VERSION}"), p.text_tertiary));
    });
}

/// The activity popover: every running and recent piece of work.
fn activity_list(ui: &mut Ui, ctx: &mut Ctx<'_>) {
    let p = colors(ui);
    ui.label(Text::Headline.color("Running and recent work", p.text));
    ui.add_space(space::S4);
    if ctx.model.activities.items().is_empty() {
        ui.label(Text::Callout.color("Nothing is running.", p.text_secondary));
    }
    for item in ctx.model.activities.items() {
        ui.add_space(space::S8);
        activity_row(ui, item, ctx.now, ctx.outbox);
    }
}

fn activity_row(ui: &mut Ui, item: &Tracked, now: f64, outbox: &mut Vec<Command>) {
    let p = colors(ui);
    ui.horizontal(|ui| {
        ui.label(Text::BodyStrong.color(&item.label, p.text));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let cancel = Button::ghost("Cancel")
                .size(Size::Small)
                .name(format!("Cancel {}", item.label));
            if item.can_cancel() && cancel.show(ui).clicked() {
                outbox.push(Command::Cancel(item.id));
            }
        });
    });
    let kind = format!(
        "{} · {}",
        activity::kind_label(item.kind),
        activity::format_elapsed(item.elapsed(now))
    );
    ui.label(Text::Mono.color(kind, p.text_tertiary));
    if let Some(detail) = &item.detail {
        ui.label(Text::Callout.color(detail, p.text_secondary));
    }
    if let Some(refusal) = &item.cancel_refusal {
        ui.label(Text::Callout.color(refusal, p.danger));
    }
    ui.label(Text::Callout.color(item.state_text(), p.tone(item.tone())));
}
