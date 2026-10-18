//! Decisions & autonomy: how much the Project Agent decides by itself, as
//! the user's default for every project, each level explained in plain
//! words.

use eframe::egui::{Align, Layout, Ui};
use polywright_core::Command;
use polywright_core::decision::AutonomyLevel;
use polywright_core::setup::SetupReport;

use super::{Field, ProjectCtx, WAITING, field_status, note, refusal};
use crate::screens::settings::SettingsSection;
use crate::theme::{Text, colors, space};
use crate::widgets::{link, option_row, section_label};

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

/// Draw Decisions & autonomy.
pub(crate) fn show(ui: &mut Ui, project: &mut ProjectCtx<'_, '_>, now: f64) {
    let p = colors(ui);
    if let Some(why) = &project.setup.refusal {
        refusal(ui, why);
    }
    let Some(report) = &project.setup.report else {
        note(ui, WAITING);
        return;
    };
    note(ui, INTRO);
    ui.add_space(space::S16);
    let status = project
        .ui_state
        .settings
        .status(Field::DefaultAutonomy, now);
    ui.horizontal(|ui| {
        ui.add_space(space::S4);
        section_label(ui, "Your default");
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            field_status(ui, status);
        });
    });
    ui.add_space(space::S8);
    let default = (!report.autonomy_from_project).then_some(report.autonomy);
    let mut chosen = None;
    for (level, explanation) in AUTONOMY {
        let name = level_name(level);
        let selected = default == Some(level);
        let full = format!("Your default: {name}");
        if option_row(ui, name, explanation, selected, &full).clicked() && !selected {
            chosen = Some(level);
        }
        ui.add_space(space::S8);
    }
    if let Some(level) = chosen {
        project.out.outbox.push(Command::SetAutonomy(level));
        project.ui_state.settings.sent(Field::DefaultAutonomy);
    }
    ui.add_space(space::S8);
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
}
