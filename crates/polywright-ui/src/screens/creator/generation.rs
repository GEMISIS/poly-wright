//! The last step, "Generate workspace": a progress row for each step of
//! setting the project up, driven by `CreationProgress`, each saying what
//! is happening while it runs; then the way into the project.
//!
//! A failed row says what happened in plain words, keeps the technical
//! detail behind "Details", and offers Retry where trying again can help:
//! saving the configuration goes back to the interview, and a scaffold or
//! panels that didn't come together are asked of the Project Agent once the
//! project opens.

use eframe::egui::{self, Ui};
use polywright_core::worker::{CreationProgress, CreationStep, StepState};

use super::frame::{self, Heading};
use super::{FlowKind, FlowOutcome, row_state};
use crate::model::creation::{Creation, step_label};
use crate::screens::project::Ctx;
use crate::theme::{Text, Tone, colors, space};
use crate::widgets::{Button, CardOpts, Size, card, disclosure, divider, progress_row};

/// What the subtitle says while a new project is set up.
pub(crate) const NEW_BUILDING: &str = "The creator is turning the interview into a project model, \
    initial codebase, and a focused set of editable panels.";

/// What the subtitle says while an existing folder is set up.
pub(crate) const SETUP_BUILDING: &str = "The creator is saving what it learned about your project \
    and making a focused set of editable panels for it.";

/// What the subtitle says once the workspace is ready.
pub(crate) const READY: &str = "Everything the interview settled is saved with the project. \
    Open it to start working with the Project Agent.";

/// What the subtitle says when some steps failed.
pub(crate) const SOME_FAILED: &str = "Some steps didn’t finish. The project still opens, and the \
    Project Agent can pick them up from there.";

/// What the Project Agent is asked when the user retries the panels.
pub(crate) const RETRY_PANELS: &str = "Suggest 2–4 starting panels for this project.";

/// The steps a flow shows, in order: a new project's four; an existing
/// folder skips the scaffold, and version control once it turns out not to
/// be needed.
fn steps(kind: FlowKind, creation: &Creation) -> Vec<CreationProgress> {
    let all = [
        CreationStep::SaveConfig,
        CreationStep::VersionControl,
        CreationStep::Scaffold,
        CreationStep::Panels,
    ];
    all.into_iter()
        .map(|step| {
            creation
                .steps
                .iter()
                .find(|known| known.step == step)
                .cloned()
                .unwrap_or(CreationProgress {
                    step,
                    state: StepState::Pending,
                    detail: None,
                })
        })
        .filter(|progress| match (kind, progress.step, &progress.state) {
            (FlowKind::NewProject, ..) => true,
            (_, CreationStep::Scaffold, _)
            | (_, CreationStep::VersionControl, StepState::Skipped) => false,
            _ => true,
        })
        .collect()
}

/// What a running step is doing, when it has not said.
pub(crate) fn doing(step: CreationStep) -> &'static str {
    match step {
        CreationStep::SaveConfig => "Writing the configuration",
        CreationStep::VersionControl => "Making the first commit",
        CreationStep::Scaffold => "Starting the scaffolder",
        CreationStep::Panels => "Choosing the panels",
    }
}

/// How the user can try a failed step again, if they can.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Retry {
    /// Go back to the interview, which can propose again.
    Interview,
    /// Open the project and ask the Project Agent for this.
    Ask(CreationStep),
}

/// How `step` can be tried again once it failed, given whether setting up
/// is over.
fn retry(step: CreationStep, finished: bool) -> Option<Retry> {
    match step {
        CreationStep::SaveConfig => Some(Retry::Interview),
        CreationStep::Scaffold | CreationStep::Panels if finished => Some(Retry::Ask(step)),
        CreationStep::VersionControl | CreationStep::Scaffold | CreationStep::Panels => None,
    }
}

/// Draw the step, and return how it ends. Once it is over, the way into
/// the project comes first, above how each step went.
pub(crate) fn show(ui: &mut Ui, kind: FlowKind, ctx: &mut Ctx<'_>) -> Option<FlowOutcome> {
    let name = super::project_name(ctx);
    let creation = &ctx.model.creation;
    let (finished, failed) = (creation.finished, creation.failed());
    let (tag, tone, title) = match (finished, failed) {
        (true, false) => (
            "workspace ready",
            Tone::Success,
            format!("{name}’s workspace is ready"),
        ),
        (true, true) => (
            "ready, with gaps",
            Tone::Warning,
            format!("{name}’s workspace is ready"),
        ),
        (false, _) => (
            "generating",
            Tone::Accent,
            format!("Building {name}’s workspace"),
        ),
    };
    let subtitle = match (finished, failed, kind) {
        (true, true, _) => SOME_FAILED,
        (true, false, _) => READY,
        (false, _, FlowKind::NewProject) => NEW_BUILDING,
        (false, _, FlowKind::ExistingFolder) => SETUP_BUILDING,
    };
    frame::heading(
        ui,
        &Heading {
            tag,
            tone,
            title: &title,
            subtitle,
        },
    );
    let mut outcome = None;
    if finished {
        let p = colors(ui);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = space::S16;
            let open = Button::primary(format!("Open {name}"))
                .trailing_icon(crate::icons::Icon::ArrowRight)
                .size(Size::Large);
            if open.show(ui).clicked() {
                outcome = Some(FlowOutcome::OpenWorkspace);
            }
            let ready = format!("{name} is ready in its own project window.");
            ui.label(Text::Callout.color(ready, p.text_secondary));
        });
        ui.add_space(space::S24);
    }
    let rows = steps(kind, &ctx.model.creation);
    let mut chosen = None;
    let opts = CardOpts {
        padding: space::S20,
        ..CardOpts::default()
    };
    card(ui, opts, |ui| {
        for (index, progress) in rows.iter().enumerate() {
            if index > 0 {
                divider(ui);
            }
            if let Some(again) = row(ui, progress, finished) {
                chosen = Some(again);
            }
        }
    });
    match chosen {
        Some(Retry::Interview) => ctx.model.creation = Creation::default(),
        Some(Retry::Ask(step)) => {
            ask(ctx, step, &name);
            outcome = Some(FlowOutcome::OpenWorkspace);
        }
        None => {}
    }
    outcome
}

/// One step's row: its progress, and when it failed, what happened, the
/// details and Retry. Returns the retry the user chose.
fn row(ui: &mut Ui, progress: &CreationProgress, finished: bool) -> Option<Retry> {
    let p = colors(ui);
    let (state, failure) = row_state(&progress.state);
    let label = step_label(progress.step);
    let detail = match (&progress.state, progress.detail.as_deref()) {
        (StepState::Failed(_), _) => Some("failed"),
        (StepState::Running, None) => Some(doing(progress.step)),
        (_, detail) => detail,
    };
    progress_row(ui, label, state, detail);
    let message = failure?;
    let mut again = None;
    egui::Frame::NONE
        .inner_margin(egui::Margin {
            left: 34,
            right: 0,
            top: 0,
            bottom: space::S12 as i8,
        })
        .show(ui, |ui| {
            ui.add(egui::Label::new(Text::Callout.color(message, p.text_secondary)).wrap());
            ui.add_space(space::S8);
            ui.horizontal(|ui| {
                if let Some(how) = retry(progress.step, finished) {
                    let name = format!("Retry {}", label.to_lowercase());
                    let button = Button::secondary("Retry").size(Size::Small).name(name);
                    if button.show(ui).clicked() {
                        again = Some(how);
                    }
                }
                if let Some(detail) = &progress.detail {
                    disclosure(ui, "Details", |ui| {
                        ui.add(egui::Label::new(Text::Mono.color(detail, p.text_tertiary)).wrap());
                    });
                }
            });
        });
    again
}

/// Ask the Project Agent to do what `step` didn't, in the conversation it
/// opened once setting up was over, and open the drawer to show it.
fn ask(ctx: &mut Ctx<'_>, step: CreationStep, name: &str) {
    let text = match step {
        CreationStep::Scaffold => format!("Scaffold {name} as we planned."),
        _ => RETRY_PANELS.to_string(),
    };
    ctx.ui_state.ask_agent(None);
    ctx.ui_state
        .unsent
        .push(crate::views::Unsent { text, panel: None });
}
