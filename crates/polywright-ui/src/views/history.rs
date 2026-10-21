//! History: what tasks changed in the project, newest first, and the way
//! to undo it.
//!
//! A task's changes land on their own, so History is where they are seen:
//! every landed task in a list on the left, with the ones still settling a
//! conflict and the ones that did not land; on the right, the selected
//! task's summary, the files it changed, Undo (or Land anyway for a task
//! that failed, Try again for one whose landing went wrong, Decide for a
//! file that waits), and its diff.

use std::cmp::Reverse;
use std::time::SystemTime;

use chrono::{DateTime, Utc};
use eframe::egui::{self, Align, Align2, Layout, Margin, Rect, Stroke, Ui, pos2, vec2};
use polywright_core::TaskId;
use polywright_core::conversation::shown_summary;
use polywright_core::landing::{self, LandRecord};
use polywright_core::task::{self as task_types, ChangedFile, TaskRecord};
use polywright_core::worker::split_details;

use super::decisions::relative;
use super::diff_view;
use super::landing::{
    Standing, acting, decide, land_anyway, problem, standing, try_again, undo, words,
};
use super::{Asked, Out, UiState};
use crate::icons::{self, Icon};
use crate::model::tasks::Tasks;
use crate::theme::{Text, Tone, Weight, colors, font, radius, space};
use crate::widgets::{
    Banner, CardOpts, banner, card, empty_state, section_label, skeleton, spinner, status_dot, tag,
};

/// How wide the task list is, in points.
const LIST_WIDTH: f32 = 300.0;

/// What the page says before anything has landed.
pub(crate) const NO_HISTORY: &str = "When a task's changes land in your project, they're listed \
    here, newest first, so you can see what changed and undo it.";

/// What the right pane says before a task is picked.
pub(crate) const PICK_TASK: &str = "Pick a task on the left to see what it changed.";

/// What a task the history knows of only by its landing is called.
pub(crate) const UNKNOWN_TASK: &str = "A task";

/// One task in History: its record, its landing, or both.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Entry<'a> {
    /// The task.
    pub(crate) task: &'a TaskId,
    /// Its record, when the shell has it.
    pub(crate) record: Option<&'a TaskRecord>,
    /// Its landing, once it has landed something.
    pub(crate) landed: Option<&'a LandRecord>,
    /// When it landed, or for one that has not, when it started.
    pub(crate) at: DateTime<Utc>,
}

impl Entry<'_> {
    /// Its title.
    pub(crate) fn title(&self) -> &str {
        self.record
            .map_or(UNKNOWN_TASK, |record| record.title.as_str())
    }

    /// Where its changes stand.
    pub(crate) fn standing(&self) -> Standing {
        let undone = self.landed.is_some_and(|landed| landed.undone);
        match (undone, self.record) {
            (true, _) => Standing::Undone,
            (false, Some(record)) => standing(record),
            (false, None) => Standing::Landed(self.landed.map_or(0, |landed| landed.files.len())),
        }
    }
}

/// Whether a task with no landing yet has something for History: changes
/// being settled, or changes that did not land.
fn listed(record: &TaskRecord) -> bool {
    matches!(
        standing(record),
        Standing::Landed(_)
            | Standing::Resolving(_)
            | Standing::NeedsYou(_)
            | Standing::Undone
            | Standing::Failed
            | Standing::Problem
    )
}

/// Every task History lists, newest first: the landed ones from the
/// worker's history, and the tasks still settling or that did not land.
pub(crate) fn entries(tasks: &Tasks) -> Vec<Entry<'_>> {
    let mut entries: Vec<Entry<'_>> = tasks
        .history
        .iter()
        .map(|landed| Entry {
            task: &landed.task,
            record: tasks.get(&landed.task),
            landed: Some(landed),
            at: landed.at,
        })
        .collect();
    let rest: Vec<Entry<'_>> = tasks
        .records
        .iter()
        .filter(|record| tasks.landing(&record.id).is_none() && listed(record))
        .map(|record| Entry {
            task: &record.id,
            record: Some(record),
            landed: None,
            at: record.created_at,
        })
        .collect();
    entries.extend(rest);
    entries.sort_by_key(|entry| Reverse(entry.at));
    entries
}

/// When `at` was, as History says it: relative for the last week, then a
/// short date such as `Oct 3`.
pub(crate) fn when(at: DateTime<Utc>, wall: SystemTime) -> String {
    relative(at.into(), wall).unwrap_or_else(|| at.format("%b %-d").to_string())
}

/// What the detail says of when an entry landed, and how much.
pub(crate) fn landed_line(entry: &Entry<'_>, wall: SystemTime) -> String {
    let at = when(entry.at, wall);
    match entry.landed {
        Some(landed) => format!(
            "Landed {at} · {}",
            super::landing::counted(landed.files.len(), "file", "files")
        ),
        None => format!("Started {at}"),
    }
}

/// What the project's tasks have cost so far: `Spent so far: $1.24`.
pub(crate) fn spent_line(micros: u64) -> String {
    format!("Spent so far: {}", crate::format::dollars(micros))
}

/// Draw the History page.
pub(crate) fn show(
    ui: &mut Ui,
    tasks: &Tasks,
    ui_state: &mut UiState,
    out: &mut Out<'_>,
    wall: SystemTime,
) {
    let entries = entries(tasks);
    if entries.is_empty() {
        if tasks.loading || tasks.history_loading {
            ui.label(Text::Caption.color("Loading the history…", colors(ui).text_tertiary));
            ui.add_space(space::S8);
            for _ in 0..3 {
                skeleton(ui, vec2(LIST_WIDTH, 64.0));
                ui.add_space(space::S8);
            }
        } else {
            ui.add_space(space::S32);
            empty_state(ui, Icon::Diff, "Nothing has landed yet", NO_HISTORY, None);
        }
        return;
    }
    egui::Panel::left("polywright-history-list")
        .resizable(false)
        .exact_size(LIST_WIDTH)
        .show_separator_line(false)
        .frame(egui::Frame::NONE.inner_margin(Margin {
            left: 0,
            right: space::S20 as i8,
            top: 0,
            bottom: 0,
        }))
        .show(ui, |ui| list(ui, (&entries, tasks.spent()), ui_state, out));
    let selected = ui_state.selected_task.clone();
    match entries
        .iter()
        .find(|entry| Some(entry.task) == selected.as_ref())
    {
        Some(entry) => detail(ui, entry, tasks, ui_state, out, wall),
        None => {
            ui.add_space(space::S48);
            empty_state(ui, Icon::Diff, "Select a task", PICK_TASK, None);
        }
    }
}

/// The list of tasks, under what they cost altogether when any said.
fn list(
    ui: &mut Ui,
    (entries, spent): (&[Entry<'_>], Option<u64>),
    ui_state: &mut UiState,
    out: &mut Out<'_>,
) {
    if let Some(micros) = spent {
        let total = spent_line(micros);
        ui.label(Text::Caption.color(total, colors(ui).text_tertiary));
        ui.add_space(space::S8);
    }
    egui::ScrollArea::vertical()
        .id_salt("polywright-history-tasks")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = space::S8;
            for entry in entries {
                let selected = ui_state.selected_task.as_ref() == Some(entry.task);
                if row(ui, entry, selected).clicked() {
                    ui_state.select_task(entry.task, out.outbox);
                }
            }
        });
}

/// One task in the list: its title, its specialist, and where its changes
/// stand.
fn row(ui: &mut Ui, entry: &Entry<'_>, selected: bool) -> egui::Response {
    let title = entry.title();
    let opts = CardOpts {
        interactive: true,
        padding: space::S12,
        name: title,
        ..CardOpts::default()
    };
    let response = card(ui, opts, |ui| {
        let p = colors(ui);
        ui.spacing_mut().item_spacing.y = space::S4;
        ui.add(egui::Label::new(Text::BodyStrong.color(title, p.text)).truncate());
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = space::S8;
            if let Some(record) = entry.record {
                ui.label(Text::Mono.color(&record.specialist, p.text_tertiary));
            }
            state_words(ui, entry.standing());
        });
    });
    if selected {
        let accent = colors(ui).accent;
        ui.painter().rect_stroke(
            response.rect,
            radius::CARD,
            Stroke::new(1.5, accent),
            egui::StrokeKind::Inside,
        );
    }
    response
}

/// Where the changes stand in words after a dot, or after an x when they
/// did not land.
fn state_words(ui: &mut Ui, standing: Standing) {
    let p = colors(ui);
    let (words, tone) = words(standing);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = space::S4;
        if tone == Tone::Danger {
            icons::show(ui, Icon::Close, 12.0, p.danger);
        } else {
            let moving = matches!(standing, Standing::Resolving(_) | Standing::Landing);
            status_dot(ui, tone, moving);
        }
        ui.label(Text::Caption.color(words, p.tone(tone)));
    });
}

fn detail(
    ui: &mut Ui,
    entry: &Entry<'_>,
    tasks: &Tasks,
    ui_state: &mut UiState,
    out: &mut Out<'_>,
    wall: SystemTime,
) {
    let p = colors(ui);
    ui.horizontal_top(|ui| {
        ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
            ui.spacing_mut().item_spacing.x = space::S8;
            if let Some(record) = entry.record {
                actions(ui, entry, record, tasks, ui_state, out);
            }
            ui.with_layout(Layout::top_down(Align::Min), |ui| {
                let title = Text::Headline.color(entry.title(), p.text);
                ui.add(egui::Label::new(title).wrap());
                ui.add_space(space::S4);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = space::S8;
                    if let Some(record) = entry.record {
                        tag(ui, &record.specialist, Tone::Neutral);
                    }
                    state_words(ui, entry.standing());
                    let line = landed_line(entry, wall);
                    ui.label(Text::Caption.color(line, p.text_tertiary));
                });
            });
        });
    });
    if let Some(record) = entry.record {
        about(ui, entry, record);
    }
    if let Some(landed) = entry.landed {
        ui.add_space(space::S8);
        for file in &landed.files {
            let (letter, path) = landed_file(file);
            file_row(ui, letter, path);
        }
    }
    if let Some(refusal) = tasks.action_refusal(entry.task) {
        ui.add_space(space::S8);
        let (text, details) = split_details(refusal);
        banner(ui, Banner::new(Tone::Danger, text).details(details));
    }
    ui.add_space(space::S16);
    diff_view::pane(ui, entry.task, tasks.diffs.get(entry.task), out);
}

/// What a task said it did, what it changed when it has not landed, why
/// it could not land, and the files still being settled.
fn about(ui: &mut Ui, entry: &Entry<'_>, record: &TaskRecord) {
    let p = colors(ui);
    if let Some(result) = &record.result {
        ui.add_space(space::S12);
        // An agent that answered in JSON reads as a line, its answer behind
        // Details.
        let (line, details) = shown_summary(&result.summary);
        let summary = Text::Body.color(line, p.text_secondary);
        ui.add(egui::Label::new(summary).wrap());
        if let Some(details) = details {
            ui.add_space(space::S4);
            super::messages::json_details(ui, &details);
        }
        if entry.landed.is_none() {
            for file in &result.changed_files {
                file_row(ui, changed_letter(file), &file.path);
            }
        }
    }
    if entry.standing() == Standing::Problem {
        ui.add_space(space::S8);
        problem(ui, record);
    }
    let conflicts = record.open_conflicts();
    if !conflicts.is_empty() {
        ui.add_space(space::S12);
        section_label(ui, "Not landed yet");
        ui.add_space(space::S4);
        for conflict in conflicts {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = space::S8;
                match &conflict.unresolved {
                    Some(_) => icons::show(ui, Icon::Warning, 14.0, p.warning),
                    None => spinner(ui, 12.0),
                };
                ui.label(Text::Mono.color(&conflict.path, p.text_secondary));
                let state = match conflict.unresolved {
                    Some(_) => "needs you",
                    None => "being resolved",
                };
                ui.label(Text::Caption.color(state, p.text_tertiary));
            });
        }
    }
}

/// The task's actions on its page, laid out right to left.
fn actions(
    ui: &mut Ui,
    entry: &Entry<'_>,
    record: &TaskRecord,
    tasks: &Tasks,
    ui_state: &mut UiState,
    out: &mut Out<'_>,
) {
    if acting(ui, &record.id, tasks) {
        return;
    }
    match entry.standing() {
        Standing::Landed(_) => undo(ui, record, Asked::History, ui_state, out),
        Standing::Failed => land_anyway(ui, record, Asked::History, ui_state, out),
        Standing::Problem => try_again(ui, record, out),
        Standing::NeedsYou(_) => decide(ui, record, ui_state),
        _ => {}
    }
}

/// The letter a landed change is marked with, and its path.
pub(crate) fn landed_file(change: &landing::FileChange) -> ((&'static str, Tone), &str) {
    match change {
        landing::FileChange::Added(path) => (("A", Tone::Success), path),
        landing::FileChange::Modified(path) => (("M", Tone::Info), path),
        landing::FileChange::Deleted(path) => (("D", Tone::Danger), path),
    }
}

/// The letter a task's own list of its changes marks a file with.
pub(crate) fn changed_letter(file: &ChangedFile) -> (&'static str, Tone) {
    match file.change {
        task_types::FileChange::Added => ("A", Tone::Success),
        task_types::FileChange::Modified => ("M", Tone::Info),
        task_types::FileChange::Deleted => ("D", Tone::Danger),
        task_types::FileChange::Other => ("R", Tone::Neutral),
    }
}

/// One changed file: its letter in a small tinted square, then its path,
/// which opens the file in the editor unless it was removed.
fn file_row(ui: &mut Ui, (letter, tone): (&str, Tone), path: &str) {
    let p = colors(ui);
    let opens = letter != "D";
    let (sense, role) = match opens {
        true => (egui::Sense::click(), egui::Role::Link),
        false => (egui::Sense::hover(), egui::Role::Label),
    };
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), 22.0), sense);
    let text = format!("{letter} {path}");
    response.widget_info(|| egui::WidgetInfo::labeled(role, true, &text));
    if response.clicked() {
        super::editor::open_later(ui.ctx(), path);
    }
    let path_color = match opens && crate::widgets::hand(ui, response).hovered() {
        true => p.accent_text,
        false => p.text_secondary,
    };
    let badge = Rect::from_min_size(pos2(rect.left(), rect.center().y - 8.0), vec2(16.0, 16.0));
    ui.painter()
        .rect_filled(badge, radius::TAG / 2, p.tone_subtle(tone));
    ui.painter().text(
        badge.center(),
        Align2::CENTER_CENTER,
        letter,
        font(10.0, Weight::MonoMedium),
        p.tone(tone),
    );
    ui.painter().text(
        pos2(badge.right() + space::S8, rect.center().y),
        Align2::LEFT_CENTER,
        path,
        Text::Mono.font(),
        path_color,
    );
}
