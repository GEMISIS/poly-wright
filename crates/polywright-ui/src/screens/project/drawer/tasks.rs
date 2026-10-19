//! The drawer's Tasks tab: the project's tasks grouped by what they need
//! (Needs you, Running, Done), and one task in detail: what it was asked,
//! where it stands, what it asks the user, what it did, and the ways to
//! its changes or to cancel it.

use eframe::egui::{self, Align, Layout, Ui};
use polywright_core::task::TaskRecord;
use polywright_core::{Command, TaskStatus};

use super::Ctx;
use crate::icons::Icon;
use crate::model::tasks::Tasks;
use crate::theme::{Text, colors, space};
use crate::views::common::task_elapsed;
use crate::views::messages::{markdown, refusal};
use crate::views::task_card::{self, Header, approval, elapsed_text, review, stage_detail};
use crate::views::{Out, UiState};
use crate::widgets::{
    Button, CardOpts, Confirm, IconButton, Size, card, confirm_popover, disclosure, empty_state,
    section_label, skeleton, text_link,
};

/// What the back button of a task's details is called.
pub(crate) const BACK: &str = "Back to tasks";

/// What the empty Tasks tab says.
pub(crate) const NO_TASKS: &str = "No tasks yet";

/// What the empty Tasks tab explains.
pub(crate) const NO_TASKS_BODY: &str = "When the Project Agent hands work to a specialist, it \
    shows up here: its progress, anything it needs from you, and its changes to review.";

/// What a task's Cancel button and its confirmation say.
pub(crate) const CANCEL: &str = "Cancel task";

/// The section of a task's details listing the calls allowed without
/// asking.
pub(crate) const ALLOWED: &str = "Allowed without asking";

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
    egui::ScrollArea::vertical()
        .id_salt("polywright-drawer-tasks")
        .auto_shrink([false, false])
        .show(ui, |ui| {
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
                    if row(ui, record, finished, ctx.wall).clicked() {
                        chosen = Some(record.id.clone());
                    }
                    ui.add_space(space::S8);
                }
            }
        });
    if chosen.is_some() {
        ctx.ui_state.chat.task = chosen;
        ctx.ui_state.chat.confirm_cancel = false;
    }
}

/// One task in the list, as a card that opens its details.
fn row(
    ui: &mut Ui,
    record: &TaskRecord,
    finished: Option<std::time::SystemTime>,
    wall: std::time::SystemTime,
) -> egui::Response {
    let elapsed = task_elapsed(record, finished, wall).map(elapsed_text);
    let opts = CardOpts {
        interactive: true,
        padding: space::S12,
        name: &record.title,
        ..CardOpts::default()
    };
    card(ui, opts, |ui| {
        task_card::header(
            ui,
            Header {
                title: &record.title,
                specialist: &record.specialist,
                status: Some(&record.status),
                sub_agents: record.sub_agents,
                elapsed: elapsed.as_deref(),
                details: false,
            },
        );
    })
}

/// One task in detail.
fn detail(ui: &mut Ui, ctx: &mut Ctx<'_>, record: &TaskRecord) {
    let p = colors(ui);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = space::S4;
        if IconButton::new(Icon::ArrowLeft, BACK).show(ui).clicked() {
            ctx.ui_state.chat.task = None;
            ctx.ui_state.chat.confirm_cancel = false;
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
    egui::ScrollArea::vertical()
        .id_salt("polywright-drawer-task")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            let opts = CardOpts {
                padding: space::S12,
                ..CardOpts::default()
            };
            card(ui, opts, |ui| {
                task_card::header(
                    ui,
                    Header {
                        title: &record.title,
                        specialist: &record.specialist,
                        status: Some(&record.status),
                        sub_agents: record.sub_agents,
                        elapsed: elapsed.as_deref(),
                        details: false,
                    },
                );
                if let Some(detail) = stage_detail(&record.status) {
                    task_card::indented(ui, &mut |ui| {
                        let line = Text::Callout.color(&detail, p.text_secondary);
                        ui.add(egui::Label::new(line).wrap());
                    });
                }
            });
            body(ui, record, &model.tasks, ui_state, &mut out);
        });
}

/// What a task's details show under its header.
fn body(
    ui: &mut Ui,
    record: &TaskRecord,
    tasks: &Tasks,
    ui_state: &mut UiState,
    out: &mut Out<'_>,
) {
    let p = colors(ui);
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
    if let Some(line) = sub_agents_line(record.sub_agents) {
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
                let path = crate::format::truncate_middle(&file.path, 48);
                if file.change == polywright_core::task::FileChange::Deleted {
                    ui.label(Text::Mono.color(path, p.text_tertiary));
                } else if text_link(ui, &path, Text::Mono).clicked() {
                    ui_state.open_file(&file.path);
                }
            }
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
    ui.add_space(space::S20);
    ui.horizontal(|ui| {
        review(ui, record, ui_state, out);
        if !record.status.is_terminal() {
            cancel(ui, record, tasks, ui_state, out);
        }
    });
    ui.add_space(space::S12);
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
fn section(ui: &mut Ui, label: &str) {
    ui.add_space(space::S20);
    section_label(ui, label);
    ui.add_space(space::S8);
}

/// Cancel task, confirmed first; "Cancelling…" once asked.
fn cancel(
    ui: &mut Ui,
    record: &TaskRecord,
    tasks: &Tasks,
    ui_state: &mut UiState,
    out: &mut Out<'_>,
) {
    let p = colors(ui);
    if tasks.cancelling.contains(&record.id) {
        ui.label(Text::Callout.color("Cancelling…", p.text_tertiary));
        return;
    }
    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
        let button = Button::destructive(CANCEL).size(Size::Small).show(ui);
        if button.clicked() {
            ui_state.chat.confirm_cancel = true;
        }
        let confirm = Confirm {
            title: "Cancel this task?",
            body: "The specialist stops where it is. You can ask the Project Agent to try \
                   again later.",
            confirm: CANCEL,
            destructive: true,
        };
        if confirm_popover(&button, &mut ui_state.chat.confirm_cancel, confirm) == Some(true) {
            out.outbox.push(Command::CancelTask(record.id.clone()));
        }
    });
}
