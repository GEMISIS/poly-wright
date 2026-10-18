//! The toolbar: back to the start page, which project this is, what the
//! Project Agent is doing, and the drawer's toggle.

use eframe::egui::{self, Align, Layout, Margin, Ui};

use super::Ctx;
use polywright_core::manifest::ProjectManifest;

use crate::format::truncate_middle;
use crate::icons::Icon;
use crate::model::Model;
use crate::screens::ShellRequest;
use crate::theme::{Text, colors, shell, space};
use crate::widgets::indicator::initials;
use crate::widgets::{AgentStatus, Button, IconButton, Size, monogram, status_pill};

/// The most characters of the project's path the toolbar shows; the full
/// path is in the tooltip.
pub(crate) const PATH_CHARS: usize = 56;

/// What the drawer's toggle says.
pub(crate) const AGENT_BUTTON: &str = "Project Agent";

/// What the back arrow is called.
pub(crate) const BACK: &str = "Back to projects";

/// What the Project Agent is doing, for the toolbar's pill: waiting for the
/// user above all, then working, then a failed turn, then missing setup.
pub(crate) fn agent_status(model: &Model) -> AgentStatus {
    let conversation = &model.conversation;
    let question_open = conversation
        .questions
        .keys()
        .any(|question| conversation.answer_to(question).is_none());
    if question_open || !model.tasks.needs_input.is_empty() {
        return AgentStatus::Waiting;
    }
    if conversation.turn.is_some() || model.activities.agents_running() > 0 {
        return AgentStatus::Working;
    }
    if conversation.refusal.is_some() {
        return AgentStatus::Error;
    }
    let needs_setup = model
        .setup
        .report
        .as_ref()
        .is_some_and(|report| report.credentials.found.is_none() || !report.project_state);
    if needs_setup {
        AgentStatus::NeedsSetup
    } else {
        AgentStatus::Ready
    }
}

/// The mono line under the project's name: its kind and stack from its
/// configuration, such as `web app · Tauri, TypeScript`, or `None` when the
/// configuration says neither.
pub(crate) fn caption(config: Option<&ProjectManifest>) -> Option<String> {
    let config = config?;
    let parts: Vec<String> = config
        .kind
        .iter()
        .cloned()
        .chain((!config.stack.is_empty()).then(|| config.stack.join(", ")))
        .collect();
    (!parts.is_empty()).then(|| parts.join(" · "))
}

/// Draw the toolbar.
pub(crate) fn show(ui: &mut Ui, ctx: &mut Ctx<'_>) {
    let p = colors(ui);
    let frame = egui::Frame::NONE
        .fill(p.toolbar)
        .inner_margin(Margin::symmetric(space::S12 as i8, 0));
    egui::Panel::top("polywright-toolbar")
        .frame(frame)
        .exact_size(shell::TOOLBAR)
        .show(ui, |ui| {
            ui.horizontal_centered(|ui| contents(ui, ctx));
        });
}

fn contents(ui: &mut Ui, ctx: &mut Ctx<'_>) {
    let p = colors(ui);
    if IconButton::new(Icon::ArrowLeft, BACK).show(ui).clicked() {
        ctx.requests.push(ShellRequest::CloseProject);
    }
    ui.add_space(space::S4);
    let name = &ctx.project.name;
    monogram(ui, &initials(name), name, 28.0);
    ui.add_space(space::S4);
    let path = ctx.project.root.display().to_string();
    let line = caption(ctx.model.project_config.as_ref())
        .unwrap_or_else(|| truncate_middle(&path, PATH_CHARS));
    ui.vertical(|ui| {
        ui.add_space(8.0);
        ui.spacing_mut().item_spacing.y = 0.0;
        ui.label(Text::Headline.color(name, p.text));
        ui.label(Text::MonoSmall.color(line, p.text_tertiary))
            .on_hover_text(&path);
    });
    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
        let open = ctx.ui_state.drawer_open;
        let toggle = if open {
            Button::secondary(AGENT_BUTTON)
        } else {
            Button::primary(AGENT_BUTTON)
        };
        if toggle
            .icon(Icon::Sparkle)
            .size(Size::Small)
            .show(ui)
            .clicked()
        {
            ctx.ui_state.drawer_open = !open;
        }
        ui.add_space(space::S4);
        status_pill(ui, agent_status(ctx.model));
    });
}
