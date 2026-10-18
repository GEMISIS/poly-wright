//! The Project Creator's flows: a new project's interview and generation
//! (`ProjectMode::Creating`), and setting up an existing folder
//! (`ProjectMode::SettingUp`).
//!
//! A functional placeholder: the top bar, the step rail and the title block
//! as the spec lays them out; the Creator conversation as the step content;
//! the generation checklist from `CreationProgress` once the proposal is
//! accepted; and "Open" with the project's name when it is over. Setting up
//! an existing
//! folder also offers "Skip the interview" and "Not now".

use eframe::egui::{self, Align, Layout, Ui};
use polywright_core::Command;
use polywright_core::worker::StepState;

use super::ShellRequest;
use super::project::Ctx;
use crate::model::creation::step_label;
use crate::theme::{Text, Tone, colors, space};
use crate::views::{Out, conversation};
use crate::widgets::{
    Button, CardOpts, ProgressState, Size, breadcrumb, card, progress_row, step_list, tag,
};

/// Which flow it is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum FlowKind {
    /// A new project.
    NewProject,
    /// An existing folder without `.polywright/`.
    ExistingFolder,
}

/// A creator flow's state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct CreatorFlow {
    /// Which flow.
    pub(crate) kind: FlowKind,
}

impl CreatorFlow {
    /// The flow for a new project.
    pub(crate) fn new_project() -> Self {
        Self {
            kind: FlowKind::NewProject,
        }
    }

    /// The flow for an existing folder.
    pub(crate) fn existing_folder() -> Self {
        Self {
            kind: FlowKind::ExistingFolder,
        }
    }
}

/// How a flow ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum FlowOutcome {
    /// Show the project's workspace.
    OpenWorkspace,
}

/// The new project flow's steps.
pub(crate) const NEW_STEPS: [&str; 3] = [
    "Describe the product",
    "Shape the approach",
    "Generate workspace",
];

/// The set-up flow's steps.
pub(crate) const SETUP_STEPS: [&str; 3] = [
    "Read the project",
    "Confirm the details",
    "Generate workspace",
];

/// What setting up an existing folder does, in plain words.
pub(crate) const SETUP_NOTE: &str = "PolyWright keeps a small configuration with your code, like \
    an editor’s workspace settings, so the project’s panels and preferences travel with it. \
    Nothing else in your project changes.";

/// What a new project's flow says about itself.
pub(crate) const NEW_NOTE: &str = "Start with intent, not a template. The creator turns the \
    conversation into the initial project model, agents, and panels.";

/// A generation step's state as a progress row shows it, with the words
/// beside it.
pub(crate) fn row_state(state: &StepState) -> (ProgressState, Option<&str>) {
    match state {
        StepState::Pending => (ProgressState::Pending, None),
        StepState::Running => (ProgressState::Running, None),
        StepState::Done => (ProgressState::Done, None),
        StepState::Failed(message) => (ProgressState::Failed, Some(message.as_str())),
        StepState::Skipped => (ProgressState::Skipped, None),
    }
}

/// Draw `flow` over the whole window.
pub(crate) fn show(ui: &mut Ui, flow: &CreatorFlow, ctx: &mut Ctx<'_>) -> Option<FlowOutcome> {
    let p = colors(ui);
    let bar = egui::Frame::NONE
        .fill(p.toolbar)
        .inner_margin(egui::Margin::symmetric(space::S16 as i8, 0));
    egui::Panel::top("polywright-creator-bar")
        .frame(bar)
        .exact_size(crate::theme::shell::TOOLBAR)
        .show(ui, |ui| {
            ui.horizontal_centered(|ui| {
                let here = match flow.kind {
                    FlowKind::NewProject => "New project",
                    FlowKind::ExistingFolder => "Set up",
                };
                if breadcrumb(ui, &["Projects", here]) == Some(0) {
                    ctx.requests.push(ShellRequest::CloseProject);
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.label(Text::Mono.color("Project Creator", p.text_tertiary));
                });
            });
        });
    let creation = &ctx.model.creation;
    let current = if creation.finished {
        3
    } else if creation.steps.is_empty() {
        1
    } else {
        2
    };
    let rail = egui::Frame::NONE
        .fill(p.sidebar)
        .inner_margin(egui::Margin::same(space::S24 as i8));
    egui::Panel::left("polywright-creator-rail")
        .frame(rail)
        .resizable(false)
        .exact_size(240.0)
        .show(ui, |ui| {
            ui.label(Text::Headline.color("Project Creator", p.text));
            ui.add_space(space::S16);
            let steps = match flow.kind {
                FlowKind::NewProject => &NEW_STEPS,
                FlowKind::ExistingFolder => &SETUP_STEPS,
            };
            step_list(ui, steps, current);
        });
    let content = egui::Frame::NONE
        .fill(p.base)
        .inner_margin(egui::Margin::symmetric(space::S40 as i8, space::S32 as i8));
    let mut outcome = None;
    egui::CentralPanel::default().frame(content).show(ui, |ui| {
        ui.set_max_width(900.0);
        let (badge, title, note) = match flow.kind {
            FlowKind::NewProject => (
                "baked into PolyWright",
                "Create a project with an agent".to_string(),
                NEW_NOTE,
            ),
            FlowKind::ExistingFolder => (
                "set up in place",
                format!("Set up {} for PolyWright", ctx.project.name),
                SETUP_NOTE,
            ),
        };
        tag(ui, badge, Tone::Accent);
        ui.add_space(space::S8);
        ui.label(Text::Title.color(title, p.text));
        ui.add_space(space::S4);
        ui.add(egui::Label::new(Text::Callout.color(note, p.text_secondary)).wrap());
        ui.add_space(space::S16);
        if ctx.model.creation.steps.is_empty() {
            if flow.kind == FlowKind::ExistingFolder {
                outcome = shortcuts(ui, ctx);
            }
            let mut out = Out { outbox: ctx.outbox };
            conversation::show(ui, ctx.model, ctx.ui_state, &mut out, ctx.wall);
        } else {
            outcome = generation(ui, ctx);
        }
    });
    outcome
}

/// The ways out of setting a folder up without the interview: save a
/// basic configuration, or open the workspace without saving anything.
fn shortcuts(ui: &mut Ui, ctx: &mut Ctx<'_>) -> Option<FlowOutcome> {
    let p = colors(ui);
    let mut outcome = None;
    if let Some(refusal) = ctx.model.setup.refusal.as_ref() {
        ui.label(Text::Callout.color(refusal, p.danger));
    }
    ui.horizontal(|ui| {
        let busy = ctx.model.setup.initializing_state;
        let skip = Button::secondary("Skip the interview")
            .size(Size::Small)
            .loading(busy);
        if skip.show(ui).clicked() {
            ctx.ui_state.skip_setup = true;
            ctx.outbox.push(Command::InitProjectState);
        }
        if Button::ghost("Not now")
            .size(Size::Small)
            .show(ui)
            .clicked()
        {
            ctx.ui_state.consent_dismissed = true;
            outcome = Some(FlowOutcome::OpenWorkspace);
        }
    });
    ui.add_space(space::S12);
    outcome
}

/// The generation checklist, and the way into the workspace once it is
/// over.
fn generation(ui: &mut Ui, ctx: &mut Ctx<'_>) -> Option<FlowOutcome> {
    let p = colors(ui);
    let mut outcome = None;
    let name = ctx.project.name.clone();
    ui.label(Text::Headline.color(format!("Building {name}’s workspace"), p.text));
    ui.add_space(space::S12);
    card(ui, CardOpts::default(), |ui| {
        for step in &ctx.model.creation.steps {
            let (state, failure) = row_state(&step.state);
            let detail = failure.or(step.detail.as_deref());
            progress_row(ui, step_label(step.step), state, detail);
        }
    });
    if ctx.model.creation.finished {
        ui.add_space(space::S16);
        if ctx.model.creation.failed() {
            let note = "Some steps didn’t finish. The project still opens, and the Project \
                        Agent can pick them up from there.";
            ui.add(egui::Label::new(Text::Callout.color(note, p.text_secondary)).wrap());
        }
        let ready = format!("{name} is ready in its own project window.");
        ui.label(Text::Callout.color(ready, p.text_secondary));
        ui.add_space(space::S8);
        if Button::primary(format!("Open {name}")).show(ui).clicked() {
            outcome = Some(FlowOutcome::OpenWorkspace);
        }
    }
    outcome
}
