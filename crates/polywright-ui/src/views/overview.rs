//! The Overview: the project at a glance.

use eframe::egui::{self, RichText, TextStyle, Ui};
use polywright_core::{Command, Entry, EntryKind, Project, ProjectSummary};

use crate::model::SummaryState;
use crate::theme;
use crate::widgets::{self, Feedback};

/// This build's version.
pub(crate) const VERSION: &str = env!("CARGO_PKG_VERSION");

/// The honest sentence about what PolyWright does to a project.
pub(crate) const AGENTS_NOTE: &str = "Opening a folder changes nothing in it. Talk to the \
    Project Agent in Conversation; specialists make their changes on task branches, and \
    nothing reaches your project until you apply it in Changes.";

/// Show the Overview of `project`, asking the worker for a fresh summary
/// through `outbox` when the user retries a failed read.
pub(crate) fn show(
    ui: &mut Ui,
    project: &Project,
    summary: &SummaryState,
    feedback: &mut Feedback,
    outbox: &mut Vec<Command>,
) {
    ui.add_space(4.0);
    ui.heading(&project.name);
    ui.add_space(4.0);
    egui::Grid::new("polywright-overview-facts")
        .num_columns(2)
        .spacing([16.0, 6.0])
        .show(ui, |ui| {
            ui.label(RichText::new("Path").weak());
            ui.add(egui::Label::new(project.root.display().to_string()).selectable(true));
            ui.end_row();
            ui.label(RichText::new(".polywright/").weak());
            ui.label(marker_text(summary));
            ui.end_row();
            ui.label(RichText::new("Version").weak());
            ui.label(VERSION);
            ui.end_row();
        });
    ui.add_space(8.0);
    egui::Frame::new()
        .fill(ui.visuals().faint_bg_color)
        .corner_radius(theme::CORNER_RADIUS)
        .inner_margin(10)
        .show(ui, |ui| {
            ui.label(AGENTS_NOTE);
        });
    ui.add_space(12.0);
    ui.label(RichText::new("Top-level entries").strong());
    match summary {
        SummaryState::Loading => {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label("Reading the project folder...");
            });
        }
        SummaryState::Failed(message) => failed(ui, message, feedback, outbox),
        SummaryState::Loaded(summary) => entries(ui, summary),
    }
}

/// What the Overview says about the project's `.polywright/` directory.
pub(crate) fn marker_text(summary: &SummaryState) -> &'static str {
    match summary {
        SummaryState::Loading => "Checking...",
        SummaryState::Loaded(summary) if summary.polywright_dir => "Present",
        SummaryState::Loaded(_) => "Not created yet. Opening a folder never creates it.",
        SummaryState::Failed(_) => "Unknown",
    }
}

fn failed(ui: &mut Ui, message: &str, feedback: &mut Feedback, outbox: &mut Vec<Command>) {
    let bad = theme::palette(ui.visuals()).bad;
    ui.label(RichText::new(format!("Could not read the project: {message}")).color(bad));
    if widgets::button(ui, feedback, "Retry").clicked() {
        outbox.push(Command::LoadSummary);
    }
}

fn entries(ui: &mut Ui, summary: &ProjectSummary) {
    if summary.entries.is_empty() {
        ui.label(RichText::new("This folder is empty.").weak());
        return;
    }
    if summary.truncated {
        let warn = theme::palette(ui.visuals()).warn;
        let note = format!(
            "Showing the first {} entries. The folder has more.",
            summary.entries.len()
        );
        ui.label(RichText::new(note).color(warn));
    } else {
        ui.label(RichText::new(entry_count(summary.entries.len())).weak());
    }
    let row_height = ui.text_style_height(&TextStyle::Body);
    egui::Frame::new()
        .fill(ui.visuals().extreme_bg_color)
        .stroke(ui.visuals().widgets.noninteractive.bg_stroke)
        .corner_radius(theme::CORNER_RADIUS)
        .inner_margin(egui::Margin::symmetric(12, 8))
        .show(ui, |ui| {
            egui::ScrollArea::vertical()
                .id_salt("polywright-entries")
                .auto_shrink([false, false])
                .show_rows(ui, row_height, summary.entries.len(), |ui, rows| {
                    for entry in summary.entries.get(rows).unwrap_or_default() {
                        ui.add(egui::Label::new(entry_text(entry)).extend());
                    }
                });
        });
}

/// How many entries a folder has, in words.
pub(crate) fn entry_count(count: usize) -> String {
    match count {
        1 => "1 entry".to_string(),
        n => format!("{n} entries"),
    }
}

/// How one entry is listed: directories bold with a trailing slash, files
/// plain, and anything else marked as such.
pub(crate) fn entry_text(entry: &Entry) -> RichText {
    match entry.kind {
        EntryKind::Dir => RichText::new(format!("{}/", entry.name)).strong(),
        EntryKind::File => RichText::new(&entry.name),
        EntryKind::Other => RichText::new(format!("{} (other)", entry.name)).italics(),
    }
}
