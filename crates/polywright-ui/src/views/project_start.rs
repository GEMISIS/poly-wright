//! Project start: the first nav item and where a project window opens.
//!
//! The project's name and what it is, the way to ask the Project Agent,
//! whether everything the project needs is ready, its panels, and its top
//! level of files.

use eframe::egui::{self, Align, Layout, Ui, vec2};
use polywright_core::setup::{BackendStatus, SetupReport};
use polywright_core::{Command, Entry, EntryKind, Project, ProjectSummary};

use super::{Out, Page, UiState};
use crate::icons::Icon;
use crate::model::workspace::GeneratedView;
use crate::model::{Model, SummaryState};
use crate::theme::{Text, Tone, colors, space};
use crate::widgets::{
    Button, CardOpts, Size, card, disclosure, divider, empty_state, key_value, section_label,
    skeleton, tag,
};

/// What the hero says for a project with no description.
pub(crate) const NO_DESCRIPTION: &str =
    "No description yet — ask the Project Agent to describe this project.";

/// What the panels section says before there are panels.
pub(crate) const NO_PANELS: &str = "The Project Agent builds panels for what you’re making — \
    try asking for one.";

/// What "Suggest panels" asks the Project Agent.
pub(crate) const SUGGEST_PANELS: &str = "Suggest panels for this project.";

/// The width at which the status card sits beside the hero.
const SIDE_BY_SIDE: f32 = 720.0;

/// Draw Project start.
pub(crate) fn show(
    ui: &mut Ui,
    project: &Project,
    model: &Model,
    ui_state: &mut UiState,
    out: &mut Out<'_>,
) {
    egui::ScrollArea::vertical()
        .id_salt("polywright-project-start")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            let width = ui.available_width();
            if width >= SIDE_BY_SIDE {
                ui.horizontal_top(|ui| {
                    let status_width = 360.0;
                    ui.allocate_ui(vec2(width - status_width - space::S24, 0.0), |ui| {
                        hero(ui, project, model, ui_state);
                    });
                    ui.add_space(space::S24);
                    ui.allocate_ui(vec2(status_width, 0.0), |ui| status(ui, model));
                });
            } else {
                hero(ui, project, model, ui_state);
                ui.add_space(space::S24);
                status(ui, model);
            }
            ui.add_space(space::S32);
            divider(ui);
            ui.add_space(space::S24);
            panels(ui, project, model, ui_state);
            ui.add_space(space::S24);
            files(ui, &model.summary, out);
            ui.add_space(space::S24);
        });
}

/// The name, what it is, and the main actions.
fn hero(ui: &mut Ui, project: &Project, model: &Model, ui_state: &mut UiState) {
    let p = colors(ui);
    ui.vertical(|ui| {
        let config = model.project_config.as_ref();
        if let Some(kind) = config.and_then(|config| config.kind.as_deref()) {
            tag(ui, kind, Tone::Secondary);
            ui.add_space(space::S8);
        }
        ui.label(Text::Display.color(&project.name, p.text));
        ui.add_space(space::S8);
        let description = config
            .map(|config| config.description.as_str())
            .filter(|description| !description.is_empty())
            .unwrap_or(NO_DESCRIPTION);
        ui.add(egui::Label::new(Text::Body.color(description, p.text_secondary)).wrap());
        ui.add_space(space::S8);
        let path = project.root.display().to_string();
        ui.add(egui::Label::new(Text::Mono.color(&path, p.text_tertiary)).truncate())
            .on_hover_text(&path);
        ui.add_space(space::S20);
        ui.horizontal(|ui| {
            let ask = Button::primary("Ask Project Agent")
                .icon(Icon::Sparkle)
                .size(Size::Large);
            if ask.show(ui).clicked() {
                ui_state.ask_agent(None);
            }
            if let Some(first) = model.workspace.views.first() {
                let open =
                    Button::secondary(format!("Open {}", first.spec.title)).size(Size::Large);
                if open.show(ui).clicked() {
                    ui_state.page = Page::Panel(first.spec.id.clone());
                }
            }
        });
    });
}

/// One row of the status card: what it is, how it stands, in what tone.
pub(crate) type StatusRow = (&'static str, &'static str, Tone);

/// The status card's rows for `report`.
pub(crate) fn status_rows(report: &SetupReport) -> [StatusRow; 4] {
    let model = if report.credentials.found.is_some() {
        ("Connected", Tone::Success)
    } else {
        ("Not connected", Tone::Warning)
    };
    let runner = match &report.backend {
        BackendStatus::Ready { .. } => ("Ready", Tone::Success),
        BackendStatus::NotInstalled { .. } => ("Not installed", Tone::Warning),
        BackendStatus::NeedsAttention { .. } => ("Needs attention", Tone::Warning),
        BackendStatus::Unknown => ("Checking…", Tone::Neutral),
    };
    let git = if report.git_repo {
        ("Ready", Tone::Success)
    } else {
        ("Not a repository", Tone::Warning)
    };
    let config = if report.project_state {
        ("Saved with the project", Tone::Success)
    } else {
        ("Not set up", Tone::Warning)
    };
    [
        ("Model connection", model.0, model.1),
        ("Task runner", runner.0, runner.1),
        ("Version control", git.0, git.1),
        ("Project configuration", config.0, config.1),
    ]
}

/// The status card: whether everything the project needs is ready.
fn status(ui: &mut Ui, model: &Model) {
    card(ui, CardOpts::default(), |ui| {
        section_label(ui, "Project status");
        ui.add_space(space::S8);
        match &model.setup.report {
            Some(report) => {
                for (index, (what, value, tone)) in status_rows(report).into_iter().enumerate() {
                    if index > 0 {
                        divider(ui);
                    }
                    key_value(ui, what, value, tone);
                }
            }
            None => {
                for _ in 0..4 {
                    skeleton(ui, vec2(ui.available_width(), 14.0));
                    ui.add_space(space::S12);
                }
            }
        }
    });
}

/// The project's panels as a grid of cards, and a card to ask for a new
/// one; or, with none yet, an invitation to ask for some.
fn panels(ui: &mut Ui, project: &Project, model: &Model, ui_state: &mut UiState) {
    let p = colors(ui);
    ui.label(Text::Headline.color("Project panels", p.text));
    let caption = format!(
        "Generated from {}’s needs, and yours to change.",
        project.name
    );
    ui.label(Text::Callout.color(caption, p.text_secondary));
    ui.add_space(space::S16);
    let views = &model.workspace.views;
    if views.is_empty() {
        let suggest = Button::secondary("Suggest panels").icon(Icon::Sparkle);
        if empty_state(ui, Icon::Panel, "No panels yet", NO_PANELS, Some(suggest))
            .is_some_and(|response| response.clicked())
        {
            ui_state.ask_agent(Some(SUGGEST_PANELS));
        }
        return;
    }
    let width = ui.available_width();
    let columns = ((width + space::S16) / (260.0 + space::S16))
        .floor()
        .max(1.0) as usize;
    let card_width = (width - space::S16 * (columns as f32 - 1.0)) / columns as f32;
    let mut chosen = None;
    for row in views.chunks(columns) {
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = space::S16;
            for view in row {
                ui.allocate_ui(vec2(card_width, 0.0), |ui| {
                    if panel_card(ui, view).clicked() {
                        chosen = Some(view.spec.id.clone());
                    }
                });
            }
        });
        ui.add_space(space::S16);
    }
    if let Some(id) = chosen {
        ui_state.page = Page::Panel(id);
    }
}

/// One panel's card: title, description and state.
fn panel_card(ui: &mut Ui, view: &GeneratedView) -> egui::Response {
    let p = colors(ui);
    let name = format!("Open {}", view.spec.title);
    let opts = CardOpts {
        interactive: true,
        name: &name,
        ..CardOpts::default()
    };
    card(ui, opts, |ui| {
        ui.set_min_height(96.0);
        ui.label(Text::Headline.color(&view.spec.title, p.text));
        ui.add_space(space::S4);
        ui.add(
            egui::Label::new(Text::Callout.color(&view.spec.description, p.text_secondary)).wrap(),
        );
        ui.with_layout(Layout::bottom_up(Align::Min), |ui| {
            let (state, color) = if view.spec.accepted {
                ("ready", p.success)
            } else {
                ("proposed", p.warning)
            };
            ui.label(Text::Mono.color(state, color));
        });
    })
}

/// The top-level entries, behind a disclosure.
fn files(ui: &mut Ui, summary: &SummaryState, out: &mut Out<'_>) {
    let p = colors(ui);
    disclosure(ui, "Files", |ui| match summary {
        SummaryState::Loading => {
            ui.label(Text::Callout.color("Reading the project folder…", p.text_secondary));
        }
        SummaryState::Failed(message) => {
            let text = format!("Could not read the project: {message}");
            ui.label(Text::Callout.color(text, p.danger));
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
    // Only the rows in view are laid out, so a folder of any size draws in
    // the same time.
    egui::ScrollArea::vertical()
        .id_salt("polywright-entries")
        .max_height(240.0)
        .auto_shrink([false, true])
        .show_rows(
            ui,
            Text::Mono.line_height(),
            summary.entries.len(),
            |ui, rows| {
                ui.spacing_mut().item_spacing.y = 0.0;
                for entry in summary.entries.get(rows).unwrap_or_default() {
                    let color = if entry.kind == EntryKind::Dir {
                        p.text
                    } else {
                        p.text_secondary
                    };
                    ui.label(Text::Mono.color(entry_text(entry), color));
                }
            },
        );
}
