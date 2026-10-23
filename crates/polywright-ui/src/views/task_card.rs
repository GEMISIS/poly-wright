//! A specialist task: the card the conversation shows for it, and the
//! pieces the drawer's Tasks tab shares with it (the status pill, the
//! specialist's icon, its request for the user, where its changes stand
//! ([`super::landing`]), and telling it something ([`tell`])).

pub(crate) mod tell;

use std::time::SystemTime;

use eframe::egui::{self, Align, CornerRadius, Layout, Rect, Role, Sense, Ui, Vec2, WidgetInfo};
use polywright_core::task::TaskRecord;
use polywright_core::{Command, TaskId, TaskStatus};

use super::answers::{self, DENY, Pick};
use super::common;
use super::messages::icon_tile;
use super::{DrawerTab, Out, UiState};
use crate::detail::AgentView;
use crate::icons::{self, Icon};
use crate::model::tasks::{NeedsInput, Tasks};
use crate::screens::project::permission::request::{self, Action, Request, ToolKind};
use crate::screens::project::permission::{ANSWER, ANSWER_HINT, OPTION, chosen_option};
use crate::theme::{Text, Tone, colors, radius, space};
use crate::widgets::{
    Button, Confirm, IconButton, Size, chip, confirm_popover_keep, divider, text_field, text_link,
};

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

/// What the button to the one panel a task the user asked for landed says.
pub(crate) const OPEN_PANEL: &str = "Open panel";

/// The panels the user asked `task` for that have landed, as their id and
/// what the button to each says: "Open panel" for one, "Open Roadmap" for
/// each of several.
pub(crate) fn open_panels(tasks: &Tasks, task: &TaskId) -> Vec<(String, String)> {
    let landed = tasks.panels.get(task).filter(|panels| panels.asked);
    let landed = landed.map_or(&[][..], |panels| panels.landed.as_slice());
    landed
        .iter()
        .map(|(id, title)| {
            let label = match landed.len() {
                1 => OPEN_PANEL.to_string(),
                _ => format!("Open {title}"),
            };
            (id.clone(), label)
        })
        .collect()
}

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
    let clicked = header(
        ui,
        Header {
            title: card.title,
            specialist: card.specialist,
            status,
            sub_agents,
            agents: card.tasks.agents.tree(card.task).is_some(),
            elapsed: elapsed.as_deref(),
            details: record.is_some(),
        },
    );
    if clicked.details {
        ui_state.drawer_tab = DrawerTab::Tasks;
        ui_state.chat.task = Some(card.task.clone());
    }
    if clicked.agents {
        reveal_agents(ui_state, card.task);
    }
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
    let detail = task_detail(card.tasks, record, ui_state.watch).filter(|_| !waiting);
    let line = |ui: &mut Ui, detail: &str| {
        let line = Text::Callout.color(detail, p.text_secondary);
        ui.add(egui::Label::new(line).truncate().selectable(true));
    };
    let can_tell = tell::can_tell(record, card.tasks);
    indented(ui, &mut |ui| {
        if record.status.is_terminal() {
            // What went wrong, if anything, what it cost, then where its
            // changes stand.
            detail.iter().for_each(|detail| line(ui, detail));
            cost_line(record).iter().for_each(|cost| line(ui, cost));
            super::landing::card_line(ui, record, card.tasks, ui_state, out);
            tell::sent(ui, card.task, card.tasks, true);
        } else {
            // Stop and the ⋯ menu keep the row's right edge; what the task
            // is doing fills the rest.
            ui.horizontal(|ui| {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    stop(ui, record, card.tasks, ui_state, out);
                    if can_tell {
                        tell::menu(ui, record, ui_state);
                    }
                    ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                        detail.iter().for_each(|detail| line(ui, detail));
                    });
                });
            });
            tell::sent(ui, card.task, card.tasks, true);
            if can_tell && ui_state.chat.telling.as_ref() == Some(card.task) {
                ui.add_space(space::S4);
                if tell::field(ui, record, ui_state, out, true) {
                    ui_state.chat.telling = None;
                }
            }
        }
        auto_approved(ui, record);
        let panels = open_panels(card.tasks, card.task);
        if !panels.is_empty() {
            ui.add_space(space::S8);
            ui.horizontal_wrapped(|ui| {
                for (view, label) in panels {
                    let open = Button::secondary(label).icon(Icon::Panel).size(Size::Small);
                    if open.show(ui).clicked() {
                        ui_state.page = super::Page::Panel(view);
                    }
                }
            });
        }
    });
}

/// What a finished task cost, when its run said: `Cost: $0.29`.
pub(crate) fn cost_line(record: &TaskRecord) -> Option<String> {
    let micros = record.result.as_ref()?.cost_micros?;
    Some(format!("Cost: {}", crate::format::dollars(micros)))
}

/// What a running task's Stop button says, and its confirmation's.
pub(crate) const STOP: &str = "Stop";

/// What a running task's Stop says once it was asked for.
pub(crate) const STOPPING: &str = "Stopping…";

/// The way out of Stop's confirmation.
pub(crate) const KEEP_GOING: &str = "Keep going";

/// What Stop's confirmation says happens.
pub(crate) const STOP_BODY: &str = "What it did so far is discarded.";

/// What Stop's confirmation asks, about the task `title`.
pub(crate) fn stop_question(title: &str) -> String {
    format!("Stop “{title}”?")
}

/// What screen readers call the Stop of the task `title`.
pub(crate) fn stop_name(title: &str) -> String {
    format!("{STOP} {title}")
}

/// A running task's Stop: a quiet button that asks first, in a popover
/// (Stop / Keep going), and then sends [`Command::StopTask`]. Once sent it
/// reads "Stopping…" until the task ends or the stop is refused.
pub(crate) fn stop(
    ui: &mut Ui,
    record: &TaskRecord,
    tasks: &Tasks,
    ui_state: &mut UiState,
    out: &mut Out<'_>,
) {
    let p = colors(ui);
    if tasks.cancelling.contains(&record.id) {
        ui.label(Text::Callout.color(STOPPING, p.text_tertiary));
        return;
    }
    let button = Button::ghost(STOP)
        .icon(Icon::Stop)
        .size(Size::Small)
        .name(stop_name(&record.title))
        .show(ui);
    if button.clicked() {
        ui_state.chat.confirm_stop = Some(record.id.clone());
    }
    let mine = ui_state.chat.confirm_stop.as_ref() == Some(&record.id);
    let mut open = mine;
    let question = stop_question(&record.title);
    let confirm = Confirm {
        title: &question,
        body: STOP_BODY,
        confirm: STOP,
        destructive: true,
    };
    if confirm_popover_keep(&button, &mut open, confirm, KEEP_GOING) == Some(true) {
        out.outbox.push(Command::StopTask(record.id.clone()));
    }
    if mine && !open {
        ui_state.chat.confirm_stop = None;
    }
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
    /// Whether its agents' tree is known, so the sub-agents it runs are a
    /// link to it.
    pub(crate) agents: bool,
    /// How long it has run, in words.
    pub(crate) elapsed: Option<&'a str>,
    /// Whether a chevron after the status leads to the task's details.
    pub(crate) details: bool,
}

/// What was clicked on a task's header.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct Clicked {
    /// The way to its details.
    pub(crate) details: bool,
    /// Its sub-agents, the way to its Agents tree.
    pub(crate) agents: bool,
}

/// Open the drawer on `task`'s details, at its Agents tree, as its
/// sub-agents link does.
pub(crate) fn reveal_agents(ui_state: &mut UiState, task: &TaskId) {
    ui_state.drawer_open = true;
    ui_state.drawer_tab = DrawerTab::Tasks;
    ui_state.chat.task = Some(task.clone());
    ui_state.chat.agents.reveal = true;
}

/// What screen readers call the sub-agents link of a task's header.
pub(crate) const SEE_AGENTS: &str = "See its agents";

/// A task's header: the specialist's icon, the title, the specialist with
/// its sub-agents and the time, and the status pill on the right, with the
/// way to its details after it when asked for. The sub-agents are a link
/// to its Agents tree once that is known. Returns what was clicked.
pub(crate) fn header(ui: &mut Ui, header: Header<'_>) -> Clicked {
    let p = colors(ui);
    let mut details = false;
    let mut agents = false;
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = space::S12;
        icon_tile(ui, specialist_icon(header.specialist), TILE, Tone::Neutral);
        ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
            if header.details {
                ui.spacing_mut().item_spacing.x = space::S4;
                let more = IconButton::new(Icon::ChevronRight, DETAILS).size(Size::Small);
                details = more.show(ui).clicked();
            }
            if let Some(status) = header.status {
                task_pill(ui, status);
            }
            ui.spacing_mut().item_spacing.x = space::S12;
            ui.with_layout(Layout::top_down(Align::Min), |ui| {
                ui.spacing_mut().item_spacing.y = space::S2;
                let title = Text::BodyStrong.color(header.title, p.text);
                ui.add(egui::Label::new(title).truncate().selectable(true));
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = space::S4 + 2.0;
                    ui.label(Text::Mono.color(header.specialist, p.text_tertiary));
                    match (sub_agents_text(header.sub_agents), header.agents) {
                        (Some(more), true) => {
                            let link = text_link(ui, &more, Text::Mono);
                            agents = link.on_hover_text(SEE_AGENTS).clicked();
                        }
                        (Some(more), false) => {
                            ui.label(Text::Mono.color(more, p.info));
                        }
                        (None, _) => {}
                    }
                    if let Some(elapsed) = header.elapsed {
                        ui.label(Text::Mono.color("·", p.text_tertiary));
                        ui.label(Text::Mono.color(elapsed, p.text_tertiary));
                    }
                });
            });
        });
    });
    Clicked { details, agents }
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
        TaskStatus::Cancelled => ("Stopped", Tone::Neutral),
    }
}

/// What a task is doing, or why it stopped, in a line: what it is doing
/// now, worded for how the user watches agents work ([`crate::doing`]),
/// what it waits for, or what went wrong.
pub(crate) fn task_detail(tasks: &Tasks, record: &TaskRecord, view: AgentView) -> Option<String> {
    match &record.status {
        TaskStatus::Running { stage } => tasks.running_words(&record.id, stage.as_ref(), view),
        status => stage_detail(status),
    }
}

/// Why a task that is not running waits, or what went wrong, in a line.
pub(crate) fn stage_detail(status: &TaskStatus) -> Option<String> {
    let first = |text: &str| text.lines().next().unwrap_or_default().trim().to_string();
    match status {
        TaskStatus::Queued => Some("Waiting for a specialist to be free".to_string()),
        TaskStatus::Starting => Some("Getting the specialist ready".to_string()),
        TaskStatus::NeedsAttention { reason } => Some(first(reason)),
        TaskStatus::Failed { message } => Some(first(message)),
        TaskStatus::Running { .. } | TaskStatus::Succeeded | TaskStatus::Cancelled => None,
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

/// The note field's hint when the request offers options.
pub(crate) const OTHER_OPTION_HINT: &str =
    "None of these fits? Deny and say what would, and the specialist rethinks it";

/// What the note field for Deny is called.
pub(crate) const WHY_NOT: &str = "Why not";

/// The note field's hint otherwise.
pub(crate) const NOTE_HINT: &str = "Why not? The specialist reads this and tries another way";

/// What Allow says: what it chooses, when the request says.
pub(crate) fn approve_label(choice: Option<&str>) -> String {
    match choice {
        Some(choice) => format!("Allow: {choice}"),
        None => "Allow".to_string(),
    }
}

/// A request in one line: the tool's verb and its arguments, such as
/// "Run npm test", or the question's first line.
pub(crate) fn request_line(read: &Request) -> String {
    match &read.action {
        Some(Action {
            kind,
            arguments: Some(arguments),
            what,
            ..
        }) => {
            let verb = match kind {
                ToolKind::Command => "Run".to_string(),
                ToolKind::Write => "Write".to_string(),
                ToolKind::Edit => "Edit".to_string(),
                ToolKind::Other => format!("{what}:"),
            };
            let arguments = arguments.split_whitespace().collect::<Vec<_>>().join(" ");
            format!("{verb} {arguments}")
        }
        Some(action) => action.what.clone(),
        None => read
            .text
            .lines()
            .next()
            .unwrap_or_default()
            .trim()
            .to_string(),
    }
}

/// How many calls were allowed without asking, in words.
pub(crate) fn auto_approved_text(count: usize) -> String {
    match count {
        1 => "1 call allowed without asking".to_string(),
        many => format!("{many} calls allowed without asking"),
    }
}

/// The quiet record of the calls allowed without asking: a line, with
/// each call in its tooltip.
pub(crate) fn auto_approved(ui: &mut Ui, record: &TaskRecord) {
    if record.auto_approved.is_empty() {
        return;
    }
    let p = colors(ui);
    let calls = record.auto_approved.join("\n");
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = space::S4 + 2.0;
        icons::show(ui, Icon::Check, 12.0, p.text_tertiary);
        let words = auto_approved_text(record.auto_approved.len());
        ui.label(Text::Caption.color(words, p.text_tertiary))
            .on_hover_text(calls);
    });
}

/// A specialist's request, compact: the request in one line, and Deny ▾
/// and Allow ▾ on the right. Deny's menu opens a note; Allow's holds the
/// wider scopes the request offers and, for a tool, "Allow everything
/// from now on", confirmed first.
pub(crate) fn approval(
    ui: &mut Ui,
    task: &TaskId,
    request: &NeedsInput,
    tasks: &Tasks,
    ui_state: &mut UiState,
    out: &mut Out<'_>,
) {
    ui.add_space(space::S12);
    divider(ui);
    ui.add_space(space::S12);
    let mut read = request::read(&request.prompt);
    // A choice made for an earlier question of the same task is not this
    // one's answer.
    let chosen = ui_state.answers.chosen.get(task);
    if let Some(chosen) = chosen.filter(|chosen| read.options.contains(chosen)) {
        read.approve = Some(chosen.clone());
    }
    let mut pick = None;
    let mut everything = false;
    indented(ui, &mut |ui| {
        let drawn = answer_row(ui, task, request, &read, tasks, ui_state);
        pick = drawn.0;
        everything = drawn.1;
    });
    if everything {
        pick = Some(Pick::AllowAll);
    } else if pick == Some(Pick::AllowAll) {
        // Chosen from the menu: confirmed first.
        ui_state.answers.confirming = Some(task.clone());
        pick = None;
    }
    match pick {
        Some(Pick::Tell) => {
            ui_state.answers.telling.insert(task.clone());
        }
        Some(pick) => {
            let note = ui_state.task_notes.remove(task).unwrap_or_default();
            let note = note.trim();
            let note = (!note.is_empty()).then(|| note.to_string());
            ui_state.answers.telling.remove(task);
            match chosen_option(&read, pick) {
                Some(option) => out.outbox.push(answers::choose(task, request, option)),
                None => out
                    .outbox
                    .extend(answers::commands(task, request, pick, note)),
            }
            ui_state.answers.chosen.remove(task);
        }
        None => {}
    }
}

/// The request in a line and the ways to answer it, under the task's
/// title. Returns what the user picked and whether they confirmed letting
/// agents run commands without asking.
fn answer_row(
    ui: &mut Ui,
    task: &TaskId,
    request: &NeedsInput,
    read: &Request,
    tasks: &Tasks,
    ui_state: &mut UiState,
) -> (Option<Pick>, bool) {
    let p = colors(ui);
    let line = request_line(read);
    let full = if read.text.is_empty() {
        line.clone()
    } else {
        read.text.clone()
    };
    ui.add(
        egui::Label::new(Text::Body.color(&line, p.text))
            .truncate()
            .selectable(true),
    )
    .on_hover_text(full);
    ui.add_space(space::S8);
    if tasks.answering.contains(task) {
        ui.horizontal(|ui| {
            crate::widgets::spinner(ui, 12.0);
            let sent = "Answer sent. Waiting for the specialist…";
            ui.label(Text::Callout.color(sent, p.text_secondary));
        });
        return (None, false);
    }
    let telling = ui_state.answers.telling.contains(task);
    if !telling && !read.options.is_empty() {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = Vec2::splat(space::S4 + 2.0);
            for option in &read.options {
                let selected = read.approve.as_deref() == Some(option.as_str());
                let name = format!("{OPTION}: {option}");
                if chip(ui, option, selected, &name).clicked() {
                    ui_state.answers.chosen.insert(task.clone(), option.clone());
                }
            }
        });
        ui.add_space(space::S8);
    }
    let mut pick = None;
    let mut everything = false;
    if telling || read.words {
        let note = ui_state.task_notes.entry(task.clone()).or_default();
        let (name, hint) = match (telling, read.options.is_empty()) {
            (false, _) => (ANSWER, ANSWER_HINT),
            (true, true) => (WHY_NOT, NOTE_HINT),
            (true, false) => (WHY_NOT, OTHER_OPTION_HINT),
        };
        text_field(ui, note, name, hint);
        ui.add_space(space::S8);
    }
    if telling {
        super::messages::trailing(ui, &mut |ui| {
            if Button::primary(DENY).size(Size::Small).show(ui).clicked() {
                pick = Some(Pick::Deny);
            }
            if Button::secondary("Cancel")
                .size(Size::Small)
                .show(ui)
                .clicked()
            {
                ui_state.answers.telling.remove(task);
            }
        });
    } else {
        let scopes = answers::scopes(request);
        let allow = if scopes.is_empty() {
            approve_label(read.approve.as_deref())
        } else {
            answers::ALLOW_ONCE.to_string()
        };
        let mut menu = None;
        super::messages::trailing(ui, &mut |ui| {
            let drawn = answers::buttons(
                ui,
                &answers::Buttons {
                    allow: &allow,
                    scopes: &scopes,
                    allow_all: read.action.is_some(),
                    size: Size::Small,
                    sending: None,
                    answering: false,
                },
            );
            pick = drawn.pick;
            menu = drawn.allow_menu;
        });
        if let Some(menu) = menu {
            let mut open = ui_state.answers.confirming.as_ref() == Some(task);
            let confirmed = answers::confirm_all(&menu, &mut open);
            ui_state.answers.confirming = open.then(|| task.clone());
            everything = confirmed;
        }
    }
    (pick, everything)
}

#[cfg(test)]
mod tests;
