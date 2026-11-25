//! Agents: the specialists the Project Agent hands work to, and the cards
//! the conversation shows when the agent creator proposes one or a task
//! needs a model that can handle some content.
//!
//! The Agents page ([`show`]) lists the project's own specialists, then
//! those installed in Leviath for every project, then the built-in ones: what each does, whether it changes files, the content it
//! needs a model for, the model it routes to and whether that model is
//! ready. Clicking one opens its own [`page`], which shows how it works. A
//! project specialist can be removed, after a confirmation, and "Make a new
//! agent" opens the drawer to ask the Project Agent for one.
//!
//! In the conversation, [`cards`] draws the [`proposal`] and
//! [`capability`] cards that arrived between two messages.

pub(crate) mod capability;
pub(crate) mod code;
pub(crate) mod flow;
pub(crate) mod page;
pub(crate) mod proposal;
pub(crate) mod update;
pub(crate) mod words;

use std::collections::BTreeMap;
use std::ops::RangeInclusive;

use eframe::egui::{self, Align, Id, Layout, Rect, Sense, Ui, Vec2, vec2};
use polywright_core::agent_page::AgentPageCommand;
use polywright_core::capability::CapabilityStatus;
use polywright_core::saved_agents::Origin;
use polywright_core::specialist::AgentSummary;
use polywright_core::{CapabilityRequestId, Command};

use super::messages::icon_tile;
use super::task_card::specialist_icon;
use super::{Out, Page, UiState};
use crate::icons::{self, Icon};
use crate::model::Model;
use crate::model::agents::Agents;
use crate::theme::{Text, Tone, colors, space};
use crate::widgets::{
    Button, CardOpts, Confirm, Size, card, confirm_popover, empty_state, link, section_label,
    skeleton, spinner, tag,
};

/// What "Make a new agent" puts in the composer.
pub(crate) const NEW_AGENT_PROMPT: &str = "Make a specialist that ";

/// What the page says about itself.
pub(crate) const INTRO: &str = "The specialists the Project Agent hands work to. Built-in ones \
    come with PolyWright, installed ones are in Leviath for every project, and the others were \
    made for this project.";

/// What the project section says before any specialist is made for it.
pub(crate) const NONE_MADE: &str = "Ask the Project Agent for a specialist that knows your \
    product, such as one that checks 3D models or reviews copy.";

/// What the page says when the list could not be read.
pub(crate) const NOT_LOADED: &str = "The agents couldn’t be listed.";

/// What an installed agent's card says of its models, which PolyWright
/// never changes.
pub(crate) const INSTALLED_MODELS: &str = "Its models are set where it was installed. Open it to \
    see each stage’s.";

/// What removing a project specialist does, as its confirmation says.
pub(crate) const REMOVE_NOTE: &str =
    "It’s deleted from this project. You can ask the Project Agent to make it again.";

/// What the agents' cards and pages keep between frames: keys being
/// entered, by request, each sent as a `Secret` and cleared at once; and
/// the stage each agent's page shows.
#[derive(Debug, Default)]
pub(crate) struct AgentsUi {
    /// API keys being entered to connect a service.
    pub(crate) keys: BTreeMap<CapabilityRequestId, String>,
    /// Brave Search keys being entered for web research.
    pub(crate) brave_keys: BTreeMap<CapabilityRequestId, String>,
    /// The stage each agent's page shows, by agent, once the user picked
    /// one.
    pub(crate) stages: BTreeMap<String, String>,
    /// The definition being written on each agent's page that shows it,
    /// as text, by agent.
    pub(crate) definitions: BTreeMap<String, String>,
    /// The name each project agent is to be saved into Leviath as, as
    /// typed on its page.
    pub(crate) save_names: BTreeMap<String, String>,
}

/// How the conversation's list lays items out: whether one came before and
/// whether it was a reply from the agent.
pub(crate) struct Flow<'a> {
    /// Whether nothing has been drawn yet.
    pub(crate) first: &'a mut bool,
    /// Whether the last thing drawn was the agent writing.
    pub(crate) after_agent: &'a mut bool,
}

/// Draw the proposal and model request cards that arrived after a number
/// of messages in `at`, oldest first, in the conversation's rhythm.
pub(crate) fn cards(
    ui: &mut Ui,
    model: &Model,
    ui_state: &mut UiState,
    out: &mut Out<'_>,
    at: RangeInclusive<usize>,
    flow: &mut Flow<'_>,
) {
    let agents = &model.agents;
    let mut gap = |ui: &mut Ui| {
        if !*flow.first {
            ui.add_space(space::S20);
        }
        *flow.first = false;
        *flow.after_agent = false;
    };
    for proposal in agents.proposals.iter().filter(|p| at.contains(&p.after)) {
        gap(ui);
        proposal::show(ui, proposal, ui_state, out);
    }
    for request in agents.requests.iter().filter(|r| at.contains(&r.after)) {
        gap(ui);
        capability::show(ui, request, model, ui_state, out);
    }
}

/// Whether the conversation has any card to show.
pub(crate) fn any_cards(agents: &Agents) -> bool {
    !agents.proposals.is_empty() || !agents.requests.is_empty()
}

/// One fact in a card: a quiet label in a column, and its value beside it.
pub(crate) fn fact(ui: &mut Ui, label: &str, value: &str) {
    let p = colors(ui);
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = space::S12;
        let (rect, _) = ui.allocate_exact_size(vec2(FACT_LABEL, 20.0), Sense::hover());
        ui.painter().text(
            rect.left_center(),
            egui::Align2::LEFT_CENTER,
            label,
            Text::Caption.font(),
            p.text_tertiary,
        );
        ui.add(egui::Label::new(Text::Callout.color(value, p.text)).wrap());
    });
}

/// How wide a fact's label column is.
pub(crate) const FACT_LABEL: f32 = 72.0;

/// A settled card, folded to one quiet line: `icon` in `tone`, then `text`,
/// then an optional link `action`. Returns whether the link was clicked.
pub(crate) fn folded(
    ui: &mut Ui,
    icon: Icon,
    tone: Tone,
    text: &str,
    action: Option<&str>,
) -> bool {
    let p = colors(ui);
    let mut clicked = false;
    egui::Frame::NONE
        .stroke(egui::Stroke::new(1.0, p.hairline))
        .corner_radius(crate::theme::radius::CARD)
        .inner_margin(egui::Margin::symmetric(space::S12 as i8, 10))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = space::S8;
                let (rect, _) = ui.allocate_exact_size(Vec2::new(16.0, 18.0), Sense::hover());
                let mark = Rect::from_center_size(rect.center(), Vec2::splat(14.0));
                let color = match tone {
                    Tone::Neutral => p.text_tertiary,
                    other => p.tone_dot(other),
                };
                icons::paint(ui.painter(), mark, icon, color);
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing.x = space::S8;
                    ui.add(egui::Label::new(Text::Callout.color(text, p.text_secondary)).wrap());
                    if let Some(action) = action {
                        clicked = link(ui, action).clicked();
                    }
                });
            });
        });
    clicked
}

/// Draw the Agents page.
pub(crate) fn show(ui: &mut Ui, agents: &Agents, ui_state: &mut UiState, out: &mut Out<'_>) {
    let Some(list) = &agents.list else {
        if agents.loading {
            for _ in 0..3 {
                skeleton(ui, vec2(ui.available_width(), 96.0));
                ui.add_space(space::S12);
            }
        } else {
            not_loaded(ui, agents, out);
        }
        return;
    };
    egui::ScrollArea::vertical()
        .id_salt("polywright-agents")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            if let Some(refused) = &agents.refusal {
                super::messages::refusal(ui, refused);
                ui.add_space(space::S16);
            }
            let from = |origin: Origin| -> Vec<&AgentSummary> {
                list.iter()
                    .filter(|agent| agent.origin() == origin)
                    .collect()
            };
            made_here(ui, &from(Origin::Project), agents, ui_state, out);
            for origin in [Origin::Installed, Origin::BuiltIn] {
                let listed = from(origin);
                if listed.is_empty() {
                    continue;
                }
                ui.add_space(space::S32);
                section_label(ui, origin.words());
                ui.add_space(space::S8);
                for agent in listed {
                    agent_card(ui, agent, agents, ui_state, out);
                    ui.add_space(space::S12);
                }
            }
            ui.add_space(space::S24);
        });
}

/// The page when the list could not be read: why, and a way to try again.
fn not_loaded(ui: &mut Ui, agents: &Agents, out: &mut Out<'_>) {
    ui.add_space(space::S32);
    let body = agents.refusal.as_deref().unwrap_or(NOT_LOADED);
    let retry = Button::secondary("Try again").size(Size::Small);
    let title = "Couldn’t load agents";
    if empty_state(ui, Icon::Warning, title, body, Some(retry)).is_some_and(|r| r.clicked()) {
        out.outbox.push(Command::LoadAgents);
    }
}

/// The project's own specialists, under their label with "Make a new
/// agent"; or, before there are any, an invitation to make one.
fn made_here(
    ui: &mut Ui,
    made: &[&AgentSummary],
    agents: &Agents,
    ui_state: &mut UiState,
    out: &mut Out<'_>,
) {
    let mut make = false;
    ui.horizontal(|ui| {
        section_label(ui, "Made for this project");
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if !made.is_empty() {
                make = Button::secondary("Make a new agent")
                    .icon(Icon::Plus)
                    .size(Size::Small)
                    .show(ui)
                    .clicked();
            }
        });
    });
    ui.add_space(space::S8);
    // Every agent PolyWright can bring to the new kind by itself, on one
    // click.
    if let Some(ids) = update::all(ui, made, !agents.updating.is_empty()) {
        out.outbox.push(Command::UpdateAgents(ids));
    }
    if made.is_empty() {
        card(ui, CardOpts::default(), |ui| {
            let action = Button::primary("Make a new agent").icon(Icon::Plus);
            let title = "No agents made for this project yet";
            let made = empty_state(ui, Icon::Sparkle, title, NONE_MADE, Some(action));
            make = made.is_some_and(|response| response.clicked());
        });
    }
    for agent in made {
        agent_card(ui, agent, agents, ui_state, out);
        ui.add_space(space::S12);
    }
    if make {
        ui_state.ask_agent(Some(NEW_AGENT_PROMPT));
    }
}

/// Whether an agent's model is ready, in words, with its tone. For a
/// project agent the worst stage speaks, by name and with only its own
/// needs: "Generate stage: no model you have can make audio".
pub(crate) fn status_words(agent: &AgentSummary) -> (String, Tone) {
    // One saved in the old format never runs: it says so, whatever else.
    if update::is_old(agent) {
        return (update::CANT_RUN.to_owned(), Tone::Warning);
    }
    let blocked = agent.blocked();
    let needs = blocked.map_or(agent.needs.as_slice(), |stage| stage.needs.as_slice());
    let said = match &agent.status {
        None | Some(CapabilityStatus::Available { .. }) => {
            return ("Ready".to_string(), Tone::Success);
        }
        Some(CapabilityStatus::NeedsProvider { offer }) => {
            format!("needs {} connected", offer.provider.name)
        }
        Some(CapabilityStatus::Unknown) => {
            format!("no model you have can {}", words::can_phrase(needs))
        }
    };
    let text = match blocked {
        Some(stage) => format!("{}: {said}", words::stage_name(&stage.stage)),
        None => words::sentence(&said),
    };
    (text, Tone::Warning)
}

/// What an agent's stages read as text standing in, because no model they
/// run on takes it: "Plan stage reads audio as text". `None` when nothing
/// does.
pub(crate) fn stand_in_note(agent: &AgentSummary) -> Option<String> {
    let notes: Vec<String> = agent
        .stages
        .iter()
        .filter(|stage| !stage.stand_in_reads.is_empty())
        .map(|stage| {
            let names: Vec<String> = stage
                .stand_in_reads
                .iter()
                .map(|mime| words::content_name(mime))
                .collect();
            format!(
                "{} reads {} as text",
                words::stage_name(&stage.stage),
                names.join(" and ")
            )
        })
        .collect();
    (!notes.is_empty()).then(|| notes.join(" · "))
}

/// The model an agent routes to, in words; for one whose models are
/// picked for each task, how they are picked.
pub(crate) fn model_words(agent: &AgentSummary) -> String {
    if let Some(note) = &agent.models_note {
        return note.clone();
    }
    let route = match &agent.status {
        Some(CapabilityStatus::Available { route }) => Some(route),
        _ => agent.route.as_ref(),
    };
    route.map_or_else(|| "Your default model".to_string(), words::route_text)
}

/// What screen readers call an agent's card, which opens its page.
pub(crate) fn open_name(name: &str) -> String {
    format!("Open {name}")
}

/// Show the page of the agent `id`, reading it fresh.
pub(crate) fn open(id: &str, ui_state: &mut UiState, out: &mut Out<'_>) {
    ui_state.page = Page::Agent(id.to_string());
    out.outbox
        .push(Command::AgentPage(AgentPageCommand::Load(id.to_string())));
}

/// One agent's card, which opens its page: its icon, name and what it
/// does, its tags, what it works with, its model and whether that is
/// ready; and Remove for one made for this project.
fn agent_card(
    ui: &mut Ui,
    agent: &AgentSummary,
    agents: &Agents,
    ui_state: &mut UiState,
    out: &mut Out<'_>,
) {
    let name = open_name(&agent.name);
    let opts = CardOpts {
        interactive: true,
        name: &name,
        ..CardOpts::default()
    };
    let opened = card(ui, opts, |ui| {
        let p = colors(ui);
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = space::S12;
            icon_tile(ui, specialist_icon(&agent.name), 32.0, Tone::Neutral);
            ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                let (rect, _) = ui.allocate_exact_size(vec2(16.0, 22.0), Sense::hover());
                let mark = Rect::from_center_size(rect.center(), Vec2::splat(14.0));
                icons::paint(ui.painter(), mark, Icon::ChevronRight, p.text_tertiary);
                if agent.origin() == Origin::Project {
                    remove(ui, agent, agents, out);
                }
                ui.with_layout(Layout::top_down(Align::Min), |ui| {
                    ui.spacing_mut().item_spacing.y = space::S2;
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = space::S8;
                        ui.label(Text::BodyStrong.color(&agent.name, p.text));
                        let (kind, tone) = if agent.read_only {
                            ("read-only", Tone::Neutral)
                        } else {
                            ("changes files", Tone::Info)
                        };
                        tag(ui, kind, tone);
                    });
                    if !agent.description.is_empty() {
                        let about = Text::Callout.color(&agent.description, p.text_secondary);
                        ui.add(egui::Label::new(about).wrap());
                    }
                });
            });
        });
        ui.add_space(space::S12);
        ui.horizontal_top(|ui| {
            ui.add_space(32.0 + space::S12);
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = space::S4;
                if !agent.needs.is_empty() {
                    let needs: Vec<String> = agent.needs.iter().map(words::need_phrase).collect();
                    fact(ui, "Works with", &needs.join(" · "));
                }
                match agent.origin() {
                    Origin::Installed => quiet_fact(ui, INSTALLED_MODELS),
                    _ => {
                        fact(ui, "Model", &model_words(agent));
                        status_fact(ui, agent);
                    }
                }
                if let Some(note) = stand_in_note(agent) {
                    quiet_fact(ui, &note);
                }
            });
        });
    });
    if opened.clicked() {
        open(&agent.id, ui_state, out);
    }
}

/// The fact that says whether an agent's model is ready, with a dot in its
/// tone.
pub(crate) fn status_fact(ui: &mut Ui, agent: &AgentSummary) {
    let p = colors(ui);
    let (text, tone) = status_words(agent);
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = space::S12;
        let (rect, _) = ui.allocate_exact_size(vec2(FACT_LABEL, 20.0), Sense::hover());
        ui.painter().text(
            rect.left_center(),
            egui::Align2::LEFT_CENTER,
            "Status",
            Text::Caption.font(),
            p.text_tertiary,
        );
        ui.spacing_mut().item_spacing.x = space::S8;
        let (dot, _) = ui.allocate_exact_size(vec2(8.0, 20.0), Sense::hover());
        ui.painter()
            .circle_filled(dot.center(), 3.5, p.tone_dot(tone));
        let words = p.tone(tone);
        ui.add(egui::Label::new(Text::Callout.color(text, words)).wrap());
    });
}

/// A soft note under an agent's facts, in the value column: something to
/// know, not to fix.
pub(crate) fn quiet_fact(ui: &mut Ui, note: &str) {
    let p = colors(ui);
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = space::S12;
        ui.allocate_exact_size(vec2(FACT_LABEL, 16.0), Sense::hover());
        ui.add(egui::Label::new(Text::Caption.color(note, p.text_tertiary)).wrap());
    });
}

/// Remove, for a project specialist: a confirmation first, then "Removing…"
/// until the list no longer has it.
fn remove(ui: &mut Ui, agent: &AgentSummary, agents: &Agents, out: &mut Out<'_>) {
    if agents.removing.contains(&agent.id) {
        let p = colors(ui);
        ui.label(Text::Caption.color("Removing…", p.text_tertiary));
        spinner(ui, 12.0);
        return;
    }
    let key = Id::unique(("polywright-remove-agent", &agent.id));
    let button = Button::ghost("Remove")
        .size(Size::Small)
        .name(format!("Remove {}", agent.name))
        .show(ui);
    let mut open = ui.data(|data| data.get_temp::<bool>(key)).unwrap_or(false);
    if button.clicked() {
        open = true;
    }
    let title = format!("Remove {}?", agent.name);
    let confirm = Confirm {
        title: &title,
        body: REMOVE_NOTE,
        confirm: "Remove",
        destructive: true,
    };
    if confirm_popover(&button, &mut open, confirm) == Some(true) {
        out.outbox.push(Command::RemoveSpecialist(agent.id.clone()));
    }
    ui.data_mut(|data| data.insert_temp(key, open));
}
