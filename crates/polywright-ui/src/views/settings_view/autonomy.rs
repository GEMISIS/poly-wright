//! Decisions & autonomy: how much the Project Agent decides by itself, as
//! the user's default for every project, each level explained in plain
//! words; and whether agents run commands without asking, flagged as risky.
//!
//! Both are the user's own, so the section shows wherever Settings opens.
//! In a project window it reads the project's setup report and changes
//! them through the project's service; on the start page and during
//! first-run setup it reads the launcher's [`UserSetup`] and changes them
//! through the launcher. Either way the user's default is always shown
//! chosen, and the switch shows what is set.

use eframe::egui::{Align, Id, Layout, Ui};
use polywright_core::Command;
use polywright_core::decision::AutonomyLevel;
use polywright_core::launcher::LauncherCommand;
use polywright_core::setup::SetupReport;

use super::{
    Field, FieldStatus, ProjectCtx, UserCtx, WAITING, field_status, group, note, refusal, row,
};
use crate::screens::settings::SettingsSection;
use crate::theme::{Text, Tone, colors, space};
use crate::widgets::{Confirm, confirm_popover_end, link, option_row, section_label, switch, tag};

/// The autonomy levels, each with the sentence that explains it.
pub(crate) const AUTONOMY: [(AutonomyLevel, &str); 3] = [
    (
        AutonomyLevel::GuideMe,
        "Asks before every decision, even ones that are easy to undo, and explains the options.",
    ),
    (
        AutonomyLevel::Balanced,
        "Asks about decisions that matter, and makes small, easily undone choices itself, \
         showing each one as an assumption you can change.",
    ),
    (
        AutonomyLevel::Autonomous,
        "Makes every easily undone decision itself and shows each assumption. Decisions that are \
         hard to undo are always yours.",
    ),
];

/// What the section says first.
pub(crate) const INTRO: &str = "How much the Project Agent decides by itself. Decisions that are \
    hard to undo are always yours.";

/// The link to this project's own level.
pub(crate) const PROJECT_LINK: &str = "Change this project’s level";

/// What the switch for running commands without asking says.
pub(crate) const UNATTENDED: &str = "Let agents run commands without asking";

/// What the switch's tag says while it is on.
pub(crate) const RISKY: &str = "Risky";

/// What running commands without asking does, and what it leaves alone.
pub(crate) const UNATTENDED_NOTE: &str = "Agents run commands and use tools without checking \
    with you first: fastest, but a mistaken command runs too. The Project Agent still asks \
    before anything that can’t be undone, and every change can be undone from History.";

/// The confirmation before turning it on.
pub(crate) const UNATTENDED_CONFIRM: Confirm<'static> = Confirm {
    title: "Run commands without asking?",
    body: "Agents won’t stop to check with you before running a command. If one is wrong, it \
           runs anyway. You can turn this off at any time.",
    confirm: "Turn on",
    destructive: false,
};

/// What the section says while the user's settings are on their way.
pub(crate) const LOADING: &str = "Loading your settings…";

/// The name of `level`, as its choice shows it.
pub(crate) fn level_name(level: AutonomyLevel) -> &'static str {
    match level {
        AutonomyLevel::GuideMe => "Guide me",
        AutonomyLevel::Balanced => "Balanced",
        AutonomyLevel::Autonomous => "Autonomous",
    }
}

/// The autonomy level in effect and where it comes from, in words, such as
/// `In effect: Balanced (your default)`.
pub(crate) fn effective_text(report: &SetupReport) -> String {
    let whose = if report.autonomy_from_project {
        "set for this project"
    } else {
        "your default"
    };
    format!("In effect: {} ({whose})", level_name(report.autonomy))
}

/// Which layer a project's level comes from, such as `Using your default
/// (Balanced)` or `Set for this project`. `default` is the user's default
/// when it is known.
pub(crate) fn layer_hint(own: Option<AutonomyLevel>, default: Option<AutonomyLevel>) -> String {
    match (own, default) {
        (Some(_), _) => "Set for this project".to_string(),
        (None, Some(level)) => format!("Using your default ({})", level_name(level)),
        (None, None) => "Using your default".to_string(),
    }
}

/// Draw Decisions & autonomy in a project window.
pub(crate) fn show(ui: &mut Ui, project: &mut ProjectCtx<'_, '_>, now: f64) {
    let p = colors(ui);
    if let Some(why) = &project.setup.refusal {
        refusal(ui, why);
    }
    let Some(report) = &project.setup.report else {
        note(ui, WAITING);
        return;
    };
    let settings = &project.ui_state.settings;
    let statuses = (
        settings.status(Field::DefaultAutonomy, now),
        settings.status(Field::RunWithoutAsking, now),
    );
    note(ui, INTRO);
    ui.add_space(space::S16);
    if let Some(level) = levels(ui, report.default_autonomy, statuses.0) {
        project.out.outbox.push(Command::SetAutonomy(level));
        project.ui_state.settings.sent(Field::DefaultAutonomy);
    }
    ui.label(Text::Callout.color(effective_text(report), p.text_secondary));
    if report.autonomy_from_project {
        let own = format!(
            "This project has its own level, {}. Your default applies to projects without one.",
            level_name(report.autonomy)
        );
        note(ui, &own);
        if link(ui, PROJECT_LINK).clicked() {
            project.ui_state.open_settings = Some(SettingsSection::Project);
        }
    }
    ui.add_space(space::S20);
    if let Some(on) = commands(ui, report.run_without_asking, statuses.1) {
        project.out.outbox.push(Command::SetRunWithoutAsking(on));
        project.ui_state.settings.sent(Field::RunWithoutAsking);
    }
}

/// Draw Decisions & autonomy with no project to ask: from what the launcher
/// last said the user set up, changed through the launcher. What the user
/// picks shows at once; the launcher's next report confirms it.
pub(crate) fn show_user(ui: &mut Ui, user: &mut UserCtx<'_>) {
    let Some(setup) = user.setup.as_deref_mut() else {
        note(ui, LOADING);
        return;
    };
    note(ui, INTRO);
    ui.add_space(space::S16);
    if let Some(level) = levels(ui, setup.autonomy, FieldStatus::Idle) {
        user.launcher.push(LauncherCommand::SetAutonomy(level));
        setup.autonomy = level;
    }
    ui.add_space(space::S12);
    if let Some(on) = commands(ui, setup.run_without_asking, FieldStatus::Idle) {
        user.launcher.push(LauncherCommand::SetRunWithoutAsking(on));
        setup.run_without_asking = on;
    }
}

/// "Your default" and a row per level, `default` chosen. Returns the level
/// the user picked, when it is a new one.
fn levels(ui: &mut Ui, default: AutonomyLevel, status: FieldStatus) -> Option<AutonomyLevel> {
    ui.horizontal(|ui| {
        ui.add_space(space::S4);
        section_label(ui, "Your default");
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            field_status(ui, status);
        });
    });
    ui.add_space(space::S8);
    let mut chosen = None;
    for (level, explanation) in AUTONOMY {
        let name = level_name(level);
        let selected = default == level;
        let full = format!("Your default: {name}");
        if option_row(ui, name, explanation, selected, &full).clicked() && !selected {
            chosen = Some(level);
        }
        ui.add_space(space::S8);
    }
    chosen
}

/// The switch for running commands without asking, `on` or not, tagged
/// risky while on. Turning it on asks first, in a popover; turning it off
/// does not. Returns the new value once the user has settled on it.
fn commands(ui: &mut Ui, on: bool, status: FieldStatus) -> Option<bool> {
    let mut change = None;
    group(ui, Some("Commands"), |ui| {
        row(ui, UNATTENDED, Some(UNATTENDED_NOTE), |ui| {
            change = unattended_switch(ui, on);
            if on {
                tag(ui, RISKY, Tone::Warning);
            }
            field_status(ui, status);
        });
    });
    change
}

/// The switch itself, and the popover that confirms turning it on.
fn unattended_switch(ui: &mut Ui, on: bool) -> Option<bool> {
    let mut flipped = on;
    let anchor = switch(ui, &mut flipped, UNATTENDED);
    let id = Id::unique("polywright-unattended-confirm");
    let mut asking = ui
        .data(|data| data.get_temp::<bool>(id))
        .unwrap_or_default();
    let mut change = None;
    match (on, flipped) {
        (false, true) => asking = true,
        (true, false) => change = Some(false),
        _ => {}
    }
    if confirm_popover_end(&anchor, &mut asking, UNATTENDED_CONFIRM) == Some(true) {
        change = Some(true);
    }
    ui.data_mut(|data| data.insert_temp(id, asking));
    change
}
