//! History: what changed in the project, newest first, and the way to undo
//! it. One timeline holds both kinds of change:
//!
//! - every change to the model (a field edited in a panel, an item an agent
//!   made, a file changed outside PolyWright), from the mutation log, each
//!   with who made it, from where, and Undo;
//! - every task's landing, with the ones still settling a conflict and the
//!   ones that did not land. The selected task shows its summary, the files
//!   it changed, Undo (or Land anyway for a task that failed, Try again for
//!   one whose landing went wrong, Decide for a file that waits), and its
//!   diff.

use std::cmp::Reverse;
use std::time::SystemTime;

use eframe::egui::{self, Align, Align2, Layout, Margin, Rect, Stroke, Ui, pos2, vec2};
use polywright_core::agents::Spend;
use polywright_core::clock::Timestamp;
use polywright_core::conversation::shown_summary;
use polywright_core::landing::{self, LandRecord};
use polywright_core::spend::spend_words;
use polywright_core::task::{self as task_types, ChangedFile, TaskRecord};
use polywright_core::timeline::{TimelineEntry, TimelineKind};
use polywright_core::worker::split_details;
use polywright_core::{Command, TaskId};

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
    Banner, Button, CardOpts, Confirm, Size, banner, card, confirm_popover_end, empty_state,
    section_label, skeleton, spinner, status_dot, tag,
};

/// How wide the task list is, in points.
const LIST_WIDTH: f32 = 300.0;

/// What the page says before anything has landed.
pub(crate) const NO_HISTORY: &str = "When a task's changes land in your project, they're listed \
    here, newest first, so you can see what changed and undo it.";

/// What the right pane says before a task is picked.
pub(crate) const PICK_TASK: &str = "Pick a change on the left to see what it did.";

/// The button that undoes a change.
pub(crate) const UNDO: &str = "Undo";

/// The button that undoes a change though what it changed changed since.
pub(crate) const UNDO_ANYWAY: &str = "Undo anyway";

/// What Undo anyway asks before it undoes.
pub(crate) const UNDO_ANYWAY_TITLE: &str = "Undo over later changes?";
/// See [`UNDO_ANYWAY_TITLE`].
pub(crate) const UNDO_ANYWAY_BODY: &str = "Later changes touched the same items. Undoing this anyway puts back what it replaced, over what they did.";
/// Its confirming button.
pub(crate) const UNDO_OVERWRITE: &str = "Undo and overwrite";

/// What an undone change says.
pub(crate) const UNDONE: &str = "Undone";

/// One row of History: a task, or a change to the model.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Row<'a> {
    /// A task's changes.
    Task(Entry<'a>),
    /// A change to the model, from the log.
    Change(&'a TimelineEntry),
}

impl Row<'_> {
    /// When it happened.
    fn at(&self) -> Timestamp {
        match self {
            Row::Task(entry) => entry.at,
            Row::Change(change) => change.at,
        }
    }
}

/// Every row History lists, newest first: the tasks, and the timeline's
/// changes to the model (its landings are the tasks').
pub(crate) fn rows<'a>(tasks: &'a Tasks, timeline: &'a [TimelineEntry]) -> Vec<Row<'a>> {
    let mut rows: Vec<Row<'a>> = entries(tasks).into_iter().map(Row::Task).collect();
    rows.extend(
        timeline
            .iter()
            .filter(|change| change.kind == TimelineKind::Mutation)
            .map(Row::Change),
    );
    rows.sort_by_key(|row| Reverse(row.at()));
    rows
}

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
    pub(crate) at: Timestamp,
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
pub(crate) fn when(at: Timestamp, wall: SystemTime) -> String {
    relative(at.into(), wall).unwrap_or_else(|| polywright_core::clock::month_day(at.utc()))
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

/// What `spend` came to so far, as every cost reads ([`spend_words`]):
/// `Spent so far: $1.24`, a floor when some of it was not priced, or
/// that the cost is unknown; `None` while nothing was spent.
pub(crate) fn spent_line(spend: &Spend) -> Option<String> {
    spend_words(spend).map(|words| format!("Spent so far: {words}"))
}

/// What the project has spent, its tasks' `tasks` and PolyWright's own
/// calls' `calls`: the whole, then how it splits when both say something,
/// such as `Tasks $8.81 · Chat $2.10`.
pub(crate) fn spent_lines(tasks: &Spend, calls: &Spend) -> Option<(String, Option<String>)> {
    let total = spent_line(&tasks.and(*calls))?;
    let split = match (spend_words(tasks), spend_words(calls)) {
        (Some(tasks), Some(calls)) => Some(format!("Tasks {tasks} · Chat {calls}")),
        _ => None,
    };
    Some((total, split))
}

/// What the project has spent, as [`spent_lines`] says it, quietly.
fn spent(ui: &mut Ui, (tasks, calls): (Spend, Spend)) {
    let Some((total, split)) = spent_lines(&tasks, &calls) else {
        return;
    };
    let p = colors(ui);
    ui.label(Text::Caption.color(total, p.text_tertiary));
    if let Some(split) = split {
        ui.label(Text::Caption.color(split, p.text_tertiary));
    }
    ui.add_space(space::S8);
}

/// Draw the History page: `tasks` and the model's `timeline`.
pub(crate) fn show(
    ui: &mut Ui,
    (tasks, timeline): (&Tasks, &[TimelineEntry]),
    ui_state: &mut UiState,
    out: &mut Out<'_>,
    wall: SystemTime,
) {
    let entries = rows(tasks, timeline);
    if entries.is_empty() {
        if tasks.loading || tasks.history_loading {
            ui.label(Text::Caption.color("Loading the history…", colors(ui).text_tertiary));
            ui.add_space(space::S8);
            for _ in 0..3 {
                skeleton(ui, vec2(LIST_WIDTH, 64.0));
                ui.add_space(space::S8);
            }
        } else {
            spent(ui, tasks.spent());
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
    let change = ui_state.selected_change;
    let found = entries.iter().find(|row| match row {
        Row::Task(entry) => change.is_none() && Some(entry.task) == selected.as_ref(),
        Row::Change(entry) => change == Some(entry.seq),
    });
    match found {
        Some(Row::Task(entry)) => detail(ui, entry, tasks, ui_state, out, wall),
        Some(Row::Change(entry)) => change_detail(ui, entry, out, wall),
        None => {
            ui.add_space(space::S48);
            empty_state(ui, Icon::Diff, "Select a task", PICK_TASK, None);
        }
    }
}

/// The list of rows, under what the project has spent.
fn list(
    ui: &mut Ui,
    (entries, spend): (&[Row<'_>], (Spend, Spend)),
    ui_state: &mut UiState,
    out: &mut Out<'_>,
) {
    spent(ui, spend);
    egui::ScrollArea::vertical()
        .id_salt("polywright-history-tasks")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = space::S8;
            for entry in entries {
                match entry {
                    Row::Task(entry) => {
                        let selected = ui_state.selected_change.is_none()
                            && ui_state.selected_task.as_ref() == Some(entry.task);
                        if row(ui, entry, selected).clicked() {
                            ui_state.selected_change = None;
                            ui_state.select_task(entry.task, out.outbox);
                        }
                    }
                    Row::Change(change) => {
                        let selected = ui_state.selected_change == Some(change.seq);
                        if change_row(ui, change, selected).clicked() {
                            ui_state.selected_change = Some(change.seq);
                        }
                    }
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

/// One change to the model in the list: what it did, and who did it.
fn change_row(ui: &mut Ui, change: &TimelineEntry, selected: bool) -> egui::Response {
    let opts = CardOpts {
        interactive: true,
        padding: space::S12,
        name: &change.summary,
        ..CardOpts::default()
    };
    let response = card(ui, opts, |ui| {
        let p = colors(ui);
        ui.spacing_mut().item_spacing.y = space::S4;
        ui.add(egui::Label::new(Text::BodyStrong.color(&change.summary, p.text)).truncate());
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = space::S8;
            ui.label(Text::Mono.color(&change.actor, p.text_tertiary));
            let (words, tone) = match change.undone {
                true => (UNDONE, Tone::Neutral),
                false => ("Applied", Tone::Success),
            };
            status_dot(ui, tone, false);
            ui.label(Text::Caption.color(words, p.tone(tone)));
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

/// The selected change to the model: what it did, who, from where, when,
/// the items it touched, and Undo (or Undo anyway).
fn change_detail(ui: &mut Ui, change: &TimelineEntry, out: &mut Out<'_>, wall: SystemTime) {
    let p = colors(ui);
    ui.horizontal_top(|ui| {
        ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
            ui.spacing_mut().item_spacing.x = space::S8;
            if change.undoable() {
                if Button::primary(UNDO).size(Size::Small).show(ui).clicked() {
                    out.outbox.push(Command::UndoEntry {
                        seq: change.seq,
                        force: false,
                    });
                }
                // Undo anyway skips the check that later changes didn't
                // touch the same items: asked first, never one click.
                let anyway = Button::ghost(UNDO_ANYWAY).size(Size::Small).show(ui);
                let asking = anyway.id.with("asking");
                let mut open = ui.data(|data| data.get_temp::<bool>(asking)) == Some(true);
                open |= anyway.clicked();
                let ask = Confirm {
                    title: UNDO_ANYWAY_TITLE,
                    body: UNDO_ANYWAY_BODY,
                    confirm: UNDO_OVERWRITE,
                    destructive: true,
                };
                if confirm_popover_end(&anyway, &mut open, ask) == Some(true) {
                    out.outbox.push(Command::UndoEntry {
                        seq: change.seq,
                        force: true,
                    });
                }
                ui.data_mut(|data| data.insert_temp(asking, open));
            }
            ui.with_layout(Layout::top_down(Align::Min), |ui| {
                let title = Text::Headline.color(&change.summary, p.text);
                ui.add(egui::Label::new(title).wrap());
                ui.add_space(space::S4);
                let line = format!(
                    "{} · {} · {}",
                    change.actor,
                    change.origin,
                    when(change.at, wall)
                );
                ui.label(Text::Caption.color(line, p.text_tertiary));
                if change.undone {
                    ui.label(Text::Caption.color(UNDONE, p.text_secondary));
                }
            });
        });
    });
    ui.add_space(space::S12);
    for key in &change.keys {
        ui.label(Text::Mono.color(key, p.text_secondary));
    }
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
