//! A specialist task: the card the conversation shows for it, and the
//! pieces the drawer's Tasks tab shares with it (the status pill, the
//! specialist's icon, its request for the user, the way to its changes).

use std::time::SystemTime;

use eframe::egui::{self, Align, CornerRadius, Layout, Rect, Role, Sense, Ui, Vec2, WidgetInfo};
use polywright_core::task::{TaskDisposition, TaskRecord};
use polywright_core::{Command, TaskId, TaskStatus};

use super::common::{self, door_badge};
use super::messages::icon_tile;
use super::{DrawerTab, Out, UiState};
use crate::icons::{self, Icon};
use crate::model::tasks::{self, NeedsInput, Tasks};
use crate::theme::{Text, Tone, colors, radius, space};
use crate::widgets::{Button, Size, divider, link, text_field};

/// What a task card reads.
pub(crate) struct TaskCard<'a> {
    /// The task.
    pub(crate) task: &'a TaskId,
    /// The specialist, as the conversation announced it.
    pub(crate) specialist: &'a str,
    /// The title, as the conversation announced it.
    pub(crate) title: &'a str,
    /// Every task the shell knows.
    pub(crate) tasks: &'a Tasks,
    /// When the task's result was posted, if it has been.
    pub(crate) finished: Option<SystemTime>,
    /// The time now.
    pub(crate) wall: SystemTime,
}

/// The side of a task's specialist icon tile.
pub(crate) const TILE: f32 = 32.0;

/// What a task card's way to its details says.
pub(crate) const DETAILS: &str = "Details";

/// What the button to a finished task's changes says.
pub(crate) const REVIEW: &str = "Review changes";

/// Draw the card for one task.
pub(crate) fn show(ui: &mut Ui, card: &TaskCard<'_>, ui_state: &mut UiState, out: &mut Out<'_>) {
    common::card(ui, &mut |ui| contents(ui, card, ui_state, out));
}

fn contents(ui: &mut Ui, card: &TaskCard<'_>, ui_state: &mut UiState, out: &mut Out<'_>) {
    let p = colors(ui);
    let record = card.tasks.get(card.task);
    let status = record.map(|record| &record.status);
    let elapsed = record
        .and_then(|record| common::task_elapsed(record, card.finished, card.wall))
        .map(elapsed_text);
    let sub_agents = record.map_or(0, |record| record.sub_agents);
    header(
        ui,
        Header {
            title: card.title,
            specialist: card.specialist,
            status,
            sub_agents,
            elapsed: elapsed.as_deref(),
        },
    );
    let Some(record) = record else {
        indented(ui, &mut |ui| {
            let wait = "Waiting for the task to start…";
            ui.label(Text::Callout.color(wait, p.text_secondary));
        });
        return;
    };
    if let Some(request) = card.tasks.needs_input.get(card.task) {
        approval(ui, card.task, request, card.tasks, ui_state, out);
    }
    if let Some(refused) = card.tasks.refusals.get(card.task) {
        ui.add_space(space::S8);
        super::messages::refusal(ui, refused);
    }
    let waiting = card.tasks.needs_input.contains_key(card.task);
    let detail = stage_detail(&record.status).filter(|_| !waiting);
    indented(ui, &mut |ui| {
        ui.horizontal(|ui| {
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if link(ui, DETAILS).clicked() {
                    ui_state.drawer_tab = DrawerTab::Tasks;
                    ui_state.chat.task = Some(card.task.clone());
                }
                ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                    if let Some(detail) = &detail {
                        let line = Text::Callout.color(detail, p.text_secondary);
                        ui.add(egui::Label::new(line).truncate());
                    }
                    review(ui, record, ui_state, out);
                });
            });
        });
    });
}

/// What a task's header row shows.
pub(crate) struct Header<'a> {
    /// The task's title.
    pub(crate) title: &'a str,
    /// The specialist doing it.
    pub(crate) specialist: &'a str,
    /// Where it stands, once the record is known.
    pub(crate) status: Option<&'a TaskStatus>,
    /// How many sub-agents it runs now.
    pub(crate) sub_agents: u32,
    /// How long it has run, in words.
    pub(crate) elapsed: Option<&'a str>,
}

/// A task's header: the specialist's icon, the title, the specialist with
/// its sub-agents and the time, and the status pill on the right.
pub(crate) fn header(ui: &mut Ui, header: Header<'_>) {
    let p = colors(ui);
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = space::S12;
        icon_tile(ui, specialist_icon(header.specialist), TILE, Tone::Neutral);
        ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
            if let Some(status) = header.status {
                task_pill(ui, status);
            }
            ui.with_layout(Layout::top_down(Align::Min), |ui| {
                ui.spacing_mut().item_spacing.y = space::S2;
                let title = Text::BodyStrong.color(header.title, p.text);
                ui.add(egui::Label::new(title).truncate());
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = space::S4 + 2.0;
                    ui.label(Text::Mono.color(header.specialist, p.text_tertiary));
                    if let Some(more) = sub_agents_text(header.sub_agents) {
                        ui.label(Text::Mono.color(more, p.info));
                    }
                    if let Some(elapsed) = header.elapsed {
                        ui.label(Text::Mono.color("·", p.text_tertiary));
                        ui.label(Text::Mono.color(elapsed, p.text_tertiary));
                    }
                });
            });
        });
    });
}

/// Lay `add` out under a task's title, past its icon.
pub(crate) fn indented(ui: &mut Ui, add: &mut dyn FnMut(&mut Ui)) {
    ui.add_space(space::S4);
    ui.horizontal_top(|ui| {
        ui.add_space(TILE + space::S12);
        ui.vertical(|ui| add(ui));
    });
}

/// "+2 sub-agents" while a task runs sub-agents, and nothing otherwise.
pub(crate) fn sub_agents_text(count: u32) -> Option<String> {
    match count {
        0 => None,
        1 => Some("+1 sub-agent".to_string()),
        many => Some(format!("+{many} sub-agents")),
    }
}

/// How long a task has run, briefly: seconds, then minutes, then hours.
pub(crate) fn elapsed_text(secs: f64) -> String {
    let secs = secs as u64;
    match secs {
        0..60 => format!("{secs} s"),
        60..3600 => format!("{} min", secs / 60),
        _ => format!("{} h {:02} min", secs / 3600, secs % 3600 / 60),
    }
}

/// A task's state in a word, and its tone.
pub(crate) fn status_word(status: &TaskStatus) -> (&'static str, Tone) {
    match status {
        TaskStatus::Queued => ("Queued", Tone::Neutral),
        TaskStatus::Starting => ("Starting", Tone::Info),
        TaskStatus::Running { .. } => ("Working", Tone::Info),
        TaskStatus::NeedsAttention { .. } => ("Waiting for you", Tone::Warning),
        TaskStatus::Succeeded => ("Done", Tone::Success),
        TaskStatus::Failed { .. } => ("Failed", Tone::Danger),
        TaskStatus::Cancelled => ("Cancelled", Tone::Neutral),
    }
}

/// What a task is doing, or why it stopped, in a line: the stage it is in,
/// what it waits for, or what went wrong.
pub(crate) fn stage_detail(status: &TaskStatus) -> Option<String> {
    let first = |text: &str| text.lines().next().unwrap_or_default().trim().to_string();
    match status {
        TaskStatus::Queued => Some("Waiting for a specialist to be free".to_string()),
        TaskStatus::Starting => Some("Getting the specialist ready".to_string()),
        TaskStatus::Running { stage: Some(stage) } => Some(first(stage)),
        TaskStatus::NeedsAttention { reason } => Some(first(reason)),
        TaskStatus::Failed { message } => Some(first(message)),
        TaskStatus::Running { stage: None } | TaskStatus::Succeeded | TaskStatus::Cancelled => None,
    }
}

/// The icon for a specialist, by its name.
pub(crate) fn specialist_icon(specialist: &str) -> Icon {
    let name = specialist.to_lowercase();
    let known = [
        ("test", Icon::Check),
        ("review", Icon::Book),
        ("investig", Icon::Search),
        ("research", Icon::Search),
        ("design", Icon::Panel),
        ("doc", Icon::Book),
        ("debug", Icon::Bug),
        ("cod", Icon::Diff),
    ];
    known
        .iter()
        .find(|(part, _)| name.contains(part))
        .map_or(Icon::Sparkle, |(_, icon)| *icon)
}

/// A task's state as a small pill: a dot (an x when it failed) and the word,
/// on the state's tint. The dot breathes while the task works.
pub(crate) fn task_pill(ui: &mut Ui, status: &TaskStatus) {
    let p = colors(ui);
    let (word, tone) = status_word(status);
    let galley = egui::WidgetText::from(Text::Caption.rich(word)).into_galley(
        ui,
        Some(egui::TextWrapMode::Extend),
        f32::INFINITY,
        Text::Caption.font(),
    );
    let size = Vec2::new(galley.size().x + 10.0 + 8.0 + 6.0 + 10.0, 22.0);
    let (rect, response) = ui.allocate_exact_size(size, Sense::hover());
    response.widget_info(|| WidgetInfo::labeled(Role::Status, true, word));
    ui.painter()
        .rect_filled(rect, CornerRadius::same(radius::PILL), p.tone_subtle(tone));
    let mark = Rect::from_center_size(
        egui::pos2(rect.left() + 14.0, rect.center().y),
        Vec2::splat(8.0),
    );
    let working = matches!(status, TaskStatus::Starting | TaskStatus::Running { .. });
    let mut dot = p.tone_dot(tone);
    if working {
        let time = ui.input(|input| input.time);
        dot = dot.gamma_multiply(crate::widgets::indicator::pulse_alpha(time));
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_secs_f32(
                crate::widgets::indicator::FRAME_SECS,
            ));
    }
    if tone == Tone::Danger {
        icons::paint(ui.painter(), mark.expand(1.0), Icon::Close, dot);
    } else {
        ui.painter().circle_filled(mark.center(), 3.5, dot);
    }
    let text = egui::pos2(mark.right() + 6.0, rect.center().y - galley.size().y / 2.0);
    ui.painter().galley(text, galley, p.tone(tone));
}

/// The way to a finished task's changes: Review changes while they wait
/// for the user, and what became of them once decided.
pub(crate) fn review(ui: &mut Ui, record: &TaskRecord, ui_state: &mut UiState, out: &mut Out<'_>) {
    if !record.status.is_terminal() {
        return;
    }
    let p = colors(ui);
    let decided = match record.disposition {
        TaskDisposition::Pending => None,
        TaskDisposition::Applied => Some("Changes applied"),
        TaskDisposition::Discarded => Some("Changes discarded"),
    };
    let open = match decided {
        None => Button::secondary(REVIEW)
            .size(Size::Small)
            .trailing_icon(Icon::ArrowRight)
            .show(ui)
            .clicked(),
        Some(words) => {
            ui.label(Text::Callout.color(words, p.text_secondary));
            link(ui, "View changes").clicked()
        }
    };
    if open {
        ui_state.open_changes(&record.id, out.outbox);
    }
}

/// The note field's hint when the request offers options.
pub(crate) const OTHER_OPTION_HINT: &str = "To pick another option, Deny and name it here";

/// What the Allow button says: what it chooses, when the request says.
pub(crate) fn approve_label(choice: Option<&str>) -> String {
    match choice {
        Some(choice) => format!("Allow: {choice}"),
        None => "Allow".to_string(),
    }
}

/// A specialist's request, inline: what it asks in plain words, how
/// reversible yes is, the options it offers, an optional note, and Allow
/// (saying what it chooses) or Deny.
pub(crate) fn approval(
    ui: &mut Ui,
    task: &TaskId,
    request: &NeedsInput,
    tasks: &Tasks,
    ui_state: &mut UiState,
    out: &mut Out<'_>,
) {
    let p = colors(ui);
    ui.add_space(space::S12);
    divider(ui);
    ui.add_space(space::S12);
    ui.horizontal(|ui| {
        ui.label(Text::Label.color("The specialist asks", p.text_tertiary));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            door_badge(ui, request.door);
        });
    });
    ui.add_space(space::S4);
    let ask = tasks::ask(&request.prompt);
    // Allow names its choice among options; a tool's whole command would
    // not fit on a button.
    let approve = ask.approve.as_deref().filter(|_| !ask.options.is_empty());
    if !ask.text.is_empty() {
        super::messages::markdown(ui, &ask.text);
    }
    for option in &ask.options {
        ui.horizontal(|ui| {
            let chosen = approve == Some(option.as_str());
            let (mark, color) = if chosen {
                (Icon::Check, p.success)
            } else {
                (Icon::Dot, p.text_tertiary)
            };
            icons::show(ui, mark, 12.0, color);
            ui.label(Text::Callout.color(option, p.text_secondary));
            if chosen {
                ui.label(Text::Caption.color("Allow picks this", p.text_tertiary));
            }
        });
    }
    ui.add_space(space::S8);
    if tasks.answering.contains(task) {
        ui.horizontal(|ui| {
            crate::widgets::spinner(ui, 12.0);
            let sent = "Answer sent. Waiting for the specialist…";
            ui.label(Text::Callout.color(sent, p.text_secondary));
        });
        return;
    }
    let note = ui_state.task_notes.entry(task.clone()).or_default();
    let hint = if ask.options.is_empty() {
        "Add a note for the specialist (optional)"
    } else {
        OTHER_OPTION_HINT
    };
    text_field(ui, note, "Note (optional)", hint);
    let mut answer = None;
    ui.add_space(space::S8);
    super::messages::trailing(ui, &mut |ui| {
        let label = approve_label(approve);
        if Button::primary(label).size(Size::Small).show(ui).clicked() {
            answer = Some(true);
        }
        if Button::secondary("Deny")
            .size(Size::Small)
            .show(ui)
            .clicked()
        {
            answer = Some(false);
        }
    });
    if let Some(approve) = answer {
        let note = ui_state.task_notes.remove(task).unwrap_or_default();
        let note = note.trim();
        out.outbox.push(Command::AnswerTask {
            task: task.clone(),
            interaction: request.interaction.clone(),
            approve,
            note: (!note.is_empty()).then(|| note.to_string()),
        });
    }
}

#[cfg(test)]
mod tests;
