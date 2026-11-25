//! One agent's page: what it is and how it works, so it is never a black
//! box; and, for an agent made for the project, a way to change it.
//!
//! ```text
//! Agents / Campaign Video Maker
//! [icon] Campaign Video Maker      [read-only]                  [Edit]
//!        Generates one short vertical video…
//! ┌ Focus · Status · Reads · Makes · Can · Models (and why) ─────────┐
//! HOW IT WORKS
//! ┌ [Brief] ──once the brief is written──▶ [Generate] ───────────────┐
//! ┌ the selected stage: models, effort, tools, turns, instructions ─┐
//! RECENT RUNS
//! ┌ each of its last runs: title, how it ended, cost, when ─────────┐
//! VERSIONS                                         [Undo last change]
//! ┌ each kept version: who, what changed, when; Go back ────────────┐
//! ```
//!
//! The Agents page opens it from an agent's card. It asks the worker for
//! the agent when it has none, and draws the stages as a flowchart
//! ([`super::flow`]); clicking a stage shows it below.
//!
//! **Edit** turns the overview and the stage into fields over a draft of
//! the agent ([`crate::model::agent_pages`]), and pins a bar to the bottom
//! that saves it or throws it away ([`form`]). Saving sends the whole
//! agent; the worker checks it as the agent creator's designs are checked
//! before anything is written, and what it finds shows in the bar, in
//! plain words, with the draft kept to fix. While editing, **Definition**
//! shows the whole agent as JSON for power users ([`definition`]), read
//! back into the same draft.
//!
//! The "…" menu ([`actions`]) resets the agent to the version PolyWright
//! designed, after a confirmation, or asks the agent creator, through the
//! Project Agent, to design it again.

pub(crate) mod actions;
pub(crate) mod definition;
pub(crate) mod form;
pub(crate) mod leviath;
mod stage;
pub(crate) mod stage_edit;
pub(crate) mod versions;

use std::time::SystemTime;

use eframe::egui::{self, Align, Id, Layout, Margin, Ui, vec2};
use polywright_core::Command;
use polywright_core::agent_page::{AgentPage, AgentPageCommand};
use polywright_core::agents::Spend;
use polywright_core::specialist::ProjectSpecialist;
use polywright_core::task::TaskRecord;

use super::{fact, flow, quiet_fact, status_fact, words};
use crate::icons::Icon;
use crate::model::Model;
use crate::model::agent_pages::{PageState, edit, raw};
use crate::model::tasks::Tasks;
use crate::theme::{Text, Tone, colors, space};
use crate::views::history::when;
use crate::views::messages::{icon_tile, refusal};
use crate::views::task_card::{specialist_icon, status_word};
use crate::views::{Out, Page, UiState};
use crate::widgets::{
    Button, CardOpts, Size, breadcrumb, card, empty_state, section_label, segmented, skeleton, tag,
};

/// What a built-in agent's page says about changing it.
pub(crate) const BUILT_IN_NOTE: &str =
    "It comes with PolyWright, so you can see how it works here but not change it.";

/// What the page of an installed agent says once it was removed.
pub(crate) const REMOVED: &str = "No project lists it any more. Runs that used it keep their \
    history.";

/// What the graph's caption says.
pub(crate) const PICK_A_STAGE: &str = "Click a stage to see what it does.";

/// What Recent runs says before the agent has run.
pub(crate) const NO_RUNS: &str = "It hasn’t run in this project yet.";

/// How many of its runs the page lists.
pub(crate) const RUNS_SHOWN: usize = 5;

/// What screen readers call an agent's Edit.
pub(crate) fn edit_name(name: &str) -> String {
    format!("Edit {name}")
}

/// What the switch between the fields and the definition is called.
pub(crate) const HOW: &str = "How to change it";

/// What the user asked of the page this frame, done once it is drawn.
#[derive(Debug, Default)]
struct Asked {
    /// Start changing the agent.
    edit: bool,
    /// What the save bar asked.
    bar: Option<form::Bar>,
    /// The version to go back to.
    back: Option<u64>,
    /// What the "…" menu asked.
    action: Option<actions::Action>,
    /// Show the definition (`true`) or the fields.
    definition: Option<bool>,
    /// What its place in Leviath asked.
    leviath: Option<leviath::Asked>,
    /// What its note about the new kind of agent asked.
    update: Option<super::update::Asked>,
}

/// Draw the page of the agent `id`.
pub(crate) fn show(
    ui: &mut Ui,
    id: &str,
    model: &mut Model,
    ui_state: &mut UiState,
    out: &mut Out<'_>,
    wall: SystemTime,
) {
    let state = model.agent_pages.get(id).cloned();
    if state.is_none() {
        // Opened from a remembered page or a link: read it now.
        out.outbox
            .push(Command::AgentPage(AgentPageCommand::Load(id.to_string())));
    }
    let name = state
        .as_ref()
        .and_then(|state| state.page.as_ref())
        .map(|page| page.specialist.name.clone())
        .or_else(|| listed_name(model, id))
        .unwrap_or_else(|| id.to_string());
    if breadcrumb(ui, &["Agents", &name]) == Some(0) {
        out.outbox.push(Command::LoadAgents);
        ui_state.page = Page::Agents;
    }
    ui.add_space(space::S16);
    let state = state.unwrap_or_default();
    let Some(page) = &state.page else {
        return missing(ui, &state, ui_state, out);
    };
    let mut asked = Asked::default();
    let updating = model.agents.updating.contains(id);
    let mut draft = state.draft.clone();
    let definitions = &mut ui_state.agents.definitions;
    if draft.is_none() {
        definitions.remove(id);
    }
    let mut text = definitions.get(id).cloned();
    let blocked = text
        .as_deref()
        .is_some_and(|text| raw::parse_definition(text, id).is_err());
    if draft.is_some() {
        let bar = egui::Frame::NONE.inner_margin(Margin {
            top: space::S12 as i8,
            bottom: space::S16 as i8,
            ..Margin::ZERO
        });
        egui::Panel::bottom(Id::unique(("polywright-agent-save", id)))
            .frame(bar)
            .show_separator_line(false)
            .show(ui, |ui| asked.bar = form::bar(ui, &state, blocked));
    }
    egui::ScrollArea::vertical()
        .id_salt(("polywright-agent-page", id))
        .auto_shrink([false, false])
        .show(ui, |ui| {
            if draft.is_none() {
                for problem in &state.problems {
                    refusal(ui, problem);
                    ui.add_space(space::S8);
                }
            }
            let editable = draft.is_none() && !state.saving;
            (asked.edit, asked.action) = hero(ui, page, draft.is_none(), editable);
            ui.add_space(space::S16);
            if draft.is_none() {
                asked.update = super::update::note(ui, &page.summary, updating);
            }
            if draft.is_some() {
                let mut at = usize::from(text.is_some());
                if segmented(ui, &mut at, &["Fields", "Definition"], HOW).changed() {
                    asked.definition = Some(at == 1);
                }
                ui.add_space(space::S12);
            }
            match (&mut draft, &mut text) {
                (Some(draft), Some(text)) => {
                    definition::show(ui, text, draft);
                }
                (Some(draft), None) => {
                    form::overview(ui, draft);
                    ui.add_space(space::S32);
                    how_it_works(ui, page, Some(draft), ui_state);
                }
                (None, _) => {
                    overview(ui, page);
                    ui.add_space(space::S32);
                    how_it_works(ui, page, None, ui_state);
                }
            }
            if draft.is_none() && (page.can_save || page.installed.is_some()) {
                ui.add_space(space::S32);
                let names = &mut ui_state.agents.save_names;
                asked.leviath = leviath::show(ui, id, page, &state, names);
            }
            ui.add_space(space::S32);
            runs(ui, &model.tasks, id, wall);
            if !page.built_in && page.installed.is_none() {
                ui.add_space(space::S32);
                let enabled = !state.saving && draft.is_none();
                asked.back = versions::show(ui, &page.versions, enabled, wall);
            }
            ui.add_space(space::S24);
        });
    if let Some(text) = text {
        ui_state.agents.definitions.insert(id.to_string(), text);
    }
    act(id, model, page, draft, asked, ui_state, out);
}

/// Do what the user asked of the page: keep the draft as they changed it,
/// start or end it, switch between its fields and its definition, save
/// it, go back to a version, or reset or redesign the agent.
fn act(
    id: &str,
    model: &mut Model,
    page: &AgentPage,
    draft: Option<ProjectSpecialist>,
    asked: Asked,
    ui_state: &mut UiState,
    out: &mut Out<'_>,
) {
    let definitions = &mut ui_state.agents.definitions;
    match (asked.definition, &draft) {
        (Some(true), Some(draft)) => {
            definitions.insert(id.to_string(), raw::definition_text(draft));
        }
        (Some(false), _) | (_, None) => {
            definitions.remove(id);
        }
        _ => {}
    }
    let pages = &mut model.agent_pages;
    if let (Some(changed), Some(slot)) = (&draft, pages.draft_mut(id)) {
        *slot = changed.clone();
    }
    if asked.edit {
        pages.edit(id);
    }
    match (asked.bar, draft) {
        (Some(form::Bar::Discard), _) => {
            pages.discard(id);
            definitions.remove(id);
        }
        (Some(form::Bar::Save), Some(draft)) => {
            let summary = edit::summary(&page.specialist, &draft);
            let save = AgentPageCommand::Save {
                agent: Box::new(draft),
                summary,
            };
            out.outbox.push(Command::AgentPage(save));
        }
        _ => {}
    }
    match asked.leviath {
        Some(leviath::Asked::Send(command)) => out.outbox.push(Command::AgentPage(command)),
        Some(leviath::Asked::Keep) => pages.keep_taken(id),
        None => {}
    }
    match asked.update {
        Some(super::update::Asked::Update) => {
            out.outbox.push(Command::UpdateAgents(vec![id.to_string()]));
        }
        Some(super::update::Asked::Undo) => {
            out.outbox.push(Command::UndoAgentUpdate(id.to_string()));
        }
        Some(super::update::Asked::Recreate(ask)) => ui_state.ask_agent(Some(&ask)),
        None => {}
    }
    if asked.action == Some(actions::Action::Redesign) {
        let name = &page.specialist.name;
        ui_state.ask_agent(Some(&format!("Redesign the {name} agent ({id}) so that ")));
    }
    let back = match asked.action {
        Some(actions::Action::Reset(seq)) => Some(seq),
        _ => asked.back,
    };
    if let Some(seq) = back {
        let restore = AgentPageCommand::Restore {
            agent: id.to_string(),
            seq,
        };
        out.outbox.push(Command::AgentPage(restore));
    }
}

/// The name the Agents page lists `id` under, if it does.
fn listed_name(model: &Model, id: &str) -> Option<String> {
    let mut listed = model.agents.list.iter().flatten();
    listed
        .find(|agent| agent.id == id)
        .map(|agent| agent.name.clone())
}

/// The page before the agent has arrived: placeholders while it is on its
/// way, else why it couldn't be read and a way back.
fn missing(ui: &mut Ui, state: &PageState, ui_state: &mut UiState, out: &mut Out<'_>) {
    if state.removed {
        ui.add_space(space::S32);
        let back = Button::secondary("Back to Agents").size(Size::Small);
        let title = "Removed from Leviath";
        if empty_state(ui, Icon::Check, title, REMOVED, Some(back)).is_some_and(|r| r.clicked()) {
            out.outbox.push(Command::LoadAgents);
            ui_state.page = Page::Agents;
        }
        return;
    }
    if state.problems.is_empty() {
        skeleton(ui, vec2(ui.available_width().min(420.0), 28.0));
        ui.add_space(space::S12);
        for _ in 0..3 {
            skeleton(ui, vec2(ui.available_width(), 96.0));
            ui.add_space(space::S12);
        }
        return;
    }
    ui.add_space(space::S32);
    let body = state.problems.join(" ");
    let back = Button::secondary("Back to Agents").size(Size::Small);
    let title = "Couldn’t open this agent";
    if empty_state(ui, Icon::Warning, title, &body, Some(back)).is_some_and(|r| r.clicked()) {
        out.outbox.push(Command::LoadAgents);
        ui_state.page = Page::Agents;
    }
}

/// The agent's icon, name, tags and what it does; for a project agent
/// not being changed (`editable`), Edit and the "…" menu, enabled unless
/// a change is on its way (`enabled`). Returns whether Edit was clicked,
/// and what the menu asked.
fn hero(
    ui: &mut Ui,
    page: &AgentPage,
    editable: bool,
    enabled: bool,
) -> (bool, Option<actions::Action>) {
    let p = colors(ui);
    let agent = &page.specialist;
    let mut edit = false;
    let mut action = None;
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = space::S12;
        icon_tile(ui, specialist_icon(&agent.name), 40.0, Tone::Accent);
        ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
            if editable && !page.built_in && page.installed.is_none() {
                action = actions::menu(ui, page, enabled);
                let button = Button::secondary("Edit")
                    .size(Size::Small)
                    .enabled(enabled)
                    .name(edit_name(&agent.name));
                edit = button.show(ui).clicked();
            }
            ui.with_layout(Layout::top_down(Align::Min), |ui| {
                ui.spacing_mut().item_spacing.y = space::S4;
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = space::S8;
                    ui.label(Text::Title.color(&agent.name, p.text));
                    let (kind, tone) = match agent.read_only {
                        true => ("read-only", Tone::Neutral),
                        false => ("changes files", Tone::Info),
                    };
                    tag(ui, kind, tone);
                    if page.built_in {
                        tag(ui, "built in", Tone::Secondary);
                    }
                    if page.installed.is_some() {
                        tag(ui, "installed", Tone::Secondary);
                    }
                });
                if !agent.description.is_empty() {
                    let about = Text::Body.color(&agent.description, p.text_secondary);
                    ui.add(egui::Label::new(about).wrap());
                }
            });
        });
    });
    (edit, action)
}

/// What the agent works on and with, where it stands, and the models it
/// runs on and why.
fn overview(ui: &mut Ui, page: &AgentPage) {
    let agent = &page.specialist;
    card(ui, CardOpts::default(), |ui| {
        ui.spacing_mut().item_spacing.y = space::S4;
        if let Some(focus) = &agent.focus {
            fact(ui, "Focus", &words::sentence(focus));
        }
        status_fact(ui, &page.summary);
        if !agent.consumes.is_empty() {
            fact(ui, "Reads", &words::kinds_phrase(&agent.consumes));
        }
        if !agent.produces.is_empty() {
            fact(ui, "Makes", &words::kinds_phrase(&agent.produces));
        }
        if !page.summary.needs.is_empty() {
            let needs: Vec<String> = page.summary.needs.iter().map(words::need_phrase).collect();
            fact(ui, "Works with", &needs.join(" · "));
        }
        fact(ui, "Can", &words::abilities(&agent.graph));
        fact(ui, "Models", &words::stage_lines(&agent.graph).join("\n"));
        if !agent.model_reason.is_empty() {
            quiet_fact(ui, &agent.model_reason);
        }
        if page.built_in {
            ui.add_space(space::S4);
            quiet_fact(ui, BUILT_IN_NOTE);
        }
    });
}

/// The stages as a flow, and the one the user picked (the first, until
/// they pick one): as it is, or as fields over `draft` while the user
/// changes the agent, the flow following the draft.
fn how_it_works(
    ui: &mut Ui,
    page: &AgentPage,
    draft: Option<&mut ProjectSpecialist>,
    ui_state: &mut UiState,
) {
    let p = colors(ui);
    let agent = &page.specialist;
    let graph = draft.as_ref().map_or(&agent.graph, |draft| &draft.graph);
    let stages = flow::stages(graph);
    let steps = flow::steps(graph);
    section_label(ui, "How it works");
    ui.add_space(space::S8);
    let key = Id::unique(("polywright-agent-flow", &agent.id));
    let diagram = flow::diagram(graph);
    let clicked = crate::views::graph::show_chart(ui, key, &diagram);
    ui.add_space(space::S4);
    ui.label(Text::Caption.color(PICK_A_STAGE, p.text_tertiary));
    let picked = &mut ui_state.agents.stages;
    if let Some(stage) = clicked {
        picked.insert(agent.id.clone(), stage);
    }
    let shown = picked
        .get(&agent.id)
        .and_then(|name| stages.iter().find(|stage| stage.name == *name))
        .or_else(|| stages.iter().find(|stage| stage.entry))
        .or(stages.first());
    let Some(shown) = shown else {
        return;
    };
    ui.add_space(space::S12);
    match draft {
        Some(draft) => {
            let choices = page
                .stages
                .iter()
                .find(|choices| choices.stage == shown.name);
            stage_edit::show(ui, shown, choices, &mut draft.graph);
        }
        None => stage::show(ui, shown, &steps),
    }
}

/// The agent's last runs, newest first: what each was, how it ended, what
/// it cost and when.
fn runs(ui: &mut Ui, tasks: &Tasks, id: &str, wall: SystemTime) {
    let p = colors(ui);
    let mut mine: Vec<&TaskRecord> = tasks
        .records
        .iter()
        .filter(|record| record.specialist == id)
        .collect();
    mine.sort_by_key(|record| std::cmp::Reverse(record.created_at));
    let spent = mine.iter().fold(Spend::default(), |sum, record| {
        sum.and(tasks.spend_of(record))
    });
    ui.horizontal(|ui| {
        section_label(ui, "Recent runs");
        if let Some(total) = crate::views::history::spent_line(&spent) {
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.label(Text::Caption.color(total, p.text_tertiary));
            });
        }
    });
    ui.add_space(space::S8);
    card(ui, CardOpts::default(), |ui| {
        if mine.is_empty() {
            ui.label(Text::Callout.color(NO_RUNS, p.text_secondary));
            return;
        }
        for (at, record) in mine.iter().take(RUNS_SHOWN).enumerate() {
            if at > 0 {
                ui.add_space(space::S8);
            }
            run_row(ui, record, &tasks.spend_of(record), wall);
        }
    });
}

/// One run: its title, then how it ended, what it cost and when.
fn run_row(ui: &mut Ui, record: &TaskRecord, spend: &Spend, wall: SystemTime) {
    let p = colors(ui);
    let (word, tone) = status_word(&record.status);
    let mut said = vec![word.to_string()];
    if let Some(words) = polywright_core::spend::spend_words(spend) {
        said.push(words);
    }
    said.push(when(record.created_at, wall));
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = space::S8;
        let (dot, _) = ui.allocate_exact_size(vec2(8.0, 18.0), egui::Sense::hover());
        ui.painter()
            .circle_filled(dot.center(), 3.5, p.tone_dot(tone));
        ui.label(Text::BodyStrong.color(&record.title, p.text));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.label(Text::Caption.color(said.join(" · "), p.text_tertiary));
        });
    });
}
