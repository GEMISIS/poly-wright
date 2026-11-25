//! The drawer's Tasks tab: the project's tasks grouped by what they need
//! (Needs you, Running, Done), and one task in detail: what it was asked,
//! where it stands, what it asks the user, what it did, and where its
//! changes stand, or the way to stop it.

use eframe::egui::{self, Align, Layout, Ui};
use polywright_core::TaskStatus;
use polywright_core::task::TaskRecord;

use super::Ctx;
use super::agents::{self, Clock};
use crate::icons::Icon;
use crate::model::Model;
use crate::model::tasks::Tasks;
use crate::theme::{Text, colors, space};
use crate::views::common::task_elapsed;
use crate::views::landing::card_line;
use crate::views::messages::{markdown, refusal};
use crate::views::task_card::{self, Header, approval, elapsed_text, task_detail, tell};
use crate::views::{Out, UiState};
use crate::widgets::{
    CardOpts, IconButton, card, disclosure, empty_state, section_label, skeleton, text_link,
};

/// What the back button of a task's details is called.
pub(crate) const BACK: &str = "Back to tasks";

/// What the empty Tasks tab says.
pub(crate) const NO_TASKS: &str = "No tasks yet";

/// What the empty Tasks tab explains.
pub(crate) const NO_TASKS_BODY: &str = "When the Project Agent hands work to a specialist, it \
    shows up here: its progress, anything it needs from you, and what it changed.";

/// The section of a task's details listing the calls allowed without
/// asking.
pub(crate) const ALLOWED: &str = "Allowed without asking";

/// The section of the list holding the steps that wait for the one before.
pub(crate) const QUEUED: &str = "Queued";

/// The groups the list shows, in order.
pub(crate) const GROUPS: [&str; 3] = ["Needs you", "Running", "Done"];

/// Draw the Tasks tab: one task's details if one is chosen and known, the
/// list otherwise.
pub(super) fn show(ui: &mut Ui, ctx: &mut Ctx<'_>) {
    let chosen = ctx.ui_state.chat.task.clone();
    let record = chosen.and_then(|task| ctx.model.tasks.get(&task).cloned());
    match record {
        Some(record) => detail(ui, ctx, &record),
        None => {
            ctx.ui_state.chat.task = None;
            list(ui, ctx);
        }
    }
}

/// Which group a task belongs in: 0 when it needs the user, 1 while it
/// runs, 2 once it has ended.
pub(crate) fn group(record: &TaskRecord, tasks: &Tasks) -> usize {
    let waiting = matches!(record.status, TaskStatus::NeedsAttention { .. })
        || tasks.needs_input.contains_key(&record.id);
    if waiting {
        0
    } else if record.status.is_terminal() {
        2
    } else {
        1
    }
}

/// The tasks, grouped, newest first in each group.
fn list(ui: &mut Ui, ctx: &mut Ctx<'_>) {
    let tasks = &ctx.model.tasks;
    if tasks.records.is_empty() {
        if tasks.loading {
            for _ in 0..3 {
                ui.add_space(space::S12);
                skeleton(ui, egui::vec2(ui.available_width(), 56.0));
            }
        } else {
            ui.add_space(space::S32);
            empty_state(ui, Icon::Tasks, NO_TASKS, NO_TASKS_BODY, None);
        }
        return;
    }
    let mut records: Vec<&TaskRecord> = tasks.records.iter().collect();
    records.sort_by_key(|record| std::cmp::Reverse(record.created_at));
    let mut chosen = None;
    let mut reveal = false;
    egui::ScrollArea::vertical()
        .id_salt("polywright-drawer-tasks")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            queued(ui, tasks);
            for (index, label) in GROUPS.iter().enumerate() {
                let group: Vec<&&TaskRecord> = records
                    .iter()
                    .filter(|record| group(record, tasks) == index)
                    .collect();
                if group.is_empty() {
                    continue;
                }
                ui.add_space(space::S12);
                section_label(ui, label);
                ui.add_space(space::S8);
                for record in group {
                    let finished = ctx.model.conversation.finished.get(&record.id).copied();
                    let (card, agents) = row(ui, record, tasks, finished, ctx.wall);
                    if card.clicked() || agents {
                        chosen = Some(record.id.clone());
                    }
                    reveal |= agents;
                    ui.add_space(space::S8);
                }
            }
        });
    if chosen.is_some() {
        ctx.ui_state.chat.task = chosen;
        ctx.ui_state.chat.confirm_stop = None;
        ctx.ui_state.chat.agents.reveal = reveal;
    }
}

/// The steps of plans in order that wait for the step before them: each
/// its agent and title, and what it follows. They are no tasks yet.
fn queued(ui: &mut Ui, tasks: &Tasks) {
    let waiting: Vec<(&str, &str)> = tasks
        .chains
        .iter()
        .flat_map(|chain| chain.queued())
        .collect();
    if waiting.is_empty() {
        return;
    }
    let p = colors(ui);
    ui.add_space(space::S12);
    section_label(ui, QUEUED);
    ui.add_space(space::S8);
    for (label, after) in waiting {
        let opts = CardOpts {
            padding: space::S12,
            name: label,
            ..CardOpts::default()
        };
        card(ui, opts, |ui| {
            ui.add(egui::Label::new(Text::Body.rich(label)).wrap());
            let follows = polywright_core::chain::queued_after(after);
            ui.add(egui::Label::new(Text::Callout.color(follows, p.text_secondary)).wrap());
        });
        ui.add_space(space::S8);
    }
}

/// One task in the list, as a card that opens its details, and whether
/// its sub-agents link was clicked, which opens them at its Agents tree.
fn row(
    ui: &mut Ui,
    record: &TaskRecord,
    tasks: &Tasks,
    finished: Option<std::time::SystemTime>,
    wall: std::time::SystemTime,
) -> (egui::Response, bool) {
    let elapsed = task_elapsed(record, finished, wall).map(elapsed_text);
    let opts = CardOpts {
        interactive: true,
        padding: space::S12,
        name: &record.title,
        ..CardOpts::default()
    };
    let mut agents = false;
    let card = card(ui, opts, |ui| {
        let clicked = task_card::header(
            ui,
            Header {
                title: &record.title,
                specialist: &record.specialist,
                status: Some(&record.status),
                sub_agents: record.sub_agents,
                agents: tasks.agents.tree(&record.id).is_some(),
                elapsed: elapsed.as_deref(),
                details: false,
            },
        );
        agents = clicked.agents;
    });
    (card, agents)
}

/// One task in detail.
fn detail(ui: &mut Ui, ctx: &mut Ctx<'_>, record: &TaskRecord) {
    let p = colors(ui);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = space::S4;
        if IconButton::new(Icon::ArrowLeft, BACK).show(ui).clicked() {
            ctx.ui_state.chat.task = None;
            ctx.ui_state.chat.confirm_stop = None;
        }
        ui.label(Text::Callout.color("All tasks", p.text_secondary));
    });
    ui.add_space(space::S12);
    let finished = ctx.model.conversation.finished.get(&record.id).copied();
    let elapsed = task_elapsed(record, finished, ctx.wall).map(elapsed_text);
    let model = &*ctx.model;
    let ui_state = &mut *ctx.ui_state;
    let mut out = Out {
        outbox: &mut *ctx.outbox,
    };
    let clock = Clock::new(ctx.now, ctx.wall);
    egui::ScrollArea::vertical()
        .id_salt("polywright-drawer-task")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            let opts = CardOpts {
                padding: space::S12,
                ..CardOpts::default()
            };
            card(ui, opts, |ui| {
                let clicked = task_card::header(
                    ui,
                    Header {
                        title: &record.title,
                        specialist: &record.specialist,
                        status: Some(&record.status),
                        sub_agents: record.sub_agents,
                        agents: model.tasks.agents.tree(&record.id).is_some(),
                        elapsed: elapsed.as_deref(),
                        details: false,
                    },
                );
                ui_state.chat.agents.reveal |= clicked.agents;
                if let Some(detail) = task_detail(&model.tasks, record, ui_state.watch) {
                    task_card::indented(ui, &mut |ui| {
                        let line = Text::Callout.color(&detail, p.text_secondary);
                        ui.add(egui::Label::new(line).wrap());
                    });
                }
            });
            body(ui, record, model, ui_state, &mut out, clock);
        });
}

/// What a task's details show under its header.
fn body(
    ui: &mut Ui,
    record: &TaskRecord,
    model: &Model,
    ui_state: &mut UiState,
    out: &mut Out<'_>,
    clock: Clock,
) {
    let p = colors(ui);
    let tasks = &model.tasks;
    if let Some(request) = tasks.needs_input.get(&record.id) {
        approval(ui, &record.id, request, tasks, ui_state, out);
    }
    if let Some(refused) = tasks.refusals.get(&record.id) {
        ui.add_space(space::S8);
        refusal(ui, refused);
    }
    section(ui, "Request");
    markdown(ui, &record.instructions);
    if !record.constraints.is_empty() {
        section(ui, "Constraints");
        let list: Vec<String> = record
            .constraints
            .iter()
            .map(|constraint| format!("- {constraint}"))
            .collect();
        markdown(ui, &list.join("\n"));
    }
    let state = agents::Section {
        tree_ui: &mut ui_state.chat.agents,
        pictures: &mut ui_state.attachments,
    };
    let shown = agents::section(ui, record, model, state, out, clock);
    if let Some(path) = ui_state.chat.agents.open_file.take() {
        ui_state.open_file(&path);
    }
    if let (false, Some(line)) = (shown, sub_agents_line(record.sub_agents)) {
        section(ui, "Sub-agents");
        ui.label(Text::Callout.color(line, p.text_secondary));
    }
    if !record.auto_approved.is_empty() {
        section(ui, ALLOWED);
        for call in &record.auto_approved {
            let call = Text::MonoSmall.color(call, p.text_secondary);
            ui.add(egui::Label::new(call).truncate());
        }
    }
    if let Some(result) = &record.result {
        section(ui, "Result");
        markdown(ui, &result.summary);
        if !result.changed_files.is_empty() {
            ui.add_space(space::S8);
            for file in &result.changed_files {
                let open = file.change != polywright_core::task::FileChange::Deleted;
                if file_line(ui, &file.path, open, PATH_CHARS) {
                    ui_state.open_file(&file.path);
                }
            }
        }
        if let Some(line) = areas_line(&result.areas) {
            ui.add_space(space::S8);
            let line = Text::Callout.color(line, p.text_secondary);
            ui.add(egui::Label::new(line).wrap());
        }
        if let Some(report) = &result.report {
            super::report::show(ui, report);
        }
        if !result.notes.is_empty() {
            ui.add_space(space::S8);
            disclosure(ui, "Details", |ui| {
                for note in &result.notes {
                    let note = Text::Caption.color(note, p.text_tertiary);
                    ui.add(egui::Label::new(note).wrap());
                }
            });
        }
    }
    if tasks.messages.contains_key(&record.id) {
        section(ui, tell::MESSAGES);
        tell::sent(ui, &record.id, tasks, false);
    }
    if tell::can_tell(record, tasks) {
        section(ui, tell::TELL_FIELD);
        tell::field(ui, record, ui_state, out, false);
    }
    ui.add_space(space::S20);
    card_line(ui, record, tasks, ui_state, out);
    if !record.status.is_terminal() {
        // The same Stop as its card in the conversation.
        ui.horizontal(|ui| {
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                task_card::stop(ui, record, tasks, ui_state, out);
            });
        });
    }
    ui.add_space(space::S12);
}

/// The most characters of a path a task's details show; a longer one is
/// cut in the middle.
pub(crate) const PATH_CHARS: usize = 48;

/// A file's path, cut in the middle to `chars`: a link that opens it when
/// `open`, quiet text when it can't be opened (deleted, or not in the
/// project). Whether the link was clicked.
pub(crate) fn file_line(ui: &mut Ui, path: &str, open: bool, chars: usize) -> bool {
    let shown = crate::format::truncate_middle(path, chars);
    if !open {
        let p = colors(ui);
        ui.label(Text::Mono.color(shown, p.text_tertiary))
            .on_hover_text(path);
        return false;
    }
    text_link(ui, &shown, Text::Mono)
        .on_hover_text(path)
        .clicked()
}

/// What a task's details say about the areas its changes touch, when they
/// touch any.
pub(crate) fn areas_line(areas: &[String]) -> Option<String> {
    match areas {
        [] => None,
        [one] => Some(format!("Touches {one}.")),
        many => Some(format!(
            "Touches {} areas: {}.",
            many.len(),
            many.join(", ")
        )),
    }
}

/// What a task's details say about its sub-agents, while it has any.
pub(crate) fn sub_agents_line(count: u32) -> Option<String> {
    match count {
        0 => None,
        1 => Some("One sub-agent is helping with part of this task.".to_string()),
        many => Some(format!(
            "{many} sub-agents are helping with parts of this task."
        )),
    }
}

/// A section's label, with room above it.
pub(crate) fn section(ui: &mut Ui, label: &str) {
    ui.add_space(space::S20);
    section_label(ui, label);
    ui.add_space(space::S8);
}
