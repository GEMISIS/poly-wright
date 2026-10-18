//! The top bar: what is open, what is running, and the sound and debug
//! switches.

use eframe::egui::{
    self, Align, Key, KeyboardShortcut, Layout, Modifiers, PopupCloseBehavior, RichText, Ui,
};
use polywright_core::{ActivityKind, Command, Project};

use super::common::{self, tone_color};
use crate::APP_NAME;
use crate::activity::{self, Activities, Tone, Tracked};
use crate::settings::Settings;
use crate::widgets::{self, Feedback};

/// The most characters of the project path the bar shows; the full path is
/// in the tooltip.
pub(crate) const PATH_CHARS: usize = 48;

/// The most characters of an activity's label the indicator shows; the full
/// label is in its popover.
pub(crate) const ACTIVITY_CHARS: usize = 32;

/// The keys that flip the Debug switch, from anywhere in the window: F12, and
/// Cmd+Shift+D on macOS or Ctrl+Shift+D elsewhere, since F12 is a media key
/// on a Mac keyboard.
pub(crate) const DEBUG_SHORTCUTS: [KeyboardShortcut; 2] = [
    KeyboardShortcut::new(Modifiers::NONE, Key::F12),
    KeyboardShortcut::new(Modifiers::COMMAND.plus(Modifiers::SHIFT), Key::D),
];

/// Everything the top bar reads and changes.
pub(crate) struct TopBar<'a> {
    /// The open project.
    pub(crate) project: &'a Project,
    /// Work in flight and recently finished.
    pub(crate) activities: &'a Activities,
    /// The current time, for elapsed times.
    pub(crate) now: f64,
    /// The sound settings the switches change.
    pub(crate) settings: &'a mut Settings,
    /// Whether the debug window is open.
    pub(crate) debug_open: &'a mut bool,
    /// Where controls queue their cues.
    pub(crate) feedback: &'a mut Feedback,
    /// Where commands for the worker go, such as a cancel.
    pub(crate) outbox: &'a mut Vec<Command>,
}

/// Show the top bar.
pub(crate) fn show(ui: &mut Ui, bar: TopBar<'_>) {
    let frame =
        egui::Frame::side_top_panel(ui.style()).inner_margin(egui::Margin::symmetric(12, 8));
    egui::Panel::top("polywright-top-bar")
        .frame(frame)
        .show(ui, |ui| {
            ui.horizontal(|ui| contents(ui, bar));
        });
}

fn contents(ui: &mut Ui, bar: TopBar<'_>) {
    let TopBar {
        project,
        activities,
        now,
        settings,
        debug_open,
        feedback,
        outbox,
    } = bar;
    ui.label(RichText::new(APP_NAME).strong().size(16.0));
    ui.separator();
    ui.label(RichText::new(&project.name).strong());
    let full_path = project.root.display().to_string();
    ui.label(RichText::new(truncate_start(&full_path, PATH_CHARS)).weak())
        .on_hover_text(full_path);
    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
        widgets::shortcut_toggle(ui, feedback, debug_open, "Debug", &DEBUG_SHORTCUTS);
        ui.separator();
        sound(ui, settings, feedback);
        ui.separator();
        activity_indicator(ui, activities, now, feedback, outbox);
    });
}

/// `text` cut to at most `max_chars` characters by dropping its start, which
/// for a path keeps the informative end.
pub(crate) fn truncate_start(text: &str, max_chars: usize) -> String {
    let count = text.chars().count();
    if count <= max_chars {
        return text.to_string();
    }
    let keep = max_chars.saturating_sub(3);
    let tail: String = text.chars().skip(count - keep).collect();
    format!("...{tail}")
}

/// `text` cut to at most `max_chars` characters by dropping its end, which
/// for a label keeps the words it starts with.
pub(crate) fn truncate_end(text: &str, max_chars: usize) -> String {
    if text.chars().count() <= max_chars {
        return text.to_string();
    }
    let head: String = text.chars().take(max_chars.saturating_sub(3)).collect();
    format!("{head}...")
}

/// The Sound switch and the volume popover. In a right-to-left layout, so
/// the volume button lands to the right of the switch.
fn sound(ui: &mut Ui, settings: &mut Settings, feedback: &mut Feedback) {
    let level = volume_text(settings.volume);
    let button = widgets::icon_button(ui, feedback, RichText::new(level), "Volume");
    widgets::toggle(ui, feedback, &mut settings.sound_enabled, "Sound");
    egui::Popup::from_toggle_button_response(&button)
        .close_behavior(PopupCloseBehavior::CloseOnClickOutside)
        .show(|ui| {
            ui.set_min_width(220.0);
            widgets::slider(ui, feedback, &mut settings.volume, 0.0..=1.0, "Cue volume");
            ui.label(
                RichText::new(volume_hint(settings.sound_enabled))
                    .small()
                    .weak(),
            );
        });
}

/// The volume as the bar shows it, such as `60%`.
pub(crate) fn volume_text(volume: f32) -> String {
    format!("{:.0}%", volume * 100.0)
}

/// The hint under the volume slider.
pub(crate) fn volume_hint(sound_enabled: bool) -> &'static str {
    if sound_enabled {
        "Let go of the slider to hear the new level."
    } else {
        "Sound is off. Turn on Sound to hear cues."
    }
}

/// The Activity indicator: a spinner and count while anything runs, how the
/// latest activity ended while it lingers, and a popover listing every
/// activity. In a right-to-left layout, so the spinner lands to the left of
/// the count.
fn activity_indicator(
    ui: &mut Ui,
    activities: &Activities,
    now: f64,
    feedback: &mut Feedback,
    outbox: &mut Vec<Command>,
) {
    let running = activities.running();
    let (text, tone) = indicator(activities);
    let mut text = RichText::new(text);
    if tone == Tone::Agent {
        text = text.strong();
    }
    if tone != Tone::Neutral {
        text = text.color(tone_color(ui, tone));
    }
    let button = widgets::icon_button(ui, feedback, text, "Activity");
    if running > 0 {
        ui.add(egui::Spinner::new());
    }
    egui::Popup::from_toggle_button_response(&button)
        .close_behavior(PopupCloseBehavior::CloseOnClickOutside)
        .show(|ui| activity_list(ui, activities, now, feedback, outbox));
}

/// What the indicator says, and in what tone.
///
/// While an agent runs it says how many agents, in the accent, so the user
/// can always tell agents are at work; while only other work runs it says
/// how much. Otherwise, while a finished activity lingers, it says how the
/// latest one ended, such as `Done: Scanning todo-web`, so even work that
/// finishes within a frame is seen to have happened. Otherwise it says
/// `Idle`.
pub(crate) fn indicator(activities: &Activities) -> (String, Tone) {
    let running = activities.running();
    let agents = activities.agents_running();
    if agents > 0 {
        let noun = if agents == 1 { "agent" } else { "agents" };
        let others = running - agents;
        let text = if others > 0 {
            format!("{agents} {noun} + {others} more running")
        } else {
            format!("{agents} {noun} running")
        };
        return (text, Tone::Agent);
    }
    if running > 0 {
        return (format!("{running} running"), Tone::Neutral);
    }
    match activities.latest_finished() {
        Some((item, finished)) => {
            let label = truncate_end(&item.label, ACTIVITY_CHARS);
            let word = activity::outcome_word(&finished.outcome);
            (format!("{word}: {label}"), item.tone())
        }
        None => ("Idle".to_string(), Tone::Neutral),
    }
}

fn activity_list(
    ui: &mut Ui,
    activities: &Activities,
    now: f64,
    feedback: &mut Feedback,
    outbox: &mut Vec<Command>,
) {
    ui.set_min_width(300.0);
    ui.label(RichText::new("Running and recent work").strong());
    if activities.items().is_empty() {
        ui.label(RichText::new("Nothing is running.").weak());
    }
    for item in activities.items() {
        ui.separator();
        activity_row(ui, item, now, feedback, outbox);
    }
}

fn activity_row(
    ui: &mut Ui,
    item: &Tracked,
    now: f64,
    feedback: &mut Feedback,
    outbox: &mut Vec<Command>,
) {
    ui.horizontal(|ui| {
        ui.label(RichText::new(&item.label).strong());
        if item.can_cancel() && widgets::button(ui, feedback, "Cancel").clicked() {
            outbox.push(Command::Cancel(item.id));
        }
    });
    let kind = format!(
        "{} - {}",
        activity::kind_label(item.kind),
        activity::format_elapsed(item.elapsed(now))
    );
    let mut kind = RichText::new(kind).small();
    kind = match item.kind {
        ActivityKind::Agent => kind.color(tone_color(ui, Tone::Agent)),
        ActivityKind::Background => kind.weak(),
    };
    ui.label(kind);
    if let Some(detail) = &item.detail {
        ui.label(detail);
    }
    if let Some(refusal) = &item.cancel_refusal {
        common::refusal(ui, refusal);
    }
    let color = tone_color(ui, item.tone());
    ui.label(RichText::new(item.state_text()).color(color));
}
