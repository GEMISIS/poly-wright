//! Advanced: the task runner's details and where everything is stored. A
//! development build shows the debug window's switch, frame timing and the
//! sound cues to audition above them; a release build has none of the three.

use std::path::Path;

use eframe::egui::{self, KeyboardShortcut, Margin, Modifiers, Ui};
use polywright_audio::Cue;
use polywright_core::Command;
use polywright_core::setup::BackendStatus;

use super::{ProjectCtx, UserCtx, group, note, row, row_divider};
use crate::debug::ms;
use crate::format::truncate_middle;
use crate::frame_stats::FrameStats;
use crate::theme::{Text, Tone, colors, space};
use crate::widgets::{Button, Size, disclosure, key_value, switch};

/// What the debug window's switch says.
pub(crate) const SHOW_DEBUG: &str = "Show the debug window";

/// What the task runner's row is called.
pub(crate) const RUNNER: &str = "Task runner (Leviath)";

/// The longest path a storage row shows; the middle gives way.
const PATH_CHARS: usize = 64;

/// A stored file's place in words: the path, or that this system has none.
pub(crate) fn location_text(path: Option<&Path>) -> String {
    match path {
        Some(path) => path.display().to_string(),
        None => "Not available on this system".to_string(),
    }
}

/// The task runner's state in words, its details, and its tone: `Ready,
/// lev 0.6.4`, still being checked, or what is wrong and what to do.
pub(crate) fn runner_text(backend: &BackendStatus) -> (String, Option<String>, Tone) {
    match backend {
        BackendStatus::Unknown => ("Checking…".to_string(), None, Tone::Neutral),
        BackendStatus::Ready { version } => (format!("Ready, {version}"), None, Tone::Success),
        BackendStatus::NotInstalled { hint } => (
            "Not installed".to_string(),
            Some(hint.clone()),
            Tone::Warning,
        ),
        BackendStatus::NeedsAttention { problem, remedy } => (
            "Needs attention".to_string(),
            Some(format!("{problem} {remedy}")),
            Tone::Warning,
        ),
        BackendStatus::NeedsProvider { problem, remedy } => (
            "Needs a provider".to_string(),
            Some(format!("{problem} {remedy}")),
            Tone::Warning,
        ),
    }
}

/// Draw Advanced, with the task runner's details when a project is open and
/// the developer's tools in a development build.
pub(crate) fn show(ui: &mut Ui, user: &mut UserCtx<'_>, project: Option<&mut ProjectCtx<'_, '_>>) {
    if user.dev_build {
        debugging(ui, user);
        timing(ui, user.stats);
        cues(ui, user);
    }
    let mut project = project;
    task_runner(ui, project.as_deref_mut());
    super::agents::show(ui, project);
    storage(ui, user);
}

/// The debug window's switch.
fn debugging(ui: &mut Ui, user: &mut UserCtx<'_>) {
    let keys = KeyboardShortcut::new(Modifiers::COMMAND.plus(Modifiers::ALT), egui::Key::I);
    let hint = format!("Also F12, or {}.", ui.ctx().format_shortcut(&keys));
    group(ui, Some("Debugging"), |ui| {
        row(ui, SHOW_DEBUG, Some(&hint), |ui| {
            switch(ui, &mut user.prefs.debug_window, SHOW_DEBUG);
        });
    });
}

/// How long recent frames took.
fn timing(ui: &mut Ui, stats: &FrameStats) {
    group(ui, Some("Frame timing"), |ui| {
        inset(ui, |ui| match stats.snapshot() {
            Some(summary) => {
                key_value(
                    ui,
                    "Frames sampled",
                    &summary.frames.to_string(),
                    Tone::Neutral,
                );
                key_value(ui, "Median", &ms(summary.p50), Tone::Neutral);
                key_value(ui, "95th percentile", &ms(summary.p95), Tone::Neutral);
                key_value(ui, "Slowest", &ms(summary.max), Tone::Neutral);
                key_value(ui, "Hitches", &summary.hitches.to_string(), Tone::Neutral);
            }
            None => {
                let p = colors(ui);
                let text =
                    "No frame times yet. The renderer reports them from the second frame on.";
                ui.add(egui::Label::new(Text::Callout.color(text, p.text_secondary)).wrap());
            }
        });
    });
}

/// A button per sound cue, to hear each one.
fn cues(ui: &mut Ui, user: &mut UserCtx<'_>) {
    group(ui, Some("Sound cues"), |ui| {
        inset(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                for cue in Cue::ALL {
                    let button = Button::secondary(cue.label())
                        .size(Size::Small)
                        .name(format!("Play {}", cue.label()));
                    if button.show(ui).clicked() {
                        user.auditioned.push(cue);
                    }
                }
            });
        });
    });
}

/// The task runner: its version and state, with what to do about it.
fn task_runner(ui: &mut Ui, project: Option<&mut ProjectCtx<'_, '_>>) {
    let p = colors(ui);
    group(ui, Some("Task runner"), |ui| {
        let Some(project) = project else {
            inset(ui, |ui| {
                let text = "Open a project to see the task runner’s details.";
                ui.label(Text::Callout.color(text, p.text_secondary));
            });
            return;
        };
        let setup = project.setup;
        let unknown = BackendStatus::Unknown;
        let backend = setup
            .report
            .as_ref()
            .map_or(&unknown, |report| &report.backend);
        let (word, detail, tone) = runner_text(backend);
        let mut check = false;
        row(ui, RUNNER, Some("Runs specialist tasks."), |ui| {
            check = Button::ghost("Check again")
                .size(Size::Small)
                .loading(setup.loading)
                .show(ui)
                .clicked();
            ui.label(Text::Mono.color(word, p.tone(tone)));
        });
        if let Some(detail) = detail {
            inset(ui, |ui| {
                disclosure(ui, "Details", |ui| {
                    let text = Text::Caption.color(detail, p.text_tertiary);
                    ui.add(egui::Label::new(text).wrap());
                });
            });
        }
        if check {
            project.out.outbox.push(Command::CheckSetup);
        }
    });
}

/// Where PolyWright keeps things, in mono.
fn storage(ui: &mut Ui, user: &mut UserCtx<'_>) {
    let locations = user.locations;
    group(ui, Some("Storage"), |ui| {
        let settings = location_text(locations.settings.as_deref());
        path_row(ui, "Your settings", &settings);
        row_divider(ui);
        let recents = location_text(locations.recents.as_deref());
        path_row(ui, "Recent projects", &recents);
        row_divider(ui);
        let window = location_text(locations.window.as_deref());
        path_row(ui, "Window preferences", &window);
    });
    note(
        ui,
        "Each project keeps its own configuration with its code, in its .polywright folder.",
    );
}

/// A stored file's row: what it is, and its path in mono.
fn path_row(ui: &mut Ui, label: &str, path: &str) {
    let p = colors(ui);
    egui::Frame::NONE
        .inner_margin(Margin::symmetric(space::S16 as i8, space::S12 as i8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing.y = space::S4;
            ui.label(Text::Callout.color(label, p.text_secondary));
            let shown = truncate_middle(path, PATH_CHARS);
            ui.label(Text::Mono.color(shown, p.text))
                .on_hover_text(path);
        });
}

/// Contents with a row's padding.
pub(crate) fn inset(ui: &mut Ui, add: impl FnOnce(&mut Ui)) {
    inset_boxed(ui, Box::new(add));
}

/// [`inset`], drawn once for every kind of contents.
fn inset_boxed(ui: &mut Ui, add: Box<dyn FnOnce(&mut Ui) + '_>) {
    egui::Frame::NONE
        .inner_margin(Margin::symmetric(space::S16 as i8, space::S12 as i8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            add(ui);
        });
}
