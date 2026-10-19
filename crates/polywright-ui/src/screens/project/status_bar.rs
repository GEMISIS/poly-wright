//! The status bar: what the Project Agent and its specialists are doing,
//! the shell's own background work, the pace of agent actions over the last
//! minute, and the version. Clicking the summary opens the activity
//! popover, where running work can be cancelled.
//!
//! ```text
//! PROJECT ACTIVITY ● Project Agent ready   ⟳ Scanning…     ╱╲_╱ 42 actions/min  v0.1.0
//! ```

use eframe::egui::{self, Align, Layout, Margin, PopupCloseBehavior, Ui, vec2};
use polywright_core::{ActivityKind, ActivityOutcome, Command};

use super::{Ctx, toolbar};
use crate::activity::{self, Activities, Tracked};
use crate::detail::AgentView;
use crate::format::truncate_end;
use crate::icons::{self, Icon};
use crate::model::Model;
use crate::theme::{Text, Tone, colors, shell, space};
use crate::widgets::{Button, Size, divider, sparkline, spinner, status_dot};

/// The most characters of an activity's label the bar shows; the full
/// label is in the popover.
pub(crate) const ACTIVITY_CHARS: usize = 40;

/// This build's version.
pub(crate) const VERSION: &str = env!("CARGO_PKG_VERSION");

/// What the summary button is called.
pub(crate) const SUMMARY_NAME: &str = "Project activity";

/// How wide the activity popover is.
pub(crate) const POPOVER_WIDTH: f32 = 360.0;

/// What the popover says when nothing runs or ran lately.
pub(crate) const NOTHING_RUNNING: &str = "Nothing is running.";

/// The status bar's summary, and its tone: the Project Agent thinking,
/// specialists working, how the latest work ended while it lingers, or
/// that the Project Agent is ready.
pub(crate) fn summary(model: &Model) -> (String, Tone) {
    let activities = &model.activities;
    let tasks = model
        .tasks
        .records
        .iter()
        .filter(|task| !task.status.is_terminal())
        .count();
    let agents = activities.agents_running().max(tasks);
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

/// The pace beside the sparkline, such as `42 actions/min`, or `None` when
/// nothing happened in the last minute, so the bar stays quiet.
pub(crate) fn pace_text(per_min: u32) -> Option<String> {
    match per_min {
        0 => None,
        1 => Some("1 action/min".to_string()),
        n => Some(format!("{n} actions/min")),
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
        .align(egui::RectAlign::TOP_START)
        .close_behavior(PopupCloseBehavior::CloseOnClickOutside)
        .width(POPOVER_WIDTH)
        .show(|ui| activity_list(ui, ctx));
    if let Some(work) = background(&ctx.model.activities) {
        ui.add_space(space::S8);
        spinner(ui, 12.0);
        ui.label(Text::Caption.color(work, p.text_tertiary));
    }
    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
        ui.label(Text::MonoSmall.color(format!("v{VERSION}"), p.text_disabled));
        let per_min = ctx.model.pace.actions_per_min(ctx.now);
        let shown = ctx.prefs.detail().activity_pace();
        if shown && let Some(pace) = pace_text(per_min) {
            ui.add_space(space::S8);
            ui.label(Text::MonoSmall.color(pace, p.text_tertiary));
            let counts = ctx.model.pace.recent_buckets(ctx.now);
            sparkline(ui, &counts, vec2(56.0, 12.0));
            // The line moves with the clock: draw it again each second.
            ui.ctx().request_repaint_after_secs(1.0);
        }
    });
}

/// The activity popover: every running and recent piece of work, with
/// Cancel where the work can be stopped. The toolbar's agent pill opens it
/// too.
pub(crate) fn activity_list(ui: &mut Ui, ctx: &mut Ctx<'_>) {
    let p = colors(ui);
    ui.set_width(POPOVER_WIDTH - space::S16);
    ui.add_space(space::S4);
    ui.label(Text::Headline.color("Activity", p.text));
    let agents = toolbar::agents(ctx.model);
    let caption = if agents == 0 {
        "Running and recent work".to_string()
    } else {
        let model = &*ctx.model;
        toolbar::breakdown(model.conversation.turn.is_some(), &model.tasks.records)
    };
    ui.add(egui::Label::new(Text::Caption.color(caption, p.text_tertiary)).wrap());
    ui.add_space(space::S8);
    let items = ctx.model.activities.items();
    if items.is_empty() && agents == 0 {
        ui.horizontal(|ui| {
            icons::show(ui, Icon::Check, 14.0, p.success);
            ui.label(Text::Callout.color(NOTHING_RUNNING, p.text_secondary));
        });
        ui.add_space(space::S4);
    }
    for item in items.iter().rev() {
        divider(ui);
        ui.add_space(space::S8);
        activity_row(ui, item, (ctx.now, ctx.prefs.agents), ctx.outbox);
        ui.add_space(space::S8);
    }
}

/// How an activity's row marks its state: a spinner while it runs, a check
/// when done, an x when it failed, a dash when it was cancelled.
fn state_mark(ui: &mut Ui, item: &Tracked) {
    let p = colors(ui);
    match item.finished.as_ref().map(|finished| &finished.outcome) {
        None => {
            spinner(ui, 14.0);
        }
        Some(ActivityOutcome::Succeeded) => {
            icons::show(ui, Icon::Check, 14.0, p.success);
        }
        Some(ActivityOutcome::Failed { .. }) => {
            icons::show(ui, Icon::Close, 14.0, p.danger);
        }
        Some(ActivityOutcome::Cancelled) => {
            icons::show(ui, Icon::Stop, 14.0, p.text_tertiary);
        }
    }
}

fn activity_row(ui: &mut Ui, item: &Tracked, at: (f64, AgentView), outbox: &mut Vec<Command>) {
    let (now, view) = at;
    let p = colors(ui);
    ui.horizontal_top(|ui| {
        ui.add_space(space::S2);
        ui.vertical(|ui| {
            ui.add_space(space::S2);
            state_mark(ui, item);
        });
        ui.add_space(space::S4);
        ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
            let cancel = Button::ghost("Cancel")
                .size(Size::Small)
                .name(format!("Cancel {}", item.label));
            if item.can_cancel() && cancel.show(ui).clicked() {
                outbox.push(Command::Cancel(item.id));
            }
            ui.with_layout(Layout::top_down(Align::Min), |ui| {
                ui.spacing_mut().item_spacing.y = space::S2;
                ui.add(egui::Label::new(Text::BodyStrong.color(&item.label, p.text)).wrap());
                let kind = format!(
                    "{} · {}",
                    activity::kind_label(item.kind),
                    activity::format_elapsed(item.elapsed(now)),
                );
                ui.label(Text::Mono.color(kind, p.text_tertiary));
                let state = Text::Callout.color(item.state_text(), p.tone(item.tone()));
                ui.add(egui::Label::new(state).wrap());
                if let Some(detail) = item.detail_for(view) {
                    ui.add(egui::Label::new(Text::Callout.color(detail, p.text_secondary)).wrap());
                }
                if let Some(refusal) = &item.cancel_refusal {
                    ui.add(egui::Label::new(Text::Callout.color(refusal, p.danger)).wrap());
                }
            });
        });
    });
}
