//! The toolbar: back to the start page, which project this is, how many
//! agents are at work, and the drawer's toggle.
//!
//! The agent pill is the toolbar's pulse. While agents run it counts them,
//! sub-agents included ("3 agents"), its dot breathing a little faster as
//! they get busier; its tooltip says who they are, and a click opens the
//! activity popover. Otherwise it says how the Project Agent stands:
//! Ready, Waiting for you, Needs setup or Error. While an agent waits for
//! the user's OK, a click on it opens the permission dialog again.

use eframe::egui::{self, Align, Layout, Margin, PopupCloseBehavior, Ui};

use super::{Ctx, status_bar};
use polywright_core::manifest::ProjectManifest;

use crate::format::{truncate_end, truncate_middle};
use crate::icons::Icon;
use crate::model::Model;
use crate::model::tasks::{PanelsProgress, Tasks};
use crate::pace;
use crate::screens::ShellRequest;
use crate::theme::{Text, Tone, colors, motion, shell, space};
use crate::widgets::indicator::initials;
use crate::widgets::live::pulse_period;
use crate::widgets::{AgentPill, AgentStatus, Button, IconButton, Size, agent_pill, monogram};

/// The most characters of the project's path the toolbar shows; the full
/// path is in the tooltip.
pub(crate) const PATH_CHARS: usize = 56;

/// The most characters of the agents' breakdown the toolbar spells out
/// beside the pill; the rest is in its tooltip.
pub(crate) const BREAKDOWN_CHARS: usize = 56;

/// What the drawer's toggle says.
pub(crate) const AGENT_BUTTON: &str = "Project Agent";

/// What the back arrow is called.
pub(crate) const BACK: &str = "Back to projects";

/// What the Project Agent is doing: waiting for the user above all, then
/// working, then a failed turn, then missing setup.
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

/// How many agents are running: the Project Agent's turn, each live task,
/// and each of their sub-agents.
pub(crate) fn agents(model: &Model) -> u32 {
    pace::agents_running(model.conversation.turn.is_some(), &model.tasks.records)
}

/// Who is running, for the pill's tooltip, such as `Project Agent · coder
/// (+2 sub-agents) · investigator`, with a panel designer's countdown
/// (`panel_designer (+3 sub-agents), 2 of 4 panels left`).
pub(crate) fn breakdown(turn_running: bool, tasks: &Tasks) -> String {
    let turn = turn_running.then(|| "Project Agent".to_string());
    let tasks = tasks
        .records
        .iter()
        .filter(|task| !task.status.is_terminal())
        .map(|task| {
            let who = match task.sub_agents {
                0 => task.specialist.clone(),
                1 => format!("{} (+1 sub-agent)", task.specialist),
                n => format!("{} (+{n} sub-agents)", task.specialist),
            };
            let left = tasks
                .panels
                .get(&task.id)
                .and_then(PanelsProgress::countdown);
            match left {
                Some(left) => format!("{who}, {left}"),
                None => who,
            }
        });
    let names: Vec<String> = turn.into_iter().chain(tasks).collect();
    if names.is_empty() {
        "No agents are running.".to_string()
    } else {
        names.join(" · ")
    }
}

/// What the pill shows: its words, a count, its dot's tone, and how fast
/// the dot breathes.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Pill {
    /// The words.
    pub(crate) label: String,
    /// The count before them, while agents run.
    pub(crate) count: Option<u32>,
    /// The dot's tone.
    pub(crate) tone: Tone,
    /// Seconds per breath of the dot, or `None` for a still dot.
    pub(crate) pulse: Option<f32>,
}

/// The pill for `model` at `now`: a question for the user first; then the
/// running agents, counted, breathing with their pace; then the Project
/// Agent's status.
pub(crate) fn pill(model: &Model, now: f64) -> Pill {
    let status = agent_status(model);
    let running = agents(model);
    let still = |status: AgentStatus| Pill {
        label: status.label().to_string(),
        count: None,
        tone: status.tone(),
        pulse: None,
    };
    match (status, running) {
        (AgentStatus::Waiting, _) => still(status),
        (_, 0) if status == AgentStatus::Working => Pill {
            pulse: Some(motion::PULSE),
            ..still(status)
        },
        (_, 0) => still(status),
        (_, running) => Pill {
            label: if running == 1 { "agent" } else { "agents" }.to_string(),
            count: Some(running),
            tone: Tone::Accent,
            pulse: Some(pulse_period(model.pace.actions_per_min(now))),
        },
    }
}

/// The mono line under the project's name: its kind and tools from its
/// configuration, such as `a weekly YouTube channel · DaVinci Resolve` or
/// `web app · Tauri, TypeScript`, or `None` when the configuration says
/// neither.
pub(crate) fn caption(config: Option<&ProjectManifest>) -> Option<String> {
    let config = config?;
    let parts: Vec<String> = config
        .kind
        .iter()
        .cloned()
        .chain((!config.tools.is_empty()).then(|| config.tools.join(", ")))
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
    if IconButton::new(Icon::Panel, "Toggle compact navigation")
        .show(ui)
        .clicked()
    {
        ctx.ui_state.nav_compact = !ctx.ui_state.nav_compact;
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
    ui.add_space(space::S8);
    crate::launch::sandbox_tag(ui);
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
        let shown = pill(ctx.model, ctx.now);
        let who = breakdown(ctx.model.conversation.turn.is_some(), &ctx.model.tasks);
        let response = agent_pill(
            ui,
            AgentPill {
                label: &shown.label,
                count: shown.count,
                tone: shown.tone,
                pulse: shown.pulse,
            },
        )
        .on_hover_text(&who);
        if shown.count.is_some() && ctx.prefs.detail().inline_breakdown() {
            ui.add_space(space::S4);
            let line = truncate_end(&who, BREAKDOWN_CHARS);
            ui.label(Text::MonoSmall.color(line, p.text_tertiary))
                .on_hover_text(&who);
        }
        // While an agent waits for the user's OK, the pill brings its
        // request back; otherwise it opens the activity popover.
        if !ctx.model.tasks.needs_input.is_empty() {
            if response.clicked() {
                ctx.ui_state.permission.review(None);
            }
            return;
        }
        egui::Popup::from_toggle_button_response(&response)
            .align(egui::RectAlign::BOTTOM_END)
            .close_behavior(PopupCloseBehavior::CloseOnClickOutside)
            .width(status_bar::POPOVER_WIDTH)
            .show(|ui| status_bar::activity_list(ui, ctx));
    });
}
