//! The Project Creator's flows: a new project's interview and generation
//! (`ProjectMode::Creating`), and setting up an existing folder
//! (`ProjectMode::SettingUp`).
//!
//! A placeholder for now that keeps both flows working end to end: the top
//! bar, the step rail and the title block as the spec lays them out, with
//! the Creator conversation as the step content for a new project, and Set
//! up / Not now for an existing folder.

use eframe::egui::{self, Align, Layout, Ui};
use polywright_core::Command;

use super::ShellRequest;
use super::project::Ctx;
use crate::theme::{Text, Tone, colors, space};
use crate::views::{Out, conversation};
use crate::widgets::{Button, CardOpts, Size, breadcrumb, card, step_list, tag};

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

/// Draw `flow` over the whole window.
pub(crate) fn show(ui: &mut Ui, flow: &CreatorFlow, ctx: &mut Ctx<'_>) -> Option<FlowOutcome> {
    let p = colors(ui);
    let mut outcome = None;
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
            let (steps, current) = match flow.kind {
                FlowKind::NewProject => (&NEW_STEPS, 1),
                FlowKind::ExistingFolder => (&SETUP_STEPS, 1),
            };
            step_list(ui, steps, current);
        });
    let content = egui::Frame::NONE
        .fill(p.base)
        .inner_margin(egui::Margin::symmetric(space::S40 as i8, space::S32 as i8));
    egui::CentralPanel::default().frame(content).show(ui, |ui| {
        ui.set_max_width(900.0);
        outcome = match flow.kind {
            FlowKind::NewProject => new_project(ui, ctx),
            FlowKind::ExistingFolder => existing_folder(ui, ctx),
        };
    });
    outcome
}

/// The new project's interview: the Creator conversation, and a way into
/// the workspace.
fn new_project(ui: &mut Ui, ctx: &mut Ctx<'_>) -> Option<FlowOutcome> {
    let p = colors(ui);
    let mut outcome = None;
    tag(ui, "baked into PolyWright", Tone::Accent);
    ui.add_space(space::S8);
    ui.horizontal(|ui| {
        ui.label(Text::Title.color("Create a project with an agent", p.text));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let open = format!("Open {}", ctx.project.name);
            if Button::secondary(open).size(Size::Small).show(ui).clicked() {
                outcome = Some(FlowOutcome::OpenWorkspace);
            }
        });
    });
    ui.label(Text::Callout.color(
        "Start with intent, not a template. The creator turns the conversation into the \
         initial project model, agents, and panels.",
        p.text_secondary,
    ));
    ui.add_space(space::S16);
    let mut out = Out {
        outbox: ctx.outbox,
    };
    conversation::show(ui, ctx.model, ctx.ui_state, &mut out, ctx.wall);
    outcome
}

/// Setting up an existing folder: what it means, Set up, and Not now.
fn existing_folder(ui: &mut Ui, ctx: &mut Ctx<'_>) -> Option<FlowOutcome> {
    let p = colors(ui);
    let mut outcome = None;
    tag(ui, "set up in place", Tone::Accent);
    ui.add_space(space::S8);
    let title = format!("Set up {} for PolyWright", ctx.project.name);
    ui.label(Text::Title.color(title, p.text));
    ui.add_space(space::S4);
    ui.add(egui::Label::new(Text::Callout.color(SETUP_NOTE, p.text_secondary)).wrap());
    ui.add_space(space::S24);
    card(ui, CardOpts::default(), |ui| {
        if let Some(refusal) = ctx.model.setup.refusal.as_ref() {
            ui.label(Text::Callout.color(refusal, p.danger));
            ui.add_space(space::S8);
        }
        ui.horizontal(|ui| {
            let busy = ctx.model.setup.initializing_state;
            let label = format!("Set up {}", ctx.project.name);
            if Button::primary(label).loading(busy).show(ui).clicked() {
                ctx.outbox.push(Command::InitProjectState);
            }
            if Button::ghost("Not now").show(ui).clicked() {
                ctx.ui_state.consent_dismissed = true;
                outcome = Some(FlowOutcome::OpenWorkspace);
            }
        });
    });
    outcome
}
