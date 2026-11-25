//! Project start: the first nav item and where a project window opens.
//!
//! ```text
//! [desktop app]                                   ┌ PROJECT STATUS ───────┐
//! Northstar                                       │ Model connection  ... │
//! A local-first planning app for small teams.     │ Task runner       ... │
//! Tauri, TypeScript · ~/Projects/northstar        └───────────────────────┘
//! [✦ Ask Project Agent] [Open Roadmap]
//! ──────────────────────────────────────────────────────────────────────────
//! Project panels                       (a grid of cards, then a dashed one)
//! Recent work                          (tasks | decisions, each "View all")
//! › Files
//! ```
//!
//! The project's name and what it is, the way to ask the Project Agent,
//! whether everything the project needs is ready, its panels, what was done
//! lately, and its top level of files. Each part has its loading and empty
//! state.

use std::cmp::Reverse;
use std::time::SystemTime;

use eframe::egui::{self, Align, Layout, Ui, vec2};
use polywright_core::task::TaskRecord;
use polywright_core::{Command, Entry, EntryKind, Project, ProjectSummary};

use super::common::{self, status_tone};
use super::decisions::{relative, when};
use super::landing::Standing;
use super::setup_checklist::{self, Variant};
use super::{Out, Page, UiState};
use crate::format::truncate_middle;
use crate::icons::{self, Icon};
use crate::model::workspace::GeneratedView;
use crate::model::{Model, SummaryState};
use crate::theme::{Text, Tone, colors, space};
use crate::widgets::indicator::initials;
use crate::widgets::{
    Button, CardOpts, Size, add_tile, card, disclosure, divider, empty_state, link, monogram,
    section_label, skeleton, status_dot, tag,
};

/// What the hero says for a project with no description.
pub(crate) const NO_DESCRIPTION: &str =
    "No description yet — ask the Project Agent to describe this project.";

/// What the panels section says before there are panels.
pub(crate) const NO_PANELS: &str = "The Project Agent builds panels for what you’re making — \
    try asking for one.";

/// What "Suggest panels" asks the Project Agent.
pub(crate) const SUGGEST_PANELS: &str = "Suggest panels for this project.";

/// What the recent tasks say before there are any.
pub(crate) const NO_TASKS: &str = "When the Project Agent hands work to a specialist, it shows \
    here.";

/// What the recent decisions say before there are any.
pub(crate) const NO_DECISIONS: &str = "Choices you make and assumptions the Project Agent \
    records show here.";

/// The width at which the status card sits beside the hero, and recent
/// tasks beside recent decisions.
const SIDE_BY_SIDE: f32 = 720.0;

/// The status card's width beside the hero.
const STATUS_WIDTH: f32 = 340.0;

/// The narrowest a panel card gets before the grid drops a column.
const CARD_MIN: f32 = 240.0;

/// How tall every panel card is, so a row of them lines up.
const CARD_HEIGHT: f32 = 150.0;

/// How many recent tasks and decisions are listed.
const RECENT_TASKS: usize = 5;
const RECENT_DECISIONS: usize = 3;

/// Draw Project start.
pub(crate) fn show(
    ui: &mut Ui,
    project: &Project,
    model: &Model,
    ui_state: &mut UiState,
    out: &mut Out<'_>,
    wall: SystemTime,
) {
    egui::ScrollArea::vertical()
        .id_salt("polywright-project-start")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            let width = ui.available_width();
            if width >= SIDE_BY_SIDE {
                ui.horizontal_top(|ui| {
                    let hero_width = width - STATUS_WIDTH - space::S32;
                    ui.allocate_ui(vec2(hero_width, 0.0), |ui| {
                        hero(ui, project, model, ui_state);
                    });
                    ui.add_space(space::S32 - ui.spacing().item_spacing.x);
                    ui.allocate_ui(vec2(STATUS_WIDTH, 0.0), |ui| {
                        status(ui, model, ui_state, out);
                    });
                });
            } else {
                hero(ui, project, model, ui_state);
                ui.add_space(space::S24);
                status(ui, model, ui_state, out);
            }
            ui.add_space(space::S32);
            divider(ui);
            ui.add_space(space::S32);
            panels(ui, project, model, ui_state, out);
            ui.add_space(space::S40);
            recent(ui, model, ui_state, out, wall);
            ui.add_space(space::S32);
            files(ui, &model.summary, out);
            ui.add_space(space::S32);
        });
}

/// The mono line under the description: the tools the project's workflow
/// uses, then where the project lives.
pub(crate) fn meta_line(project: &Project, tools: &[String]) -> String {
    let path = truncate_middle(&project.root.display().to_string(), 48);
    if tools.is_empty() {
        path
    } else {
        format!("{} · {path}", tools.join(", "))
    }
}

/// The name, what it is, and the main actions.
fn hero(ui: &mut Ui, project: &Project, model: &Model, ui_state: &mut UiState) {
    let p = colors(ui);
    ui.vertical(|ui| {
        let config = model.project_config.as_ref();
        if let Some(kind) = config.and_then(|config| config.kind.as_deref()) {
            tag(ui, kind, Tone::Secondary);
            ui.add_space(space::S12);
        }
        ui.label(Text::Display.color(&project.name, p.text));
        ui.add_space(space::S8);
        let description = config
            .map(|config| config.description.as_str())
            .filter(|description| !description.is_empty());
        match description {
            Some(description) => {
                ui.add(egui::Label::new(Text::Body.color(description, p.text_secondary)).wrap());
            }
            None if config.is_none() && model.setup.report.is_none() => {
                skeleton(ui, vec2(ui.available_width().min(360.0), 14.0));
            }
            None => {
                ui.add(egui::Label::new(Text::Body.color(NO_DESCRIPTION, p.text_tertiary)).wrap());
            }
        }
        ui.add_space(space::S8);
        let tools = config.map(|config| config.tools.as_slice()).unwrap_or(&[]);
        let path = project.root.display().to_string();
        ui.add(
            egui::Label::new(Text::Mono.color(meta_line(project, tools), p.text_tertiary))
                .truncate(),
        )
        .on_hover_text(&path);
        ui.add_space(space::S24);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = space::S8;
            let ask = Button::primary("Ask Project Agent")
                .icon(Icon::Sparkle)
                .size(Size::Large);
            if ask.show(ui).clicked() {
                ui_state.ask_agent(None);
            }
            if let Some(first) = model.workspace.views.first() {
                let open = Button::secondary(format!("Open {}", first.spec.title))
                    .trailing_icon(Icon::ArrowRight)
                    .size(Size::Large);
                if open.show(ui).clicked() {
                    ui_state.page = Page::Panel(first.spec.id.clone());
                }
            }
        });
    });
}

/// The status card: whether everything the project needs is ready, as the
/// compact setup checklist, with each missing item's action.
fn status(ui: &mut Ui, model: &Model, ui_state: &mut UiState, out: &mut Out<'_>) {
    let opts = CardOpts {
        padding: space::S20,
        ..CardOpts::default()
    };
    card(ui, opts, |ui| {
        section_label(ui, "Project status");
        ui.add_space(space::S8);
        setup_checklist::show(ui, Variant::Compact, &model.setup, ui_state, out);
    });
}

/// A section's title, its caption, and an optional link on the right.
fn section_title(ui: &mut Ui, title: &str, caption: &str) {
    let p = colors(ui);
    ui.label(Text::Headline.color(title, p.text));
    ui.add_space(space::S2);
    ui.add(egui::Label::new(Text::Callout.color(caption, p.text_secondary)).wrap());
    ui.add_space(space::S16);
}

/// The project's panels as a grid of cards, and a dashed card to ask for a
/// new one; skeleton cards while they load; or, with none yet, an
/// invitation to ask for some.
fn panels(
    ui: &mut Ui,
    project: &Project,
    model: &Model,
    ui_state: &mut UiState,
    out: &mut Out<'_>,
) {
    let caption = format!(
        "Generated from {}’s needs, and yours to change.",
        project.name
    );
    section_title(ui, "Project panels", &caption);
    let workspace = &model.workspace;
    let views = &workspace.views;
    if views.is_empty() && !workspace.loading {
        let suggest = Button::secondary("Suggest panels").icon(Icon::Sparkle);
        if empty_state(ui, Icon::Panel, "No panels yet", NO_PANELS, Some(suggest))
            .is_some_and(|response| response.clicked())
        {
            ui_state.ask_agent(Some(SUGGEST_PANELS));
        }
        // With the chat closed, what is worth adding shows here: closing
        // the drawer loses nothing.
        if !ui_state.drawer_open {
            super::conversation::start::suggested(ui, model, ui_state, out);
        }
        return;
    }
    let width = ui.available_width();
    let gap = space::S16;
    let columns = ((width + gap) / (CARD_MIN + gap)).floor().max(1.0) as usize;
    let card_width = (width - gap * (columns as f32 - 1.0)) / columns as f32;
    // Every panel, then the dashed New panel card; or skeletons.
    let cells: Vec<Option<&GeneratedView>> = if views.is_empty() {
        Vec::new()
    } else {
        views.iter().map(Some).chain([None]).collect()
    };
    let skeletons = if views.is_empty() { 3 } else { 0 };
    let mut chosen = None;
    let mut new_panel = false;
    let total = cells.len() + skeletons;
    for start in (0..total).step_by(columns) {
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            for index in start..(start + columns).min(total) {
                ui.allocate_ui(vec2(card_width, CARD_HEIGHT), |ui| {
                    ui.set_width(card_width);
                    match cells.get(index) {
                        Some(Some(view)) => {
                            let changed = workspace.changed.contains(&view.spec.id);
                            let failed = model.panels.failed(&view.spec.id);
                            if panel_card(ui, view, changed, failed).clicked() {
                                chosen = Some(view.spec.id.clone());
                            }
                        }
                        Some(None) => {
                            new_panel |= add_tile(
                                ui,
                                "New panel",
                                "Ask the Project Agent for one",
                                CARD_HEIGHT,
                            )
                            .clicked();
                        }
                        None => {
                            skeleton(ui, vec2(card_width, CARD_HEIGHT));
                        }
                    }
                });
            }
        });
        ui.add_space(gap);
    }
    if let Some(id) = chosen {
        ui_state.page = Page::Panel(id);
    }
    if new_panel {
        ui_state.new_panel.ask();
    }
}

/// The tone a panel's state reads in on Project start's cards: failed when
/// its file is broken or it does not compile (`failed`), else ready once
/// kept, else proposed.
pub(crate) fn state_tone(view: &GeneratedView, failed: bool) -> (&'static str, Tone) {
    if failed || view.broken() {
        ("failed", Tone::Danger)
    } else if view.spec.accepted {
        ("ready", Tone::Success)
    } else {
        ("proposed", Tone::Warning)
    }
}

/// One panel's card: its monogram and state (`failed` when it does not
/// compile), title, and two lines of description.
fn panel_card(ui: &mut Ui, view: &GeneratedView, changed: bool, failed: bool) -> egui::Response {
    let p = colors(ui);
    let name = format!("Open {}", view.spec.title);
    let opts = CardOpts {
        interactive: true,
        name: &name,
        ..CardOpts::default()
    };
    card(ui, opts, |ui| {
        ui.set_min_height(CARD_HEIGHT - space::S16 * 2.0);
        ui.horizontal(|ui| {
            monogram(ui, &initials(&view.spec.title), &view.spec.title, 30.0);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let (state, tone) = state_tone(view, failed);
                if changed && tone == Tone::Success {
                    tag(ui, "updated", Tone::Secondary);
                } else {
                    tag(ui, state, tone);
                }
            });
        });
        ui.add_space(space::S12);
        ui.add(egui::Label::new(Text::Headline.color(&view.spec.title, p.text)).truncate());
        ui.add_space(space::S2);
        let mut job = egui::text::LayoutJob::simple(
            view.spec.description.clone(),
            Text::Callout.font(),
            p.text_secondary,
            ui.available_width(),
        );
        job.wrap.max_rows = 2;
        job.wrap.overflow_character = Some('…');
        ui.label(job);
    })
}

/// What was done lately: the latest tasks and the latest decisions, each
/// with a way to see them all.
fn recent(ui: &mut Ui, model: &Model, ui_state: &mut UiState, out: &mut Out<'_>, wall: SystemTime) {
    section_title(
        ui,
        "Recent work",
        "What specialists did and what was decided, newest first.",
    );
    let width = ui.available_width();
    if width >= SIDE_BY_SIDE {
        ui.horizontal_top(|ui| {
            let half = (width - space::S16) / 2.0;
            ui.spacing_mut().item_spacing.x = space::S16;
            ui.allocate_ui(vec2(half, 0.0), |ui| {
                recent_tasks(ui, model, ui_state, out, wall);
            });
            ui.allocate_ui(vec2(half, 0.0), |ui| {
                recent_decisions(ui, model, ui_state, wall);
            });
        });
    } else {
        recent_tasks(ui, model, ui_state, out, wall);
        ui.add_space(space::S16);
        recent_decisions(ui, model, ui_state, wall);
    }
}

/// A recent-work card's header: its label, and "View all" opening `page`.
fn recent_header(ui: &mut Ui, label: &str, page: Page, ui_state: &mut UiState) {
    ui.horizontal(|ui| {
        section_label(ui, label);
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let name = format!("View all {}", page.label().to_lowercase());
            let view_all = ui
                .scope(|ui| link(ui, "View all"))
                .inner
                .on_hover_text(&name);
            if view_all.clicked() {
                ui_state.page = page;
            }
        });
    });
    ui.add_space(space::S4);
}

/// The latest tasks, newest first.
pub(crate) fn latest_tasks(tasks: &[TaskRecord]) -> Vec<&TaskRecord> {
    let mut latest: Vec<&TaskRecord> = tasks.iter().collect();
    latest.sort_by_key(|record| Reverse(record.created_at));
    latest.truncate(RECENT_TASKS);
    latest
}

fn recent_tasks(
    ui: &mut Ui,
    model: &Model,
    ui_state: &mut UiState,
    out: &mut Out<'_>,
    wall: SystemTime,
) {
    card(ui, CardOpts::default(), |ui| {
        let p = colors(ui);
        recent_header(ui, "Tasks", Page::History, ui_state);
        let tasks = &model.tasks;
        if tasks.records.is_empty() {
            if tasks.loading {
                for _ in 0..3 {
                    ui.add_space(space::S8);
                    skeleton(ui, vec2(ui.available_width(), 14.0));
                }
            } else {
                ui.add_space(space::S4);
                ui.add(egui::Label::new(Text::Callout.color(NO_TASKS, p.text_tertiary)).wrap());
            }
            ui.add_space(space::S4);
            return;
        }
        for (index, record) in latest_tasks(&tasks.records).into_iter().enumerate() {
            if index > 0 {
                divider(ui);
            }
            task_row(ui, record, ui_state, out, wall);
        }
    });
}

fn task_row(
    ui: &mut Ui,
    record: &TaskRecord,
    ui_state: &mut UiState,
    out: &mut Out<'_>,
    wall: SystemTime,
) {
    let p = colors(ui);
    ui.add_space(space::S8);
    ui.horizontal_top(|ui| {
        let (words, tone) = match record.status.is_terminal() {
            true => super::landing::row_state(record),
            false => (
                common::status_text(&record.status),
                status_tone(&record.status),
            ),
        };
        ui.vertical(|ui| {
            ui.add_space(5.0);
            status_dot(ui, tone, tone == Tone::Info);
        });
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = space::S2;
            ui.add(egui::Label::new(Text::BodyStrong.color(&record.title, p.text)).truncate());
            let ago = relative(record.created_at.into(), wall)
                .unwrap_or_else(|| polywright_core::clock::month_day(record.created_at.utc()));
            let line = format!("{} · {ago}", record.specialist);
            ui.horizontal(|ui| {
                ui.label(Text::Mono.color(line, p.text_tertiary));
                ui.add(egui::Label::new(Text::Caption.color(&words, p.tone(tone))).truncate());
            });
            match super::landing::standing(record) {
                Standing::NeedsYou(_) => {
                    let name = format!("Decide: {}", record.title);
                    let decide = ui.scope(|ui| link(ui, "Decide →")).inner;
                    if decide.on_hover_text(&name).clicked() {
                        ui_state.conflict = Some(super::conflict::Sheet::on(&record.id));
                    }
                }
                Standing::Landed(_) | Standing::Undone => {
                    let name = format!("See changes: {}", record.title);
                    let see = ui.scope(|ui| link(ui, "See changes →")).inner;
                    if see.on_hover_text(&name).clicked() {
                        ui_state.open_history(&record.id, out.outbox);
                    }
                }
                _ => {}
            }
        });
    });
    ui.add_space(space::S8);
}

fn recent_decisions(ui: &mut Ui, model: &Model, ui_state: &mut UiState, wall: SystemTime) {
    card(ui, CardOpts::default(), |ui| {
        let p = colors(ui);
        recent_header(ui, "Decisions", Page::Decisions, ui_state);
        let ledger = &model.ledger;
        if ledger.records.is_empty() {
            if ledger.loading {
                for _ in 0..3 {
                    ui.add_space(space::S8);
                    skeleton(ui, vec2(ui.available_width(), 14.0));
                }
            } else {
                ui.add_space(space::S4);
                ui.add(egui::Label::new(Text::Callout.color(NO_DECISIONS, p.text_tertiary)).wrap());
            }
            ui.add_space(space::S4);
            return;
        }
        let mut latest: Vec<_> = ledger.records.iter().collect();
        latest.sort_by_key(|record| Reverse(record.at));
        for (index, record) in latest.into_iter().take(RECENT_DECISIONS).enumerate() {
            if index > 0 {
                divider(ui);
            }
            ui.add_space(space::S8);
            ui.add(egui::Label::new(Text::BodyStrong.color(&record.summary, p.text)).truncate());
            ui.add_space(space::S2);
            let line = format!(
                "{} · {}",
                common::decided_by_label(record.decided_by),
                when(record, wall)
            );
            ui.label(Text::Caption.color(line, p.text_tertiary));
            ui.add_space(space::S8);
        }
    });
}

/// The top-level entries, behind a disclosure.
fn files(ui: &mut Ui, summary: &SummaryState, out: &mut Out<'_>) {
    let p = colors(ui);
    disclosure(ui, "Files", |ui| match summary {
        SummaryState::Loading => {
            ui.label(Text::Callout.color("Reading the project folder…", p.text_secondary));
        }
        SummaryState::Failed(message) => {
            ui.horizontal(|ui| {
                icons::show(ui, Icon::Close, 14.0, p.danger);
                let text = format!("Could not read the project: {message}");
                ui.label(Text::Callout.color(text, p.danger));
            });
            if Button::secondary("Try again")
                .size(Size::Small)
                .show(ui)
                .clicked()
            {
                out.outbox.push(Command::LoadSummary);
            }
        }
        SummaryState::Loaded(summary) => entries(ui, summary),
    });
}

/// How many entries a folder has, in words.
pub(crate) fn entry_count(count: usize) -> String {
    match count {
        1 => "1 entry".to_string(),
        n => format!("{n} entries"),
    }
}

/// How one entry is listed: directories with a trailing slash, anything
/// that is neither a file nor a directory marked as such.
pub(crate) fn entry_text(entry: &Entry) -> String {
    match entry.kind {
        EntryKind::Dir => format!("{}/", entry.name),
        EntryKind::File => entry.name.clone(),
        EntryKind::Other => format!("{} (other)", entry.name),
    }
}

fn entries(ui: &mut Ui, summary: &ProjectSummary) {
    let p = colors(ui);
    if summary.entries.is_empty() {
        ui.label(Text::Callout.color("This folder is empty.", p.text_secondary));
        return;
    }
    let count = if summary.truncated {
        format!(
            "Showing the first {} entries. The folder has more.",
            summary.entries.len()
        )
    } else {
        entry_count(summary.entries.len())
    };
    ui.label(Text::Caption.color(count, p.text_tertiary));
    ui.add_space(space::S4);
    // Only the rows in view are laid out, so a folder of any size draws in
    // the same time.
    egui::ScrollArea::vertical()
        .id_salt("polywright-entries")
        .max_height(240.0)
        .auto_shrink([false, true])
        .show_rows(
            ui,
            Text::Mono.line_height() + space::S4,
            summary.entries.len(),
            |ui, rows| {
                ui.spacing_mut().item_spacing.y = space::S4;
                for entry in summary.entries.get(rows).unwrap_or_default() {
                    let (icon, color) = if entry.kind == EntryKind::Dir {
                        (Icon::Folder, p.text)
                    } else {
                        (Icon::Panel, p.text_secondary)
                    };
                    ui.horizontal(|ui| {
                        icons::show(ui, icon, 12.0, p.text_tertiary);
                        ui.label(Text::Mono.color(entry_text(entry), color));
                    });
                }
            },
        );
}
